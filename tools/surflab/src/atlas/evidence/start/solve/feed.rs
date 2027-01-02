// SPDX-License-Identifier: GPL-2.0-or-later
//! Only `show` allocates paths. Nothing here alters scores, snapshots or inputs.
use super::{Node, Search};
use std::{io, rc::Rc, time::Instant};
use wosnext::{
    Result, V, check,
    labfeed::{Batch, Dot, PREVIEW_INTERVAL, PREVIEW_PATHS, Phase, TAIL},
    simulation::Player,
};

#[derive(Clone, Default)]
pub(super) struct Trail {
    // Siblings share the entire prefix; only surviving previews and exact
    // replay need to materialize a contiguous path.
    previous: Option<Rc<Trail>>,
    dots: Vec<Dot>,
    pub step: usize,
    teleports: Option<i32>,
    pub(super) width: usize,
    pub(super) round: usize,
}
impl Trail {
    pub fn extend(&self) -> Self {
        Self {
            previous: Some(Rc::new(self.clone())),
            dots: Vec::with_capacity(super::HOP),
            ..*self
        }
    }
    fn reverse(&self) -> impl Iterator<Item = &Dot> {
        std::iter::successors(Some(self), |t| t.previous.as_deref())
            .flat_map(|t| t.dots.iter().rev())
    }
    fn line(&self) -> Vec<Dot> {
        let mut dots: Vec<_> = self.reverse().copied().collect();
        dots.reverse();
        dots
    }
    pub fn prefix(&self, at: usize) -> Self {
        let mut dots = self.line();
        dots.truncate(at);
        Self {
            dots,
            ..Self::default()
        }
    }
    fn tail(&self) -> Vec<V> {
        let mut tail = Vec::with_capacity(TAIL);
        for d in self.reverse().take(TAIL) {
            tail.push(d.pos);
            if d.flags & wosnext::labfeed::CUT != 0 {
                break;
            }
        }
        tail.reverse();
        tail
    }
}

fn sample(nodes: &[Node]) -> impl Iterator<Item = &Node> {
    let n = PREVIEW_PATHS.min(nodes.len());
    (0..n).map(move |i| &nodes[(2 * i + 1) * nodes.len() / (2 * n)])
}

#[derive(Default)]
pub(super) struct Feed {
    pub enabled: bool,
    pub width: usize,
    pub round: usize,
    pub thin: bool,
    last: Option<Instant>,
}
impl Feed {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }
    pub fn note(&self, t: &mut Trail, p: &Player, step: usize) {
        if self.enabled {
            let cut = t
                .teleports
                .replace(p.teleports)
                .is_some_and(|n| n != p.teleports);
            t.dots.push(Dot::sample(p, cut, false));
            t.step = step;
            t.width = self.width;
            t.round = self.round;
        }
    }
    pub fn candidates(&self, nodes: &[Node]) -> Vec<(usize, Vec<V>)> {
        if !self.due() {
            return vec![];
        }
        sample(nodes).map(|n| (n.vis.step, n.vis.tail())).collect()
    }
    // Skip redundant previews rather than sleeping in the solver. Final
    // results bypass the throttle and always come from the full replay.
    fn due(&self) -> bool {
        self.enabled && self.last.is_none_or(|t| t.elapsed() >= PREVIEW_INTERVAL)
    }
    fn emit(&mut self, b: Batch) -> Result<()> {
        b.write_to(io::stdout().lock())?;
        self.last = Some(Instant::now());
        Ok(())
    }
    pub fn result(
        &mut self,
        t: &Trail,
        frames: &[Player],
        zero: usize,
        takeoff: Option<usize>,
        done: bool,
        steps: usize,
    ) -> Result<()> {
        let dots = t.line();
        check(frames.len() == dots.len(), "preview length diverged")?;
        // Terminal paths only ever come from the fresh replay, not a beam node.
        let mut lead = Vec::with_capacity(frames.len());
        for (i, p) in frames.iter().enumerate() {
            check(
                dots[i].pos == p.pos && dots[i].speed == p.speed(),
                "preview did not replay",
            )?;
            let cut = i > 0 && frames[i - 1].teleports != p.teleports;
            lead.push(Dot::sample(p, cut, takeoff == Some(i)));
        }
        self.emit(Batch {
            phase: if done {
                Phase::Verified
            } else {
                Phase::Partial
            },
            width: t.width as u32,
            round: t.round as u32,
            kept: 1,
            steps: steps as u32,
            zero,
            lead,
            paths: vec![],
            pruned: vec![],
        })
    }
}
impl Search<'_> {
    pub(super) fn publish(&mut self, beam: &[Node], sampled: Vec<(usize, Vec<V>)>) -> Result<()> {
        if !self.feed.due() || beam.is_empty() || (self.feed.thin && self.feed.round % 2 == 1) {
            return Ok(());
        }
        let lead = beam
            .iter()
            .min_by(|a, b| {
                self.target
                    .distance(a.state.p)
                    .total_cmp(&self.target.distance(b.state.p))
            })
            .unwrap();
        let paths = sample(beam)
            .filter(|n| n.vis.step != lead.vis.step)
            .map(|n| n.vis.tail())
            .filter(|s| s.len() > 1)
            .collect();
        let pruned = sampled
            .into_iter()
            .filter(|(id, path)| path.len() > 1 && !beam.iter().any(|n| n.vis.step == *id))
            .map(|(_, s)| s)
            .collect();
        self.feed.emit(Batch {
            phase: if self.feed.round == 0 {
                Phase::Launch
            } else {
                Phase::Search
            },
            width: self.feed.width as u32,
            round: self.feed.round as u32,
            steps: self.stats.steps as u32,
            kept: beam.len() as u32,
            zero: lead.path.len() - 1 - lead.elapsed as usize,
            lead: lead.vis.line(),
            paths,
            pruned,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forks_keep_the_full_lead_but_never_draw_a_tail_across_a_cut() {
        let feed = Feed::new(true);
        let mut start = Trail::default();
        let mut p = Player::default();
        feed.note(&mut start, &p, 1);
        let mut fork = start.extend();
        p.teleports += 1;
        p.pos[0] = 128.;
        feed.note(&mut fork, &p, 2);
        let mut end = fork.extend();
        p.pos[0] += 1.;
        feed.note(&mut end, &p, 3);
        assert_eq!(end.line().len(), 3);
        assert_eq!(end.tail(), vec![[128., 0., 0.], p.pos]);
        assert_eq!(end.prefix(2).line(), fork.line());
        assert_eq!(start.line().len(), 1);
    }
}

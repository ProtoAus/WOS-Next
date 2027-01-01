// SPDX-License-Identifier: GPL-2.0-or-later
//! Only `show` allocates paths. Nothing here alters scores, snapshots or inputs.
use super::{Node, Search};
use std::{
    io, thread,
    time::{Duration, Instant},
};
use wosnext::{
    Result, V, check,
    labfeed::{Batch, Dot, PATHS, Phase, TAIL},
    simulation::Player,
};

#[derive(Clone, Default)]
pub(super) struct Trail {
    pub dots: Vec<Dot>,
    pub step: usize,
    teleports: Option<i32>,
    pub(super) width: usize,
    pub(super) round: usize,
}
impl Trail {
    pub fn extend(&self) -> Self {
        let mut dots = Vec::with_capacity(self.dots.len() + super::HOP);
        dots.extend_from_slice(&self.dots);
        Self { dots, ..*self }
    }
    fn tail(&self) -> Vec<V> {
        let tail = &self.dots[self.dots.len().saturating_sub(TAIL)..];
        let last = tail
            .iter()
            .rposition(|d| d.flags & wosnext::labfeed::CUT != 0)
            .unwrap_or(0);
        tail[last..].iter().map(|d| d.pos).collect()
    }
}

fn sample(nodes: &[Node]) -> impl Iterator<Item = &Node> {
    let n = PATHS.min(nodes.len());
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
        if !self.enabled {
            return vec![];
        }
        sample(nodes).map(|n| (n.vis.step, n.vis.tail())).collect()
    }
    fn emit(&mut self, b: Batch) -> Result<()> {
        // A visual search is intentionally paced. No waiting on the solve path.
        if let Some(t) = self.last {
            thread::sleep(Duration::from_millis(105).saturating_sub(t.elapsed()));
        }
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
        check(frames.len() == t.dots.len(), "preview length diverged")?;
        // Terminal paths only ever come from the fresh replay, not a beam node.
        let mut lead = Vec::with_capacity(frames.len());
        for (i, p) in frames.iter().enumerate() {
            check(
                t.dots[i].pos == p.pos && t.dots[i].speed == p.speed(),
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
        // At most 97 initial + 48 resumed + 49 fallback + 1 final batches.
        if !self.feed.enabled || beam.is_empty() || (self.feed.thin && self.feed.round % 2 == 1) {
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
            lead: lead.vis.dots.clone(),
            paths,
            pruned,
        })
    }
}

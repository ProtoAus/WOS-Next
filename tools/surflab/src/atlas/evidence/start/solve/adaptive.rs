// SPDX-License-Identifier: GPL-2.0-or-later
//! Second chances are whole, unexpanded branches. Never splice two paths or
//! start the clock from a player pose. The first pass keeps the fixed-width
//! beam exactly as before; new work has a separate bounded allowance.
use super::{HOP, Node, ROUNDS, Search, landing, pilot, rank};
use wosnext::Result;

const RESERVES: usize = 6;
const PER_FORK: usize = 8;
const REPAIR_STEPS: usize = 110_000;
const REPAIR_ROUNDS: usize = 48;

#[derive(Default)]
pub(super) struct Reserve {
    forks: Vec<(usize, Vec<Node>)>,
}
impl Reserve {
    pub fn save(&mut self, round: usize, nodes: Vec<Node>) {
        if nodes.is_empty() || self.capacity(round) == 0 {
            return;
        }
        // Spread the retained forks over the line, rather than filling the
        // buffer with six adjacent frames of the same falling trajectory.
        if self.forks.len() == RESERVES {
            self.forks.remove(0);
        }
        self.forks.push((round, nodes));
    }
    pub fn capacity(&self, round: usize) -> usize {
        if round < ROUNDS && self.forks.last().is_none_or(|(at, _)| round >= at + 4) {
            PER_FORK
        } else {
            0
        }
    }
    fn resume(&mut self, failed_at: usize) -> Option<(usize, Vec<Node>)> {
        // Prefer a decision about a hundred ticks upstream. The last few
        // commands of a fall are often already beyond steering recovery.
        let want = failed_at.saturating_sub(7);
        let i = self
            .forks
            .iter()
            .enumerate()
            .min_by_key(|(_, (at, _))| at.abs_diff(want))?
            .0;
        Some(self.forks.remove(i))
    }
}

fn width(exiting: bool, stalled: usize, lost: usize, parents: usize) -> usize {
    if stalled >= 3 || lost * 3 >= parents {
        64
    } else if exiting || stalled > 0 {
        40
    } else {
        20
    }
}

impl Search<'_> {
    pub(super) fn recover(
        &mut self,
        mut reserves: Reserve,
        best: &mut Option<Node>,
        forecast: &landing::Forecast<'_>,
    ) -> Result<()> {
        let stop = self.stats.steps + REPAIR_STEPS;
        let failed_at = self.feed.round;
        while let Some((depth, mut beam)) = reserves.resume(failed_at) {
            if self.stats.repair_rounds >= REPAIR_ROUNDS || self.stats.steps + HOP > stop {
                break;
            }
            self.stats.resumed += 1;
            // A saved prefix can be the closest one even if every child dies.
            self.retain_closest(&beam, best)?;
            self.feed.width = beam.len();
            let mut stalled = 0;
            let mut nearest = f32::INFINITY;
            for round in depth + 1..=ROUNDS {
                if self.stats.repair_rounds >= REPAIR_ROUNDS || self.stats.steps + HOP > stop {
                    return Ok(());
                }
                self.feed.round = round;
                self.stats.repair_rounds += 1;
                let mut next = Vec::new();
                let mut lost = 0;
                let mut tried = 0;
                for parent in &mut beam {
                    if self.stats.steps + HOP > stop {
                        break;
                    }
                    tried += 1;
                    parent.remember_exit(self.world.chart);
                    let count = next.len();
                    self.stats.exit_forks += usize::from(parent.off);
                    for action in pilot::menu(parent, self.world.chart, self.target) {
                        if self.stats.steps + HOP > stop {
                            break;
                        }
                        let Some(child) = self.branch(parent, action)? else {
                            continue;
                        };
                        if child.finished() {
                            *best = Some(child);
                            return Ok(());
                        }
                        next.push(child);
                    }
                    lost += usize::from(count == next.len());
                }
                if next.is_empty() {
                    break;
                }
                if self.advance(&beam, &mut next)? {
                    reserves = Reserve::default();
                    *best = None;
                    nearest = f32::INFINITY;
                }
                let distance = next
                    .iter()
                    .map(|n| self.target.distance(n.state.p))
                    .fold(f32::INFINITY, f32::min);
                if distance + 24. < nearest {
                    stalled = 0;
                    nearest = distance;
                } else {
                    stalled += 1;
                }
                let limit = width(next.iter().any(|n| n.off), stalled, lost, tried);
                self.feed.width = limit;
                self.stats.peak = self.stats.peak.max(limit);
                let candidates = self.feed.candidates(&next);
                let (kept, _, routes) = rank::select(next, self.target, limit, forecast, true, 0);
                self.stats.routes = self.stats.routes.max(routes);
                beam = kept;
                for n in &mut beam {
                    n.vis.width = limit;
                }
                self.publish(&beam, candidates)?;
                self.retain_closest(&beam, best)?;
                if stalled >= 8 {
                    break;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn avoid_an_unexpandable_last_round_and_space_the_forks() {
        let mut reserve = Reserve::default();
        reserve.forks.push((80, Vec::new()));
        reserve.forks.push((88, Vec::new()));
        assert_eq!(reserve.capacity(91), 0);
        assert_eq!(reserve.capacity(92), PER_FORK);
        assert_eq!(reserve.capacity(ROUNDS), 0);
        assert_eq!(reserve.resume(ROUNDS).unwrap().0, 88);
        assert_eq!(reserve.resume(ROUNDS).unwrap().0, 80);
        assert!(reserve.resume(ROUNDS).is_none());
    }
    #[test]
    fn spend_on_exits_attrition_and_stalls_then_shrink() {
        assert_eq!(width(false, 0, 0, 24), 20);
        assert_eq!(width(true, 0, 0, 24), 40);
        assert_eq!(width(false, 1, 0, 24), 40);
        assert_eq!(width(false, 3, 0, 24), 64);
        assert_eq!(width(false, 0, 8, 24), 64);
    }
}

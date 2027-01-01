// SPDX-License-Identifier: GPL-2.0-or-later
//! Keep the fastest verified finish. Try bounded steering adjustments strictly
//! after departure. Every promotion needs a new, shorter, checked tape.
use super::{HOP, Input, Node, Player, Search, Snapshot, Tape, angle, check, feed};
use wosnext::Result;

const WINDOWS: usize = 12;
const PASSES: usize = 2;
const BUDGET: usize = 42_000;

fn better(new: u32, old: u32) -> bool {
    new > 0 && new < old
}

impl Search<'_> {
    pub(super) fn checked(&mut self, node: &Node) -> Result<()> {
        let tape = Tape {
            map: self.world.map,
            route: self.world.route,
            from: None,
            inputs: node.path.clone(),
            elapsed_ticks: node.elapsed,
        };
        let mut last = None;
        let finish =
            self.world
                .checker
                .verify_observed(&Tape::decode(&tape.encode()?)?, |_, _, p, _| {
                    last = Some(*p);
                    Ok(())
                })?;
        check(
            finish.elapsed_ticks == node.elapsed && last == Some(node.state.p),
            "finish changed on verification",
        )
    }

    // Capture the original, timed prefix once per window. This includes native
    // collision state and the entire course clock, not just velocity/position.
    fn checkpoint(&mut self, best: &Node, at: usize) -> Result<Snapshot> {
        let mut p = self.reset()?;
        for &input in &best.path[..at] {
            self.tick(&mut p, input)?;
        }
        check(self.world.course.attempt().running(), "lost timed prefix")?;
        Snapshot::capture(p, &self.world.course)
    }

    fn turn(&self, mut p: Player, input: Input, degrees: f32) -> Result<Input> {
        let mut cmd = self.cmd;
        input.apply(&mut p, &mut cmd);
        Input::capture([p.pitch, angle(p.yaw + degrees)], &cmd)
    }

    fn shorter(
        &mut self,
        best: &Node,
        prefix: &Snapshot,
        at: usize,
        degrees: f32,
    ) -> Result<Option<Node>> {
        let mut p = prefix.restore(&mut self.world.course)?;
        let mut path = best.path[..at].to_vec();
        let mut vis = feed::Trail::default();
        if self.feed.enabled {
            vis.dots.extend_from_slice(&best.vis.dots[..at]);
        }
        let departure = best.path.len() - best.elapsed as usize;
        for i in at..best.path.len() - 1 {
            let mut input = best.path[i];
            if i - at < HOP {
                input = self.turn(p, input, degrees)?;
            }
            let before = p;
            self.tick(&mut p, input)?;
            let Ok(done) = self.world.route.finished(true, &self.world.course) else {
                return Ok(None);
            };
            if !done && p.teleports != before.teleports {
                return Ok(None);
            }
            path.push(input);
            self.feed.note(&mut vis, &p, self.stats.steps);
            if done {
                let elapsed = (path.len() - departure) as u32;
                if !better(elapsed, best.elapsed) {
                    return Ok(None);
                }
                let candidate = Node {
                    path,
                    vis,
                    state: Snapshot::capture(p, &self.world.course)?,
                    elapsed,
                    contact: Default::default(),
                    off: false,
                    via: [None; 2],
                };
                // Never discard the verified incumbent on a rejected edit.
                if self.checked(&candidate).is_ok() {
                    return Ok(Some(candidate));
                }
                break;
            }
        }
        Ok(None)
    }

    pub(super) fn refine(&mut self, mut best: Node) -> Result<Node> {
        let stop = self.stats.steps + BUDGET;
        for pass in 0..PASSES {
            let initial = best.elapsed;
            for window in 1..=WINDOWS {
                let n = best.path.len();
                if best.elapsed < 2 || self.stats.steps + n > stop {
                    return Ok(best);
                }
                // Work backwards from the finish. Never edit the launch or
                // the command that starts the timer, even on very short lines.
                let tail = (best.elapsed as usize * window).div_ceil(WINDOWS);
                if tail < 2 {
                    continue;
                }
                let at = n - tail;
                let prefix = self.checkpoint(&best, at)?;
                let shifts = if pass == 0 {
                    [-4., 4., -12., 12.]
                } else {
                    [-1., 1., -6., 6.]
                };
                for degrees in shifts {
                    if self.stats.steps + tail > stop {
                        return Ok(best);
                    }
                    self.stats.refinements += 1;
                    if let Some(candidate) = self.shorter(&best, &prefix, at, degrees)? {
                        self.stats.gained += best.elapsed - candidate.elapsed;
                        best = candidate;
                        break;
                    }
                }
            }
            if best.elapsed == initial {
                break;
            }
        }
        Ok(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ties_and_invalid_finishes_never_replace_the_verified_line() {
        for old in [1, 2, 480, u32::MAX] {
            assert!(!better(0, old));
            assert!(!better(old, old));
            assert_eq!(better(old - 1, old), old > 1);
            assert!(!better(old.saturating_add(1), old));
        }
    }
}

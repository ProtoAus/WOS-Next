// SPDX-License-Identifier: GPL-2.0-or-later
//! Ride a path that the local mover scouted. Both movers share one movement
//! step, but not the collision queries, so the same commands drift apart
//! after a few ramps. The path is therefore a suggestion: every tick here is
//! the native mover's and the clock is the native clock.
use super::{HOP, LAST, LAUNCH, Node, Player, ROUNDS, Search, Snapshot, feed};
use std::collections::{BTreeSet, VecDeque};
use wosnext::{
    Result,
    labfeed::{Dot, MAX_STEPS},
    labmemory::Session,
    labsteer::Wish,
};

/// Further off the path than this there is nothing left to follow.
const LOST: f32 = 260.;
/// Riders per hop on the path, and with one more try behind them each time
/// that the path was lost at the same place.
const WIDTH: [usize; 6] = [6, 24, 48, 96, 192, 256];
/// Earlier hops to go back to, and riders remembered of each.
const PAST: usize = 64;
const KEPT: usize = 16;
/// Steps that stay for the search from nothing, should the path lead nowhere.
const SPARE: usize = MAX_STEPS as usize * 3 / 10;

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

#[derive(Clone, Copy)]
enum Ride {
    /// The scout's commands as they are.
    Tape,
    /// The same turns from this rider's own heading, after steering to one
    /// side for a few ticks.
    Turns { side: f32, ticks: usize },
    /// The same turns, after a short coast.
    Coast(usize),
    /// Steer at the path this many ticks ahead.
    Chase(usize),
    /// Bring the heading in line with the scout's.
    Align,
}
const RIDES: [Ride; 14] = [
    Ride::Tape,
    Ride::Turns { side: 0., ticks: 0 },
    Ride::Chase(5),
    Ride::Chase(9),
    Ride::Chase(14),
    Ride::Chase(24),
    Ride::Align,
    Ride::Turns { side: 1., ticks: 2 },
    Ride::Turns {
        side: -1.,
        ticks: 2,
    },
    Ride::Turns { side: 1., ticks: 5 },
    Ride::Turns {
        side: -1.,
        ticks: 5,
    },
    Ride::Coast(3),
    Ride::Coast(8),
    Ride::Turns { side: 1., ticks: 9 },
];

/// Nearly the same rider. Finer than a search would use, since a few units
/// decide at the edge of a ramp, and coarser with every try, so that the later
/// ones look around the path instead of crowding on it.
fn cell(p: Player, tries: usize) -> [i32; 6] {
    let grain = 1. + 0.8 * tries as f32;
    let at = |i: usize| (p.pos[i] / (10. * grain)).round() as i32;
    let to = |i: usize| (p.vel[i] / (30. * grain)).round() as i32;
    [at(0), at(1), at(2), to(0), to(1), to(2)]
}

/// A rider, the next command of the scout's line, and how far off it is.
struct Rider {
    node: Node,
    at: usize,
    off: f32,
}

impl Search<'_> {
    /// The furthest native rider along the scouted path, and the last one that
    /// had just been credited with a gate.
    pub(super) fn follow(&mut self, memory: &Session) -> Result<(Option<Node>, Option<Node>)> {
        let Some(line) = memory.saved.first() else {
            return Ok((None, None));
        };
        let (inputs, path) = (&line.inputs, &memory.scout);
        if inputs.len() != path.len() {
            return Ok((None, None));
        }
        let wishes: Vec<Wish> = inputs
            .iter()
            .enumerate()
            .map(|(i, input)| {
                let before = i.checked_sub(1).map_or(Player::default(), |j| Player {
                    pos: path[j].pos,
                    vel: path[j].vel,
                    grounded: i32::from(path[j].flags & 2 != 0),
                    ..Player::default()
                });
                Wish::read(*input, &before)
            })
            .collect();
        let Some(first) = self.launch_tape(inputs)? else {
            return Ok((None, None));
        };
        let at = first.path.len();
        let mut beam = vec![Rider {
            node: first,
            at,
            off: 0.,
        }];
        let mut credited = None;
        let mut best = None;
        self.feed.round = 0;
        // Where the path was lost last, how often, and the hops before it.
        let (mut trouble, mut tries) = (0, 0);
        let mut past: VecDeque<Vec<Rider>> = VecDeque::new();
        loop {
            let off = beam[0].off;
            let wide = tries > 0 && beam[0].at < trouble + 4 * HOP;
            let width = match off {
                _ if wide => WIDTH[tries],
                ..24. => WIDTH[0],
                ..90. => WIDTH[1],
                _ => WIDTH[2],
            };
            let coarse = if wide { tries } else { 0 };
            self.feed.width = width;
            self.feed.round = (self.feed.round + 1).min(ROUNDS);
            let mut next: Vec<Rider> = vec![];
            for r in &beam {
                for ride in RIDES {
                    if self.stats.steps + HOP > MAX_STEPS as usize - LAST - SPARE {
                        return Ok((best, credited));
                    }
                    let (at, n) = (r.at, &r.node);
                    let child = self.drive(n, |p, i| {
                        let k = at + i;
                        let Some(wish) = wishes.get(k).copied() else {
                            let last = path.len() - 1;
                            return Wish::along(p, path[last].vel).input(p);
                        };
                        if !matches!(ride, Ride::Tape) && Wish::hops(&p) {
                            return Wish::hop().input(p);
                        }
                        if p.grounded != 0 || p.speed() < 60. {
                            return Ok(inputs[k]);
                        }
                        match ride {
                            Ride::Tape => return Ok(inputs[k]),
                            Ride::Turns { side, ticks } if i < ticks => Wish::turn(side * 90.),
                            Ride::Coast(ticks) if i < ticks => Wish::default(),
                            Ride::Chase(look) => {
                                Wish::towards(p, path[(k + look).min(path.len() - 1)].pos)
                            }
                            Ride::Align => Wish::along(p, path[(k + 2).min(path.len() - 1)].vel),
                            _ => wish,
                        }
                        .input(p)
                    })?;
                    let Some(child) = child else {
                        continue;
                    };
                    if child.finished() {
                        return Ok((Some(child), None));
                    }
                    let used = child.path.len() - n.path.len();
                    let p = child.state.p;
                    let seen = at + used;
                    let near = (seen.saturating_sub(7)..=seen + 7)
                        .filter_map(|k| {
                            let dot: &Dot = path.get(k.checked_sub(1)?)?;
                            let late = (k as f32 - seen as f32).abs();
                            let off = apart(dot.pos, p.pos) + 0.3 * apart(dot.vel, p.vel);
                            Some((off + late, k))
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0));
                    if let Some((off, at)) = near
                        && off < LOST
                    {
                        let node = child;
                        next.push(Rider { node, at, off });
                    }
                }
            }
            if next.is_empty() {
                // Lost it. Come back to this place from further up, with more
                // riders, as often as that helps.
                let at = beam[0].at;
                if at > trouble + 4 * HOP {
                    tries = 0;
                }
                trouble = trouble.max(at);
                tries += 1;
                if tries >= WIDTH.len() {
                    return Ok((best, credited));
                }
                let back = trouble.saturating_sub(HOP * (2 << tries));
                let mut last = None;
                while let Some(old) = past.pop_back() {
                    let there = old[0].at <= back;
                    last = Some(old);
                    if there {
                        break;
                    }
                }
                let Some(old) = last else {
                    return Ok((best, credited));
                };
                beam = old;
                continue;
            }
            // Early exits from a ramp end a hop early. Nobody may win by
            // having ridden less of the path, so judge progress as well.
            next.sort_by(|a, b| {
                let key = |r: &Rider| r.off - 3. * r.at as f32;
                key(a).total_cmp(&key(b))
            });
            let mut seen = BTreeSet::new();
            next.retain(|r| seen.len() < width && seen.insert(cell(r.node.state.p, coarse)));
            let before = beam[0].node.state.attempt;
            let now = next[0].node.state.attempt;
            if (now.leg(), now.checkpoints()) != (before.leg(), before.checkpoints()) {
                credited = Some(self.copy_running(&next[0].node)?);
            }
            if best
                .as_ref()
                .is_none_or(|b: &Node| b.path.len() < next[0].node.path.len())
            {
                best = Some(self.copy_running(&next[0].node)?);
            }
            let old = std::mem::replace(&mut beam, next);
            past.push_back(old.into_iter().take(KEPT).collect());
            if past.len() > PAST {
                past.pop_front();
            }
            let shown: Vec<Node> = beam
                .iter()
                .map(|r| self.copy_running(&r.node))
                .collect::<Result<_>>()?;
            self.publish(&shown, vec![])?;
            if beam[0].at + 1 >= path.len() {
                return Ok((best, credited));
            }
        }
    }

    /// The scout's own way off the pad, until the native clock starts.
    fn launch_tape(&mut self, inputs: &[wosnext::commands::Input]) -> Result<Option<Node>> {
        let mut p = self.reset()?;
        let mut vis = feed::Trail::default();
        let mut path = vec![];
        let mut hopped = false;
        for &input in inputs.iter().take(LAUNCH) {
            let stood = p.grounded != 0;
            self.tick(&mut p, input)?;
            // The final audit allows one takeoff here and no second landing.
            if hopped && p.grounded != 0 {
                return Ok(None);
            }
            hopped |= stood && p.grounded == 0 && p.vel[2] > 100.;
            self.feed.note(&mut vis, &p, self.stats.steps);
            path.push(input);
            if p.teleports != 0 || !matches!(self.finished(false), Ok(false)) {
                return Ok(None);
            }
            if self.world.course.attempt().running() {
                self.stats.launches += 1;
                return Ok(Some(Node {
                    vis,
                    state: Snapshot::capture(p, &self.world.course)?,
                    elapsed: 0,
                    path,
                    contact: super::Contact::default(),
                    via: [None; 2],
                    off: false,
                }));
            }
        }
        Ok(None)
    }
}

#[test]
fn a_rider_beside_the_path_steers_back_to_it() {
    let p = Player {
        pos: [0., 50., 0.],
        vel: [800., 0., 0.],
        ..Player::default()
    };
    // The path runs along the x axis, to the right of this rider.
    assert!(Wish::towards(p, [300., 0., 0.]).turn < 0.);
    assert!(Wish::along(p, [800., 90., 0.]).turn > 0.);
}

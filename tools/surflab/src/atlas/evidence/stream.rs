// SPDX-License-Identifier: GPL-2.0-or-later
//! One audit per uninterrupted timed attempt. No guide, input or native calls.
use super::{Atlas, Id, endpoint};
use crate::atlas::Chart;
use wosnext::{Result, V, simulation::Player};

pub const HOLD: usize = 8;
const AIR: usize = 3;

/// A measured boundary state, not a restorable engine snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boundary {
    pub tick: usize,
    pub patch: usize,
    pub player: Player,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub source_board: usize,
    /// First airborne tick and the patch at the *end* of the source ride.
    pub launch: Boundary,
    /// First boarding tick. Published only after HOLD ticks without a floor.
    pub landing: Boundary,
    /// Number of consecutive flights ending here in this attempt, not graph hops.
    pub depth: usize,
}
impl Flight {
    pub fn edge(&self) -> (usize, usize) {
        (self.launch.patch, self.landing.patch)
    }
    pub fn air(&self) -> usize {
        self.landing.tick - self.launch.tick
    }
}

#[derive(Clone, Copy)]
struct Ride {
    first: usize,
    player: Player,
    head: [Id; 4],
    tail: [Id; 4],
    depth: usize,
}
#[derive(Clone, Copy)]
struct Exit {
    board: usize,
    launch: Boundary,
    depth: usize,
}

/// Never combine audits across restarts, different courses or independent forks.
/// Push post-step states, in order, including every air, ground and unknown tick.
/// The producer must signal additional discontinuities that Player doesn't encode.
pub struct Stream<'a> {
    atlas: &'a Atlas,
    last: Option<(usize, i32)>,
    ride: Option<Ride>,
    exit: Option<Exit>,
    blocked: bool,
    flights: Vec<Flight>,
    invalid: bool,
}
impl Chart {
    pub fn attempt_audit(&self) -> Stream<'_> {
        Stream {
            atlas: &self.atlas,
            last: None,
            ride: None,
            exit: None,
            blocked: false,
            flights: vec![],
            invalid: false,
        }
    }
}
impl Stream<'_> {
    /// Break a bridge for an external event (e.g. a known jump). A partial
    /// contact cannot become a new source without first seeing a release.
    pub fn break_continuity(&mut self) {
        self.ride = None;
        self.exit = None;
        self.blocked = true;
    }
    /// Returns a newly identified boarding patch once, on its eighth tick.
    /// A landing alone needn't be connected to any preceding ride.
    pub fn push(&mut self, tick: usize, p: &Player, normal: V) -> Result<Option<usize>> {
        if !p
            .pos
            .iter()
            .chain(&p.vel)
            .chain(&normal)
            .all(|v| v.is_finite())
        {
            self.invalid = true;
            return Err("non-finite flight sample".into());
        }
        self.observe(tick, *p, self.atlas.identify(p, normal))
    }
    fn observe(&mut self, tick: usize, p: Player, id: Id) -> Result<Option<usize>> {
        if self.invalid
            || self
                .last
                .is_some_and(|(t, _)| t.checked_add(1) != Some(tick))
        {
            self.invalid = true;
            return Err("discontinuous flight samples".into());
        }
        let teleported = self
            .last
            .replace((tick, p.teleports))
            .is_some_and(|(_, tp)| tp != p.teleports);
        if teleported || p.grounded != 0 {
            self.break_continuity();
        }
        if self.blocked {
            self.blocked = p.boarding != 0;
            return Ok(None);
        }
        if p.boarding == 0 {
            if let Some(r) = self.ride.take() {
                // Every intervening ride replaces the old exit, even a one-tick graze.
                self.exit = match endpoint(&r.tail, false) {
                    Id::Patch(patch) if tick - r.first >= HOLD => Some(Exit {
                        board: r.first,
                        launch: Boundary {
                            tick,
                            patch,
                            player: p,
                        },
                        depth: r.depth,
                    }),
                    _ => None,
                };
            }
            return Ok(None);
        }
        let r = self.ride.get_or_insert(Ride {
            first: tick,
            player: p,
            head: [Id::Missing; 4],
            tail: [Id::Missing; 4],
            depth: 0,
        });
        let offset = tick - r.first;
        if offset < 4 {
            r.head[offset] = id;
        }
        r.tail.rotate_left(1);
        r.tail[3] = id;
        if offset != HOLD - 1 {
            return Ok(None);
        }
        let before = self.exit.take();
        let Id::Patch(patch) = endpoint(&r.head, true) else {
            return Ok(None);
        };
        if let Some(prev) = before
            && r.first - prev.launch.tick >= AIR
            && patch != prev.launch.patch
        {
            // Only this exact live ride can carry depth forward. Entry and exit
            // patches may differ on a curve. Equal patch IDs cannot join two rides.
            r.depth = prev.depth + 1;
            self.flights.push(Flight {
                source_board: prev.board,
                launch: prev.launch,
                landing: Boundary {
                    tick: r.first,
                    patch,
                    player: r.player,
                },
                depth: r.depth,
            });
        }
        Ok(Some(patch))
    }
    pub fn finish(self) -> Result<Vec<Flight>> {
        if self.invalid {
            return Err("invalidated flight audit".into());
        }
        Ok(self.flights)
    }
}

#[cfg(test)]
mod tests;

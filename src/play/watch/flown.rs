// SPDX-License-Identifier: GPL-2.0-or-later
//! A stretch of a watched run, flown again quickly and unseen, with every tick
//! of it kept. It begins at the run's start or at one of its snapshots.
use super::{Game, Player, V, wrap};
use crate::{
    pack::*,
    play::{
        demoline::marks::{Marker, Moment},
        history::{Local, Slot},
        record::{
            check::{Replay, Seen},
            file::{self, Run},
            snap::Snap,
        },
        saves::{Line, Track},
    },
    telemetry::STEP,
};
use std::sync::Arc;

use super::store::Store;

/// View samples: about one a millisecond is more than any screen shows.
const FINE: f64 = 1. / 15.;

/// The state after one tick.
#[derive(Clone, Copy)]
pub(in crate::play) struct Sample {
    pub player: Player,
    pub local: Local,
    pub normal: Option<V>,
    /// Pitch and yaw this tick's turn keys or stick added at its beginning.
    pub turn: [f32; 2],
    /// Not reached by flying: nothing in between can be shown.
    pub jump: bool,
}

/// Pitch and yaw from a moment on, in ticks.
#[derive(Clone, Copy, Debug)]
pub(in crate::play) struct Look {
    pub at: f64,
    pub angles: [f32; 2],
}

/// Where the player looked, oldest first.
#[derive(Default)]
pub(in crate::play) struct Looks(pub Store<Look, 4096>);
impl Looks {
    pub fn add(&mut self, at: f64, now: [f32; 2]) {
        let at = self.0.last().map_or(at, |l| at.max(l.at));
        if self.0.last().is_some_and(|l| l.angles == now) {
            return;
        }
        let next = Look { at, angles: now };
        match &mut self.0.end()[..] {
            [.., a, b] if b.at > a.at && at - a.at < FINE => *b = next,
            _ => self.0.push(next),
        }
    }
    /// From here on, at once: a turn key, or the other side of a teleport.
    pub fn step(&mut self, at: f64, now: [f32; 2]) {
        let Some(&last) = self.0.last() else {
            return;
        };
        let at = at.max(last.at);
        self.0.push(Look { at, ..last });
        self.0.push(Look { at, angles: now });
    }

    pub fn at(&mut self, at: f64) -> [f32; 2] {
        let next = self.0.partition_point(|l| l.at <= at);
        let Some(a) = next.checked_sub(1).and_then(|i| self.0.get(i)) else {
            return self.0.get(0).map_or([0.; 2], |l| l.angles);
        };
        let Some(b) = self.0.get(next) else {
            return a.angles;
        };
        // A hand that rested began to move just before its next movement.
        let start = a.at.max(b.at - 1.);
        let t = ((at - start) / (b.at - start).max(1e-6)).clamp(0., 1.) as f32;
        [
            a.angles[0] + (b.angles[0] - a.angles[0]) * t,
            a.angles[1] + wrap(b.angles[1] - a.angles[1]) * t,
        ]
    }
}

struct Flight {
    replay: Replay,
    turn: [f32; 2],
    jump: bool,
    /// A save was loaded since the last tick.
    loaded: bool,
    /// The mover and the game where this flight waits, while the game shows
    /// another moment or another stretch is flown.
    slot: Slot,
    prev: Player,
    warped: bool,
}
impl Flight {
    fn wait(&mut self, g: &Game) -> Result<()> {
        (self.prev, self.warped) = (g.prev, g.warped);
        let kept = self.slot.capture(&g.player, Local::from_game(g));
        check(kept, "could not keep this moment")
    }
    fn go_on(&self, g: &mut Game) -> Result<()> {
        self.slot.load(&mut g.player)?.apply(g);
        (g.prev, g.warped) = (self.prev, self.warped);
        Ok(())
    }
}

/// Up to where a stretch is flown: the last tick, or where the next one begins.
pub(in crate::play) struct Stop {
    pub tick: u32,
    pub pos: usize,
}

pub(in crate::play) struct Part {
    /// The tick of the first sample, and the snapshot it was flown from.
    pub first: u32,
    pub from: Option<Arc<Snap>>,
    pub samples: Store<Sample, 512>,
    pub looks: Looks,
    /// Jumps, landings and so on, with their speeds.
    pub marks: Marker,
    line: Track,
    /// None: all of it is there.
    flight: Option<Flight>,
}

fn angles(p: &Player) -> [f32; 2] {
    [p.pitch, p.yaw]
}

impl Part {
    /// `first`: keep nothing before this tick. `clock`: when the run's starts.
    pub fn begin(
        run: &Arc<Run>,
        from: Option<Arc<Snap>>,
        first: u32,
        clock: f64,
        g: &mut Game,
    ) -> Result<Self> {
        g.ticks = 0;
        g.warped = false;
        let replay = Replay::begin(run.clone(), from.as_deref(), g)?;
        let ticks = replay.ticks;
        let first = first.max(ticks);
        let mut out = Self {
            first,
            from,
            samples: Store::default(),
            looks: Looks::default(),
            marks: Marker::default(),
            line: Track::from((f64::from(first) - clock).max(0.) as u32),
            flight: Some(Flight {
                replay,
                turn: [0.; 2],
                jump: true,
                loaded: false,
                slot: Slot::reserve(&g.player)?,
                prev: g.prev,
                warped: false,
            }),
        };
        out.looks.0.push(Look {
            at: ticks.into(),
            angles: angles(&g.player),
        });
        out.keep(g, clock);
        out.flight.as_mut().unwrap().wait(g)?;
        Ok(out)
    }

    pub fn ready(&self) -> bool {
        self.flight.is_none()
    }
    /// The tick the flying has reached. None: it is through.
    pub fn flown(&self) -> Option<u32> {
        Some(self.flight.as_ref()?.replay.ticks)
    }
    /// The tick after the last one kept.
    pub fn end(&self) -> u32 {
        self.first + self.samples.len() as u32
    }
    pub fn sample(&mut self, tick: u32) -> Option<Sample> {
        self.samples.get(tick.checked_sub(self.first)? as usize)
    }

    fn keep(&mut self, g: &mut Game, clock: f64) {
        let Some(f) = &mut self.flight else { return };
        let p = &g.player;
        let ticks = f.replay.ticks;
        if let Some(last) = self.looks.0.last().map(|l| l.angles)
            && last != angles(p)
        {
            self.looks.step(f64::from(ticks), angles(p));
        }
        let turn = std::mem::take(&mut f.turn);
        let jump = std::mem::take(&mut f.jump) || g.warped;
        self.marks.add(Moment {
            tick: ticks,
            pos: p.pos,
            vel: p.vel,
            grounded: p.grounded != 0,
            ramp: p.boarding != 0,
            jump: g.cmd.jump != 0,
            apart: jump,
            loaded: std::mem::take(&mut f.loaded),
            gravity: g.cmd.gravity,
            dt: STEP.as_secs_f32(),
        });
        if ticks < self.first {
            return;
        }
        let run = f64::from(ticks) - clock;
        if run >= 0. {
            self.line.fly(p.pos, jump && run > 0.);
        }
        self.samples.push(Sample {
            player: *p,
            local: Local::from_game(g),
            normal: g.ramp_normal(),
            turn,
            jump,
        });
    }

    /// Fly on until `enough` says so, asked every half second of the run, or to
    /// its end. True as soon as it has left the recorded path and only follows it.
    pub fn fly(
        &mut self,
        g: &mut Game,
        clock: f64,
        stop: &Stop,
        lines: &mut Vec<Line>,
        enough: impl Fn(&Self) -> bool,
    ) -> Result<bool> {
        let Some(f) = &self.flight else {
            return Ok(false);
        };
        f.go_on(g)?;
        let done = self.fly_on(g, clock, stop, enough)?;
        let f = self.flight.as_mut().unwrap();
        let drawn = !f.replay.exact;
        if done {
            self.flight = None;
            self.line.end(self.samples.last().map(|s| s.player.pos));
            self.samples.close();
            self.looks.0.close();
            self.marks.end();
        } else {
            f.wait(g)?;
        }
        lines.append(&mut self.line.parts);
        Ok(drawn)
    }

    fn fly_on(
        &mut self,
        g: &mut Game,
        clock: f64,
        stop: &Stop,
        enough: impl Fn(&Self) -> bool,
    ) -> Result<bool> {
        loop {
            let end = self.end();
            let f = self.flight.as_mut().ok_or("nothing to fly")?;
            if end > stop.tick || f.replay.pos() >= stop.pos {
                return Ok(true);
            }
            if f.replay.ticks % 32 == 31 && enough(self) {
                return Ok(false);
            }
            let f = self.flight.as_mut().unwrap();
            let before = angles(&g.player);
            match f.replay.next(g)? {
                Seen::End => return Err("this recording ends too early".into()),
                Seen::Input(at) => self.looks.add(at, angles(&g.player)),
                Seen::Mark(pos, _) => {
                    let same = file::same(pos, g.player.pos);
                    check(
                        same || !f.replay.exact,
                        "recorded with another version of the movement: it cannot be shown",
                    )?;
                }
                Seen::Set => {
                    let now = angles(&g.player);
                    if now != before {
                        f.turn = [now[0] - before[0], wrap(now[1] - before[1])];
                        self.looks.step(f64::from(f.replay.ticks + 1), now);
                    }
                }
                Seen::Tick if f.replay.exact => self.keep(g, clock),
                Seen::Tick => {}
                Seen::Path(pos) if f.replay.exact => {
                    if file::same(pos, g.player.pos) {
                        continue;
                    }
                    // By the rules it was recorded with, only a wrong snapshot
                    // leads elsewhere.
                    let wrong = self.from.is_some() && f.replay.run.motion == file::MOTION;
                    check(!wrong, "a snapshot is not of this run")?;
                    // Flown by other rules than these: follow its path.
                    f.replay.exact = false;
                    g.player = Player {
                        pitch: g.player.pitch,
                        yaw: g.player.yaw,
                        ..g.prev
                    };
                    let kept = end > f.replay.ticks;
                    if let Some(s) = self.samples.end().pop_if(|_| kept) {
                        (f.turn, f.jump) = (s.turn, s.jump);
                    }
                    if let Some(s) = self.samples.last() {
                        s.local.apply(g);
                    }
                    g.step_drawn(&f.replay, pos);
                    self.keep(g, clock);
                }
                Seen::Path(pos) => {
                    g.step_drawn(&f.replay, pos);
                    self.keep(g, clock);
                }
                Seen::Cut(_) => f.loaded = true,
                Seen::Retry => {
                    f.jump = true;
                    let ticks = f64::from(f.replay.ticks);
                    self.looks.step(ticks, angles(&g.player));
                }
            }
        }
    }
}

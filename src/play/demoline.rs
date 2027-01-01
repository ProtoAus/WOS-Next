// SPDX-License-Identifier: GPL-2.0-or-later
//! Lines of recorded runs in the world, to fly along: chosen in the
//! leaderboard, shown a little ahead of the player and with the speeds of that
//! run. Each run is flown again once, unseen, in the time a frame can spare.
pub mod marks;
mod public;
pub use public::{Choice, Recording};

use super::{
    Game, V,
    history::{Local, Slot},
    record::file::Time,
    watch::flown::{Part, Stop},
};
use crate::{pack::*, scene::*, telemetry::STEP};
use marks::Mark;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// So many at once.
const MOST: usize = 8;
/// Of each frame, while something is still to be flown.
const SLICE: Duration = Duration::from_micros(1200);
/// And under a menu, where nobody steers.
const QUIET: Duration = Duration::from_millis(8);
/// Shown behind and ahead of the player, in ticks: a second and four.
pub const BEHIND: f32 = 1. / 0.015;
pub const AHEAD: f32 = 4. / 0.015;
/// The whole line is looked through so often, in frames.
const LOOK: u32 = 16;
/// And this many points either side of the last place in every one: no more,
/// or a turn back beside it would be taken for the way there.
const NEAR: usize = 24;

/// A run in the list, the same after the list has changed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Which {
    Local {
        created: u64,
        ticks: u32,
        tick: u32,
        leg: (usize, usize),
        /// When it was over.
        at: u64,
    },
    Public(Recording, (usize, usize)),
}

#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub pos: V,
    pub tick: f32,
    /// Nothing leads here from the one before.
    pub apart: bool,
}

pub struct Demoline {
    pub which: Which,
    pub name: String,
    /// Its place in the list when it was chosen.
    pub place: usize,
    pub time: Time,
    /// One every second tick.
    pub points: Vec<Point>,
    pub marks: Vec<Mark>,
    /// The energy it began with.
    pub level: f32,
    /// The point beside the player.
    pub at: Option<usize>,
    looked: u32,
    /// Still to be flown, up to this tick; its clock starts at the second.
    flying: Option<(Box<Part>, u32, f64)>,
}

#[derive(Default)]
pub struct Demolines {
    pub lines: Vec<Demoline>,
    pub revision: u64,
    slot: Option<Slot>,
    // Serial public reads, independent of watch playback and the mover.
    download: Option<public::Download>,
    /// The player was put somewhere else: then the way begins anew.
    epoch: u64,
}

fn off(a: V, b: V) -> f32 {
    let d = add(a, scale(b, -1.));
    dot(d, d)
}

impl Demoline {
    pub fn ready(&self) -> bool {
        match self.which {
            Which::Local { .. } => self.flying.is_none(),
            Which::Public(..) => !self.points.is_empty(),
        }
    }

    /// The ticks shown now.
    pub fn window(&self) -> Option<[f32; 2]> {
        let now = self.points.get(self.at?)?.tick;
        Some([now - BEHIND, now + AHEAD])
    }

    /// Where on it the player is. Of several times it came by here the one that
    /// was followed so far, then the one nearest to that in time, or the first.
    fn follow(&mut self, eye: V) {
        let n = self.points.len();
        let near = |range: std::ops::Range<usize>, points: &[Point]| {
            let d = |&i: &usize| off(points[i].pos, eye);
            range.min_by(|a, b| d(a).total_cmp(&d(b)))
        };
        if let Some(at) = self.at {
            let range = at.saturating_sub(NEAR)..(at + NEAR).min(n);
            self.at = near(range, &self.points);
        }
        self.looked += 1;
        if self.at.is_some() && !self.looked.is_multiple_of(LOOK) {
            return;
        }
        let Some(best) = near(0..n, &self.points) else {
            return;
        };
        let best = off(self.points[best].pos, eye).sqrt();
        let most = (best * 1.5).max(best + 128.).powi(2);
        if let Some(at) = self.at
            && off(self.points[at].pos, eye) <= most
        {
            return;
        }
        // Each stretch that comes near enough, by its nearest point.
        let mut found: Option<usize> = None;
        let mut pass: Option<usize> = None;
        let old = self.at;
        let mut take = |i: usize| {
            let nearer = |f: usize| old.is_some_and(|o| i.abs_diff(o) < f.abs_diff(o));
            if found.is_none_or(nearer) {
                found = Some(i);
            }
        };
        for (i, p) in self.points.iter().enumerate() {
            let d = off(p.pos, eye);
            if d > most {
                pass.take().into_iter().for_each(&mut take);
            } else if pass.is_none_or(|b| d < off(self.points[b].pos, eye)) {
                pass = Some(i);
            }
        }
        pass.into_iter().for_each(&mut take);
        self.at = found;
    }

    fn landed(&mut self, part: &mut Part) {
        let (first, last) = (part.first, part.end());
        self.points = (first..last)
            .filter_map(|t| Some((t, part.sample(t)?)))
            .filter(|(t, s)| s.jump || (t - first).is_multiple_of(2) || t + 1 == last)
            .map(|(t, s)| Point {
                pos: s.player.pos,
                tick: t as f32,
                apart: s.jump,
            })
            .collect();
        self.level = part.sample(first).map_or(0., |s| {
            s.player.mechanical_energy(s.local.cmd.gravity.max(1.))
        });
        self.marks = part.marks.between(first as f32, last as f32).to_vec();
    }
}

impl Demolines {
    pub fn shows(&self, which: Which) -> Option<usize> {
        self.lines.iter().position(|l| l.which == which)
    }
    fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn clear(&mut self) {
        if let Some(job) = &mut self.download {
            job.cancelled = true;
        }
        self.lines.clear();
        self.touch();
    }

    /// The fastest green, over yellow to red for the slowest, among those of
    /// the same stage. `beside`: a run that is green already.
    pub fn colour(&self, i: usize, beside: Option<Time>) -> V {
        let own = &self.lines[i].time;
        let times = self
            .lines
            .iter()
            .map(|l| &l.time)
            .filter(|t| t.leg == own.leg);
        let n = times.clone().count();
        let place = times.filter(|t| t.seconds < own.seconds).count();
        let mut part = if n > 1 {
            place as f32 / (n - 1) as f32
        } else {
            0.
        };
        if beside.is_some() {
            part = 0.5 + part * 0.5;
        }
        const RANGE: [V; 3] = [[0.3, 1., 0.35], [1., 0.9, 0.22], [1., 0.22, 0.22]];
        let (from, part) = if part < 0.5 {
            (0, part * 2.)
        } else {
            (1, part * 2. - 1.)
        };
        let [a, b] = [RANGE[from], RANGE[from + 1]];
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part)
    }
}

impl Game {
    /// Show the line of a run in the list, or take it away. Returns whether it
    /// is shown now.
    pub(super) fn demoline(
        &mut self,
        file: usize,
        tick: u32,
        leg: (usize, usize),
        place: usize,
    ) -> Result<bool> {
        let f = self.times.files.get(file).ok_or("no such run")?;
        let time = f.find(tick, leg).ok_or("no such time")?;
        let which = f.which(&time, tick);
        if let Some(i) = self.demolines.shows(which) {
            self.demolines.lines.remove(i);
            self.demolines.touch();
            return Ok(false);
        }
        check(f.playable, "only the time of this run was kept")?;
        check(
            self.times.same_map(f),
            "this run was made on another version of the map",
        )?;
        check(
            self.demolines.lines.len() < MOST,
            &format!("{MOST} lines is the limit; hide one first"),
        )?;
        let name = f.head.player.clone();
        let run = Arc::new(f.run()?);
        check(tick <= run.ticks && tick > 0, "damaged recording")?;
        let ticks = (time.seconds / STEP.as_secs_f64()).round() as u32;
        let from = tick.saturating_sub(ticks);
        let clock = f64::from(from) + 1.;
        let near = run.snaps.iter().rev().find(|s| s.ticks <= from).cloned();
        let part = self.aside(|g| match Part::begin(&run, near.clone(), from, clock, g) {
            Err(_) if near.is_some() => Part::begin(&run, None, from, clock, g),
            done => done,
        })??;
        self.demolines.lines.push(Demoline {
            which,
            name,
            place,
            time,
            points: vec![],
            marks: vec![],
            level: 0.,
            at: None,
            looked: self.demolines.lines.len() as u32 * 2,
            flying: Some((Box::new(part), tick, clock)),
        });
        self.demolines.touch();
        Ok(true)
    }

    /// Do something with the mover between two ticks, and leave no trace of it.
    fn aside<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> Result<T> {
        let mut slot = match self.demolines.slot.take() {
            Some(slot) => slot,
            None => Slot::reserve(&self.player)?,
        };
        let kept = slot.capture(&self.player, Local::from_game(self));
        check(kept, "could not keep this moment")?;
        let (player, prev, warped) = (self.player, self.prev, self.warped);
        let (epoch, revision) = (self.strafe_epoch, self.hud_revision);
        let (turn, alpha) = (self.live_turn, self.render_alpha);
        let label = self.course_label.clone();
        let done = work(self);
        slot.load(&mut self.player)?.apply(self);
        (self.player, self.prev, self.warped) = (player, prev, warped);
        (self.strafe_epoch, self.hud_revision) = (epoch, revision);
        (self.live_turn, self.render_alpha) = (turn, alpha);
        self.course_label = label;
        self.demolines.slot = Some(slot);
        Ok(done)
    }

    /// Once a frame, after the ticks. `quiet`: a menu has the keys. Returns what
    /// went wrong with one of them.
    pub fn demoline_frame(&mut self, eye: V, quiet: bool) -> Option<String> {
        let mut failed = self.demolines.poll_public(&self.times.map);
        let lines = &mut self.demolines.lines;
        if let Some(i) = lines.iter().position(|l| l.flying.is_some()) {
            let mut line = lines.remove(i);
            let until = Instant::now() + if quiet { QUIET } else { SLICE };
            let done = self.aside(|g| line.fly(g, until));
            match done.and_then(|done| done) {
                Ok(()) => {
                    if line.ready() {
                        self.demolines.touch();
                    }
                    self.demolines.lines.insert(i, line);
                }
                Err(e) => {
                    self.demolines.touch();
                    failed = Some(format!("no line of this run: {e}"));
                }
            }
        }
        let epoch = self.strafe_epoch;
        let anew = std::mem::replace(&mut self.demolines.epoch, epoch) != epoch;
        let lines = self.demolines.lines.iter_mut().enumerate();
        for (i, l) in lines.filter(|(_, l)| l.ready()) {
            if anew {
                // Not all of them in the same frame.
                (l.at, l.looked) = (None, i as u32 * 2);
            }
            l.follow(eye);
        }
        failed
    }
}

impl Demoline {
    fn fly(&mut self, g: &mut Game, until: Instant) -> Result<()> {
        let Some((part, tick, clock)) = &mut self.flying else {
            return Ok(());
        };
        let stop = Stop {
            tick: *tick,
            pos: usize::MAX,
        };
        part.fly(g, *clock, &stop, &mut vec![], |_| Instant::now() >= until)?;
        if part.ready() {
            let (mut part, ..) = self.flying.take().unwrap();
            self.landed(&mut part);
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests;

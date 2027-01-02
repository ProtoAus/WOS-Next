// SPDX-License-Identifier: GPL-2.0-or-later
//! Watching a recorded run. It is flown again once, quickly and unseen, and
//! every tick of that is kept. Any moment can then be shown at once, in either
//! direction and between two ticks, with the HUD as the player had it. A run
//! may take hours: showing begins at once and stays behind the flying. A moment
//! far ahead is flown to from the snapshot before it, and the rest later.
mod again;
pub(super) mod flown;
mod store;

use super::{
    Console, Game, Player, V,
    demoline::{Which, marks::Mark},
    history::{Local, Slot},
    record::{
        Own,
        check::Replay,
        file::{self, Run, Time},
    },
};
use crate::{course::Kind, pack::*, scene::*, telemetry::STEP};
use flown::{Part, Stop};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Shown before the clock starts: a second and a half.
const LEAD: u32 = 100;
/// Spent on a frame while the moment to show is not there yet. Later a
/// quarter of each frame's time, within these.
const SLICE: Duration = Duration::from_millis(25);
const SHARE: [Duration; 2] = [Duration::from_millis(1), Duration::from_millis(8)];
/// How long to prepare for in a frame that shows something. `idle`: what a frame
/// limit would sleep away otherwise.
fn share(elapsed: Duration, idle: Duration) -> Duration {
    let share = (elapsed / 4).clamp(SHARE[0], SHARE[1]);
    share.max(idle * 3 / 4).min(SLICE)
}
/// So many ticks the flying has to be ahead: the view between two of them needs
/// the mouse after them.
const AHEAD: f64 = 8.;
/// A snapshot this many ticks before the moment to show, or more: going back a
/// little from there is likely.
const BACK: u32 = 200;
/// No nearer than this: so many are flown in the same frame.
const NEAR: u32 = 1000;
/// The free camera, in units per second.
const FLY: f32 = 900.;

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: V,
    pub pitch: f32,
    pub yaw: f32,
}

/// What was going on before the replay, to go back to.
struct Live {
    slot: Slot,
    since: u64,
    view: Camera,
}

pub struct Watch {
    pub player: String,
    pub time: Time,
    run: Arc<Run>,
    /// In order. Each is flown up to the beginning of the next.
    parts: Vec<Part>,
    /// Off once one of them turned out wrong.
    snaps: bool,
    /// The first and the last tick to show.
    first: u32,
    last: u32,
    /// In ticks: where showing begins, the clock starts, and all ends.
    pub begin: f64,
    pub from: f64,
    pub end: f64,
    /// Stages that begin on the way, and where saves were loaded.
    pub stages: Vec<(usize, f64)>,
    pub cuts: Vec<f64>,
    pub at: f64,
    pub playing: bool,
    pub speed: f32,
    /// Not flown again, only drawn: the movement has changed since.
    pub drawn: bool,
    pub camera: Option<Camera>,
    shown: Option<u32>,
    /// The moment on screen. None before the first one is ready.
    posed: Option<f64>,
    /// The flying has used the game since then.
    flown: bool,
    /// What preparing took in the last frame, and what a frame has to spare.
    took: Duration,
    idle: Duration,
    angles: [f32; 2],
    turn: f32,
    normal: Option<V>,
    live: Live,
    /// To go back in it: the player's own try that is shown, and the other one
    /// if there is one. Empty for a run from the list.
    pub tries: Vec<Own>,
    /// How long a key for back or forth is held, in seconds.
    scrub: f32,
}

/// What to show of a run, in ticks.
struct Show {
    run: Arc<Run>,
    time: Time,
    /// Where the clock starts, and where showing begins and ends.
    from: u32,
    begin: u32,
    last: u32,
    tries: Vec<Own>,
}

fn axis(c: &Console, a: &str, b: &str) -> f32 {
    f32::from(i8::from(c.down(a)) - i8::from(c.down(b)))
}

fn wrap(a: f32) -> f32 {
    (a + 540.).rem_euclid(360.) - 180.
}

impl Watch {
    /// The stretch that has the state after this tick, or will have it.
    fn part(&self, tick: u32) -> usize {
        // Its own first tick lacks the one before it.
        let i = self.parts.partition_point(|p| p.first < tick);
        i.saturating_sub(1)
    }
    fn tick(&self, at: f64) -> u32 {
        (at.floor() as u32).min(self.last)
    }
    fn all(&self) -> bool {
        self.parts.iter().all(Part::ready)
    }
    /// 0 to 1 while there is nothing to show yet: without snapshots, a stage
    /// late in a run is flown to from the start of that run.
    pub fn loading(&self) -> Option<f32> {
        let p = &self.parts[self.part(self.tick(self.at))];
        let flown = p.flown().filter(|_| self.posed.is_none())?;
        let from = p.from.as_ref().map_or(0, |s| s.ticks);
        let to = f64::from(self.last).min(self.at + AHEAD) - f64::from(from);
        Some(((flown - from) as f32 / to.max(1.) as f32).min(1.))
    }
    /// From where to where any moment can be shown.
    pub fn prepared(&self) -> impl Iterator<Item = [f64; 2]> {
        self.parts.iter().enumerate().map(|(i, p)| {
            let next = self.parts.get(i + 1);
            let end = match next.map_or(self.end, |n| n.first.into()) {
                end if p.ready() => end,
                end => (f64::from(p.end()) - AHEAD).min(end),
            };
            let from = f64::from(p.first).max(self.begin);
            [from, end.max(from)]
        })
    }
    fn ready(&self) -> bool {
        self.ready_in(&self.parts[self.part(self.tick(self.at))])
    }
    fn ready_in(&self, p: &Part) -> bool {
        p.ready() || f64::from(p.end()) >= self.need()
    }
    fn need(&self) -> f64 {
        (self.at + AHEAD).min(f64::from(self.last) + 1.)
    }
    /// The run's clock, and what it stops at.
    pub fn clock(&self) -> [f64; 2] {
        let all = self.time.seconds;
        let now = (self.at - self.from) * STEP.as_secs_f64();
        [now.clamp(0., all), all]
    }
    /// Along the timeline, 0 to 1.
    pub fn along(&self, at: f64) -> f32 {
        ((at - self.begin) / (self.end - self.begin)).clamp(0., 1.) as f32
    }
    /// Is it this run, whatever part of it?
    pub fn shows(&self, which: Which) -> bool {
        matches!(which, Which::Local { created, ticks, .. }
            if (self.run.start.created, self.run.ticks) == (created, ticks))
    }
    /// Jumps, landings and so on of some ticks, as far as they are prepared.
    pub fn marks(&self, from: f32, to: f32) -> impl Iterator<Item = &Mark> {
        let near = move |p: &&Part| (p.first as f32) <= to && p.end() as f32 >= from;
        let parts = self.parts.iter().filter(near);
        parts.flat_map(move |p| p.marks.between(from, to))
    }
    fn view(&self) -> Option<Camera> {
        match self.posed {
            None => Some(self.live.view),
            Some(_) => self.camera,
        }
    }

    /// Which stretch to fly now, begun if need be. None: all is there.
    fn next(&mut self, g: &mut Game) -> Result<Option<usize>> {
        let tick = self.tick(self.at);
        let i = self.part(tick);
        let mut i = i;
        // The last tick to begin at.
        let mut most = tick.saturating_sub(BACK);
        if self.ready_in(&self.parts[i]) {
            let open = |&i: &usize| !self.parts[i].ready();
            if let Some(i) = (i..self.parts.len()).find(open) {
                return Ok(Some(i));
            }
            let Some(before) = (0..i).rev().find(open) else {
                return Ok(None);
            };
            // Whoever goes back comes by its end first.
            i = before;
            most = self.parts[i + 1].first.saturating_sub(1);
        }
        // From a snapshot, if this stretch has not got that far by itself.
        let flown = self.parts[i].flown().unwrap_or(0);
        let near = self.run.snaps.iter().rev();
        let near = near.filter(|_| self.snaps).find(|s| s.ticks <= most);
        let Some(snap) = near.filter(|s| s.ticks > flown + NEAR).cloned() else {
            return Ok(Some(i));
        };
        let part = Part::begin(&self.run, Some(snap), self.first, self.from, g)?;
        self.parts.insert(i + 1, part);
        Ok(Some(i + 1))
    }

    /// At the end of a frame: how long one may take by the frame limit (zero
    /// without one), and how long this one did.
    pub fn frame_took(&mut self, limit: Duration, frame: Duration) {
        self.idle = limit.saturating_sub(frame.saturating_sub(self.took));
    }

    /// From the beginning, or the last snapshot before it.
    fn start(&mut self, g: &mut Game) -> Result<()> {
        let id = g.run_line.as_ref().map_or(0, |l| l.0) + 1;
        g.run_line = Some((id, vec![]));
        (self.posed, self.shown, self.drawn) = (None, None, false);
        let mut near = self.run.snaps.iter().rev().filter(|_| self.snaps);
        let near = near.find(|s| s.ticks + BACK <= self.first).cloned();
        let begin = |from, g: &mut Game| Part::begin(&self.run, from, self.first, self.from, g);
        let part = match begin(near.clone(), g) {
            Err(_) if near.is_some() => begin(None, g),
            done => done,
        };
        self.parts = vec![part?];
        Ok(())
    }

    /// Fly one stretch on. False: there is none left.
    fn fly(&mut self, g: &mut Game, enough: impl Fn(&Part) -> bool) -> Result<bool> {
        let Some(i) = self.next(g)? else {
            return Ok(false);
        };
        let next = self.parts.get(i + 1).and_then(|p| p.from.as_ref());
        let stop = Stop {
            tick: next.map_or(self.last, |_| u32::MAX),
            pos: next.map_or(usize::MAX, |s| s.at),
        };
        let (id, mut line) = g.run_line.take().unwrap_or_default();
        let drawn = self.parts[i].fly(g, self.from, &stop, &mut line, enough);
        g.run_line = Some((id, line));
        self.drawn |= drawn?;
        Ok(true)
    }

    /// Fly on for so long, or until the moment to show is there.
    fn load(&mut self, g: &mut Game, most: Duration) -> Result<()> {
        let began = Instant::now();
        let need = (!self.ready()).then(|| self.need());
        let late = || began.elapsed() > most;
        let there = |p: &Part| need.is_some_and(|n| f64::from(p.end()) >= n);
        self.flown = true;
        loop {
            match self.fly(g, |p| late() || there(p)) {
                Ok(true) => {}
                Ok(false) => return Ok(()),
                // Rather all of it again than nothing, or something wrong.
                Err(_) if self.snaps && !self.run.snaps.is_empty() => {
                    self.snaps = false;
                    self.start(g)?;
                }
                Err(e) => return Err(e),
            }
            if late() || need.is_some() && self.ready() {
                return Ok(());
            }
        }
    }

    fn seek(&mut self, at: f64) {
        self.at = at.clamp(self.begin, self.end);
        self.shown = None;
    }
}

impl Game {
    pub fn watching(&self) -> bool {
        self.watch.is_some()
    }

    /// Movement keys as the shown player had them.
    pub fn down(&self, c: &Console, key: &str) -> bool {
        let Some(w) = &self.watch else {
            return c.down(key) || !c.captured() && self.gamepad.shows(key);
        };
        let cmd = &self.cmd;
        match key {
            "+forward" => cmd.forward > 0.,
            "+back" => cmd.forward < 0.,
            "+moveright" => cmd.side > 0.,
            "+moveleft" => cmd.side < 0.,
            "+jump" => cmd.jump != 0,
            "+duck" => cmd.duck != 0,
            "+left" => w.turn > 0.,
            "+right" => w.turn < 0.,
            _ => false,
        }
    }

    /// The plane under the shown player.
    pub(super) fn watched_normal(&self) -> Option<Option<V>> {
        self.watch.as_ref().map(|w| w.normal)
    }
    pub(super) fn watch_view(&self) -> Option<Camera> {
        self.watch.as_ref()?.view()
    }

    /// Show a run up to `tick`, from its list entry.
    pub fn watch(&mut self, file: usize, tick: u32, leg: (usize, usize)) -> Result<()> {
        let f = self.times.files.get(file).ok_or("no such run")?;
        let time = f.find(tick, leg).ok_or("no such time")?;
        check(f.playable, "only the time of this run was kept")?;
        check(
            self.times.same_map(f),
            "this run was made on another version of the map",
        )?;
        self.watch_run(f.run()?, time, tick)
    }

    pub fn watch_run(&mut self, run: Run, time: Time, tick: u32) -> Result<()> {
        let ticks = (time.seconds / STEP.as_secs_f64()).round() as u32;
        let from = tick.saturating_sub(ticks);
        self.show(Show {
            run: Arc::new(run),
            time,
            from,
            begin: from.saturating_sub(LEAD),
            last: tick,
            tries: vec![],
        })
    }

    fn show(&mut self, s: Show) -> Result<()> {
        let Show {
            run,
            time,
            from,
            begin,
            last: tick,
            tries,
        } = s;
        check(tick <= run.ticks && tick > 0, "damaged recording")?;
        let live = match self.watch.take() {
            Some(w) => Live {
                view: self.camera_now(w.view()),
                ..w.live
            },
            None => {
                let mut slot = Slot::reserve(&self.player)?;
                check(
                    slot.capture(&self.player, Local::from_game(self)),
                    "could not keep this moment",
                )?;
                Live {
                    slot,
                    since: self.record.pause(),
                    view: self.camera_now(None),
                }
            }
        };
        let ends = run.splits.iter().filter(|s| s.time.leg.0 == 0);
        let stages = ends
            .filter(|s| time.leg == (0, 0) && s.tick < tick)
            .map(|s| (s.time.leg.1 + 1, f64::from(s.tick) + 1.))
            .collect();
        let cuts = run.cuts.iter().filter(|&&c| c > from && c < tick);
        let cuts = cuts.map(|&c| f64::from(c) + 1.).collect();
        let end = f64::from(tick) + 1.;
        // Going back begins at the end.
        let own = !tries.is_empty();
        let mut watch = Box::new(Watch {
            player: run.player.clone(),
            time,
            run,
            parts: vec![],
            snaps: true,
            first: begin,
            last: tick,
            begin: f64::from(begin) + 1.,
            from: f64::from(from) + 1.,
            end,
            stages,
            cuts,
            at: if own { end } else { f64::from(begin) + 1. },
            playing: !own,
            speed: 1.,
            drawn: false,
            camera: None,
            shown: None,
            posed: None,
            flown: false,
            took: Duration::ZERO,
            idle: Duration::ZERO,
            angles: [0.; 2],
            turn: 0.,
            normal: None,
            live,
            tries,
            scrub: 0.,
        });
        self.noclip = false;
        match watch.start(self) {
            Ok(()) => {
                self.watch = Some(watch);
                Ok(())
            }
            Err(e) => {
                self.back(watch.live);
                Err(e)
            }
        }
    }

    fn camera_now(&self, free: Option<Camera>) -> Camera {
        free.unwrap_or_else(|| {
            let p = &self.player;
            Camera {
                eye: add(p.pos, [0., 0., p.eye]),
                pitch: p.pitch,
                yaw: p.yaw,
            }
        })
    }

    fn back(&mut self, live: Live) {
        match live.slot.load(&mut self.player) {
            // Time to think in the middle of a run: like a save, not in one go.
            Ok(local) => local.restore(self, Kind::Segmented),
            Err(_) => self.restart(),
        }
        self.record.go_on(live.since);
        self.record_resumed();
    }

    pub fn close_watch(&mut self) {
        if let Some(w) = self.watch.take() {
            self.back(w.live);
        }
    }

    /// The commands of the viewer's keys and buttons.
    pub(super) fn watch_command(&mut self, args: &str) {
        let Some(w) = self.watch.as_mut().filter(|w| w.posed.is_some()) else {
            return;
        };
        let (word, value) = args.split_once(' ').unwrap_or((args, ""));
        let n = value.parse::<f64>().unwrap_or(0.);
        match word {
            "pause" => {
                if w.at >= w.end {
                    w.seek(w.begin);
                    w.playing = true;
                } else {
                    w.playing = !w.playing;
                }
            }
            // Seconds.
            "skip" => w.seek(w.at + n / STEP.as_secs_f64()),
            "tick" => {
                w.playing = false;
                w.seek(w.at.round() + n);
            }
            // Along the timeline.
            "to" => w.seek(w.begin + (w.end - w.begin) * n),
            "speed" => w.speed = (n as f32).clamp(0.1, 8.),
            "camera" => {
                let view = w.camera.take();
                let now = self.camera_now(None);
                if let Some(w) = self.watch.as_mut().filter(|_| view.is_none()) {
                    w.camera = Some(now);
                }
            }
            _ => {}
        }
    }

    /// The mouse in the free camera, in degrees.
    pub(super) fn watch_look(&mut self, [pitch, yaw]: [f32; 2]) {
        let now = self.camera_now(None);
        if let Some(w) = self.watch.as_mut().filter(|w| w.posed.is_some()) {
            let cam = w.camera.get_or_insert(now);
            cam.pitch = (cam.pitch + pitch).clamp(-89., 89.);
            cam.yaw = (cam.yaw + yaw) % 360.;
        }
    }

    fn watch_fly(&mut self, c: &Console, seconds: f32) {
        let Some(w) = &self.watch else { return };
        // As the player saw it, left and right go back and forth in time.
        let free = w.camera.is_some();
        let starts = free || w.tries.is_empty();
        let axis = |on, a, b| if on { axis(c, a, b) } else { 0. };
        let wish = [
            axis(starts, "+forward", "+back"),
            axis(free, "+moveright", "+moveleft"),
            axis(starts, "+moveup", "+movedown"),
        ];
        if wish == [0.; 3] {
            return;
        }
        let now = self.camera_now(None);
        let Some(w) = &mut self.watch else { return };
        let cam = w.camera.get_or_insert(now);
        let (sp, cp) = cam.pitch.to_radians().sin_cos();
        let (sy, cy) = cam.yaw.to_radians().sin_cos();
        let mut way = add(
            scale([cp * cy, cp * sy, -sp], wish[0]),
            scale([sy, -cy, 0.], wish[1]),
        );
        way[2] += wish[2];
        let fast = if c.down("+speed") { 3. } else { 1. };
        let len = dot(way, way).sqrt().max(1.);
        cam.eye = add(cam.eye, scale(way, FLY * fast * seconds / len));
    }

    /// Once a frame. Returns how far the view turned, for the mouse display:
    /// degrees of yaw and pitch.
    pub fn watch_frame(&mut self, c: &mut Console, elapsed: Duration) -> Option<[f32; 2]> {
        // The Finder shares the bar, not the demo or its simulation.
        if !c.watch.tas || self.watch.is_some() {
            c.watch.show(self.watch.is_some());
        }
        c.watch.hours = (self.watch.as_ref()).is_some_and(|w| w.time.seconds >= 3600.);
        c.watch.own = self.watch.as_ref().is_some_and(|w| w.own());
        let mut w = self.watch.take()?;
        if !w.all() {
            let most = if w.ready() {
                share(elapsed, w.idle)
            } else {
                SLICE
            };
            // Teleports of the flying are not those of the picture.
            let epoch = self.strafe_epoch;
            let began = Instant::now();
            let done = w.load(self, most);
            w.took = began.elapsed();
            self.strafe_epoch = epoch;
            if let Err(e) = done {
                self.back(w.live);
                c.watch.show(false);
                c.log(&format!("error: {e}"));
                c.board_failed(&e.to_string());
                return None;
            }
            if !w.ready() {
                // The last moment stays on screen until the wanted one is there.
                let wanted = w.at;
                let posed = w.posed.inspect(|&at| w.at = at);
                self.watch = Some(w);
                if posed.is_some() {
                    self.pose_watch();
                    self.watch_fly(c, elapsed.as_secs_f32());
                }
                if let Some(w) = &mut self.watch {
                    w.at = wanted;
                }
                return Some([0.; 2]);
            }
        }
        w.scrub(c, elapsed.as_secs_f32());
        let steady = w.shown.is_some();
        if w.playing {
            w.at += elapsed.as_secs_f64() / STEP.as_secs_f64() * f64::from(w.speed);
            if w.at >= w.end {
                w.at = w.end;
                w.playing = false;
            }
        }
        self.watch = Some(w);
        self.watch_fly(c, elapsed.as_secs_f32());
        let old = self.watch.as_ref().map_or([0.; 2], |w| w.angles);
        self.pose_watch();
        let new = self.watch.as_ref().map_or([0.; 2], |w| w.angles);
        Some(if steady {
            [wrap(new[1] - old[1]), new[0] - old[0]]
        } else {
            [0.; 2]
        })
    }

    /// Put the game into the moment to show.
    fn pose_watch(&mut self) {
        let Some(mut w) = self.watch.take() else {
            return;
        };
        // As in play: between the last tick and the one before, but the view
        // is always the latest.
        let now = w.tick(w.at);
        let part = (w.at - f64::from(now)).clamp(0., 1.) as f32;
        let i = w.part(now);
        let before = now.checked_sub(1).and_then(|t| w.parts[i].sample(t));
        let Some(s) = w.parts[i].sample(now) else {
            return;
        };
        self.player = s.player;
        self.prev = before.filter(|_| !s.jump).map_or(s.player, |b| b.player);
        // Where one stretch follows another, the hand's way on is in the second.
        let i = w.part(now + 1);
        let [pitch, yaw] = w.parts[i].looks.at(w.at);
        w.angles = [
            pitch - s.turn[0] * (1. - part),
            (yaw - s.turn[1] * (1. - part)) % 360.,
        ];
        [self.player.pitch, self.player.yaw] = w.angles;
        self.render_alpha = part;
        w.posed = Some(w.at);
        if std::mem::take(&mut w.flown) || w.shown != Some(now) {
            s.local.apply(self);
        }
        if w.shown != Some(now) {
            self.live_turn = None;
            self.hud_revision = self.hud_revision.wrapping_add(1);
            let old = w.shown.filter(|&old| old < now && now - old <= 512);
            // A seek or a teleport: nothing leads from there to here.
            let mut jumped = |t| {
                let i = w.part(t);
                w.parts[i].sample(t).is_none_or(|s| s.jump)
            };
            if old.is_none_or(|old| (old + 1..=now).any(&mut jumped)) {
                self.reset_strafe();
            }
            w.shown = Some(now);
        }
        (w.turn, w.normal) = (s.turn[1], s.normal);
        self.watch = Some(w);
    }

    /// One tick along a recorded path, without the mover.
    fn step_drawn(&mut self, replay: &Replay, pos: V) {
        let old = self.player;
        let way = add(pos, scale(old.pos, -1.));
        let warp = file::far(old.pos, pos);
        self.prev = old;
        self.cmd = replay.cmd;
        self.ticks += 1;
        self.player.pos = pos;
        if warp {
            self.player.teleports += 1;
        } else {
            self.player.vel = scale(way, 1. / self.cmd.dt);
        }
        self.player.eye = if self.cmd.duck != 0 { 47. } else { 64. };
        self.player.ducked = self.cmd.duck;
        (self.player.grounded, self.player.boarding) = (0, 0);
        self.warped = warp;
        let p = self.player;
        if let Some(course) = &mut self.course {
            course.tick(&old, &p, self.cmd.dt);
        }
        self.update_anchor(warp);
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-2.0-or-later
//! Watching a recorded run. It is flown again once, quickly and unseen, and
//! every tick of that is kept. Any moment can then be shown at once, in either
//! direction and between two ticks, with the HUD as the player had it.
use super::{
    Console, Game, Player, V,
    history::{Local, Slot},
    record::{
        check::{Replay, Seen},
        file::{self, Run, Time},
    },
    saves::Line,
};
use crate::{course::Kind, pack::*, scene::*, telemetry::STEP};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

const TICK_US: f64 = STEP.as_micros() as f64;
/// Shown before the clock starts: a second and a half.
const LEAD: u32 = 100;
/// Spent on a frame while the run is being prepared.
const SLICE: Duration = Duration::from_millis(25);
/// View samples: about one a millisecond is more than any screen shows.
const FINE: f64 = 1. / 15.;
/// The free camera, in units per second.
const FLY: f32 = 900.;

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: V,
    pub pitch: f32,
    pub yaw: f32,
}

/// The state after one tick.
struct Sample {
    player: Player,
    local: Local,
    normal: Option<V>,
    /// Pitch and yaw this tick's turn keys or stick added at its beginning.
    turn: [f32; 2],
    /// Not reached by flying: nothing in between can be shown.
    jump: bool,
}

/// Pitch and yaw from a moment on, in ticks.
#[derive(Clone, Copy, Debug)]
struct Look {
    at: f64,
    angles: [f32; 2],
}

/// Where the player looked, oldest first.
struct Looks(Vec<Look>);
impl Looks {
    fn add(&mut self, at: f64, now: [f32; 2]) {
        let n = self.0.len();
        let at = self.0.last().map_or(at, |l| at.max(l.at));
        if self.0.last().is_some_and(|l| l.angles == now) {
            return;
        }
        let next = Look { at, angles: now };
        match self.0[n.saturating_sub(2)..] {
            [a, ref mut b] if b.at > a.at && at - a.at < FINE => *b = next,
            _ => self.0.push(next),
        }
    }
    /// From here on, at once: a turn key, or the other side of a teleport.
    fn step(&mut self, at: f64, now: [f32; 2]) {
        let Some(&last) = self.0.last() else {
            return;
        };
        let at = at.max(last.at);
        self.0
            .extend([Look { at, ..last }, Look { at, angles: now }]);
    }

    fn at(&self, at: f64) -> [f32; 2] {
        let next = self.0.partition_point(|l| l.at <= at);
        let Some(a) = next.checked_sub(1).map(|i| self.0[i]) else {
            return self.0.first().map_or([0.; 2], |l| l.angles);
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

struct Loader {
    replay: Replay,
    to: u32,
    // Microseconds of all input so far. A tick has no time of its own, but it
    // came before the input after it and after the input before it.
    clock: i64,
    phase: Option<f64>,
    turn: [f32; 2],
    jump: bool,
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
    loader: Option<Loader>,
    first: u32,
    samples: Vec<Sample>,
    looks: Looks,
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
    angles: [f32; 2],
    turn: f32,
    normal: Option<V>,
    live: Live,
}

fn wrap(a: f32) -> f32 {
    (a + 540.).rem_euclid(360.) - 180.
}
fn angles(p: &Player) -> [f32; 2] {
    [p.pitch, p.yaw]
}

impl Loader {
    /// When an input came, in ticks.
    fn time(&mut self, us: i64) -> f64 {
        self.clock += us;
        let ticks = f64::from(self.replay.ticks);
        let off = self.clock as f64 - ticks * TICK_US;
        // Corrects itself: a load or a slow frame moves the clock.
        let phase = self.phase.unwrap_or(off).min(off).max(off - TICK_US);
        self.phase = Some(phase);
        ticks + (off - phase) / TICK_US
    }
}

impl Watch {
    /// 0 to 1 while the run is being prepared.
    pub fn loading(&self) -> Option<f32> {
        let l = self.loader.as_ref()?;
        Some(l.replay.ticks as f32 / l.to.max(1) as f32)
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
    fn view(&self) -> Option<Camera> {
        self.loader.as_ref().map(|_| self.live.view).or(self.camera)
    }

    fn keep(&mut self, g: &Game, l: &mut Loader) {
        let p = &g.player;
        let ticks = l.replay.ticks;
        if let Some(last) = self.looks.0.last().map(|l| l.angles)
            && last != angles(p)
        {
            self.looks.step(f64::from(ticks), angles(p));
        }
        let turn = std::mem::take(&mut l.turn);
        let jump = std::mem::take(&mut l.jump) || g.warped;
        if ticks < self.first {
            return;
        }
        self.samples.push(Sample {
            player: *p,
            local: Local::from_game(g),
            normal: g.ramp_normal(),
            turn,
            jump,
        });
    }

    /// Fly on for a while. True once all that will be shown is there.
    fn load(&mut self, g: &mut Game) -> Result<bool> {
        let Some(mut l) = self.loader.take() else {
            return Ok(true);
        };
        let began = Instant::now();
        while self.first + (self.samples.len() as u32) <= l.to {
            if l.replay.ticks % 32 == 31 && began.elapsed() > SLICE {
                self.loader = Some(l);
                return Ok(false);
            }
            let before = angles(&g.player);
            match l.replay.next(g)? {
                Seen::End => return Err("this recording ends too early".into()),
                Seen::Input(us) => {
                    let at = l.time(us);
                    self.looks.add(at, angles(&g.player));
                }
                Seen::Mark(us, pos, _) => {
                    l.time(us);
                    let same = file::same(pos, g.player.pos);
                    check(
                        same || !l.replay.exact,
                        "recorded with another version of the movement: it cannot be shown",
                    )?;
                }
                Seen::Set => {
                    let now = angles(&g.player);
                    if now != before {
                        l.turn = [now[0] - before[0], wrap(now[1] - before[1])];
                        self.looks.step(f64::from(l.replay.ticks + 1), now);
                    }
                }
                Seen::Tick if l.replay.exact => self.keep(g, &mut l),
                Seen::Tick => {}
                Seen::Path(pos) if l.replay.exact => {
                    if file::same(pos, g.player.pos) {
                        continue;
                    }
                    // Flown by other rules than these: follow its path.
                    l.replay.exact = false;
                    self.drawn = true;
                    g.player = Player {
                        pitch: g.player.pitch,
                        yaw: g.player.yaw,
                        ..g.prev
                    };
                    if let Some(s) = self.samples.pop() {
                        (l.turn, l.jump) = (s.turn, s.jump);
                    }
                    if let Some(s) = self.samples.last() {
                        s.local.apply(g);
                    }
                    g.step_drawn(&l.replay, pos);
                    self.keep(g, &mut l);
                }
                Seen::Path(pos) => {
                    g.step_drawn(&l.replay, pos);
                    self.keep(g, &mut l);
                }
                Seen::Cut(_) => self.cuts.push(f64::from(l.replay.ticks) + 1.),
                Seen::Retry => {
                    l.jump = true;
                    self.looks
                        .step(f64::from(l.replay.ticks), angles(&g.player));
                }
            }
        }
        self.cuts.retain(|&c| c > self.from && c < self.end);
        Ok(true)
    }

    /// The way of the feet while the clock ran.
    fn line(&self) -> Line {
        let mut line = Line::default();
        let from = (self.from as u32).saturating_sub(self.first) as usize;
        for (i, s) in self.samples.iter().enumerate().skip(from) {
            line.fly(s.player.pos, s.jump && i > from);
        }
        if let Some(s) = self.samples.last() {
            line.reach(s.player.pos);
        }
        line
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
            return c.down(key);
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
        let ticks = (time.seconds / STEP.as_secs_f64()).round() as u32;
        let from = tick.saturating_sub(ticks);
        let begin = from.saturating_sub(LEAD);
        let ends = run.splits.iter().filter(|s| s.time.leg.0 == 0);
        let stages = ends
            .filter(|s| time.leg == (0, 0) && s.tick < tick)
            .map(|s| (s.time.leg.1 + 1, f64::from(s.tick) + 1.))
            .collect();
        let mut watch = Box::new(Watch {
            player: run.player.clone(),
            time,
            loader: None,
            first: begin,
            samples: Vec::with_capacity((tick - begin) as usize + 1),
            looks: Looks(vec![]),
            begin: f64::from(begin) + 1.,
            from: f64::from(from) + 1.,
            end: f64::from(tick) + 1.,
            stages,
            cuts: vec![],
            at: f64::from(begin) + 1.,
            playing: true,
            speed: 1.,
            drawn: false,
            camera: None,
            shown: None,
            angles: [0.; 2],
            turn: 0.,
            normal: None,
            live,
        });
        self.ticks = 0;
        self.noclip = false;
        match Replay::begin(run, self) {
            Ok(replay) => {
                watch.looks.0.push(Look {
                    at: 0.,
                    angles: angles(&self.player),
                });
                let mut loader = Loader {
                    replay,
                    to: tick,
                    clock: 0,
                    phase: None,
                    turn: [0.; 2],
                    jump: true,
                };
                if begin == 0 {
                    watch.keep(self, &mut loader);
                }
                watch.loader = Some(loader);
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
        let Some(w) = self.watch.as_mut().filter(|w| w.loader.is_none()) else {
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
        if let Some(w) = self.watch.as_mut().filter(|w| w.loader.is_none()) {
            let cam = w.camera.get_or_insert(now);
            cam.pitch = (cam.pitch + pitch).clamp(-89., 89.);
            cam.yaw = (cam.yaw + yaw) % 360.;
        }
    }

    fn watch_fly(&mut self, c: &Console, seconds: f32) {
        let axis = |a, b| f32::from(i8::from(c.down(a)) - i8::from(c.down(b)));
        let wish = [
            axis("+forward", "+back"),
            axis("+moveright", "+moveleft"),
            axis("+moveup", "+movedown"),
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
        c.watch.show(self.watch.is_some());
        let mut w = self.watch.take()?;
        if w.loader.is_some() {
            match w.load(self) {
                Ok(false) => {
                    self.watch = Some(w);
                    return Some([0.; 2]);
                }
                Ok(true) => {
                    let id = self.run_line.as_ref().map_or(0, |l| l.0) + 1;
                    self.run_line = Some((id, Rc::new(w.line())));
                }
                Err(e) => {
                    self.back(w.live);
                    c.watch.show(false);
                    c.log(&format!("error: {e}"));
                    c.board_failed(&e.to_string());
                    return None;
                }
            }
        }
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
        let last = w.samples.len() - 1;
        let tick = (w.at.floor() as u32).saturating_sub(w.first) as usize;
        let i = tick.clamp(0, last);
        let part = (w.at - f64::from(w.first) - i as f64).clamp(0., 1.) as f32;
        let s = &w.samples[i];
        self.player = s.player;
        self.prev = match i.checked_sub(1) {
            Some(before) if !s.jump => w.samples[before].player,
            _ => s.player,
        };
        let [pitch, yaw] = w.looks.at(w.at);
        w.angles = [
            pitch - s.turn[0] * (1. - part),
            (yaw - s.turn[1] * (1. - part)) % 360.,
        ];
        [self.player.pitch, self.player.yaw] = w.angles;
        self.render_alpha = part;
        let now = w.first + i as u32;
        if w.shown != Some(now) {
            s.local.apply(self);
            self.live_turn = None;
            self.hud_revision = self.hud_revision.wrapping_add(1);
            let from = w
                .shown
                .filter(|&old| old < now)
                .map_or(0, |old| (old + 1).saturating_sub(w.first) as usize);
            // A seek or a teleport: nothing leads from there to here.
            if from == 0 || w.samples[from..=i].iter().any(|s| s.jump) {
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
        let warp = dot(way, way) > 256. * 256.;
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

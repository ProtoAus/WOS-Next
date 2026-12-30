// SPDX-License-Identifier: GPL-2.0-or-later
//! Watching a recorded run. It is flown again once, quickly and unseen, and
//! every tick of that is kept. Any moment can then be shown at once, in either
//! direction and between two ticks, with the HUD as the player had it. A run
//! may take hours: showing begins at once and stays behind the flying.
mod store;

use super::{
    Console, Game, Player, V,
    history::{Local, Slot},
    record::{
        check::{Replay, Seen},
        file::{self, Run, Time},
    },
    saves::Track,
};
use crate::{course::Kind, pack::*, scene::*, telemetry::STEP};
use std::time::{Duration, Instant};
use store::Store;

const TICK_US: f64 = STEP.as_micros() as f64;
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
#[derive(Clone, Copy)]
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
#[derive(Default)]
struct Looks(Store<Look, 4096>);
impl Looks {
    fn add(&mut self, at: f64, now: [f32; 2]) {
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
    fn step(&mut self, at: f64, now: [f32; 2]) {
        let Some(&last) = self.0.last() else {
            return;
        };
        let at = at.max(last.at);
        self.0.push(Look { at, ..last });
        self.0.push(Look { at, angles: now });
    }

    fn at(&mut self, at: f64) -> [f32; 2] {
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

struct Loader {
    replay: Replay,
    to: u32,
    // Microseconds of all input so far. A tick has no time of its own, but it
    // came before the input after it and after the input before it.
    clock: i64,
    phase: Option<f64>,
    turn: [f32; 2],
    jump: bool,
    /// The game where the flying stopped, while it shows another moment. The
    /// mover itself is only ever used by the flying.
    state: Option<(Player, Player, Local, bool)>,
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
    samples: Store<Sample, 512>,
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
    /// 0 to 1 while there is nothing to show yet: a stage late in a run is
    /// flown to from the start of that run.
    pub fn loading(&self) -> Option<f32> {
        let l = self.loader.as_ref().filter(|_| self.posed.is_none())?;
        Some(l.replay.ticks as f32 / f64::from(l.to).min(self.at + AHEAD) as f32)
    }
    /// Up to where any moment can be shown.
    pub fn reached(&self) -> f64 {
        let ticks = f64::from(self.first) + self.samples.len() as f64;
        match self.loader {
            Some(_) => (ticks - AHEAD).clamp(self.begin, self.end),
            None => self.end,
        }
    }
    fn ready(&self) -> bool {
        self.loader.as_ref().is_none_or(|l| self.ready_at(l))
    }
    fn ready_at(&self, l: &Loader) -> bool {
        let need = (self.at + AHEAD).min(f64::from(l.to) + 1.);
        f64::from(self.first) + self.samples.len() as f64 >= need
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
        match self.posed {
            None => Some(self.live.view),
            Some(_) => self.camera,
        }
    }

    fn keep(&mut self, g: &mut Game, l: &mut Loader) {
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
        let run = f64::from(ticks) - self.from;
        if run >= 0.
            && let Some((_, line)) = &mut g.run_line
        {
            line.fly(p.pos, jump && run > 0.);
        }
        self.samples.push(Sample {
            player: *p,
            local: Local::from_game(g),
            normal: g.ramp_normal(),
            turn,
            jump,
        });
    }

    /// At the end of a frame: how long one may take by the frame limit (zero
    /// without one), and how long this one did.
    pub fn frame_took(&mut self, limit: Duration, frame: Duration) {
        self.idle = limit.saturating_sub(frame.saturating_sub(self.took));
    }

    /// Fly on for so long, or until the moment to show is there.
    fn load(&mut self, g: &mut Game, most: Duration) -> Result<()> {
        let Some(mut l) = self.loader.take() else {
            return Ok(());
        };
        if let Some((player, prev, local, warped)) = l.state.take() {
            local.apply(g);
            (g.player, g.prev, g.warped) = (player, prev, warped);
        }
        self.flown = true;
        let began = Instant::now();
        let waiting = !self.ready_at(&l);
        while self.first + (self.samples.len() as u32) <= l.to {
            if l.replay.ticks % 32 == 31 && (began.elapsed() > most || waiting && self.ready_at(&l))
            {
                l.state = Some((g.player, g.prev, Local::from_game(g), g.warped));
                self.loader = Some(l);
                return Ok(());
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
                    if let Some(s) = self.samples.end().pop() {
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
                Seen::Cut(_) => {}
                Seen::Retry => {
                    l.jump = true;
                    self.looks
                        .step(f64::from(l.replay.ticks), angles(&g.player));
                }
            }
        }
        if let Some((_, line)) = &mut g.run_line {
            line.end(self.samples.last().map(|s| s.player.pos));
        }
        Ok(())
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
        let cuts = run.cuts.iter().filter(|&&c| c > from && c < tick);
        let cuts = cuts.map(|&c| f64::from(c) + 1.).collect();
        let mut watch = Box::new(Watch {
            player: run.player.clone(),
            time,
            loader: None,
            first: begin,
            samples: Store::default(),
            looks: Looks::default(),
            begin: f64::from(begin) + 1.,
            from: f64::from(from) + 1.,
            end: f64::from(tick) + 1.,
            stages,
            cuts,
            at: f64::from(begin) + 1.,
            playing: true,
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
        });
        self.ticks = 0;
        self.noclip = false;
        let id = self.run_line.as_ref().map_or(0, |l| l.0) + 1;
        self.run_line = Some((id, Track::default()));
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
                    state: None,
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
        c.watch.hours = (self.watch.as_ref()).is_some_and(|w| w.time.seconds >= 3600.);
        let mut w = self.watch.take()?;
        if w.loader.is_some() {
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
        let before = i.checked_sub(1).and_then(|i| w.samples.get(i));
        let Some(s) = w.samples.get(i) else { return };
        self.player = s.player;
        self.prev = before.filter(|_| !s.jump).map_or(s.player, |b| b.player);
        let [pitch, yaw] = w.looks.at(w.at);
        w.angles = [
            pitch - s.turn[0] * (1. - part),
            (yaw - s.turn[1] * (1. - part)) % 360.,
        ];
        [self.player.pitch, self.player.yaw] = w.angles;
        self.render_alpha = part;
        let now = w.first + i as u32;
        w.posed = Some(w.at);
        if std::mem::take(&mut w.flown) || w.shown != Some(now) {
            s.local.apply(self);
        }
        if w.shown != Some(now) {
            self.live_turn = None;
            self.hud_revision = self.hud_revision.wrapping_add(1);
            let from = w
                .shown
                .filter(|&old| old < now)
                .map_or(0, |old| (old + 1).saturating_sub(w.first) as usize);
            // A seek or a teleport: nothing leads from there to here.
            let mut jumped = |i| w.samples.get(i).is_none_or(|s| s.jump);
            if from == 0 || i - from > 512 || (from..=i).any(&mut jumped) {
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

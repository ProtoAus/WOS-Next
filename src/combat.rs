// SPDX-License-Identifier: GPL-2.0-or-later
//! Courtyard client. Local inputs own the camera, never the verdict. Keep
//! predicted mover checkpoints separate from the received spectator history.
use crate::{
    audio::{
        Audio,
        arena::{Heard, Take},
    },
    console::Console,
    play::{Cmd, Game, Player},
    scene::{Scene, add, dot, scale},
    ui::combat::{Match, STAYS},
    video::{Event, View},
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use surf_rooms::{
    Client,
    arena::{
        Cause, Flight, Input, Kind, Mode, Object, Phase, Rider, STEP_MS, Snapshot, V,
        sim::predict_action,
    },
};
mod camera;
#[cfg(test)]
mod duel;
mod fall;
mod flight;
mod sound;
mod steady;
use camera::{Boom, FALL, Replay, Shot, Stage};
pub(crate) use fall::{Body, HIPS};

/// Received frames kept for replays. Poses only, never images.
const HISTORY: usize = 128;
/// Spectators see this much of the past, so that aim and motion are smooth.
const BEHIND: u32 = 45;

/// One line of the knockout feed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Knock {
    pub at: u32,
    pub killer: u32,
    pub victim: u32,
    pub cause: Cause,
    /// With a ball or a bomb on fire, or while they were dizzy.
    pub hot: bool,
    pub dizzy: bool,
}
/// What the HUD says about a camera that is not your own eyes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Picture {
    Own,
    /// Your body is still falling.
    Down(u32),
    Replay {
        killer: u32,
        victim: u32,
    },
    Watching(u32),
}

#[derive(Default)]
pub(crate) struct Buttons {
    edge: u8,
    held: u8,
    pad: u8,
    pub scores: bool,
    vote: bool,
}
impl Buttons {
    pub fn clear(&mut self) {
        *self = Self::default()
    }
    /// Overlay only in an arena; never rewrite a user's normal surf binds.
    pub fn event(&mut self, e: &Event, blocked: bool, fresh: bool) -> bool {
        if matches!(e.kind, 9 | 14) {
            self.clear();
            return false;
        }
        if matches!(e.kind, 2 | 3) && e.name().eq_ignore_ascii_case("tab") {
            self.scores = !blocked && e.kind == 2;
            return !blocked;
        }
        if self.scores && !blocked && e.kind == 2 && e.name().eq_ignore_ascii_case("f") {
            self.vote |= fresh;
            return true;
        }
        let (bit, down, pad) = match (e.kind, e.key) {
            (6 | 7, 1) => (1, e.kind == 6, false),
            (6 | 7, 3) => (2, e.kind == 6, false),
            (11, 4 | 5) => (if e.key == 5 { 1 } else { 2 }, e.dx > 14000., true),
            _ => return false,
        };
        let held = if pad { &mut self.pad } else { &mut self.held };
        if down {
            if !blocked && *held & bit == 0 && (fresh || pad) {
                self.edge |= bit;
            }
            *held |= bit;
        } else {
            *held &= !bit;
        }
        if blocked {
            self.edge = 0;
        }
        !blocked
    }
    fn take(&mut self, r: Rider, now: u32, active: bool) -> u8 {
        if !active || !r.alive || r.dizzy_until > now {
            self.edge = 0;
            return 0;
        }
        if r.ready_ms > now {
            self.edge &= self.held | self.pad;
            return 0;
        }
        std::mem::take(&mut self.edge)
    }
}

/// Everybody moves, all the way to the next round. Only its countdown holds them.
fn moving(s: &Snapshot) -> bool {
    s.phase != Phase::Freeze
}
/// The buttons that do something: once a round is over, a swing for show.
fn buttons(s: &Snapshot) -> u8 {
    match s.phase {
        Phase::Warmup | Phase::Live => 3,
        Phase::Freeze => 0,
        Phase::Result => surf_rooms::arena::sim::shown(s.mode),
    }
}
fn pose(r: Rider) -> Player {
    Player {
        pos: r.pos,
        vel: r.vel,
        pitch: r.pitch,
        yaw: r.yaw,
        eye: r.eye,
        grounded: r.ground as i32,
        ducked: r.duck as i32,
        ..Player::default()
    }
}
fn sub(a: V, b: V) -> V {
    add(a, scale(b, -1.))
}
fn length(a: V) -> f32 {
    dot(a, a).sqrt()
}
fn movement(input: Input, dizzy: bool, duck: bool) -> Cmd {
    let defaults = Cmd::native_defaults();
    if dizzy {
        return Cmd {
            duck: duck as i32,
            ..defaults
        };
    }
    Cmd {
        forward: input.forward,
        side: input.side,
        jump: input.jump as i32,
        duck: input.duck as i32,
        walk: input.walk as i32,
        ..defaults
    }
}

fn bend(a: f32, b: f32, f: f32) -> f32 {
    a + ((b - a + 180.).rem_euclid(360.) - 180.) * f
}
/// Move the poses of one received frame towards the next. States, stock and
/// times stay those of the older frame.
fn between(s: &mut Snapshot, next: &Snapshot, at: f64) {
    let span = next.now_ms.saturating_sub(s.now_ms);
    let f = (at - f64::from(s.now_ms)).max(0.) as f32 / span.max(1) as f32;
    if span == 0 || span > 250 || f > 1. {
        return;
    }
    let mix = |a: V, b: V| add(a, scale(sub(b, a), f));
    for r in s.riders.iter_mut().filter(|r| r.alive) {
        if let Some(n) = next.rider(r.id)
            && n.life == r.life
            && length(sub(n.pos, r.pos)) < 256.
        {
            r.pos = mix(r.pos, n.pos);
            r.vel = mix(r.vel, n.vel);
            r.eye += (n.eye - r.eye) * f;
            r.pitch = bend(r.pitch, n.pitch, f);
            r.yaw = bend(r.yaw, n.yaw, f);
        }
    }
    // Also what sits on somebody or is in a hand: it goes where they go.
    for o in s.objects.iter_mut().filter(|o| o.state != Flight::Rest) {
        if let Some(n) = next.objects.iter().find(|n| n.id == o.id)
            && length(sub(n.pos, o.pos)) < 400.
        {
            o.pos = mix(o.pos, n.pos);
            if n.state == o.state {
                o.vel = mix(o.vel, n.vel);
            }
        }
    }
    s.now_ms = at as u32;
}
/// The frame at a past moment, and the one after it.
fn recorded(history: &VecDeque<Snapshot>, at: f64) -> Option<(&Snapshot, Option<&Snapshot>)> {
    let i = history
        .partition_point(|s| f64::from(s.now_ms) <= at)
        .max(1)
        - 1;
    Some((history.get(i)?, history.get(i + 1)))
}

/// Absolute age of a local gesture in the *rendered* timeline. Never restart
/// its animation when the server echoes it after a long round trip.
#[derive(Clone, Copy, Default)]
struct Gesture {
    seq: u32,
    at: u32,
    yaw: f32,
    pitch: f32,
    press: u8,
    toss: bool,
    confirmed: u32,
}

pub struct Session {
    mode: Mode,
    id: u32,
    seq: u32,
    received: Instant,
    latest: Snapshot,
    pending: VecDeque<Input>,
    /// The last two commands that went out.
    sent: [Input; 2],
    /// Match time of the picture.
    moment: f64,
    flight: flight::Preview,
    gestures: VecDeque<Gesture>,
    history: VecDeque<Snapshot>,
    replay: Option<Replay>,
    boom: Boom,
    falls: Vec<fall::Fall>,
    bodies: Vec<Body>,
    feed: VecDeque<Knock>,
    /// When this phase began, in the time of the match.
    phase_at: u32,
    picture: Picture,
    outside: bool,
    /// Where the last frame was seen from: the ear, and where a cut starts.
    camera: Shot,
    follow: usize,
    rendered: Snapshot,
    /// What the picture shows, and the same in whole milliseconds.
    pace: steady::Pace,
    clock: u32,
    drift: steady::Drift,
    smoothing: V,
    live: bool,
    beat: sound::Beat,
    heard: Vec<Heard>,
    /// Sounds of hits that are decided, for when the bat arrives.
    late: Vec<(u32, Heard)>,
}
impl Session {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            id: 0,
            seq: 0,
            received: Instant::now(),
            latest: Snapshot {
                mode,
                ..Default::default()
            },
            pending: VecDeque::with_capacity(96),
            sent: [Input::default(); 2],
            moment: 0.,
            flight: flight::Preview::default(),
            gestures: VecDeque::new(),
            history: VecDeque::new(),
            replay: None,
            boom: Boom::default(),
            falls: vec![],
            bodies: vec![],
            feed: VecDeque::new(),
            phase_at: 0,
            picture: Picture::Own,
            outside: false,
            camera: Shot::default(),
            follow: 0,
            rendered: Snapshot {
                mode,
                ..Default::default()
            },
            pace: steady::Pace::default(),
            clock: 0,
            drift: steady::Drift::default(),
            smoothing: [0.; 3],
            live: false,
            beat: sound::Beat::default(),
            heard: vec![],
            late: vec![],
        }
    }
    fn recycle(&mut self) {
        self.pending.clear();
        self.flight = flight::Preview::default();
    }
    fn local(&self, mut r: Rider, now: u32) -> Rider {
        for a in &self.gestures {
            if a.confirmed == 0 {
                predict_action(&mut r, self.mode, a.press, a.at);
            }
            if a.toss && r.toss_ms != 0 {
                r.toss_ms = a.at;
            }
            if !a.toss && r.swing_ms != 0 {
                // Recovery is part of the same predicted click. Echoing it must
                // not add a network round trip to the player's attack cadence.
                if r.ready_ms != 0 {
                    r.ready_ms = a.at + r.ready_ms.saturating_sub(r.swing_ms);
                }
                r.swing_ms = a.at;
                if now.saturating_sub(a.at) >= 650 {
                    r.swing_ms = 0;
                    r.swing_side = 0;
                }
            }
        }
        r
    }
    /// `r` is turned the way they look as they click.
    fn gesture(&mut self, r: Rider, press: u8, at: u32, seq: u32) -> bool {
        let mut next = r;
        predict_action(&mut next, self.mode, press, at);
        let toss = r.toss_ms != next.toss_ms;
        if !toss && r.swing_ms == next.swing_ms {
            return false;
        }
        self.gestures.retain(|a| a.toss != toss);
        self.gestures.push_back(Gesture {
            seq,
            at,
            yaw: r.yaw,
            pitch: r.pitch,
            press,
            toss,
            confirmed: 0,
        });
        true
    }
    pub fn tick(
        &mut self,
        g: &mut Game,
        c: &mut Console,
        client: Option<&Client>,
        mut audio: Option<&mut Audio>,
    ) {
        let Some(client) = client.filter(|_| self.live) else {
            c.swings.clear();
            return;
        };
        let Some(r) = self.latest.rider(self.id).copied() else {
            return;
        };
        let active = moving(&self.latest);
        g.tick_with_view(c);
        let now = self.clock.max(self.latest.now_ms);
        let local = self.local(r, now);
        let press = if let Some(p) = &self.replay {
            // The click that came a moment too late must not skip it.
            if std::mem::take(&mut c.swings.edge) != 0
                && p.start.elapsed() > Duration::from_millis(900)
            {
                self.replay = None;
            }
            0
        } else if !r.alive {
            if std::mem::take(&mut c.swings.edge) != 0 {
                self.follow = self.follow.wrapping_add(1);
            }
            0
        } else {
            c.swings.take(local, now, active && !c.captured()) & buttons(&self.latest)
        };
        self.seq = self.seq.wrapping_add(1).max(1);
        let cmd = if c.captured() {
            Cmd::native_defaults()
        } else {
            g.cmd
        };
        let input = Input {
            seq: self.seq,
            seen_ms: now,
            round: self.latest.round,
            press: press
                | if std::mem::take(&mut c.swings.vote) && !c.captured() {
                    if r.vote_ffa { 8 } else { 4 }
                } else {
                    0
                },
            yaw: g.player.yaw % 360.,
            pitch: g.player.pitch,
            forward: cmd.forward,
            side: cmd.side,
            jump: cmd.jump != 0,
            duck: cmd.duck != 0,
            walk: cmd.walk != 0,
        };
        if !client.arena_send(input) {
            return;
        }
        self.sent = [self.sent[1], input];
        if !active || !r.alive {
            return;
        }
        if press != 0
            && self.gesture(
                Rider {
                    yaw: input.yaw,
                    pitch: input.pitch,
                    ..local
                },
                press,
                now,
                self.seq,
            )
            && let Some(a) = &mut audio
        {
            a.arena(&sound::swing(local.weapon));
        }
        let Some(world) = &mut g.surf else { return };
        g.prev = g.player;
        g.cmd = movement(input, r.dizzy_until > now, r.duck);
        world.step(&mut g.player, g.cmd, None);
        g.ticks += 1;
        g.hud_revision = g.hud_revision.wrapping_add(1);
        if self.pending.len() >= 96 {
            self.pending.pop_front();
        }
        self.pending.push_back(input);
        if let Some(a) = audio {
            a.tick(g, None);
        }
    }
    /// The match has answered these clicks, or never took them.
    fn echoed(&mut self, r: Rider) {
        self.gestures.retain_mut(|a| {
            if a.seq > r.ack {
                return true;
            }
            let echo = if a.toss { r.toss_ms } else { r.swing_ms };
            if echo == 0 || (a.confirmed != 0 && a.confirmed != echo) {
                return false;
            }
            a.confirmed = echo;
            true
        });
    }
    fn reconcile(&mut self, g: &mut Game, r: Rider, reset: bool) {
        let Some(world) = &mut g.surf else { return };
        let (old, before, bank) = (g.player, g.prev, world.ramp_normal);
        let mut p = pose(r);
        // An ACK can skip commands under loss. Restore actual server crouch,
        // landing and grip state, never a guessed local checkpoint.
        world.arena_restore(&p, &r.carry);
        if reset || !r.alive {
            self.recycle();
            self.gestures.clear();
            self.smoothing = [0.; 3];
        } else {
            while self.pending.front().is_some_and(|p| p.seq <= r.ack) {
                self.pending.pop_front();
            }
            self.echoed(r);
        }
        let mut prev = p;
        for (i, &input) in self.pending.iter().enumerate() {
            prev = p;
            p.yaw = input.yaw;
            p.pitch = input.pitch;
            let dizzy = r.dizzy_until > self.latest.now_ms + STEP_MS * (i as u32 + 1);
            world.step(&mut p, movement(input, dizzy, r.duck), None);
        }
        if !reset && r.alive {
            p.pitch = old.pitch;
            p.yaw = old.yaw;
            let delta = sub(old.pos, p.pos);
            if length(delta) < 40. && length(delta) > 0.2 {
                self.smoothing = add(self.smoothing, delta);
            }
            // The answer to the very last command: nothing is replayed, but
            // the picture is still on its way from the step before it.
            if self.pending.is_empty() && length(delta) < 40. {
                p.boarding = old.boarding;
                world.ramp_normal = bank;
                prev = Player {
                    pos: sub(before.pos, delta),
                    eye: before.eye,
                    ..p
                };
            }
            if length(delta) >= 40. || length(self.smoothing) > 48. {
                self.smoothing = [0.; 3]
            }
        }
        g.player = p;
        g.prev = prev;
    }
    pub fn receive(
        &mut self,
        g: &mut Game,
        c: &mut Console,
        client: Option<&Client>,
        now: Instant,
        audio: Option<&mut Audio>,
    ) {
        let Some((id, s, r)) = client.and_then(|cl| {
            let s = cl.arena_snapshot()?;
            let id = cl.arena_id();
            (s.mode == self.mode).then_some((id, s, *s.rider(id)?))
        }) else {
            self.live = false;
            self.replay = None;
            self.gestures.clear();
            self.recycle();
            c.swings.clear();
            return;
        };
        // The portraits at the top, as those of any other list.
        if c.front_browser().is_none()
            && let (Some(b), Some(client)) = (c.browser.as_deref_mut(), client)
        {
            let others = client.members().iter().map(|m| m.name());
            b.service_riders(now, others.chain(client.name()));
        }
        if self.live && self.id == id && s.now_ms == self.latest.now_ms {
            if now.saturating_duration_since(self.received) > Duration::from_millis(750) {
                self.live = false;
                c.swings.clear();
            }
            return;
        }
        if !self.live && self.id == id && s.now_ms == self.latest.now_ms {
            return;
        }
        if s.phase != self.latest.phase || s.round != self.latest.round {
            self.phase_at = s.now_ms;
        }
        if self.id != id {
            c.log(
                "In a match: hitboxes shows what hits and what can be hit, \
                 thirdperson your own rider, firstperson goes back.",
            );
        }
        let old = self.latest.rider(id).copied();
        let reset = !self.live
            || self.id != id
            || s.round != self.latest.round
            || old.is_none_or(|p| p.life != r.life);
        if reset {
            if self.id != id || s.round != self.latest.round {
                self.falls.clear();
                self.feed.clear();
            }
            self.boom = Boom::default();
            self.late.clear();
            self.history.clear();
            self.replay = None;
            self.clock = s.now_ms;
            self.pace = steady::Pace::start(s.now_ms);
            self.drift.clear();
            self.follow = 0;
            c.release();
            g.gamepad.release();
        } else if let Some(previous) = old {
            for v in s.riders.iter().filter(|v| !v.alive) {
                if self.latest.rider(v.id).is_some_and(|p| p.alive) {
                    self.feed.push_back(Knock {
                        at: s.now_ms,
                        killer: v.killer,
                        victim: v.id,
                        cause: v.blow.cause,
                        hot: v.blow.hot,
                        dizzy: v.blow.dizzy,
                    });
                }
            }
            while self.feed.len() > 5 {
                self.feed.pop_front();
            }
            let hit = r.hit_ms != 0 && previous.hit_ms != r.hit_ms;
            let swing = sound::Own {
                heard: hit && self.flight.confirm(r),
                lead: if hit {
                    r.swing_ms
                        .saturating_sub(self.local(r, self.clock).swing_ms)
                } else {
                    0
                },
            };
            if let Some(a) = audio {
                self.heard.clear();
                let ear = &self.camera;
                if sound::between(
                    &self.latest,
                    s,
                    id,
                    ear,
                    swing,
                    &mut self.heard,
                    &mut self.late,
                ) {
                    a.hush(Take::Birds);
                    a.hush(Take::Ring);
                }
                self.heard.iter().for_each(|h| a.arena(h));
            }
            if previous.alive && !r.alive {
                self.replay = Some(Replay::new(now, FALL, &r, self.camera));
            }
            if self.latest.phase != s.phase {
                // Those who are out see what ended the round, also in place
                // of the rest of an earlier replay. The others play on.
                if s.phase == Phase::Result
                    && !r.alive
                    && let Some(v) = s
                        .riders
                        .iter()
                        .filter(|v| !v.alive && v.ko_ms + 1200 > s.now_ms)
                        .max_by_key(|v| v.ko_ms)
                    && self.replay.as_ref().is_none_or(|p| p.ko != v.ko_ms)
                {
                    self.replay = Some(Replay::new(now, FALL, v, self.camera));
                }
            }
        }
        self.live = true;
        self.received = now;
        self.id = id;
        self.seq = self.seq.max(r.ack);
        self.latest.clone_from(s);
        self.reconcile(g, r, reset);
        if self.history.len() >= HISTORY {
            let mut old = self.history.pop_front().unwrap();
            old.clone_from(s);
            self.history.push_back(old)
        } else {
            self.history.push_back(s.clone())
        }
    }
    pub fn present(
        &mut self,
        g: &Game,
        c: &Console,
        scene: &mut Scene,
        view: &mut View,
        now: Instant,
        mut audio: Option<&mut Audio>,
    ) {
        if !self.live {
            scene.arena(&Snapshot::default(), 0., 0, &[], 0., 0);
            return;
        }
        let delta = self.pace.step(now, self.latest.now_ms, self.received) as f32;
        // States and their times are never older than the frame they are from.
        let clock = (self.pace.at as u32)
            .max(self.latest.now_ms)
            .max(self.clock);
        self.clock = clock;
        if let Some(a) = &mut audio {
            self.late.retain(|(at, h)| {
                let wait = *at > clock;
                if !wait {
                    a.arena(h);
                }
                wait
            });
        }
        let r = *self.latest.rider(self.id).unwrap();
        let map = g.scenery();
        let me = self.id;
        let mut at = self.pace.at;
        // Your own knockout is over once you stand again. Others' replays
        // belong to the end of the round.
        let mut replay = self.replay.take().filter(|p| {
            if p.victim == self.id {
                !r.alive
            } else {
                self.latest.phase == Phase::Result
            }
        });
        let stage = replay.as_ref().map_or(Stage::Over, |p| p.stage(now));
        let past = match stage {
            Stage::Eyes(t) | Stage::Outside(t) => Some(t),
            Stage::Over => {
                replay = None;
                None
            }
            Stage::Live(_) => None,
        };
        let past = past.or((!r.alive).then(|| (self.pace.at - f64::from(BEHIND)).max(0.)));
        if let Some((frame, next)) = past.and_then(|at| recorded(&self.history, at)) {
            at = past.unwrap_or(at);
            self.drift.clear();
            self.rendered.clone_from(frame);
            if let Some(next) = next {
                between(&mut self.rendered, next, at);
            }
        } else {
            self.rendered.clone_from(&self.latest);
            // Aim arrives in 30 ms steps. Turn towards it, a frame late.
            if let Some(old) = self.history.iter().rev().nth(1)
                && let span = self.latest.now_ms.saturating_sub(old.now_ms)
                && (1..=90).contains(&span)
            {
                let f = ((at - f64::from(self.latest.now_ms)) as f32 / span as f32).clamp(0., 1.);
                for p in self.rendered.riders.iter_mut().filter(|p| p.alive) {
                    if let Some(o) = old.rider(p.id).filter(|o| o.life == p.life) {
                        p.pitch = bend(o.pitch, p.pitch, f);
                        p.yaw = bend(o.yaw, p.yaw, f);
                    }
                }
            }
        }
        let s = &mut self.rendered;
        let lead = at - f64::from(s.now_ms);
        let dt = lead.clamp(-30., 60.) as f32 * 0.001;
        s.now_ms = s.now_ms.max(at as u32);
        if dt != 0. {
            for other in s.riders.iter_mut().filter(|p| p.alive) {
                other.pos = add(other.pos, scale(other.vel, dt));
            }
            for o in &mut s.objects {
                if o.state == Flight::Flying {
                    let end = add(o.pos, scale(o.vel, dt));
                    o.pos = map
                        .and_then(|m| m.visual_contact(o.pos, end))
                        .map_or(end, |(p, _)| p);
                }
            }
        }
        if past.is_none() {
            self.drift.ease(s, self.latest.now_ms, delta);
        }
        self.moment = at.max(f64::from(self.rendered.now_ms.saturating_sub(40)));
        self.knocked(g, past.is_none());
        let s = &self.rendered;
        let now_ms = s.now_ms;
        let step = delta * 0.001;
        self.picture = Picture::Own;
        // Whose eyes the picture is from; 0 from outside.
        let mut eyes = self.id;
        if let Some(p) = &mut replay
            && past.is_some()
            && !matches!(stage, Stage::Live(_))
        {
            let body = self.bodies.iter().find(|b| b.id == p.victim);
            let (shot, who) = if matches!(stage, Stage::Eyes(_)) {
                let avoid = if p.victim == self.id { 0 } else { self.id };
                p.eyes(map, s, avoid, at).unwrap_or((p.last, 0))
            } else {
                (p.outside(map, at, body), 0)
            };
            shot.apply(view);
            eyes = who;
            self.picture = Picture::Replay {
                killer: p.killer,
                victim: p.victim,
            };
        } else if let (Some(p), Stage::Live(t)) =
            (replay.as_ref().filter(|p| p.victim == self.id), &stage)
        {
            let body = self.bodies.iter().find(|b| b.id == self.id);
            p.fall(map, *t, body).apply(view);
            eyes = 0;
            self.picture = Picture::Down(p.killer);
        } else if !r.alive {
            let alive = s.riders.iter().filter(|p| p.alive).count();
            let seen = s
                .riders
                .iter()
                .filter(|p| p.alive)
                .nth(self.follow % alive.max(1));
            eyes = 0;
            if let Some(p) = seen {
                let shot = Shot::of(p);
                let left = p.dizzy_until.saturating_sub(now_ms);
                let outside = self.boom.place(map, p.id, shot, left, step);
                outside.unwrap_or(shot).apply(view);
                eyes = if outside.is_some() { 0 } else { p.id };
                self.picture = Picture::Watching(p.id);
            } else {
                self.camera.apply(view);
            }
        } else {
            self.smoothing = scale(self.smoothing, (-0.024 * delta).exp());
            let end = add(view.eye, self.smoothing);
            let clear = map.is_none_or(|m| m.visual_contact(view.eye, end).is_none());
            let shift = if clear { self.smoothing } else { [0.; 3] };
            view.eye = add(view.eye, shift);
            let mut local = self.local(r, clock);
            // Cover the interval between a physical press and its next 15 ms command.
            let edge = c.swings.edge & buttons(&self.latest);
            if edge != 0 && !c.captured() {
                predict_action(&mut local, self.mode, edge, clock);
            }
            local.pos = g.player.pos;
            local.vel = g.player.vel;
            local.eye = g.player.eye;
            local.yaw = view.yaw;
            local.pitch = view.pitch;
            local.duck = g.player.ducked != 0;
            local.ground = g.player.grounded != 0;
            let s = &mut self.rendered;
            let then = *s.rider(self.id).unwrap_or(&local);
            if let Some(p) = s.riders.iter_mut().find(|p| p.id == self.id) {
                // Seen from behind, the body moves as the camera does: between
                // two steps, not from one to the next.
                let pos = add(g.feet(g.render_alpha), shift);
                *p = Rider { pos, ..local };
            }
            if local.toss_ms != 0
                && !s
                    .objects
                    .iter()
                    .any(|o| o.state == Flight::Toss && o.owner == me)
            {
                s.objects.push(Object {
                    state: Flight::Toss,
                    owner: me,
                    pos: view.eye,
                    since_ms: local.toss_ms,
                    kind: if r.fires > 0 { Kind::Fire } else { Kind::Ball },
                    ..Default::default()
                });
            }
            for o in s
                .objects
                .iter_mut()
                .filter(|o| o.state == Flight::Toss && o.owner == me)
            {
                if local.toss_ms != 0 {
                    o.since_ms = local.toss_ms;
                }
            }
            let known = flight::Known {
                map,
                history: &self.history,
                then,
                sent: self.sent,
            };
            if self.flight.show(&known, s, local, &self.gestures)
                && let Some(a) = &mut audio
            {
                a.arena(&sound::crack(local.weapon, clock));
            }
            // You cannot look around a hit to the head; you see yourself.
            let left = r.dizzy_until.saturating_sub(clock);
            if let Some(shot) = self.boom.place(map, me, Shot::from(view), left, step) {
                shot.apply(view);
                eyes = 0;
            }
            if left > 0 {
                let t = steady::Pace::seconds(self.pace.at);
                let fade = (left.min(3000 - left.min(3000)) as f32 / 250.).min(1.);
                let k = fade * (1. - 0.55 * self.boom.out);
                view.pitch += 4. * (1.7 * t).sin() * k;
                view.yaw += 5. * (1.1 * t).sin() * k;
                view.roll += 10. * (2.3 * t).sin() * k;
            }
        }
        let time = steady::Pace::seconds(at);
        self.replay = replay;
        self.camera = Shot::from(view);
        if let Some(beep) = self.beat.step(&self.rendered, me, &self.camera)
            && let Some(a) = audio
        {
            a.arena(&beep);
        }
        self.shake(view);
        self.outside = eyes != self.id;
        let flash = self.beat.flash(self.rendered.now_ms);
        scene.arena(&self.rendered, time, eyes, &self.bodies, flash, c.boxes());
    }
    /// The last picture was from your own eyes, not a replay's or another's.
    pub fn own_eyes(&self) -> bool {
        !self.live || !self.outside
    }
    /// Your own swing is on your screen before the match knows of it: by how
    /// many milliseconds, if it was yours.
    fn lead(&self, killer: u32) -> u32 {
        let Some(r) = self.latest.rider(self.id).filter(|r| r.id == killer) else {
            return 0;
        };
        let shown = self.local(*r, self.clock).swing_ms;
        if shown == 0 {
            // Its animation is over already.
            return if r.swing_ms == 0 { 0 } else { 1000 };
        }
        r.swing_ms.saturating_sub(shown)
    }
    /// Every body still in the picture. One short solve per knockout.
    fn knocked(&mut self, g: &Game, live: bool) {
        let now = self.rendered.now_ms;
        self.bodies.clear();
        self.falls.retain(|f| f.ko_ms + 12_000 > self.latest.now_ms);
        for r in &self.rendered.riders {
            if r.alive || r.ko_ms == 0 || r.ko_ms > now || now - r.ko_ms > 7000 {
                continue;
            }
            let known = self
                .falls
                .iter()
                .position(|f| f.id == r.id && f.ko_ms == r.ko_ms);
            let early = if live { self.lead(r.killer) } else { 0 };
            let i = known.unwrap_or_else(|| {
                // A stick or lance lands as a pickup; only a bat flies along.
                let bat = self
                    .history
                    .iter()
                    .rev()
                    .filter(|s| s.now_ms < r.ko_ms)
                    .find_map(|s| s.rider(r.id).filter(|r| r.alive))
                    .is_none_or(|r| r.weapon == surf_rooms::arena::Weapon::Bat);
                let sweep = |a, b, radius| g.surf.as_ref()?.projectile(a, b, radius);
                #[cfg(feature = "box3d")]
                let mesh = |p| g.scenery().map_or(vec![], |m| m.wreck_mesh(p));
                #[cfg(not(feature = "box3d"))]
                let mesh = |_| vec![];
                self.falls.iter_mut().for_each(fall::Fall::finish);
                self.falls
                    .push(fall::Fall::new(&sweep, mesh, *r, bat, early));
                self.falls.len() - 1
            });
            // To the fraction: a whole millisecond more or less is seen.
            let at = self.moment.max(f64::from(r.ko_ms));
            self.bodies.push(self.falls[i].at(at, live));
        }
    }
    /// A bomb that goes off nearby.
    fn shake(&self, view: &mut View) {
        if self.mode != Mode::Bomb {
            return;
        }
        for r in self.rendered.riders.iter().filter(|r| !r.alive) {
            let age = (self.moment - f64::from(r.ko_ms)).max(0.) as f32 * 0.001;
            let near = 1. - length(sub(r.pos, view.eye)) / 900.;
            if r.ko_ms == 0 || age >= 0.45 || near <= 0. {
                continue;
            }
            let k = near * (1. - age / 0.45).powi(2);
            view.pitch += 3. * (53. * age).sin() * k;
            view.roll += 4. * (41. * age).sin() * k;
        }
    }
    pub fn hud(&self, ui: &mut crate::ui::Ui, c: &Console, client: Option<&Client>, view: &View) {
        if self.live {
            // A replay turns back the picture, not the clock and the scores.
            let own = self.picture == Picture::Own;
            let s = if own { &self.rendered } else { &self.latest };
            let look = Match {
                s,
                me: self.id,
                client,
                browser: c.browser.as_deref(),
                view,
                scores: c.swings.scores,
                picture: self.picture,
                since: self.latest.now_ms.saturating_sub(self.phase_at),
                boxes: c.boxes(),
            };
            let feed = self.feed.iter().filter(|k| k.at + STAYS > s.now_ms);
            ui.combat(&look, feed);
        } else {
            ui.status_banner("Courtyard  /  Waiting for arena server  /  Esc: lobbies");
        }
    }
}

/// Running over a flat floor. An answer from the match that agrees must not
/// move what is drawn between two steps, whatever it has answered so far.
#[cfg(test)]
pub(crate) fn answers_do_not_move_the_picture(g: &mut Game) {
    let mut session = Session::new(Mode::Battle);
    let mut sent = VecDeque::new();
    for seq in 1..=80 {
        let input = Input {
            seq,
            forward: 450.,
            side: if seq > 40 { 450. } else { 0. },
            ..Input::default()
        };
        g.prev = g.player;
        let world = g.surf.as_mut().unwrap();
        world.step(&mut g.player, movement(input, false, false), None);
        let p = g.player;
        sent.push_back(Rider {
            id: 1,
            alive: true,
            ack: seq,
            pos: p.pos,
            vel: p.vel,
            eye: p.eye,
            ground: p.grounded != 0,
            duck: p.ducked != 0,
            carry: world.arena_read(),
            ..Rider::default()
        });
        session.pending.push_back(input);
        // None, one or two commands are still on their way.
        let late = seq as usize % 3;
        if sent.len() <= late {
            continue;
        }
        let r = sent[sent.len() - 1 - late];
        let shown = [0., 0.4, 1.].map(|f| g.feet(f));
        session.reconcile(g, r, false);
        for (f, old) in [0., 0.4, 1.].into_iter().zip(shown) {
            let off = length(sub(g.feet(f), old));
            assert!(off < 0.05, "{seq} late {late} at {f}: {off}");
        }
        assert!(seq < 10 || length(sub(g.player.pos, g.prev.pos)) > 2.);
        assert_eq!(session.smoothing, [0.; 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn click_once_queue_only_while_held() {
        let mut b = Buttons {
            edge: 1,
            held: 1,
            ..Default::default()
        };
        let r = Rider {
            alive: true,
            ready_ms: 800,
            ..Default::default()
        };
        assert_eq!(b.take(r, 500, true), 0);
        assert_eq!(b.take(r, 800, true), 1);
        assert_eq!(b.take(r, 801, true), 0);
        b.edge = 2;
        assert_eq!(b.take(r, 400, true), 0);
        assert_eq!(b.take(r, 800, true), 0);
        b.edge = 1;
        assert_eq!(b.take(r, 900, false), 0);
        assert_eq!(b.take(r, 910, true), 0);
    }
    #[test]
    fn predicted_swing_does_not_restart_on_echo() {
        let mut session = Session::new(Mode::Battle);
        let mut r = Rider {
            alive: true,
            ..Default::default()
        };
        assert!(session.gesture(r, 1, 200, 7));
        assert_eq!(session.local(r, 250).swing_ms, 200);
        r.swing_ms = 410;
        r.ack = 7;
        session.gestures[0].confirmed = 410;
        assert_eq!(session.local(r, 480).swing_ms, 200);
        assert_eq!(session.local(r, 850).swing_ms, 0);
    }
    #[test]
    fn recorded_poses_move_between_frames_and_states_do_not() {
        let frame = |now_ms, x, yaw, swing_ms| Snapshot {
            now_ms,
            riders: vec![Rider {
                id: 1,
                life: 3,
                alive: true,
                pos: [x, 0., 0.],
                yaw,
                swing_ms,
                ..Default::default()
            }],
            ..Default::default()
        };
        let history: VecDeque<_> = [frame(100, 0., 350., 0), frame(130, 30., 10., 128)].into();
        let (a, b) = recorded(&history, 115.).unwrap();
        let mut s = a.clone();
        between(&mut s, b.unwrap(), 115.);
        assert_eq!((s.now_ms, s.riders[0].swing_ms), (115, 0));
        assert!((s.riders[0].pos[0] - 15.).abs() < 0.001);
        // The short way round, never through the back of the head.
        assert!((s.riders[0].yaw - 360.).abs() < 0.001);
        // Before the first frame and after the last one, show what there is.
        assert_eq!(recorded(&history, 5.).unwrap().0.now_ms, 100);
        let (last, next) = recorded(&history, 900.).unwrap();
        assert!(last.now_ms == 130 && next.is_none());
        assert!(recorded(&VecDeque::new(), 5.).is_none());
        // A respawn is a cut.
        let mut far = frame(130, 30., 10., 0);
        far.riders[0].life = 4;
        let mut s = history[0].clone();
        between(&mut s, &far, 115.);
        assert_eq!(s.riders[0].pos, [0.; 3]);
    }
}

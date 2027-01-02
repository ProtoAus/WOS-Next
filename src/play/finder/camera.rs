// SPDX-License-Identifier: GPL-2.0-or-later
//! Finder cameras consume drawing samples. No player, mover, recording or timer writes.
use super::Finder;
use crate::{
    console::Console,
    play::{surf::Hulls, watch::Camera},
    scene::{add, dot, scale},
    video::View,
};
use wosnext::{
    V,
    labfeed::{Batch, CUT, Dot},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Player,
    Chase,
    First,
    Start,
    Free,
}
impl Mode {
    pub const ALL: [Self; 5] = [
        Self::Player,
        Self::Chase,
        Self::First,
        Self::Start,
        Self::Free,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Player => "Play",
            Self::Chase => "Chase",
            Self::First => "First person",
            Self::Start => "Start",
            Self::Free => "Free",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Chase => "chase",
            Self::First => "first",
            Self::Start => "start",
            Self::Free => "free",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Player => Self::Chase,
            Self::Chase => Self::First,
            Self::First => Self::Start,
            Self::Start => Self::Free,
            Self::Free => Self::Player,
        }
    }
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn turn(a: f32, b: f32, t: f32) -> f32 {
    a + ((b - a + 180.).rem_euclid(360.) - 180.) * t
}
// Smooth steering corrections and support older guides whose yaw pointed
// straight into the ramp. Show travel on generated previews and replays only.
// Work from samples rather than camera history so seeks, pause and
// different frame rates agree. Only look around within this continuous leg.
fn travel(line: &Batch, i: usize) -> f32 {
    let mut lo = i;
    let mut hi = i;
    for _ in 0..5 {
        if lo > 0 && line.lead[lo].flags & CUT == 0 {
            lo -= 1;
        }
        if hi + 1 < line.lead.len() && line.lead[hi + 1].flags & CUT == 0 {
            hi += 1;
        }
    }
    let mut v = [0.; 2];
    for j in lo..=hi {
        let weight = (6 - i.abs_diff(j)) as f32;
        for (k, f) in v.iter_mut().enumerate() {
            *f += line.lead[j].vel[k] * weight;
        }
    }
    if v[0].hypot(v[1]) > 1. {
        return v[1].atan2(v[0]).to_degrees();
    }
    // At rest hold the previous heading rather than an arbitrary new wish.
    // Bound this lookup for long idle gaps; never cross a portal.
    for j in (i.saturating_sub(64)..=i).rev() {
        let d = line.lead[j];
        if d.vel[0].hypot(d.vel[1]) > 1. {
            return d.vel[1].atan2(d.vel[0]).to_degrees();
        }
        if d.flags & CUT != 0 || j == 0 {
            return d.yaw;
        }
    }
    line.lead[i].yaw
}
fn sample(line: &Batch, at: f32, generated: bool) -> Dot {
    let t = at.clamp(0., (line.lead.len() - 1) as f32);
    let i = t as usize;
    let pose = |j: usize| {
        let mut d = line.lead[j];
        if generated {
            d.yaw = travel(line, j);
        }
        d
    };
    let a = pose(i);
    // A final stage gate can drop the player into the next room. End the
    // presentation on this side of the gate; never fly through the wall.
    if a.flags & CUT != 0 && i + 1 == line.lead.len() && i > 0 {
        return pose(i - 1);
    }
    if i + 1 == line.lead.len() || line.lead[i + 1].flags & CUT != 0 {
        return a;
    }
    let b = pose(i + 1);
    let f = t.fract();
    Dot {
        pos: std::array::from_fn(|j| mix(a.pos[j], b.pos[j], f)),
        vel: std::array::from_fn(|j| mix(a.vel[j], b.vel[j], f)),
        speed: mix(a.speed, b.speed, f),
        eye: mix(a.eye, b.eye, f),
        pitch: mix(a.pitch, b.pitch, f),
        yaw: turn(a.yaw, b.yaw, f),
        ..a
    }
}
fn bearing(p: Dot) -> f32 {
    if p.speed > 40. {
        p.vel[1].atan2(p.vel[0]).to_degrees()
    } else {
        p.yaw
    }
}
fn start(line: &Batch) -> Camera {
    let a = line.lead[0];
    let z = line.lead[line.zero];
    let [x, y, _] = add(z.pos, scale(a.pos, -1.));
    let yaw = if x.hypot(y) > 2. {
        y.atan2(x).to_degrees()
    } else {
        a.yaw
    };
    Camera {
        eye: add(a.pos, [0., 0., a.eye + 10.]),
        yaw,
        pitch: 8.,
    }
}
fn chase(p: Dot, world: Option<&Hulls>, recorded: bool) -> Camera {
    let yaw = if recorded { bearing(p) } else { p.yaw };
    let (s, c) = yaw.to_radians().sin_cos();
    let pivot = add(p.pos, [0., 0., p.eye.clamp(30., 60.)]);
    let offset = [-c * 142., -s * 142., 44.];
    let fraction = world.map_or(1., |w| w.camera_reach(pivot, add(pivot, offset)));
    Camera {
        eye: add(pivot, scale(offset, fraction)),
        yaw,
        pitch: 14.,
    }
}

impl Finder {
    pub fn sample(&self) -> Option<Dot> {
        self.frame
            .as_ref()
            .map(|b| sample(b, self.cursor, !self.public_replay))
    }
    pub fn observing(&self) -> bool {
        self.camera != Mode::Player && self.frame.is_some()
    }
    pub(crate) fn set_camera(&mut self, mode: Mode) {
        if self.camera != mode {
            self.free = (mode == Mode::Free).then_some(self.spectator).flatten();
            self.spectator = None;
            self.camera = mode;
        }
    }
    pub fn look(&mut self, [pitch, yaw]: [f32; 2]) {
        if let Some(cam) = &mut self.free {
            cam.pitch = (cam.pitch + pitch).clamp(-89., 89.);
            cam.yaw = (cam.yaw + yaw) % 360.;
        }
    }
    pub(super) fn fly(&mut self, c: &Console, seconds: f32) {
        let Some(cam) = &mut self.free else { return };
        if c.captured() {
            return;
        }
        let axis = |a, b| i32::from(c.down(a)) as f32 - i32::from(c.down(b)) as f32;
        let (s, co) = cam.yaw.to_radians().sin_cos();
        let (p, cp) = cam.pitch.to_radians().sin_cos();
        let mut delta = add(
            scale([co * cp, s * cp, -p], axis("+forward", "+back")),
            scale([s, -co, 0.], axis("+moveright", "+moveleft")),
        );
        delta[2] += axis("+jump", "+duck") + axis("+moveup", "+movedown");
        let rate = if c.down("+speed") { 2400. } else { 800. };
        cam.eye = add(
            cam.eye,
            scale(delta, rate * seconds / dot(delta, delta).sqrt().max(1.)),
        );
    }
    pub(super) fn camera_at(&self, world: Option<&Hulls>) -> Option<Camera> {
        let line = self.frame.as_ref()?;
        let p = self.sample()?;
        let cam = match self.camera {
            Mode::Player => return None,
            Mode::First => Camera {
                eye: add(p.pos, [0., 0., p.eye]),
                yaw: p.yaw,
                pitch: p.pitch,
            },
            Mode::Start => start(line),
            Mode::Chase => chase(p, world, self.public_replay),
            Mode::Free => self
                .free
                .unwrap_or_else(|| chase(p, world, self.public_replay)),
        };
        Some(cam)
    }
    pub fn apply(&self, v: &mut View) {
        let Some(cam) = self.spectator else { return };
        v.eye = cam.eye;
        v.pitch = cam.pitch;
        v.yaw = cam.yaw;
    }
    pub fn rider(&self, eye: V) -> Option<Dot> {
        if self.camera == Mode::First || !self.frame.as_ref()?.final_line() {
            return None;
        }
        let d = self.sample()?;
        let delta = add(add(d.pos, [0., 0., d.eye]), scale(eye, -1.));
        (dot(delta, delta) > 32. * 32.).then_some(d)
    }
}

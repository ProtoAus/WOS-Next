// SPDX-License-Identifier: GPL-2.0-or-later
//! Snapshot-only arena presentation. Match time drives the same rig during
//! prediction, spectating and replay. Props never participate in hit tests.
use super::{Batch, Instance, gait, gear::Vertex, playback, rig};
use crate::{
    combat::{Body, HIPS},
    play::surf::Hulls,
    scene::{V, add, dot, scale},
    video::View,
};
use std::f32::consts::{PI, TAU};
use surf_rooms::arena::{Flight, Kind, Mode, Object, Rider, Snapshot, Weapon};

mod boxes;
mod crew;
mod flare;
mod limp;
mod props;
mod swing;
#[cfg(test)]
mod tests;
mod view;
pub use crew::Crew;
pub use limp::{Limp, Shape, Strike};

const Z: V = [0., 0., 1.];
const INK: u32 = 0x202639;
const STEEL: u32 = 0x657389;
const WHITE: u32 = 0xfff6dc;
const AMBER: u32 = 0xffad28;
const FLAME: u32 = 0xff4821;
const ICE: u32 = 0x86f7ff;
/// Everybody for themselves, everybody in a colour of their own: the bomb
/// wears that of whoever it is after.
const FFA: [[u32; 2]; 12] = [
    [0xf2622e, 0xffd9a0],
    [0x2b8cf5, 0xa8ecff],
    [0x39b54a, 0xd2ffb0],
    [0xc23bd6, 0xffc4fb],
    [0xe8b420, 0xfff3b8],
    [0x14b8b0, 0xb6fff2],
    [0xe83a66, 0xffc2d2],
    [0x6b55e8, 0xd0c8ff],
    [0x8dbf1f, 0xf0ffad],
    [0xb5683a, 0xffdcc0],
    [0x4a72a8, 0xcfe4ff],
    [0xe58ad0, 0xffe6fa],
];
pub(crate) fn colours(side: u8, id: u32, ffa: bool) -> [u32; 2] {
    if ffa {
        FFA[id as usize % FFA.len()]
    } else {
        team(side)
    }
}
fn team(side: u8) -> [u32; 2] {
    if side == 1 {
        [0xf04329, 0xffcb55]
    } else {
        [0x2267f4, ICE]
    }
}
fn sub(a: V, b: V) -> V {
    add(a, scale(b, -1.))
}
fn along(a: V, b: V, t: f32) -> V {
    add(a, scale(b, t))
}
fn mix(a: V, b: V, t: f32) -> V {
    along(a, sub(b, a), t)
}
fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn age(now: u32, start: u32) -> u32 {
    if start == 0 {
        u32::MAX
    } else {
        now.checked_sub(start).unwrap_or(u32::MAX)
    }
}
fn yaw(v: V, (s, c): (f32, f32)) -> V {
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c, v[2]]
}

// Negative link IDs in the immutable equipment stream and matching negative
// paint.w tags on instances. Keep in this order for rider_gpu.h. A capped
// taper and a sphere cover everything from the fingers to the wing spars.
pub(super) fn meshes(out: &mut Vec<Vertex>) {
    let mut band = |link, sides, lo: (f32, f32), hi: (f32, f32), cap| {
        let point = |i, (r, z): (f32, f32)| {
            let (s, c) = (TAU * i as f32 / sides as f32).sin_cos();
            let [x, y, z] = [r * c, r * s, z].map(|v: f32| (v * 512.).round() as i16);
            Vertex {
                point: [x, y, z, link],
                surface: [0, 0, cap, 0],
            }
        };
        for i in 0..sides {
            let (a, b, c, d) = (
                point(i, lo),
                point(i, hi),
                point(i + 1, hi),
                point(i + 1, lo),
            );
            if hi.0 > 0. {
                out.extend([a, b, c]);
            }
            if lo.0 > 0. {
                out.extend([a, c, d]);
            }
        }
    };
    band(-1, 14, (0., 0.), (1., 0.), -1);
    band(-1, 14, (1., 0.), (1., 1.), 0);
    band(-1, 14, (1., 1.), (0., 1.), 1);
    let ring = |i| {
        let (s, c) = (PI * i as f32 / 7.).sin_cos();
        (s.max(0.), -c)
    };
    for i in 0..7 {
        band(-2, 12, ring(i), ring(i + 1), 0);
    }
    // Light: one square, stood up towards the eye by rider.vert.
    for (x, y) in [(-1, -1), (1, -1), (1, 1), (-1, -1), (1, 1), (-1, 1)] {
        out.push(Vertex {
            point: [x * 512, y * 512, 0, -3],
            surface: [0; 4],
        });
    }
}

// rider.frag surface IDs. The sign selects camera space (viewmodel only).
#[derive(Clone, Copy)]
#[repr(u8)]
enum Finish {
    Paint = 17,
    Light,
    Stitch,
    Fire,
    Tape,
    Belt,
    Trail,
    // Light, added to the picture (flare.rs).
    Halo,
    /// The same through walls.
    Beacon,
    Flame,
    Pool,
    Gleam,
    Streak,
    Beam,
    // Solid again: a dizzy eye, a feather.
    Swirl,
    Plume,
}
struct Art<'a> {
    batch: &'a mut Batch,
    crew: &'a mut Crew,
    camera: &'a Camera,
    map: Option<&'a Hulls>,
    local: bool,
    particles: bool,
    time: f32,
    /// The bomb's beep, 1 to 0 in 150 ms.
    flash: f32,
    /// Every thickness below is multiplied by this.
    girth: f32,
    /// How solid: a body close to the camera lets you see past it.
    alpha: f32,
}
impl Art<'_> {
    fn prop(&mut self, mut piece: Instance, finish: Finish, tag: f32) {
        // Bound uploads even on a corrupt snapshot. Live objects are submitted
        // before decorative ground stock. Keep room for all the rider bodies,
        // and for everything solid before anything that only shines.
        if self.batch.instances.len() >= if tag == -3. { 1500 } else { 2048 } {
            return;
        }
        // The fraction is half of what is missing.
        let finish = finish as u8 as f32 + 0.499 * (1. - self.alpha.clamp(0., 1.));
        piece.paint[2] = if self.local { -finish } else { finish };
        piece.paint[3] = tag;
        self.batch.instances.push(piece);
    }
    fn orb(&mut self, p: V, radius: f32, spin: f32, colors: [u32; 2], finish: Finish) {
        let (s, c) = spin.sin_cos();
        let piece = Instance::new(p, (0., radius), [s, c, 0.], colors, 1.);
        self.prop(piece, finish, -2.);
    }
    fn bead(&mut self, p: V, r: f32, color: u32) {
        self.orb(p, r, 0., [color; 2], Finish::Light)
    }
    fn taper(&mut self, a: V, b: V, r: [f32; 2], colors: [u32; 2], finish: Finish) {
        let axis = sub(b, a);
        if dot(axis, axis) < 0.0001 {
            return;
        }
        let r = r.map(|r| r * self.girth);
        let piece = Instance::new(a, (r[1], r[0]), axis, colors, 1.);
        self.prop(piece, finish, -1.);
    }
    fn bar(&mut self, a: V, b: V, r: f32, color: u32) {
        self.taper(a, b, [r; 2], [color; 2], Finish::Paint)
    }
    fn glow(&mut self, a: V, b: V, r: f32, color: u32) {
        self.taper(a, b, [r; 2], [color; 2], Finish::Light)
    }
}

/// Cull behind the eye and above/below the view. View has no aspect ratio;
/// leave horizontal clipping to the GPU, including ultrawide spectators.
struct Camera {
    eye: V,
    forward: V,
    left: V,
    up: V,
    tan: f32,
    /// The hands are drawn through a fixed lens (rider.vert), the world
    /// through the player's own: its picture is so many times larger.
    lens: f32,
}
impl Camera {
    fn new(v: &View) -> Self {
        let (s, c) = v.pitch.to_radians().sin_cos();
        let rot = v.yaw.to_radians().sin_cos();
        let (s2, c2) = v.roll.to_radians().sin_cos();
        let right = [rot.0, -rot.1, 0.];
        let up = yaw([s, 0., c], rot);
        let tan = if v.fov > 0. {
            0.75 * (0.5 * v.fov.to_radians()).tan()
        } else {
            0.75
        };
        Self {
            eye: v.eye,
            forward: yaw([c, 0., -s], rot),
            left: add(scale(right, -c2), scale(up, s2)),
            up: add(scale(up, c2), scale(right, s2)),
            tan,
            lens: 1.36 * tan,
        }
    }
    /// Where something in your hands is in the world behind it.
    fn held(&self, [x, y, z]: V) -> V {
        let across = along(scale(self.left, y), self.up, z);
        along(along(self.eye, self.forward, x), across, self.lens)
    }
    fn distance(&self, p: V, r: f32) -> Option<f32> {
        let d = sub(p, self.eye);
        let z = dot(d, self.forward);
        (z >= -r && dot(d, self.up).abs() <= z * self.tan + r * (1. + self.tan))
            .then(|| dot(d, d).sqrt())
    }
}

/// The body the camera follows: how solid it is this close, and what its own
/// mover knows of the ground. Everybody else's feet are worked out.
#[derive(Clone, Copy)]
pub struct Own {
    pub id: u32,
    pub fade: f32,
    pub footing: Option<super::terrain::Footing>,
}
/// One picture of a match.
#[derive(Default)]
pub struct Stage {
    pub snapshot: Snapshot,
    /// The first-person rider, or zero for an external camera.
    pub me: u32,
    pub bodies: Vec<Body>,
    pub flash: f32,
    /// Yourself from behind.
    pub own: Option<Own>,
    /// Seconds, for whatever only has to keep moving.
    pub time: f32,
    /// The kinds of boxes to draw (boxes.rs).
    pub boxes: u8,
}

/// Append to the ordinary rider batch, after its per-frame clear.
pub fn draw(batch: &mut Batch, stage: &Stage, crew: &mut Crew, view: &View, map: Option<&Hulls>) {
    let snapshot = &stage.snapshot;
    let camera = Camera::new(view);
    let me = match stage.own {
        Some(own) if own.id == stage.me => 0,
        _ => stage.me,
    };
    let first_person = me != 0 && snapshot.rider(me).is_some_and(|r| r.alive);
    crew.begin(snapshot);
    let mut art = Art {
        batch,
        crew,
        camera: &camera,
        map,
        local: false,
        particles: view.particles,
        time: stage.time,
        flash: stage.flash,
        girth: 1.,
        alpha: 1.,
    };
    for r in snapshot.riders.iter().take(surf_rooms::arena::LIMIT) {
        art.local = false;
        if !r.alive {
            let body = stage.bodies.iter().find(|b| b.id == r.id && b.fade > 0.);
            // Where the bat meets them, once it does.
            let since = body.map_or(-1., |b| b.struck);
            if (0. ..0.36).contains(&since)
                && art.particles
                && camera.distance(r.pos, 160.).is_some()
            {
                let bomb = snapshot.mode == Mode::Bomb;
                let spot = match body {
                    Some(b) if !bomb => add(b.feet, r.blow.spot),
                    _ => along(r.pos, Z, 38.),
                };
                art.burst(spot, since / 0.36, bomb);
            }
            if let Some(b) = body {
                art.fallen(b, colours(r.team, r.id, snapshot.ffa), &camera);
            }
            continue;
        }
        if first_person && r.id == me {
            art.local = true;
            let mut m = art.crew.take(r);
            art.view(r, snapshot, &mut m, colours(r.team, r.id, snapshot.ffa));
            art.crew.keep(r, m);
            continue;
        }
        let reach = swing::reach(r.weapon) + 44.;
        if let Some(d) = camera.distance(along(r.pos, Z, 36.), reach) {
            let own = stage.own.filter(|o| o.id == r.id);
            let fade = own.map_or(1., |o| o.fade);
            let mut m = art.crew.take(r);
            art.alpha = fade;
            art.rider(r, snapshot, &mut m, d, own);
            art.alpha = 1.;
            art.crew.keep(r, m);
        }
    }
    for rest in [false, true] {
        for o in &snapshot.objects {
            if (o.state == Flight::Rest) != rest {
                continue;
            }
            art.local = first_person
                && match o.state {
                    Flight::Toss => o.owner == me,
                    Flight::Held | Flight::Latched => o.target == me,
                    _ => false,
                };
            let distance = if art.local {
                0.
            } else {
                let radius = match o.kind {
                    Kind::Lance => 164.,
                    Kind::Stick => 100.,
                    Kind::Bomb => 110.,
                    _ if rest => 30.,
                    _ => 84.,
                };
                let Some(d) = camera.distance(o.pos, radius) else {
                    continue;
                };
                d
            };
            art.object(o, snapshot, distance);
        }
    }
    if stage.boxes != 0 {
        art.boxes(stage);
    }
    // Batch::push has already grouped palette-driven riders. Partition the
    // rest in place, without sorting or allocating: far, tapers, orbs, light.
    let items = &mut art.batch.instances[art.batch.palettes.len()..];
    let mut next = 0;
    for tag in [0., -1., -2.] {
        for i in next..items.len() {
            if items[i].paint[3] == tag {
                items.swap(i, next);
                next += 1;
            }
        }
    }
}

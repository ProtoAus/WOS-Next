// SPDX-License-Identifier: GPL-2.0-or-later
//! Light: a quiet outline round the balls and the bomb in the colour of
//! whoever they are after, and fire that burns. Squares that are added to the
//! finished picture (rider_gpu.h), so their order does not matter.
use super::*;

/// 0xrrggbb, dimmed.
pub(super) fn lit(color: u32, k: f32) -> u32 {
    let part = |shift: u32| {
        let v = (color >> shift & 255) as f32 * k.max(0.);
        (v.min(255.) as u32) << shift
    };
    part(16) | part(8) | part(0)
}
pub(super) fn mixed(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0., 1.);
    let part = |shift: u32| {
        let [a, b] = [a, b].map(|c| (c >> shift & 255) as f32);
        ((a + (b - a) * t) as u32) << shift
    };
    part(16) | part(8) | part(0)
}
const WARM: u32 = 0xffc74d;
/// The one it follows: their side, or in a free-for-all their own colour.
pub(super) fn hunted(snap: &Snapshot, o: &Object) -> u32 {
    match snap.rider(o.target) {
        Some(r) if snap.ffa => mixed(colours(0, r.id, true)[0], 0xffffff, 0.12),
        Some(r) if r.team == 1 => 0xff6633,
        Some(_) => 0x5ca3ff,
        None => WARM,
    }
}

impl Art<'_> {
    /// `colors`: outside and core. `extra` is the solid thing's share of the
    /// radius (Halo) or the clock of a flame.
    fn flare(&mut self, p: V, r: f32, axis: V, extra: f32, colors: [u32; 2], finish: Finish) {
        if !self.particles && finish as u8 != Finish::Beacon as u8 {
            return;
        }
        let piece = Instance::new(p, (extra, r), axis, colors, 1.);
        self.prop(piece, finish, -3.);
    }
    /// An outline of light round something of radius `r`.
    fn halo(&mut self, p: V, r: f32, color: u32, k: f32, seen: bool) {
        let finish = if seen { Finish::Beacon } else { Finish::Halo };
        let c = lit(color, k);
        self.flare(p, r * 2.2, [0.; 3], 1. / 2.2, [c, c], finish);
    }
    /// A flash that is gone at once.
    pub(super) fn pop(&mut self, p: V, r: f32, color: u32, k: f32) {
        self.flare(p, r, [0.; 3], 0., [lit(color, 0.8 * k); 2], Finish::Gleam);
    }
    /// A ball on fire: the flames come from behind it and round its edge, and
    /// only a thin one licks over the leather, so it stays a baseball.
    pub(super) fn burning(&mut self, p: V, vel: V, level: f32, size: f32) {
        let eye = if self.local { [0.; 3] } else { self.camera.eye };
        let away = sub(p, eye);
        let away = scale(away, 1. / dot(away, away).sqrt().max(1.));
        self.flame(along(p, away, 3.9 * size), vel, level, size);
        let t = self.time * 1.3;
        let lick = along(along(p, away, -3.9 * size), Z, -1.2 * size);
        let speed = dot(vel, vel).sqrt();
        let up = if speed > 60. {
            along(scale(vel, -4. * size / speed), Z, 4. * size)
        } else {
            [0., 0., 8. * size]
        };
        self.flare(
            lick,
            3.1 * size,
            up,
            t.rem_euclid(64.) + 31.,
            [lit(0xff4a0c, 0.3), lit(0xffa030, 0.12)],
            Finish::Flame,
        );
    }
    /// Three tongues and a few sparks, streaming back from `vel` or standing.
    pub(super) fn flame(&mut self, p: V, vel: V, level: f32, size: f32) {
        let far = !self.local && self.camera.distance(p, 40.).is_none_or(|d| d > 700.);
        let speed = dot(vel, vel).sqrt();
        let moving = speed > 60.;
        let back = if moving {
            scale(vel, -1. / speed)
        } else if self.local {
            [-0.12, 0., 1.]
        } else {
            Z
        };
        let level = level.clamp(1., 6.);
        let len =
            (16. + 7. * level + speed.min(4000.) * 0.008) * size * if moving { 1. } else { 0.55 };
        let side = if back[2].abs() > 0.9 {
            [0., 1., 0.]
        } else {
            [-back[1], back[0], 0.]
        };
        let t = self.time;
        for i in 0..if far { 2 } else { 3 } {
            let k = i as f32;
            let f = t * (11. + 4. * k) + 1.7 * k;
            let wide = (6.6 + 0.8 * level) * (1. - 0.16 * k) * size;
            let from = along(
                p,
                side,
                ((f.sin() * 0.7 + (k - 1.) * 1.3) * size).clamp(-3., 3.),
            );
            let reach = len * (0.8 + 0.2 * (1.3 * f).sin()) * (1. + 0.25 * k);
            let tip = along(scale(back, reach), side, (0.7 * f).sin() * 2.2 * size);
            let heat = 0.85 - 0.18 * k;
            self.flare(
                from,
                wide,
                tip,
                (t * (1. + 0.17 * k)).rem_euclid(64.) + 7.3 * k,
                [lit(0xff3a08, heat), lit(0xffc860, heat)],
                Finish::Flame,
            );
        }
        self.flare(
            p,
            11. * size,
            [0.; 3],
            0.,
            [lit(0xff7a1c, 0.42); 2],
            Finish::Gleam,
        );
        for i in 0..if far { 0 } else { 4 } {
            let seed = i as f32 * 0.618;
            let u = (t * (1.3 + 0.3 * seed) + seed).fract();
            let (s, c) = (seed * 29. + 3. * u).sin_cos();
            let at = add(
                along(p, back, len * (0.3 + 1.1 * u)),
                scale([s, c, 0.4 * s + 0.6 * u], (2. + 4. * u) * size),
            );
            let c = lit(0xff9a3c, 0.9 * (1. - u));
            self.flare(at, (1.5 - u) * size, [0.; 3], 0., [c; 2], Finish::Gleam);
        }
    }
    /// On the ground: a faint outline and a warm pool under it.
    pub(super) fn lying(&mut self, p: V, fire: bool, phase: f32, dist: f32) {
        if dist > 2600. {
            return;
        }
        let pulse = 0.8 + 0.2 * (phase * 1.1).sin();
        let far = 1. - ease((dist - 1800.) / 800.);
        let color = if fire { 0xff6a20 } else { 0xffe2a8 };
        self.halo(
            p,
            3.8,
            color,
            if fire { 0.6 } else { 0.3 } * pulse * far,
            false,
        );
        if dist < 900. {
            let floor = along(p, Z, -4.6);
            let c = lit(color, if fire { 0.34 } else { 0.16 } * pulse);
            self.flare(floor, 24., [0.; 3], 0., [c; 2], Finish::Pool);
        }
        if fire && dist < 1500. {
            self.burning(p, [0.; 3], 1., 0.9);
        }
    }
    /// A stick or a lance to pick up, seen from afar: a spot of light on the
    /// floor under it and a soft beam up from there.
    pub(super) fn spotlight(&mut self, floor: V, color: u32, phase: f32, dist: f32) {
        let far = 1. - ease((dist - 2600.) / 900.);
        if far <= 0. {
            return;
        }
        let k = far * (0.92 + 0.08 * (phase * 0.9).sin());
        self.flare(
            along(floor, Z, 0.6),
            38.,
            [0.; 3],
            0.,
            [lit(color, 0.5 * k); 2],
            Finish::Pool,
        );
        let core = lit(mixed(color, WHITE, 0.35), 0.48 * k);
        self.flare(
            floor,
            38.,
            [0., 0., 130.],
            0.26,
            [lit(color, 0.36 * k), core],
            Finish::Beam,
        );
    }
    /// A tossed or hit ball. After somebody: their colour, blinking.
    pub(super) fn flying(&mut self, o: &Object, p: V, size: f32, snap: &Snapshot, dist: f32) {
        let fire = o.kind == Kind::Fire;
        if o.state != Flight::Flying || !o.hot {
            if fire {
                self.burning(p, [0.; 3], 1., 0.8 * size);
            }
            return;
        }
        let (color, k) = if snap.rider(o.target).is_some() {
            let t = snap.now_ms.saturating_sub(o.since_ms) as f32 * 0.001;
            (hunted(snap, o), 0.45 + 0.35 * (TAU * 7. * t).cos())
        } else {
            (if fire { 0xff7a24 } else { WHITE }, 0.4)
        };
        self.halo(p, 3.9 * size, color, k, false);
        if fire || o.hits > 0 {
            let level = f32::from(o.hits).max(1.);
            if fire {
                self.burning(p, o.vel, level, 1.);
            } else {
                self.flame(p, o.vel, level, 1.);
            }
        } else if self.particles && dist < 2600. {
            // A short streak of air.
            let speed = dot(o.vel, o.vel).sqrt().max(1.);
            let back = scale(o.vel, -(speed * 0.035).clamp(8., 64.) / speed);
            self.flare(
                p,
                3.4,
                back,
                0.,
                [lit(color, 0.2), lit(WHITE, 0.24)],
                Finish::Streak,
            );
        }
    }
    /// The bomb: an outline everybody sees through the walls, and a lamp's
    /// glow on the beep.
    pub(super) fn aura(&mut self, p: V, r: f32, ink: u32, flying: Option<&Object>) {
        let k = self.flash;
        self.halo(p, r * (1.12 + 0.1 * k), ink, 0.42 + 0.5 * k, !self.local);
        let wide = (12. + 26. * k) * r / 7.4;
        self.flare(
            p,
            wide,
            [0.; 3],
            0.,
            [lit(ink, 0.1 + 0.42 * k); 2],
            Finish::Gleam,
        );
        let Some(o) = flying else { return };
        if o.hot {
            self.flame(p, o.vel, 3., 1.25);
        } else if self.particles {
            let speed = dot(o.vel, o.vel).sqrt().max(1.);
            let back = scale(o.vel, -(speed * 0.046).clamp(10., 96.) / speed);
            let colors = [lit(ink, 0.55), lit(mixed(ink, WHITE, 0.6), 0.7)];
            self.flare(p, 5.6, back, 0., colors, Finish::Streak);
        }
    }
}

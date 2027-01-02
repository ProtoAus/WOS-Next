// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    flare::{hunted, lit, mixed},
    *,
};

const GLOVE: u32 = 0xd5dbe4;
const PALM: u32 = 0x39424f;
fn cross([x, y, z]: V, [a, b, c]: V) -> V {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}
/// The thumb line and, square to it, the way to the wrist.
fn square(g: &rig::Glove) -> (V, V) {
    let unit = |v: V| scale(v, dot(v, v).max(1e-9).sqrt().recip());
    let axis = unit(g.along);
    (axis, unit(along(g.back, axis, -dot(axis, g.back))))
}
/// Which way the palm of an open hand faces. The thumb line decides it: with
/// the thumb on the wrong side this is the back of the other hand.
fn facing_out(g: &rig::Glove, side: f32) -> V {
    let (thumb, back) = square(g);
    scale(cross(thumb, back), side)
}
/// The middle of a ball of radius `r` that lies in this hand.
pub(super) fn seat(g: &rig::Glove, side: f32, size: f32, r: f32) -> V {
    along(g.palm, facing_out(g, side), r + 1.1 * size)
}
/// An open hand with its palm towards `up` and its fingers towards `out`.
pub(super) fn open(palm: V, out: V, up: V, side: f32) -> rig::Glove {
    rig::Glove {
        palm,
        along: scale(cross(up, out), side),
        back: scale(out, -1.),
    }
}

impl Art<'_> {
    /// `size` of the whole thing: one in the world, less in your own hands.
    pub(super) fn weapon(
        &mut self,
        w: Weapon,
        grip: V,
        axis: V,
        size: f32,
        [shell, trim]: [u32; 2],
        near: bool,
    ) {
        let len = swing::reach(w) - 14.;
        let point = |t: f32| along(grip, axis, t * size);
        let wide = self.girth;
        self.girth = size;
        if near {
            self.taper(point(-8.), point(8.), [1.5, 1.42], [INK; 2], Finish::Tape);
            self.taper(
                point(-9.4),
                point(-8.7),
                [1.5, 2.25],
                [STEEL; 2],
                Finish::Paint,
            );
            self.taper(
                point(-8.7),
                point(-7.9),
                [2.25, 1.55],
                [STEEL; 2],
                Finish::Paint,
            );
            self.glow(point(7.6), point(8.6), 1.75, trim);
        }
        let from = if near { 8. } else { -7. };
        match w {
            Weapon::Bat => {
                // Turned: a slow flare, a barrel, a rounded end.
                let wood = [WHITE; 2];
                if near {
                    for (a, b, r) in [
                        (from, 18., [1.42, 1.66]),
                        (18., 24., [1.66, 2.32]),
                        (24., 30., [2.32, 3.28]),
                        (30., 33., [3.28, 3.64]),
                    ] {
                        self.taper(point(a), point(b), r, wood, Finish::Paint);
                    }
                    self.taper(
                        point(33.),
                        point(38.),
                        [3.64, 3.9],
                        [shell; 2],
                        Finish::Paint,
                    );
                    self.taper(
                        point(38.),
                        point(42.5),
                        [3.9, 3.88],
                        [INK; 2],
                        Finish::Paint,
                    );
                    self.taper(
                        point(42.5),
                        point(len - 0.6),
                        [3.88, 3.5],
                        [INK; 2],
                        Finish::Paint,
                    );
                    self.taper(
                        point(len - 0.6),
                        point(len),
                        [3.5, 2.3],
                        [INK; 2],
                        Finish::Paint,
                    );
                    self.glow(point(32.4), point(33.3), 3.74, trim);
                    self.glow(point(37.6), point(38.6), 4.0, trim);
                } else {
                    self.taper(point(from), point(31.), [1.5, 3.6], wood, Finish::Paint);
                    self.taper(
                        point(31.),
                        point(38.),
                        [3.6, 3.9],
                        [shell; 2],
                        Finish::Paint,
                    );
                    self.taper(point(38.), point(len), [3.9, 3.5], [INK; 2], Finish::Paint);
                }
            }
            Weapon::Stick => {
                self.bar(point(from), point(71.), 1.5, WHITE);
                self.bar(point(71.), point(len), 1.92, shell);
                self.glow(point(len - 2.), point(len), 2.02, trim);
                if near {
                    for i in 0..3 {
                        let k = 57. + i as f32 * 4.;
                        self.bar(point(k), point(k + 2.), 1.68, INK);
                    }
                    self.glow(point(13.), point(16.), 1.67, trim);
                }
            }
            Weapon::Lance => {
                self.taper(
                    point(from),
                    point(110.),
                    [2.3, 1.38],
                    [shell; 2],
                    Finish::Paint,
                );
                self.taper(
                    point(110.),
                    point(124.),
                    [1.38, 3.6],
                    [STEEL; 2],
                    Finish::Paint,
                );
                self.taper(
                    point(124.),
                    point(len),
                    [3.6, 0.12],
                    [WHITE, trim],
                    Finish::Trail,
                );
                if near {
                    self.taper(point(12.), point(16.), [3., 5.8], [INK; 2], Finish::Paint);
                    self.glow(point(16.), point(17.), 5.8, trim);
                    self.taper(
                        point(17.),
                        point(22.),
                        [5.8, 2.3],
                        [STEEL; 2],
                        Finish::Paint,
                    );
                    for k in [25., 30., 35.] {
                        self.glow(point(k), point(k + 2.), 2.32, trim);
                    }
                    self.glow(point(121.), point(124.), 3.75, trim);
                }
            }
        }
        self.girth = wide;
    }
    /// A joint: covers the ends of the two rods that meet in it.
    fn knuckle(&mut self, p: V, r: f32, color: u32) {
        self.orb(p, r * self.girth, 0., [color; 2], Finish::Paint)
    }
    /// A hand closed round a shaft `girth` thick: the palm on the near side,
    /// four fingers round the far one, the thumb across them. side: 1 the
    /// left hand, -1 the right one. Replaces the mitten of the mesh.
    pub(super) fn fist(&mut self, g: &rig::Glove, girth: f32, side: f32, size: f32) {
        let (axis, back) = square(g);
        let across = scale(cross(axis, back), -side);
        let at = |deg: f32, r: f32, up: f32| {
            let (s, c) = deg.to_radians().sin_cos();
            let p = along(g.palm, axis, up * size);
            along(along(p, back, c * r), across, s * r)
        };
        let wide = self.girth;
        self.girth = size;
        let wrist = along(g.palm, back, 4.4 * size);
        self.cuff(wrist, back, size);
        // The heel of the hand, along the shaft.
        let heel = girth + 1.1 * size;
        let (a, b) = (at(-6., heel, -2.1), at(-22., heel, 2.1));
        self.taper(a, b, [1.35, 1.5], [PALM; 2], Finish::Paint);
        self.knuckle(a, 1.35, PALM);
        self.knuckle(b, 1.5, PALM);
        let r = girth + 0.9 * size;
        for i in 0..4 {
            // The little finger is the thinnest, and they lie close together.
            let up = -2.55 + 1.7 * i as f32;
            let k = 0.86 + 0.05 * i as f32;
            let root = along(wrist, axis, 0.45 * up * size);
            let chain = [
                at(52., r + 0.55 * size, up + 0.1),
                at(112., r + 0.25 * size, up),
                at(182., r + 0.08 * size, up - 0.05),
                at(248., r, up - 0.1),
            ];
            self.taper(root, chain[0], [1.25, 1.1 * k], [STEEL; 2], Finish::Paint);
            self.knuckle(chain[0], 1.16 * k, STEEL);
            for (n, color) in [STEEL, GLOVE, GLOVE].into_iter().enumerate() {
                let r = [1.04, 0.98, 0.94, 0.86].map(|r| r * k);
                let [a, b] = [chain[n], chain[n + 1]];
                self.taper(a, b, [r[n], r[n + 1]], [color; 2], Finish::Paint);
                self.knuckle(b, r[n + 1] * 1.01, GLOVE);
            }
        }
        let (root, bend, tip) = (
            at(-50., r + 0.7 * size, 1.9),
            at(-106., r + 0.75 * size, 3.5),
            at(-166., r + 1.15 * size, 3.1),
        );
        self.taper(
            along(wrist, axis, size),
            root,
            [1.3, 1.25],
            [STEEL; 2],
            Finish::Paint,
        );
        self.knuckle(root, 1.27, STEEL);
        self.taper(root, bend, [1.2, 1.08], [STEEL; 2], Finish::Paint);
        self.knuckle(bend, 1.1, GLOVE);
        self.taper(bend, tip, [1.06, 0.95], [GLOVE; 2], Finish::Paint);
        self.knuckle(tip, 0.96, GLOVE);
        self.girth = wide;
    }
    fn cuff(&mut self, wrist: V, back: V, size: f32) {
        let end = along(wrist, back, 1.1 * size);
        self.taper(wrist, end, [1.9, 2.3], [PALM; 2], Finish::Paint);
        self.knuckle(wrist, 1.9, PALM);
    }
    /// A hand closed round a ball of radius `r` that lies in it: the palm
    /// under it, four fingers up its far side and over the middle, the thumb
    /// up the other. side: as in `fist`; grip: 1 tight, less to show more of
    /// the ball, and then how far the hand has let go of it.
    pub(super) fn cup(
        &mut self,
        g: &rig::Glove,
        side: f32,
        size: f32,
        r: f32,
        [grip, open]: [f32; 2],
    ) {
        let (thumb, back) = square(g);
        let out = scale(back, -1.);
        // Straighter fingers, and as long as before.
        let bend = 1. - 0.62 * open;
        let (grip, r) = (grip * bend, r / bend);
        let (palm, middle) = (seat(g, side, size, 0.), seat(g, side, size, r));
        let up = facing_out(g, side);
        // On the ball: degrees up from the palm, on the side `turn` degrees
        // from the fingers towards the thumb.
        let round = |deg: f32, turn: f32, thick: f32| {
            let (s, c) = (grip * deg).to_radians().sin_cos();
            let (y, x) = turn.to_radians().sin_cos();
            let way = along(scale(out, x), thumb, y);
            let r = r + 0.92 * thick * size;
            along(along(middle, up, -c * r), way, s * r)
        };
        let wide = self.girth;
        self.girth = size;
        let wrist = along(g.palm, back, 4.4 * size);
        self.cuff(wrist, back, size);
        let deep = along(palm, up, -1.3 * size);
        for (over, fat) in [(-1.5, 1.35), (0., 1.5), (1.4, 1.45)] {
            let heel = along(along(deep, back, 2.4 * size), thumb, 0.8 * over * size);
            let ridge = along(along(deep, back, -0.9 * size), thumb, over * size);
            self.taper(heel, ridge, [fat, 1.3], [PALM; 2], Finish::Paint);
            self.knuckle(heel, fat, PALM);
        }
        for i in 0..4 {
            // From the little finger to the first one, next to the thumb.
            let at = i as f32 - 1.5;
            let k = [0.88, 0.97, 1., 0.95][i];
            let (turn, reach) = (4. + 27. * at, [0.86, 0.97, 1., 0.95][i]);
            let knuckle = along(
                along(along(deep, out, 1.5 * size), thumb, 1.7 * at * size),
                up,
                -0.1,
            );
            let chain = [
                knuckle,
                round(50. * reach, turn, 1.08 * k),
                round(88. * reach, turn, k),
                round(119. * reach, turn, 0.9 * k),
            ];
            let root = along(along(wrist, thumb, 0.8 * at * size), up, -0.5 * size);
            self.taper(root, knuckle, [1.15, 1.14 * k], [STEEL; 2], Finish::Paint);
            self.knuckle(knuckle, 1.2 * k, STEEL);
            for n in 0..3 {
                let fat = [1.12, 1.06, 0.98, 0.86].map(|f| f * k);
                self.taper(
                    chain[n],
                    chain[n + 1],
                    [fat[n], fat[n + 1]],
                    [GLOVE; 2],
                    Finish::Paint,
                );
                self.knuckle(chain[n + 1], fat[n + 1] * 1.01, GLOVE);
            }
        }
        let base = along(along(deep, back, 1.9 * size), thumb, 2.1 * size);
        let chain = [
            base,
            round(52., 118., 1.15),
            round(86., 108., 1.05),
            round(112., 98., 0.95),
        ];
        self.taper(wrist, base, [1.3, 1.35], [STEEL; 2], Finish::Paint);
        self.knuckle(base, 1.37, STEEL);
        for n in 0..3 {
            let fat = [1.3, 1.16, 1.08, 0.94];
            self.taper(
                chain[n],
                chain[n + 1],
                [fat[n], fat[n + 1]],
                [GLOVE; 2],
                Finish::Paint,
            );
            self.knuckle(chain[n + 1], fat[n + 1] * 1.01, GLOVE);
        }
        self.girth = wide;
    }
    pub(super) fn ball(&mut self, p: V, fire: bool, spin: f32, size: f32) {
        // The same white leather and red seam, scorched if it is on fire.
        let finish = if fire { Finish::Fire } else { Finish::Stitch };
        self.orb(p, 3.74 * size, spin, [WHITE, 0xb91738], finish);
    }
    fn pickup(&mut self, o: &Object, dist: f32) {
        let phase = self.time * 2.7 + (o.id % 53) as f32;
        let p = along(o.pos, Z, 1.8 + phase.sin() * 1.4);
        let color = match o.kind {
            Kind::Stick => ICE,
            Kind::Lance => 0xeaadff,
            Kind::Fire => AMBER,
            _ => WHITE,
        };
        if matches!(o.kind, Kind::Stick | Kind::Lance) {
            // Upright and a little tilted, turning and bobbing over its light.
            let (weapon, warm) = if o.kind == Kind::Lance {
                (Weapon::Lance, 0xe2b8ff)
            } else {
                (Weapon::Stick, 0xffebb8)
            };
            let t = self.time + (o.id % 53) as f32;
            let axis = yaw([0.34, 0., 0.94], (t * 0.9).sin_cos());
            let half = 0.5 * (swing::reach(weapon) - 14. - 8.) * 0.8;
            let bob = 7. + 2.5 * (t * 2.1).sin();
            let middle = along(o.pos, Z, half * axis[2] + bob);
            let grip = along(middle, axis, -half);
            let close = dist < 880. && self.batch.instances.len() < 1024;
            self.weapon(weapon, grip, axis, 0.8, [INK, color], close);
            self.spotlight(along(o.pos, Z, -3.), warm, t, dist);
            return;
        } else {
            self.ball(p, o.kind == Kind::Fire, phase * 0.38, 1.);
            self.lying(p, o.kind == Kind::Fire, phase, dist);
        }
        if dist < 540. && self.particles && self.batch.instances.len() < 1024 {
            let foot = along(o.pos, Z, -3.);
            for i in 0..3 {
                let angle = (phase * 0.27 + i as f32 * TAU / 3.).sin_cos();
                self.glow(
                    add(foot, yaw([6., -2., 0.], angle)),
                    add(foot, yaw([6., 2., 0.], angle)),
                    0.36,
                    color,
                );
            }
        }
    }
    pub(super) fn object(&mut self, o: &Object, snap: &Snapshot, dist: f32) {
        if o.kind == Kind::Bomb {
            self.bomb(o, snap, dist);
            return;
        }
        if o.state == Flight::Rest {
            self.pickup(o, dist);
            return;
        }
        let elapsed = snap.now_ms.saturating_sub(o.since_ms);
        let (p, size) = if self.local {
            let p = view::toss_position(elapsed);
            (p, view::ball_size(p))
        } else {
            (o.pos, 1.)
        };
        self.flying(o, p, size, snap, dist);
        let spin = elapsed as f32
            * (if o.state == Flight::Toss {
                0.007
            } else {
                0.024
            })
            * (if o.hits % 2 == 0 { 1. } else { -1. });
        self.ball(p, o.kind == Kind::Fire, spin, size);
    }
    fn bomb(&mut self, o: &Object, snap: &Snapshot, dist: f32) {
        let latched = o.state == Flight::Latched;
        let flying = o.state == Flight::Flying;
        let elapsed = snap.now_ms.saturating_sub(o.since_ms) as f32 * 0.001;
        let target = snap.rider(o.target);
        let belt = target.map_or(AMBER, |r| colours(r.team, r.id, snap.ffa)[0]);
        let ink = hunted(snap, o);
        // Everything on it that blinks keeps the time of its beep.
        let blink = 2. * self.flash - 1.;
        let lamp = lit(mixed(FLAME, 0xffef9b, self.flash), 0.55 + 0.45 * self.flash);
        let facing = if self.local {
            (0., -1.)
        } else if flying {
            o.vel[1].atan2(o.vel[0]).sin_cos()
        } else {
            target.map_or((0., 1.), |r| r.yaw.to_radians().sin_cos())
        };
        let center = if self.local {
            if latched {
                [26., 8., -9.]
            } else {
                [33., 12., -7.5 + 0.7 * (self.time * 4.).sin()]
            }
        } else {
            o.pos
        };
        let radius = if self.local { 5. } else { 7.4 };
        let recoil = if flying && o.hits > 0 {
            1. - ease(elapsed / 0.16)
        } else {
            0.
        };
        let size = radius
            * (1.
                + if latched {
                    0.075 * blink
                } else {
                    0.09 * recoil
                });
        let at = |x, y, z| add(center, yaw(scale([x, y, z], size), facing));
        self.orb(center, size, 0., [INK, belt], Finish::Belt);
        self.aura(center, size, ink, flying.then_some(o));
        let near = dist < 1650.;
        if near {
            // Opposing signal lenses keep the lamp visible when the bomb recedes.
            for end in [-1., 1.] {
                self.bar(
                    at(0.82 * end, 0., 0.24),
                    at(1.01 * end, 0., 0.24),
                    size * 0.3,
                    STEEL,
                );
                self.bead(at(1.03 * end, 0., 0.24), size * 0.22, lamp);
            }
            self.bar(at(0., 0., 0.86), at(0., 0., 1.12), size * 0.4, STEEL);
            let spark = at(-0.6, 0.06 * blink, 1.55 + 0.07 * blink);
            self.bar(at(0., 0., 1.1), at(-0.14, 0., 1.46), size * 0.095, AMBER);
            self.bar(at(-0.14, 0., 1.46), spark, size * 0.085, WHITE);
            self.bead(spark, size * 0.16, AMBER);
            if self.particles {
                for i in 0..3 {
                    let t = (self.time * 6. + i as f32 / 3.).fract();
                    let direction = yaw([-0.42, 0.33 * (i as f32 - 1.), 0.36], facing);
                    self.glow(
                        along(spark, direction, t * size),
                        along(spark, direction, (t + 0.2) * size),
                        size * 0.045,
                        AMBER,
                    );
                }
            }
        }
        // A quick launch snap, then short beats alternating with a glide.
        // Bank towards the same target as the belt; fold tight on latch.
        let spread = if flying {
            ease(elapsed / 0.09)
        } else if latched {
            0.
        } else {
            0.16
        };
        let bank = if flying {
            target.map_or(0., |r| {
                let d = sub(r.pos, center);
                ((d[1] * facing.1 - d[0] * facing.0) / 260.).clamp(-0.48, 0.48)
            })
        } else {
            0.
        };
        let beat = (elapsed * 31.).sin() * (0.52 + 0.48 * (elapsed * 6.).cos());
        for side in [-1., 1.] {
            let angle =
                1.18 * (1. - spread) + spread * (0.18 + 0.58 * beat - side * bank) - recoil * 0.68;
            let (s, c) = angle.sin_cos();
            let hinge = at(0., side * 0.9, 0.);
            let elbow = at(-0.16, side * (0.9 + 1.08 * c), 1.08 * s);
            let (s2, c2) = (angle - 0.32 * spread + 0.22 * beat).sin_cos();
            let tip = at(
                -0.64,
                side * (0.9 + 1.08 * c + 1.35 * c2),
                1.08 * s + 1.35 * s2,
            );
            self.glow(hinge, elbow, size * 0.17, ICE);
            self.taper(
                elbow,
                tip,
                [0.21 * size, 0.025 * size],
                [WHITE, ICE],
                Finish::Trail,
            );
            if near {
                self.orb(hinge, 0.26 * size, 0., [STEEL; 2], Finish::Paint);
                self.bead(elbow, 0.21 * size, WHITE);
                for i in 1..=2 {
                    let k = i as f32;
                    let root = mix(elbow, hinge, 0.32 * k);
                    let end = add(
                        mix(tip, hinge, 0.19 * k),
                        yaw(scale([-0.43 * k, 0., -0.33 * k], size), facing),
                    );
                    self.taper(
                        root,
                        end,
                        [size * 0.16, 0.035 * size],
                        [ICE, WHITE],
                        Finish::Trail,
                    );
                }
            }
        }
    }
    /// Where somebody was hit: a bomb throws a ring, a bat a small flash and
    /// a few splinters.
    pub(super) fn burst(&mut self, p: V, t: f32, bomb: bool) {
        let grown = 1. - (1. - t).powi(3);
        let radius = grown * if bomb { 61. } else { 15. };
        let size = if bomb { 0.7 } else { 0.42 };
        let point = |i| add(p, yaw([radius, 0., 0.], (i as f32 * TAU / 14.).sin_cos()));
        for i in 0..14 {
            if bomb {
                self.glow(point(i), point(i + 1), 1.1 * (1. - t), AMBER);
            }
            if i % 2 == 0 {
                let rise = (20. + i as f32 * 4.) * 4. * t * (1. - t) * size;
                let chip = along(point(i), Z, rise);
                self.taper(
                    mix(p, chip, 0.85),
                    chip,
                    [1.6 * size * (1. - t), 0.22 * size],
                    [WHITE, FLAME],
                    Finish::Trail,
                );
            }
        }
        if !bomb {
            self.pop(p, 20. * (0.5 + 0.5 * grown), 0xbfe6ff, (1. - t) * (1. - t));
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
use super::{flare::lit, *};

pub(super) use surf_rooms::arena::sim::reach;

// Grip relative to the shoulder midpoint, barrel yaw (unwrapped), elevation,
// torso coil, and how much the swing plane follows the rider's look. The
// drive through 110/180/250 ms is shared with the viewmodel, not re-timed.
type Key = [f32; 7];
const TIMES: [u32; 12] = [0, 31, 61, 86, 110, 180, 250, 330, 400, 470, 550, 650];
const BAT: [Key; 12] = [
    [5., -12., 0., -160., 54., -24., 0.],
    [3., -12.5, 2., -154., 52., -30., 0.],
    [2., -13., 3.5, -142., 47., -34., 0.2],
    [8., -8., -1., -120., 28., -30., 0.7],
    [12., -5., 1., -75., 14., -18., 1.],
    [14., 0., 2., 0., 11., 8., 1.],
    [12., 6., 1., 75., 14., 32., 1.],
    [6., 9., 3., 150., 32., 48., 0.7],
    [1., 11., 7., 155., 52., 54., 0.35],
    [11., 8., 7., 180., 86., 40., 0.4],
    [14., -6., 5., 240., 85., 0., 0.3],
    [5., -12., 0., 200., 54., -24., 0.],
];
fn key(i: usize, back: bool) -> Key {
    if !back {
        return BAT[i];
    }
    match i {
        0 => BAT[11],
        11 => BAT[0],
        1 => [12., -7., 5., 185., 86., -20., 0.4],
        2 => [12., 8., 5., 160., 84., 10., 0.5],
        9 => [3., -11., 4., -158., 53., -30., 0.1],
        10 => [4., -11.5, 1.5, -159., 54., -26., 0.],
        _ => {
            let [x, y, z, a, b, c, d] = BAT[i];
            [x, -y, z, -a, b, -c, d]
        }
    }
}
fn stroke(ms: u32, back: bool) -> Key {
    if ms >= 650 {
        return BAT[0];
    }
    let i = TIMES.partition_point(|&t| t <= ms) - 1;
    let j = i + 1;
    let dt = (TIMES[j] - TIMES[i]) as f32;
    let t = (ms - TIMES[i]) as f32 / dt;
    let a = key(i, back);
    let b = key(j, back);
    let tangent = |k: usize| -> Key {
        if k == 0 || k == 11 {
            return [0.; 7];
        }
        let v = key(k - 1, back);
        let w = key(k + 1, back);
        std::array::from_fn(|n| (w[n] - v[n]) * dt / (TIMES[k + 1] - TIMES[k - 1]) as f32)
    };
    let (u, v) = (tangent(i), tangent(j));
    std::array::from_fn(|n| {
        a[n] + (b[n] - a[n]) * ease(t) + t * (1. - t) * ((1. - t) * u[n] - t * v[n])
    })
}
fn pitch([x, y, z]: V, degrees: f32) -> V {
    let (s, c) = degrees.to_radians().sin_cos();
    [c * x + s * z, y, c * z - s * x]
}
/// 0 at rest, 1 through the whole drive.
pub(super) fn action(ms: u32) -> f32 {
    let t = ms as f32;
    ease(t / 110.) * ease((650. - t) / 250.)
}
/// 1 while both hands are on the bat for the drive, whatever they held.
pub(super) fn both(ms: u32) -> f32 {
    let t = ms as f32;
    ease(t / 85.) * ease((650. - t) / 230.)
}
/// 1 while the bat may bounce and lag; 0 while it is swung for real.
pub(super) fn freedom(ms: u32) -> f32 {
    let t = ms as f32;
    ease(1. - t / 25.).max(ease((t - 430.) / 200.))
}
/// The shaft in the body's axes, from between the shoulders.
struct Motion {
    grip: V,
    axis: V,
    twist: f32,
    /// How deep the batter sits into the swing.
    load: f32,
    ms: u32,
}
impl Motion {
    fn sample(r: &Rider, ms: u32) -> Self {
        let t = ms as f32;
        let back = r.swing_side == 2;
        let [x, y, z, mut angle, mut lift, mut twist, mut aim] = stroke(ms, back);
        let mut grip = [x, y, z];
        if r.weapon == Weapon::Lance {
            let load = ease(t / 110.) * ease((180. - t) / 70.);
            let drive = ease((t - 110.) / 70.) * ease((400. - t) / 150.);
            let side = if back { -1. } else { 1. };
            // Across from the loaded side and back into the pocket.
            let sweep = side
                * (ease(t / 100.) * -61. + ease((t - 110.) / 140.) * 128.
                    - ease((t - 330.) / 320.) * 67.);
            grip = [
                7. + 5. * drive - 3. * load,
                -5. + 0.05 * sweep,
                -5. + 4. * drive - 2. * load,
            ];
            angle = 4. + sweep;
            lift = 6. + 2. * action(ms);
            twist = -24. + 0.45 * sweep;
            aim = 1.;
        }
        let tilt = ((r.pitch + 180.).rem_euclid(360.) - 180.).clamp(-58., 58.) * aim.clamp(0., 1.);
        let (s, c) = lift.to_radians().sin_cos();
        let axis = pitch(yaw([c, 0., s], angle.to_radians().sin_cos()), tilt);
        Self {
            grip: pitch(grip, 0.85 * tilt),
            axis,
            twist: twist.to_radians(),
            load: ease(t / 70.) * ease((360. - t) / 230.),
            ms,
        }
    }
}

/// The ball in the left hand: held out, thrown up, and the way down to the
/// hip for the next one. From between the shoulders.
fn offhand(toss: u32) -> V {
    const REST: V = [14.5, 11.5, -1.5];
    const THROW: V = [18., 3., 4.9];
    const HIP: V = [4., 15., -11.1];
    let t = toss as f32;
    let dip = ease(t / 65.) * ease((130. - t) / 65.);
    if toss <= 130 {
        along(mix(REST, THROW, ease(t / 130.)), Z, -3.2 * dip)
    } else if toss <= 400 {
        mix(THROW, HIP, ease((t - 130.) / 270.))
    } else {
        mix(HIP, REST, ease((t - 400.) / 440.))
    }
}
/// On the visor: forward, apart and up of the head's joint, and their size.
const EYES: [f32; 4] = [6.55, 2.15, 0.55, 1.9];
/// An angle as a colour, for a surface that turns (rider.frag).
fn spun(angle: f32) -> u32 {
    let n = (angle.rem_euclid(TAU) / TAU * 65_535.) as u32;
    (n >> 8) << 16 | (n & 255) << 8
}
/// That hand is open to the sky, its fingers forward and a little in.
const FACE: V = [-0.14, -0.22, 1.];
const FINGERS: V = [0.86, -0.5, 0.];
const BALL: f32 = 3.78;
/// Carried on a shoulder, the shaft against the neck: chest axes.
const REST_HAND: V = [9.5, 9.5, 13.];
const REST_AXIS: V = [-0.76, 0.05, 0.645];
fn mirrored([x, y, z]: V, side: f32) -> V {
    [x, y * side, z]
}
/// Both fists along the shaft, from the grip: left, right.
fn spread(w: Weapon) -> [f32; 2] {
    if w == Weapon::Lance {
        [2.3, -5.6]
    } else {
        [-3.9, 2.6]
    }
}

impl Art<'_> {
    pub(super) fn rider(
        &mut self,
        r: &Rider,
        snap: &Snapshot,
        m: &mut crew::Member,
        distance: f32,
        own: Option<Own>,
    ) {
        let fade = self.alpha;
        let now = snap.now_ms;
        let paint = colours(r.team, r.id, snap.ffa);
        let rot = r.yaw.to_radians().sin_cos();
        let t = self.time;
        let dt = m.clock(t);
        let ms = age(now, r.swing_ms).min(650);
        let dizzy = r.dizzy_until > now;
        let toss = age(now, r.toss_ms);
        let took = age(now, r.pickup_ms);
        let near = distance < 1250.;
        let fast = r.ground && r.vel[0].hypot(r.vel[1]) > rig::stride::RUN;
        let detailed = near || fast || action(ms) > 0. || dizzy || toss < 840 || took < 640;
        let mut keys = gait(r.vel, rot, r.duck, t * 10. + (r.id % 16) as f32 * 0.23);
        if !r.ground && !r.duck {
            keys = [7., 34., (r.vel[2].abs() / 900.).min(1.)];
        }
        let mut body = Instance::new(r.pos, rot, keys, paint, 1.);
        body.light(fade, playback::aperture(t, r.id));
        let world = |v| add(r.pos, yaw(v, rot));
        let stroke = Motion::sample(r, ms);
        if !detailed {
            // Match the GPU's two-key interpolation at this distance.
            let hand = rig::Glove::of(&rig::sample(keys), 1);
            self.batch.instances.push(body);
            let axis = yaw(stroke.axis, rot);
            self.weapon(r.weapon, world(hand.palm), axis, 1., paint, false);
            m.shape = None;
            return;
        }

        let lance = r.weapon == Weapon::Lance;
        // Down in a quarter of a second once there is a floor, and up again in
        // time to be on both feet when it is over.
        let left = r.dizzy_until.saturating_sub(now) as f32;
        let goal = f32::from(r.ground && left > 150.);
        m.seat += (goal - m.seat).clamp(-3.3 * dt, 2.6 * dt);
        if m.fresh {
            m.seat = goal;
        }
        let seated = ease(m.seat);
        let low = ease(left / 320.).max(seated);
        let stock = snap.mode == Mode::Battle && r.balls > 0 && !lance;
        let action = action(ms);
        // Down to the floor in 200 ms and back: the free hand, or both with
        // a new weapon in them.
        let u = took as f32;
        let scoop = ease(u / 200.) * ease((640. - u) / 440.) * (1. - action);
        let mut pose = m.stand(r, t, r.pitch + 38. * scoop, self.map, own);
        let wobble = t + (r.id % 16) as f32 * 1.37;
        if low > 0. && seated > 0. {
            rig::sit(&mut pose, seated, wobble);
        }
        let slide = m.sliding();
        let plant = m.planted() * (1. - low) * (1. - slide) * if r.duck { 0. } else { 1. };
        // One hand leans on a bank, whoever carries what. It only leaves for
        // the swing itself, and then the bat has both.
        let ms_f = ms as f32;
        let leave = ease(1. - ms_f / 30.).max(ease((ms_f - 400.) / 250.));
        let brace = m.braced() * leave * (1. - low);
        let (brace_left, brace_right) = (brace.max(0.), (-brace).max(0.));
        let goal = f32::from((stock || toss < 400) && !dizzy && m.braced() >= 0.);
        m.ball += (goal - m.ball).clamp(-5. * dt, 5. * dt);
        if m.fresh {
            m.ball = goal;
        }
        let held = ease(m.ball) * (1. - brace_left) * (1. - both(ms));
        // With one hand on it the bat lies on that shoulder, not in the air.
        let settle = ease(1. - ms_f / 55.).max(ease((ms_f - 430.) / 220.));
        let one = f32::from(!lance);
        let on_right = (held.max(brace_left) * settle * one).min(1. - brace_right);
        let on_left = brace_right * one;
        let twist = stroke.twist * (1. - on_right) * (1. - on_left) * (1. - low);
        let braced = [0, 1].map(|i| rig::chain(&pose, i));
        let lean = (2. + 9. * stroke.load) * plant + 5. * scoop;
        // Only from a standstill: running feet already have somewhere to be.
        let still = 1. - ease(r.vel[0].hypot(r.vel[1]) / 120.);
        let step = ease(ms_f / 120.) * ease((620. - ms_f) / 240.) * plant * still;
        rig::coil(
            &mut pose,
            twist,
            lean.to_radians(),
            stroke.load,
            plant,
            step,
            slide,
        );

        let shoulders = [0, 1].map(|i| rig::shoulder(&pose, i));
        let centre = scale(add(shoulders[0], shoulders[1]), 0.5);
        let chest = pose[7];
        let mut grip = add(centre, stroke.grip);
        let mut axis = stroke.axis;
        if !r.ground && lance {
            grip = along(grip, chest.rotate(Z), -1.5);
        }
        grip = add(
            grip,
            scale([0., 2., -11.], if stock { 0.35 } else { 1. } * scoop),
        );
        let knock = 1. - ease(age(now, r.hit_ms) as f32 / 140.);
        grip = add(grip, [-2. * knock, 0., 1.3 * knock]);
        for (weight, side) in [(on_right, -1.), (on_left, 1.)] {
            if weight <= 0. {
                continue;
            }
            // From one shoulder to the other round the front of the helmet,
            // with the bat stood up.
            let over = if side > 0. { (PI * weight).sin() } else { 0. };
            let hand = chest.transform(mirrored(REST_HAND, side));
            grip = along(
                mix(grip, hand, weight),
                chest.rotate([1., 0., 0.]),
                7. * over,
            );
            axis = mix(axis, chest.rotate(mirrored(REST_AXIS, side)), weight);
            axis = along(axis, chest.rotate(Z), over);
        }
        // Sat down with your head spinning: across the lap, hands on it, the
        // barrel over the left knee.
        grip = mix(grip, add(centre, [8.5, -4., -17.5]), low);
        axis = mix(axis, [0.46, 0.87, 0.17], low);
        let loose = freedom(ms) * (1. - 0.9 * on_right.max(on_left));
        axis = scale(axis, 1. / dot(axis, axis).max(1e-4).sqrt());
        axis = add(axis, scale(m.sway(dt, r, axis, false), loose));
        axis = scale(axis, 1. / dot(axis, axis).max(1e-4).sqrt());

        // Fists square to the shaft, wrists towards the elbows. Move the bat
        // rather than stretch an arm or let a hand slip off it.
        let spots = spread(r.weapon);
        let elbows = [1., -1.].map(|side| [-3., 7. * side, -12.]);
        let glove = |i: usize, grip: V| {
            let palm = along(grip, axis, spots[i]);
            let back = sub(add(shoulders[i], elbows[i]), palm);
            rig::Glove {
                palm,
                along: axis,
                back,
            }
        };
        let busy = [held.max(brace_left), brace_right];
        for _ in 0..4 {
            for i in 0..2 {
                let d = sub(glove(i, grip).palm, shoulders[i]);
                let (len, most) = (dot(d, d).sqrt(), rig::REACH - 2. + 40. * busy[i]);
                if len > most {
                    grip = along(grip, d, most / len - 1.);
                }
            }
        }
        let drive = stroke.load * (1. - on_right.max(on_left));
        for i in 0..2 {
            let side = if i == 0 { 1. } else { -1. };
            let mut hand = glove(i, grip);
            let mut pole = [-0.42, side, -0.65 + 0.75 * drive * f32::from(i == 1)];
            if i == 0 && held > 0. {
                let mut ball = add(centre, offhand(toss));
                ball = mix(
                    ball,
                    add(centre, [16., 9., -20.1]),
                    if stock { scoop } else { 0. },
                );
                let open = props::open(ball, FINGERS, FACE, 1.);
                let down = sub(ball, props::seat(&open, 1., 1., BALL));
                hand = rig::Glove {
                    palm: mix(hand.palm, add(ball, down), held),
                    along: mix(hand.along, open.along, held),
                    back: mix(hand.back, open.back, held),
                };
                pole = mix(pole, [-0.35, 0.65, -1.], held);
            }
            rig::arm(&mut pose, i, &hand, pole);
            rig::relax(&mut pose, i, braced[i], [brace_left, brace_right][i]);
        }
        let gloves = [0, 1].map(|i| rig::Glove::of(&pose, i));
        // The bat belongs to the hand that keeps it.
        let keeper = usize::from(on_left < 0.5);
        let grip = along(gloves[keeper].palm, axis, -spots[keeper]);
        let axis = yaw(axis, rot);

        if near {
            self.marks(&pose, r, paint, world);
        }
        if dizzy && distance < 1800. {
            self.dazed(&pose[10], wobble, rot, distance, world);
        }
        let mut drawn = 0;
        // Finger by finger only as near as you see yourself from behind.
        if distance < 260. {
            let girth = if lance { 2.2 } else { 1.55 };
            for (i, g) in gloves.iter().enumerate() {
                let g = rig::Glove {
                    palm: world(g.palm),
                    along: yaw(g.along, rot),
                    back: yaw(g.back, rot),
                };
                let side = if i == 0 { 1. } else { -1. };
                if [brace_left, brace_right][i] > 0.3 {
                    continue; // flat on the ramp: the mesh's own
                }
                drawn |= [super::super::LEFT, super::super::RIGHT][i];
                if i == 0 && held > 0.5 {
                    self.cup(&g, side, 1., BALL, [0.77, 0.]);
                } else {
                    self.fist(&g, girth, side, 1.);
                }
            }
        }
        let hand = world(grip);
        m.shape = Some(crew::Last {
            pose: limp::placed(&pose, r.pos, r.yaw.to_radians()),
            feet: r.pos,
            weapon: (r.weapon, hand, axis),
        });
        self.batch.push(body, pose, 0);
        self.batch.parts(drawn);
        self.weapon(r.weapon, hand, axis, 1., paint, near);
        let carrying = stock
            && !dizzy
            && held > 0.5
            && toss >= 400
            && !snap
                .objects
                .iter()
                .any(|o| o.state == Flight::Toss && o.owner == r.id);
        // The first ball only shows once the hand has reached it.
        if carrying && (r.balls > 1 || took >= 200) {
            let p = world(props::seat(&gloves[0], 1., 1., BALL));
            self.ball(p, r.fires > 0, t * 0.65, ease(4. * held - 2.));
            if r.fires > 0 {
                self.flame(p, scale(r.vel, 0.4), 1., 0.9);
            }
        }
        if let Some(mut scrape) = m.scrape
            && self.particles
            && distance < 1600.
        {
            scrape.hand = scrape.hand.filter(|_| leave > 0.9);
            let skid = super::super::Skid::world(scrape, r.pos, rot, r.vel, fade, r.id);
            self.crew
                .skids
                .extend(skid.map(|s| (1. / distance.max(1.), s)));
        }
        if (110..=330).contains(&ms) && distance < 2200. {
            self.sweep(r, &stroke, hand, rot);
        }
    }

    /// Red wears a chevron; blue wears twin rails, on the front and back
    /// plates: legible without telling the two hues apart.
    fn marks(&mut self, pose: &rig::Pose, r: &Rider, paint: [u32; 2], world: impl Fn(V) -> V) {
        for face in [-1., 1.] {
            let at = |y, z| world(pose[7].transform([face * 5.98, y, z]));
            for side in [-1., 1.] {
                let y = side * 2.5;
                let top = if r.team == 1 { 0. } else { y };
                self.glow(at(y, 7.5), at(top, 11.25), 0.61, paint[1]);
            }
        }
    }
    /// Spirals for eyes, one turning each way, and three little birds round
    /// the head: one yellow, one blue, one pink.
    fn dazed(
        &mut self,
        head: &rig::Joint,
        t: f32,
        rot: (f32, f32),
        distance: f32,
        world: impl Fn(V) -> V,
    ) {
        let on = |v: V| world(head.transform(v));
        let ahead = yaw(head.rotate([1., 0., 0.]), rot);
        for side in [1., -1.] {
            let eye = on([EYES[0], EYES[1] * side, EYES[2]]);
            self.taper(
                eye,
                along(eye, ahead, 0.22),
                [EYES[3]; 2],
                [spun(side * t * 11.), 0],
                Finish::Swirl,
            );
        }
        for (i, color) in [0xffdb33, 0x66bfff, 0xff8cb3].into_iter().enumerate() {
            let n = i as f32;
            let (s, c) = (t * 3.6 + n * TAU / 3.).sin_cos();
            let at = [10. * s, 10. * c, 11. + 1.2 * (t * 6. + n).sin()];
            let flap = (t * 22. + 1.7 * n).sin();
            let bird = |v: V| {
                // Forward along its circle, left, up.
                let [x, y, z] = scale(v, 1.8);
                on(add(at, [x * c + y * s, y * c - x * s, z]))
            };
            self.bird(bird, flap, color, distance < 700.);
        }
    }
    fn bird(&mut self, at: impl Fn(V) -> V, flap: f32, color: u32, near: bool) {
        let dark = lit(color, 0.72);
        let paint = Finish::Plume;
        // Breast, tail and head.
        self.taper(
            at([0.9, 0., 0.]),
            at([-0.9, 0., 0.08]),
            [0.92, 0.5],
            [color, dark],
            paint,
        );
        self.taper(
            at([-0.9, 0., 0.08]),
            at([-2., 0., 0.34]),
            [0.5, 0.26],
            [dark; 2],
            paint,
        );
        self.orb(at([1.25, 0., 0.42]), 1.12, 0., [color; 2], Finish::Light);
        self.taper(
            at([1.7, 0., 0.4]),
            at([2.5, 0., 0.3]),
            [0.46, 0.05],
            [0xff8c1a; 2],
            paint,
        );
        for side in [1., -1.] {
            let tip = [side * 2.5, 1.9 * flap + 0.5];
            let feathers: &[[f32; 3]] = if near {
                &[[0.6, 0.35, 1.], [0.2, -0.3, 0.94], [-0.2, -0.95, 0.82]]
            } else {
                &[[0.2, -0.3, 1.]]
            };
            for &[root, end, long] in feathers {
                self.taper(
                    at([root, 0.3 * side, 0.3]),
                    at([end, tip[0] * long, tip[1] * long]),
                    [0.5, 0.24],
                    [color, lit(color, 1.12)],
                    paint,
                );
            }
            if near {
                self.orb(
                    at([1.62, 0.36 * side, 0.66]),
                    0.2,
                    0.,
                    [INK; 2],
                    Finish::Light,
                );
            }
        }
    }
    /// Where the barrel has just been.
    fn sweep(&mut self, r: &Rider, now: &Motion, hand: V, rot: (f32, f32)) {
        let len = reach(r.weapon) - 14.;
        let fade = ease((400. - now.ms as f32) / 80.);
        let point = |ago: u32| {
            let m = Motion::sample(r, now.ms - ago);
            let g = add(hand, yaw(sub(m.grip, now.grip), rot));
            let a = yaw(m.axis, rot);
            [0.45, 1.].map(|k| along(g, a, k * len))
        };
        for i in 0..8 {
            let ([a, b], [d, c]) = (point(8 * i), point(8 * i + 8));
            let k = |i: u32| 0.55 * fade * (1. - i as f32 / 8.);
            self.crew.ribbons.push(crew::Ribbon {
                quad: [a, b, c, d],
                alpha: [k(i), k(i + 1)],
            });
        }
    }

    /// Knocked out: limp in the air, then still. The path is solved already.
    pub(super) fn fallen(&mut self, b: &Body, paint: [u32; 2], camera: &Camera) {
        let Some(distance) = camera.distance(b.hips, 48.) else {
            return;
        };
        // The picture leaves from the head it was in: not through the chest.
        let solid = b.fade * ((distance - 30.) / 35.).clamp(0., 1.);
        let mut body = Instance::new(b.hips, (0., 1.), [0.; 3], paint, solid);
        body.light(solid, 0.12);
        // From how they stood into the fall, not from one pose to another.
        let last = self.crew.last(b.id).filter(|_| b.struck < Body::GIVE);
        if let Some(last) = last
            && b.struck < 0.
        {
            let moved = sub(b.feet, last.feet);
            let (weapon, hand, axis) = last.weapon;
            self.weapon(weapon, add(hand, moved), axis, 1., paint, distance < 1250.);
        }
        if let Some(mut shape) = b.shape {
            if let Some(last) = last {
                let mut pose = last.pose;
                limp::shift(&mut pose, sub(b.feet, last.feet));
                let from = Shape::new(pose);
                let k = ease(b.struck / Body::GIVE);
                shape.pose = rig::mix(&from.pose, &shape.pose, k);
                shape.hips = mix(from.hips, shape.hips, k);
            }
            body = Instance::new(shape.hips, (0., 1.), [0.; 3], paint, solid);
            body.light(solid, 0.12);
            self.batch.push(body, shape.pose, 0);
            self.loose_bat(b, paint, distance);
            return;
        }
        let loose = 1. - b.landed;
        let t = b.age * 11. + b.id as f32;
        let mut pose = rig::blend(
            &rig::animate([7., 34., 0.4], 0., 20. * t.sin() * loose, 0., false),
            &rig::animate([0., 0., 0.], 0., 25., 0., false),
            b.landed * 0.7,
        );
        rig::coil(
            &mut pose,
            0.35 * (t * 0.6).sin() * loose,
            0.,
            0.,
            0.,
            0.,
            0.,
        );
        for (i, side) in [1., -1.].into_iter().enumerate() {
            let (s, c) = (t * 0.8 + side).sin_cos();
            let hand = mix(
                [-1. + 9. * s, side * 7., 3. + 9. * c],
                [-2., side * 8., -7.],
                b.landed,
            );
            let hand = rig::Glove {
                palm: add(rig::shoulder(&pose, i), hand),
                along: [1., 0., 0.],
                back: [0., -side, 0.3],
            };
            rig::arm(&mut pose, i, &hand, [-0.35, side * 0.65, -1.]);
        }
        let ground = mix(Z, b.ground, b.landed);
        rig::tumble(&mut pose, HIPS, b.yaw, (b.axis, b.angle), ground);
        self.batch.push(body, pose, 0);
        self.loose_bat(b, paint, distance);
    }
    fn loose_bat(&mut self, b: &Body, paint: [u32; 2], distance: f32) {
        if let Some((p, axis)) = b.bat.filter(|_| b.struck >= 0.) {
            self.alpha = b.fade;
            self.weapon(
                Weapon::Bat,
                along(p, axis, -18.),
                axis,
                1.,
                paint,
                distance < 1250.,
            );
            self.alpha = 1.;
        }
    }
}

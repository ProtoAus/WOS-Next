// SPDX-License-Identifier: GPL-2.0-or-later
//! Your own hands. The barrel loads off the right edge, crosses the whole
//! picture and comes back round below it to the shoulder; a right click goes
//! under to the left first and swings back across. The keys are the old
//! game's. While it can hit, the end of the drawn shaft lies on the line from
//! your eye to the end of the one that counts.
use super::{crew::Member, *};

/// ms, yaw to the right (unwrapped) and elevation of the shaft in degrees,
/// then the grip: forward, right and up of the eye.
type Key = [f32; 6];
type Keys = [Key; 12];
const FORE: Keys = [
    [0., 102., 50., 18.5, 17., -10.4],
    [34., 110., 57., 17.5, 17.5, -9.],
    [67., 121., 46., 16., 15.5, -8.],
    [92., 104., 25., 15.3, 10., -7.8],
    [110., 72., 15., 15., 4., -7.8],
    [180., 0., 20., 15., -8.5, -8.],
    [250., -72., 15., 14., -15., -8.3],
    [310., -114., 35., 16.5, -14.5, -8.6],
    [380., -122., 44., 17.5, -13.5, -10.],
    [470., -186., 26., 13.5, 1., -17.],
    [555., -240., 43., 17., 14., -12.5],
    [650., -258., 50., 18.5, 17., -10.4],
];
const BACK: Keys = [
    [0., 102., 50., 18.5, 17., -10.4],
    [31., 140., 46., 16.5, 12., -13.5],
    [58., 205., 26., 13., 0., -17.],
    [89., 256., 24., 15., -11., -9.],
    [110., 288., 15., 15., -4., -7.8],
    [180., 360., 20., 15., 8.5, -8.],
    [250., 432., 15., 14., 15., -8.3],
    [310., 474., 34., 16.5, 16., -8.8],
    [380., 482., 45., 18., 17.5, -9.8],
    [470., 474., 50., 18.6, 17.6, -10.3],
    [560., 465., 51., 18.6, 17.2, -10.5],
    [650., 462., 50., 18.5, 17., -10.4],
];
const LANCE_FORE: Keys = [
    [0., 4., 12., 11.2, 6.7, -8.4],
    [31., 12., 14., 11., 8.5, -8.6],
    [61., 38., 12., 11., 10.5, -8.8],
    [89., 58., 9., 11.3, 8., -8.6],
    [110., 61., 8., 11.5, 4., -8.2],
    [180., 0., 10., 12.5, -6., -8.4],
    [250., -61., 8., 10.5, -13., -8.6],
    [315., -88., 9., 10.5, -14.5, -9.],
    [390., -82., 12., 11., -11., -10.],
    [480., -48., 14., 11.4, -3., -9.6],
    [570., -14., 13., 11.3, 4., -8.8],
    [650., 4., 12., 11.2, 6.7, -8.4],
];
const LANCE_BACK: Keys = [
    [0., 4., 12., 11.2, 6.7, -8.4],
    [31., -4., 13., 11., 3., -9.],
    [61., -30., 11., 11., -5., -9.],
    [89., -57., 9., 11., -7., -8.6],
    [110., -61., 8., 11.5, -4., -8.2],
    [180., 0., 10., 12.5, 6., -8.4],
    [250., 61., 8., 10.5, 13., -8.6],
    [315., 88., 9., 10.5, 15., -9.],
    [390., 86., 13., 11., 14.5, -9.5],
    [480., 56., 15., 11.4, 11.5, -9.2],
    [570., 22., 13., 11.3, 8., -8.6],
    [650., 4., 12., 11.2, 6.7, -8.4],
];
pub(super) fn size(w: Weapon) -> f32 {
    if w == Weapon::Lance { 0.68 } else { 0.6 }
}
/// The robot's own arms, a little larger than the bat they hold.
const ARMS: f32 = 0.72;

fn spline(keys: &Keys, ms: f32) -> Key {
    let i = keys.partition_point(|k| k[0] <= ms).clamp(1, 11) - 1;
    let (a, b) = (keys[i], keys[i + 1]);
    let dt = b[0] - a[0];
    let t = ((ms - a[0]) / dt).clamp(0., 1.);
    let slope = |k: usize, n: usize| {
        if k == 0 || k == 11 {
            return 0.;
        }
        let (u, v) = (keys[k - 1], keys[k + 1]);
        (v[n] - u[n]) / (v[0] - u[0]) * dt
    };
    std::array::from_fn(|n| {
        let (p, q) = (slope(i, n), slope(i + 1, n));
        let (t2, t3) = (t * t, t * t * t);
        (2. * t3 - 3. * t2 + 1.) * a[n]
            + (t3 - 2. * t2 + t) * p
            + (3. * t2 - 2. * t3) * b[n]
            + (t3 - t2) * q
    })
}
/// Forward, left, up from a yaw to the right and an elevation.
fn direction(yaw: f32, up: f32) -> V {
    let (s, c) = yaw.to_radians().sin_cos();
    let (z, r) = up.to_radians().sin_cos();
    [r * c, -r * s, z]
}
/// The end of the shaft that hits (sim/battle.rs), from the eye, in its axes.
fn contact(w: Weapon, ms: f32, back: bool, pitch: f32) -> V {
    let phase = ((ms - 180.) / 70.).clamp(-1.4, 1.4) * if back { -1. } else { 1. };
    let aim = pitch.clamp(-58., 58.);
    let lance = w == Weapon::Lance;
    let look = |down: f32| {
        let (s, c) = down.to_radians().sin_cos();
        [c, 0., -s]
    };
    let turn = phase * if lance { 62. } else { 75. };
    let rise = if lance { 0. } else { 11. + 3. * phase * phase };
    let hand = along([0., 5. * phase, -19.], look(aim), 14. - 2. * phase * phase);
    let shaft = yaw(look(aim - rise), turn.to_radians().sin_cos());
    let [x, y, z] = along(hand, shaft, swing::reach(w) - 14.);
    let (s, c) = pitch.to_radians().sin_cos();
    [c * x - s * z, y, s * x + c * z]
}
/// Grip and unit direction of the drawn shaft. `lens`: how much wider the
/// hands are drawn than the world behind them.
pub(super) fn shaft(w: Weapon, ms: u32, back: bool, pitch: f32, lens: f32) -> (V, V) {
    let keys = match (w == Weapon::Lance, back) {
        (false, false) => &FORE,
        (false, true) => &BACK,
        (true, false) => &LANCE_FORE,
        (true, true) => &LANCE_BACK,
    };
    let ms = if ms >= 650 { 0. } else { ms as f32 };
    let [_, mut turn, mut lift, x, right, z] = spline(keys, ms);
    let grip = [x, -right, z];
    let hits = ease((ms - 80.) / 30.).min(ease((315. - ms) / 65.));
    if hits > 0. {
        let [fx, fy, fz] = contact(w, ms, back, pitch);
        let ray = [fx, fy / lens, fz / lens];
        let ray = scale(ray, 1. / dot(ray, ray).sqrt());
        let len = (swing::reach(w) - 14.) * size(w);
        let s = dot(ray, grip);
        let far = s + (s * s - dot(grip, grip) + len * len).max(0.).sqrt();
        let [dx, dy, dz] = sub(scale(ray, far), grip);
        let goal = (-dy).atan2(dx).to_degrees();
        turn += ((goal - turn + 180.).rem_euclid(360.) - 180.) * hits;
        lift += (dz.atan2(dx.hypot(dy)).to_degrees() - lift) * hits;
    }
    (grip, direction(turn, lift))
}

/// Your left hand from the press of a toss on: ms, where the middle of a ball
/// in it is from the eye (forward, left, up), degrees the fingers point up,
/// and how far the hand is open. It dips, throws with a turn of the wrist,
/// goes on up after the ball, then down to the hip and back with the next.
const TOSS: Keys = [
    [0., 18.5, 9.3, -7.4, 0., 0.],
    [45., 18.2, 9.1, -9.1, -8., 0.],
    [85., 19., 8.3, -8.3, -3., 0.05],
    [115., 20., 7.5, -6.1, 8., 0.3],
    [140., 20.6, 7.1, -4.5, 17., 0.7],
    [180., 20.8, 6.9, -3.6, 21., 0.95],
    [240., 20., 7.5, -5.2, 12., 0.85],
    [335., 16., 9.8, -14., -8., 0.55],
    [425., 12., 12., -23.6, -16., 0.3],
    [500., 12., 12.3, -24., -12., 0.1],
    [680., 16.6, 11., -11.4, -3., 0.],
    [840., 18.5, 9.3, -7.4, 0., 0.],
];
/// The ball leaves it.
const LEAVE: u32 = 125;
/// A ball thrown up loses the speed of the hand in about this many ms.
const SLOW: f32 = 55.;
/// The next one is in it.
const NEXT: u32 = 440;

fn lob(toss: u32) -> Key {
    spline(&TOSS, if toss >= 840 { 0. } else { toss as f32 })
}
/// The ball in that hand, or where it would be.
fn offhand(toss: u32, took: u32) -> V {
    let [_, x, y, z, ..] = lob(toss);
    let hand = [x, y, z];
    // A scoop: down under the middle, out to the left, a little over and back.
    let t = took as f32;
    if took < 200 {
        return along(hand, [-5., -7.5, -11.4], ease(t / 200.));
    }
    if took >= 640 {
        return hand;
    }
    let u = (t - 200.) / 440.;
    let k = 1. - (1. - u) * (1. - u);
    let way = add(
        scale([13.5, 2., -18.3], (1. - k) * (1. - k)),
        scale([23.5, 17., -11.3], 2. * k * (1. - k)),
    );
    let lift = 3. * (PI * ((u - 0.3) / 0.7).clamp(0., 1.)).sin();
    along(along(way, hand, k * k), Z, lift)
}
/// The ball in that hand, or on its way up from it: first as it was thrown,
/// then on the path that the match has for it.
pub(super) fn toss_position(toss: u32) -> V {
    if toss <= LEAVE {
        return offhand(toss, u32::MAX);
    }
    let [a, b] = [LEAVE - 12, LEAVE].map(|ms| offhand(ms, u32::MAX));
    let since = (toss - LEAVE) as f32;
    // It goes on as the hand sent it, and slows down.
    let thrown = along(b, sub(b, a), SLOW / 12. * (1. - (-since / SLOW).exp()));
    let t = toss as f32 * 0.001;
    let height = 250. * t - 450. * t * t;
    let arc = [31., 1.8, (height * 0.47 - 1.5).clamp(-15., 15.)];
    mix(thrown, arc, ease(since / 190.))
}
/// The hand under a ball there: the palm up and a little to you, the fingers
/// away from you and in front of you. `up`: degrees they point up.
fn under(ball: V, up: f32, size: f32) -> rig::Glove {
    let (s, c) = (up + 4.).to_radians().sin_cos();
    let tip = |[x, y, z]: V| [c * x - s * z, y, s * x + c * z];
    let fingers = tip([0.84, -0.54, 0.]);
    let face = tip([-0.35, -0.22, 0.93]);
    let g = props::open(ball, fingers, face, 1.);
    let down = sub(ball, props::seat(&g, 1., ARMS, 3.78 * size));
    rig::Glove {
        palm: add(ball, down),
        ..g
    }
}
/// As large on the screen in the hand as where you meet it.
pub(super) fn ball_size([x, _, _]: V) -> f32 {
    (x / 31.).clamp(0.55, 1.)
}

impl Art<'_> {
    pub(super) fn view(&mut self, r: &Rider, snap: &Snapshot, m: &mut Member, paint: [u32; 2]) {
        let now = snap.now_ms;
        let dt = m.clock(self.time);
        let lance = r.weapon == Weapon::Lance;
        let scale_by = size(r.weapon);
        let ms = age(now, r.swing_ms).min(650);
        let back = r.swing_side == 2;
        let pitch = (r.pitch + 180.).rem_euclid(360.) - 180.;
        let lens = self.camera.lens;
        let (mut grip, mut axis) = shaft(r.weapon, ms, back, pitch, lens);
        // A swing owns the barrel. The bounce and the lag sit the drive out.
        let free = swing::freedom(ms);
        let t = self.time;
        let speed = r.vel[0].hypot(r.vel[1]).min(320.) / 320.;
        m.pace = (m.pace + dt * speed / 0.9).fract();
        let footing = f32::from(r.ground);
        m.footing += (footing - m.footing).clamp(-8. * dt, 8. * dt);
        let lift = 0.65 * speed * m.footing * free;
        let (s, _) = (TAU * m.pace).sin_cos();
        let bounce = [
            0.,
            -lift * s,
            lift * ((2. * TAU * m.pace).cos() - 1.) + 0.22 * (t * 2.1).sin() * free,
        ];
        let lag = scale(m.sway(dt, r, axis, true), free);
        let knock = 1. - ease(age(now, r.hit_ms) as f32 / 140.);
        let low = ease(r.dizzy_until.saturating_sub(now) as f32 / 320.);
        let took = age(now, r.pickup_ms);
        let stock = snap.mode == Mode::Battle && r.balls > 0 && !lance;
        let toss = age(now, r.toss_ms);
        let action = swing::action(ms);
        // A new weapon comes up from the floor in both hands.
        let scoop = if stock {
            0.3
        } else {
            ease(took as f32 / 200.) * ease((640. - took as f32) / 440.)
        } * f32::from(took < 640)
            * (1. - action);
        let sway = [4. * lag[0], 7. * lag[1], 7. * lag[2]];
        let common = add(bounce, [0., 0., -17. * low]);
        grip = add(add(grip, common), sway);
        grip = add(grip, [-2. * knock, 0., 1.1 * knock]);
        grip = along(grip, [-4., 2., -9.], scoop);
        axis = add(axis, lag);
        axis = scale(axis, 1. / dot(axis, axis).max(0.01).sqrt());
        // Both fists on the shaft, the right one above the left one; or the
        // left one under a ball, and its way from one to the other.
        let goal = f32::from(stock || toss < 400);
        m.ball += (goal - m.ball).clamp(-5. * dt, 5. * dt);
        if m.fresh {
            m.ball = goal;
            m.footing = footing;
        }
        let [up, down] = if lance { [1.6, -3.6] } else { [2.4, -2.4] };
        let right = rig::Glove {
            palm: along(grip, axis, up),
            along: axis,
            back: sub([-0.35, -0.45, -1.], scale(axis, 0.3)),
        };
        let mut left = rig::Glove {
            palm: along(grip, axis, down),
            along: axis,
            back: sub([-0.4, 0.3, -1.], scale(axis, 0.2)),
        };
        // Once you swing the ball goes in the pocket and the bat gets both.
        let held = ease(m.ball) * (1. - swing::both(ms));
        if held > 0. {
            let at = add(add(offhand(toss, took), common), sway);
            let hand = under(at, lob(toss)[4], ball_size(at));
            left = rig::Glove {
                palm: mix(left.palm, hand.palm, held),
                along: mix(left.along, hand.along, held),
                back: mix(left.back, hand.back, held),
            };
        }
        let pose = rig::view_arms([left, right], ARMS);
        self.batch.hands(pose, paint, ARMS);
        let girth = [1.6, 1.5][usize::from(!lance)] * scale_by;
        self.fist(&right, girth, -1., ARMS);
        if held < 0.5 {
            self.fist(&left, girth, 1., ARMS);
        } else {
            let open = lob(toss)[5];
            self.cup(&left, 1., ARMS, 3.78 * ball_size(left.palm), [0.84, open]);
        }
        self.weapon(r.weapon, grip, axis, scale_by, paint, true);
        let carrying = stock
            && low == 0.
            && toss >= NEXT
            && !snap
                .objects
                .iter()
                .any(|o| o.state == Flight::Toss && o.owner == r.id);
        // The first ball only shows once the hand has reached it.
        if carrying && held > 0.5 && (r.balls > 1 || took >= 200) {
            let size = ball_size(left.palm);
            let p = props::seat(&left, 1., ARMS, 3.78 * size);
            let size = size * ease(4. * held - 2.);
            self.ball(p, r.fires > 0, self.time * 0.65, size);
            if r.fires > 0 {
                self.burning(p, [0.; 3], 1., size * 0.8);
            }
        }
        // The barrel's path: a crossing is only a few pictures long.
        if (110..=330).contains(&ms) {
            let len = (swing::reach(r.weapon) - 14.) * scale_by;
            let fade = ease((400. - ms as f32) / 80.);
            let point = |ago: u32| {
                let (g, a) = shaft(r.weapon, ms - ago, back, pitch, lens);
                let g = add(g, sub(grip, shaft(r.weapon, ms, back, pitch, lens).0));
                [0.45, 1.].map(|k| self.camera.held(along(g, a, k * len)))
            };
            for i in 0..8 {
                let [a, b] = point(8 * i);
                let [d, c] = point(8 * i + 8);
                let k = |i: u32| 0.55 * fade * (1. - i as f32 / 8.);
                self.crew.ribbons.push(crew::Ribbon {
                    quad: [a, b, c, d],
                    alpha: [k(i), k(i + 1)],
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_barrel_crosses_the_picture_and_lands_on_what_it_hits() {
        for w in [Weapon::Bat, Weapon::Stick, Weapon::Lance] {
            for back in [false, true] {
                let side = if back { -1. } else { 1. };
                let end = |ms, pitch| {
                    let (g, a) = shaft(w, ms, back, pitch, 1.02);
                    along(g, a, (swing::reach(w) - 14.) * size(w))
                };
                for pitch in [-40., 0., 40.] {
                    // Right to left for a left click, through the middle.
                    assert!(end(118, pitch)[1] * side < -12.);
                    assert!(end(242, pitch)[1] * side > 12.);
                    for ms in (112..250).step_by(6) {
                        let [x, y, z] = end(ms, pitch);
                        let [u, v, h] = contact(w, ms as f32, back, pitch);
                        assert!((y / x - v / u / 1.02).abs() < 0.02 || u < 8., "{w:?} {ms}");
                        assert!((z / x - h / u / 1.02).abs() < 0.02 || u < 8., "{w:?} {ms}");
                    }
                }
                // No jump anywhere, and back where it began.
                let mut last = end(0, 0.);
                for ms in 1..=660 {
                    let next = end(ms, 0.);
                    let d = sub(next, last);
                    assert!(dot(d, d).sqrt() < 4.5, "{w:?} {back} {ms} {d:?}");
                    last = next;
                }
            }
        }
    }
}

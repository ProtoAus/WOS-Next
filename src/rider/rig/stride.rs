// SPDX-License-Identifier: GPL-2.0-or-later
//! Live, distance-driven gait adapted from WOS cl_stride.qc / cl_quakeplayer.qc.
//! Plants and filtered travel stay in the world. Only the final IK targets
//! are in the rider's look frame; the orbit camera never steers the body.
use super::*;
use std::f32::consts::{PI, TAU};

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn delta(from: f32, to: f32) -> f32 {
    (to - from + 180.).rem_euclid(360.) - 180.
}
fn lerp(a: V, b: V, f: f32) -> V {
    add(a, scale(sub(b, a), f))
}

/// Faster over a floor than anybody runs: the boots stop stepping and slide.
pub const SLIDE: f32 = 430.;
/// Slow enough again to get back to running.
pub const RUN: f32 = 320.;
/// How far a slider's hips are turned out of the way they go.
const SIDE_ON: f32 = 62.;
/// How far apart their knees go, as contact::legs() counts it.
pub(super) const SPREAD: f32 = 1.2;

#[derive(Default)]
pub struct Stride {
    last: Option<(f32, V)>,
    heading: f32,
    pivot: Option<Pivot>,
    speed: f32,
    drive: V,
    travel: V,
    commitment: f32,
    phase: f32,
    plants: [Option<(f32, V)>; 2],
    /// Past SLIDE and not below RUN since.
    sliding: bool,
    /// 0 running, 1 sliding.
    slide: f32,
    /// The boot in front in a slide: 1 the left one, -1 the right one.
    front: f32,
    /// On its way to `front`, while the boots change places.
    lead: f32,
    /// The way they go, in the air too.
    course: V,
}
struct Pivot {
    start: f32,
    span: f32,
    progress: f32,
}

fn cycle(speed: f32, low: f32, across: f32) -> (f32, f32, f32) {
    let run = ease((speed - 85.) / 160.);
    let length = 56. + 48. * run + 44. * sprint(speed);
    let duty = (19. + 2. * run) / length;
    let length = length * (1. - 0.39 * low) * (1. - 0.17 * across.abs());
    (run, length, duty)
}

/// From a run to as fast as legs go: longer steps, and more of them.
fn sprint(speed: f32) -> f32 {
    ease((speed - 270.) / 260.)
}

fn crouch(p: &Pose) -> f32 {
    ((31.8 - p[0].p[2]) / 15.4).clamp(0., 1.)
}

/// Sample steady motion without accumulating any history in the viewer.
pub fn preview(p: &mut Pose, t: f32, speed: f32, sideways: bool, carry: bool) {
    let heading: f32 = if sideways { 17. } else { 0. };
    let across = if sideways {
        heading.to_radians().cos()
    } else {
        0.
    };
    let (_, length, _) = cycle(speed, crouch(p), across);
    let mut stride = Stride {
        last: Some((t, [0.; 3])),
        travel: if sideways { Y } else { X },
        speed,
        heading,
        commitment: 1.,
        phase: (t * speed / length).rem_euclid(1.),
        ..Default::default()
    };
    stride.step(p, [0.; 3], 0., true, t, carry);
}

impl Stride {
    // Return each boot's heading relative to the pelvis, and its lift.
    fn steer(&mut self, yaw: f32, dt: f32, low: f32, grounded: bool) -> [(f32, f32); 2] {
        let gap = delta(self.heading, yaw);
        let k = ease(self.slide);
        if !grounded || self.speed > 8. || k > 0. {
            self.pivot = None;
            let (s, c) = yaw.to_radians().sin_cos();
            let [x, y, _] = self.travel;
            let (f, l) = (c * x + s * y, c * y - s * x);
            // Fold the back half into a backpedal, not a 180-degree turn.
            let goal = 70. * l * f + 17. * l * ease((l.abs() - 0.72) / 0.28);
            let speed = if grounded {
                ease((self.speed - 8.) / 36.)
            } else {
                1.
            };
            let target = if grounded { yaw + goal } else { yaw };
            let target = target + delta(target, yaw + self.side_on(yaw)) * k;
            let speed = speed.max(k);
            // Hips that come round in a slide take their time.
            let most = 480. * dt / k.max(0.01);
            let by = delta(self.heading, target) * (1. - (-14. * speed * dt).exp());
            self.heading += by.clamp(-most, most);
            return [(0., 0.); 2];
        }
        if self.pivot.is_none() && gap.abs() > 52. {
            self.pivot = Some(Pivot {
                start: self.heading,
                span: gap.clamp(-84., 84.),
                progress: 0.,
            });
        }
        let Some(p) = &mut self.pivot else {
            return [(0., 0.); 2];
        };
        // Retarget only the leading foot while it is still in the air. The
        // other foot stays fixed, even if the mouse keeps moving.
        if p.progress < 0.5 {
            let sign = p.span.signum();
            p.span = sign * (sign * delta(p.start, yaw)).clamp(p.span.abs(), 84.);
        }
        let duration = (0.36 + 0.07 * low) / (1. + ease((gap.abs() - 70.) / 65.));
        p.progress += dt / duration;
        // On an instant flick the whole stance must catch up too. Advance
        // the pivot origin with it so it can't snap back on the next tick.
        let lead = ease(2. * p.progress);
        let follow = ease(2. * p.progress - 1.);
        self.heading = p.start + p.span * 0.5 * (lead + follow);
        let lag = delta(self.heading, yaw);
        p.start += lag - lag.clamp(-86., 86.);
        let open = 0.5 * p.span.abs() * (lead - follow);
        let lift = |t: f32| 4. * t * (1. - t);
        let (l, r) = if p.span > 0. {
            (lead, follow)
        } else {
            (follow, lead)
        };
        if p.progress >= 1. {
            self.pivot = None;
        }
        [(open, lift(l)), (-open, lift(r))]
    }

    /// 0 running, 1 sliding.
    pub fn slide(&self) -> f32 {
        ease(self.slide)
    }
    /// Left 0, right 1.
    pub fn front(&self) -> usize {
        usize::from(self.front < 0.)
    }
    /// Where a slider's hips face, from where they look.
    fn side_on(&self, yaw: f32) -> f32 {
        let way = self.course[1].atan2(self.course[0]).to_degrees();
        delta(yaw, way - SIDE_ON * self.lead()).clamp(-78., 78.)
    }
    fn lead(&self) -> f32 {
        self.lead * (1.5 - 0.5 * self.lead * self.lead)
    }
    fn skate(&mut self, moved: V, yaw: f32, grounded: bool, dt: f32) {
        let distance = dot(moved, moved).sqrt();
        if dt <= 0. {
            return;
        }
        let rate = distance / dt;
        if rate > 60. {
            let way = scale(moved, distance.recip());
            // In the air nobody sees it turn.
            let follow = if self.slide == 0. || dot(self.course, way) < -0.9 {
                1.
            } else {
                1. - (-14. * dt).exp()
            };
            let mean = lerp(self.course, way, follow);
            self.course = scale(mean, dot(mean, mean).max(1e-6).sqrt().recip());
        }
        self.sliding = grounded && rate > if self.sliding { RUN } else { SLIDE };
        let way = self.course[1].atan2(self.course[0]).to_degrees();
        let [left, right] = [1., -1.].map(|f| delta(yaw, way - SIDE_ON * f).abs());
        if self.sliding && self.slide == 0. {
            // The left side leads, as with a bat; the right one if that
            // would turn their back on where they look.
            self.front = if left <= right + 30. { 1. } else { -1. };
            self.lead = self.front;
        } else if self.lead == self.front {
            // They turned too far for it: the other boot goes in front.
            let [this, other] = if self.front > 0. {
                [left, right]
            } else {
                [right, left]
            };
            if this > 105. && other < this - 30. {
                self.front = -self.front;
            }
        }
        self.lead += (self.front - self.lead).clamp(-dt / 0.14, dt / 0.14);
        let step = if self.sliding { dt / 0.18 } else { -dt / 0.32 };
        self.slide = (self.slide + step).clamp(0., 1.);
    }

    fn advance(&mut self, feet: V, yaw: f32, grounded: bool, t: f32) -> (f32, V) {
        let mut dt = 0.;
        let mut moved = [0.; 3];
        if let Some((last, origin)) = self.last
            && (0.0..0.24).contains(&(t - last))
            && (feet[0] - origin[0]).hypot(feet[1] - origin[1]) < 128f32.max(4500. * (t - last))
        {
            dt = t - last;
            let delta = [feet[0] - origin[0], feet[1] - origin[1], 0.];
            let distance = dot(delta, delta).sqrt();
            moved = delta;
            self.skate(delta, yaw, grounded, dt);
            if dt > 0. {
                let filter = 1. - (-16. * dt).exp();
                let speed = if grounded {
                    (distance / dt).min(560.)
                } else {
                    0.
                };
                self.speed += (speed - self.speed) * filter;
                let drive = if grounded && distance > 0.0001 {
                    scale(delta, distance.recip())
                } else {
                    [0.; 3]
                };
                self.drive = lerp(self.drive, drive, filter);
                self.travel = lerp(self.travel, self.drive, 1. - (-23. * dt).exp());
                let strength = (dot(self.travel, self.travel).sqrt() * 1.15).min(1.);
                self.commitment += (strength - self.commitment) * (1. - (-13. * dt).exp());
            }
        } else {
            *self = Self {
                heading: yaw,
                ..Self::default()
            };
        }
        self.last = Some((t, feet));
        (dt, moved)
    }

    /// Start from the breathing idle / crouch blend, not a forward or a
    /// sideways clip. One step phase drives both axes, including reversals.
    pub fn step(&mut self, p: &mut Pose, feet: V, yaw: f32, grounded: bool, t: f32, carry: bool) {
        let (dt, moved) = self.advance(feet, yaw, grounded, t);
        let distance = dot(moved, moved).sqrt();
        let low = crouch(p);
        let steps = self.steer(yaw, dt, low, grounded);
        // Don't wind up the spine or reverse the chest abruptly on a flick.
        let twist = delta(yaw, self.heading).clamp(-86., 86.);
        self.heading = twist + yaw;
        let belt = Joint::new(turn(Z, twist.to_radians()), [0.; 3]);
        let (s, c) = self.heading.to_radians().sin_cos();
        let forward = [c, s, 0.];
        let left = [-s, c, 0.];
        let along = dot(self.travel, forward);
        let across = dot(self.travel, left);
        let slide = self.slide();
        let walk = ease((self.speed - 2.) / (86. - 42. * low)) * (0.35 + 0.65 * self.commitment);
        let walk = walk * (1. - slide);
        let (run, cycle, duty) = cycle(self.speed, low, across);
        let most = (3.3 + 0.6 * sprint(self.speed)) * dt;
        // Legs that cannot keep up step on as if they could: what is too
        // much takes the boots along, or they would trail behind the body.
        let extra = scale(moved, 1. - most / (distance / cycle).max(most).max(1e-6));
        for (_, plant) in self.plants.iter_mut().flatten() {
            *plant = add(*plant, extra);
        }
        if grounded {
            self.phase =
                (self.phase + (distance / cycle).min(most) * (0.5 + 0.5 * self.commitment)).fract();
        }
        let width =
            5. + low + walk * (1.25 + (across.abs() * duty * cycle * 0.5 - 2.).clamp(0., 3.));
        // Shorten stance rather than scissoring the feet during a sidestep.
        let duty = duty.min((width - 3.4) * 2. / (across.abs() * cycle).max(1.));
        // Side-on to the way they go, the weight behind: one leg out in front
        // and the other bent under them. Ducked, sat on that one.
        let (ahead, aside) = (dot(self.course, forward), dot(self.course, left));
        let way = [ahead, aside, 0.];
        // Around this the front of whatever stands on the floor comes up.
        let edge = [aside, -ahead, 0.];
        for (i, (boot, side)) in [(3, 1.), (6, -1.)].into_iter().enumerate() {
            let phase = (self.phase + i as f32 * 0.5).fract();
            let rest = add(feet, scale(left, side * width));
            let plant = match self.plants[i] {
                Some((previous, plant)) if grounded && walk > 0. && phase >= previous => plant,
                _ => add(rest, scale(self.travel, cycle * (0.5 * duty - phase))),
            };
            self.plants[i] = (grounded && walk > 0.).then_some((phase, plant));
            let u = ((phase - duty) / (1. - duty)).max(0.);
            // The swing catches up to a moving target, not a second plant.
            let pass = ease(u) + 3. * u * (1. - u) * (u - ease(u));
            let next = add(rest, scale(self.travel, cycle * (0.5 * duty + 1. - phase)));
            let stride = scale(sub(lerp(plant, next, pass), rest), walk);
            let arc = (PI * u).sin() * walk;
            let (open, raise) = steps[i];
            let x = dot(stride, forward).clamp(-17., 17.);
            let y = (width + side * dot(stride, left) + 1.4 * (raise + arc)).clamp(3.4, 19.);
            let lift = arc * (5.4 - 2.5 * low) * (1.18 - 0.36 * u) + raise * (3.8 - 1.6 * low);
            let toe = turn(Y, (18. - 31. * u).to_radians() * arc * along);
            let mut at = [x, side * y, 0.];
            let (mut toe, mut lift) = (toe, lift);
            if slide > 0. {
                let lead = self.lead();
                // 1 for the boot in front, 0 for the one behind.
                let front = 0.5 + 0.5 * side * lead;
                let passing = 1. - lead * lead;
                let pick = |back: f32, ahead: f32| back + (ahead - back) * front;
                let spot = scale(way, pick(-12. + 13. * low, 15.));
                // Wide enough not to walk a tightrope.
                let spot = add(spot, scale([-aside, ahead, 0.], 3.5 * side * lead.abs()));
                let wide = (2. + 4. * passing) * side * ahead.abs();
                let spot = add(spot, [2.5 * aside.abs(), wide, 0.]);
                // The toes in front point half the way they go.
                let out = pick(-0.15 * lead, 0.55 * aside);
                let dig = pick(0.16, 0.27);
                let flat = product(turn(edge, dig), turn(Z, out));
                at = lerp(at, spot, slide);
                toe = contact::towards(toe, flat, slide);
                // It steps there, and past the other one.
                if side == self.front {
                    lift += 14. * slide * (1. - slide) + 3. * passing * slide;
                }
            }
            at[2] = contact::sole(Joint::new(toe, [0.; 3])) + lift;
            let frame = Joint::new(turn(Z, (twist + open).to_radians()), [0.; 3]);
            p[boot] = frame.concat(Joint::new(toe, at));
        }
        let (swing, shift) = ((self.phase - duty * 0.5) * TAU).sin_cos();
        let shift = shift * walk + 1.35 * (steps[1].1 - steps[0].1);
        let swing = -swing * walk;
        p[0].p[1] += 0.9 * shift;
        p[0].p[2] -= (1.65 + 0.65 * run) * walk * (1. - low) + 0.55 * swing * swing;
        if slide > 0. {
            let back = scale(way, -3.5 - 5.5 * low);
            let seat = add(back, [-1.5, 0., 23. - 11.5 * low + 0.35 * (2.7 * t).sin()]);
            let pelvis = product(turn(edge, 0.12 * slide), p[0].q);
            p[0] = Joint::new(pelvis, lerp(p[0].pos(), seat, slide));
        }
        p[0] = belt.concat(p[0]);
        contact::legs(p, SPREAD * slide);

        // Shoulders follow just part of the belt, visor stays on target.
        let stride = swing * along;
        let chest = (twist * if carry { 0.32 } else { 0.58 }).clamp(-62., 62.) - 7. * stride;
        let tilt = product(
            turn(X, -0.035 * (shift + 2.5 * across * walk)),
            turn(Y, walk * along * (0.12 - 0.07 * low)),
        );
        // Back from the way they go, and bent over the knees.
        let (sin, cos) = (twist - chest).to_radians().sin_cos();
        let edge = [aside * cos + ahead * sin, aside * sin - ahead * cos, 0.];
        let tilt = product(
            product(
                turn(edge, (0.27 + 0.15 * low) * slide),
                turn(Y, 0.13 * (1. - low) * slide),
            ),
            tilt,
        );
        let neck = p[9].q;
        let at = p[0].transform([0., 0., 4.]);
        let rotate = product(turn(Z, chest.to_radians()), tilt);
        let offset = sub(at, Joint::new(rotate, [0.; 3]).rotate(p[7].pos()));
        let shoulder_frame = Joint::new(rotate, offset);
        for joint in &mut p[7..] {
            *joint = shoulder_frame.concat(*joint);
        }
        let at = p[9].pos();
        let counter = product(neck, p[9].inverse().q);
        contact::pivot(&mut p[9..11], counter, at);
        if !carry {
            let reach =
                4. * walk + (4.5 * across.abs() * walk - 6. * swing * across) * (1. - 0.55 * low);
            for (i, side) in [(11, 1.), (14, -1.)] {
                let wave = (32. - 13. * low) * side * stride;
                let arm = product(
                    turn(X, side * reach.to_radians()),
                    turn(Y, wave.to_radians()),
                );
                let shoulder = p[i].pos();
                contact::pivot(&mut p[i..i + 3], arm, shoulder);
                let elbow = p[i + 1].pos();
                let curl = (-24. * walk + 9. * stride * side) * (1. - low);
                contact::pivot(&mut p[i + 1..i + 3], turn(Y, curl.to_radians()), elbow);
            }
            if slide > 0. {
                self.balance(p, yaw, low, slide, t);
            }
        }
    }
}

impl Stride {
    /// Free arms in a slide: one points the way, the other one is up behind
    /// for balance, or down on the floor if they are that low.
    fn balance(&self, p: &mut Pose, yaw: f32, low: f32, slide: f32, t: f32) {
        let (s, c) = yaw.to_radians().sin_cos();
        let [x, y, _] = self.course;
        let way = [c * x + s * y, c * y - s * x, 0.];
        let sway = 0.08 * (2.7 * t).sin();
        let mix = |a: V, b: V| lerp(a, b, low);
        for (i, side) in [(11, 1.), (14, -1.)] {
            let out = scale(p[7].rotate(Y), side);
            let (upper, lower) = if side == self.front {
                let fore = scale(way, 0.5);
                (
                    add(add(fore, scale(out, 0.55)), [0., 0., -0.62 + sway]),
                    add(add(way, scale(out, 0.15)), [0., 0., -0.12 + sway]),
                )
            } else {
                let aft = scale(way, -0.55);
                let high = add(aft, scale(out, 0.6));
                (
                    add(high, mix([0., 0., -0.3 - sway], [0., 0., -0.7])),
                    add(high, mix([0.35, 0., 0.25 - sway], [0., 0., -1.])),
                )
            };
            for (j, dir) in [(i, upper), (i + 1, lower), (i + 2, lower)] {
                p[j].q = contact::towards(p[j].q, aim(dir), slide);
            }
            attach(p, i + 1, i, [0., 0., -11.]);
            attach(p, i + 2, i + 1, [0., 0., -11.]);
        }
    }
}
/// A link that hangs along -Z, turned the shortest way to point there.
fn aim(v: V) -> Q {
    let [x, y, z] = scale(v, dot(v, v).sqrt().recip());
    unit([y, -x, 0., 1. - z])
}

#[cfg(test)]
mod tests;

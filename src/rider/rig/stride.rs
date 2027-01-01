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
}
struct Pivot {
    start: f32,
    span: f32,
    progress: f32,
}

fn cycle(speed: f32, low: f32, across: f32) -> (f32, f32, f32) {
    let run = ease((speed - 85.) / 160.);
    let length = 56. + 48. * run;
    let duty = (19. + 2. * run) / length;
    let length = length * (1. - 0.39 * low) * (1. - 0.17 * across.abs());
    (run, length, duty)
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
        if !grounded || self.speed > 8. {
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
            self.heading += delta(self.heading, target) * (1. - (-14. * speed * dt).exp());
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

    fn advance(&mut self, feet: V, yaw: f32, grounded: bool, t: f32) -> (f32, f32) {
        let mut dt = 0.;
        let mut distance = 0.;
        if let Some((last, origin)) = self.last
            && (0.0..0.24).contains(&(t - last))
            && (feet[0] - origin[0]).hypot(feet[1] - origin[1]) < 128.
        {
            dt = t - last;
            let delta = [feet[0] - origin[0], feet[1] - origin[1], 0.];
            distance = dot(delta, delta).sqrt();
            if dt > 0. {
                let filter = 1. - (-16. * dt).exp();
                let speed = if grounded {
                    (distance / dt).min(420.)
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
        (dt, distance)
    }

    /// Start from the breathing idle / crouch blend, not a forward or a
    /// sideways clip. One step phase drives both axes, including reversals.
    pub fn step(&mut self, p: &mut Pose, feet: V, yaw: f32, grounded: bool, t: f32, carry: bool) {
        let (dt, distance) = self.advance(feet, yaw, grounded, t);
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
        let walk = ease((self.speed - 2.) / (86. - 42. * low)) * (0.35 + 0.65 * self.commitment);
        let (run, cycle, duty) = cycle(self.speed, low, across);
        if grounded {
            self.phase = (self.phase
                + (distance / cycle).min(3.3 * dt) * (0.5 + 0.5 * self.commitment))
                .fract();
        }
        let width =
            5. + low + walk * (1.25 + (across.abs() * duty * cycle * 0.5 - 2.).clamp(0., 3.));
        // Shorten stance rather than scissoring the feet during a sidestep.
        let duty = duty.min((width - 3.4) * 2. / (across.abs() * cycle).max(1.));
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
            let z = contact::sole(Joint::new(toe, [0.; 3])) + lift;
            let frame = Joint::new(turn(Z, (twist + open).to_radians()), [0.; 3]);
            p[boot] = frame.concat(Joint::new(toe, [x, side * y, z]));
        }
        let (swing, shift) = ((self.phase - duty * 0.5) * TAU).sin_cos();
        let shift = shift * walk + 1.35 * (steps[1].1 - steps[0].1);
        let swing = -swing * walk;
        p[0].p[1] += 0.9 * shift;
        p[0].p[2] -= (1.65 + 0.65 * run) * walk * (1. - low) + 0.55 * swing * swing;
        p[0] = belt.concat(p[0]);
        contact::legs(p, 0.);

        // Shoulders follow just part of the belt, visor stays on target.
        let stride = swing * along;
        let chest = (twist * if carry { 0.32 } else { 0.58 }).clamp(-62., 62.) - 7. * stride;
        let tilt = product(
            turn(X, -0.035 * (shift + 2.5 * across * walk)),
            turn(Y, walk * along * (0.12 - 0.07 * low)),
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
        }
    }
}

#[cfg(test)]
mod tests;

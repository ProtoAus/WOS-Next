// SPDX-License-Identifier: GPL-2.0-or-later
//! Contact signals for presentation only. Inputs and outputs are never fed
//! back to the mover. A ramp is identified by a supporting plane, not speed.
#[cfg(test)]
use super::rig;
use super::rig::{
    Pose,
    contact::{self, Contact, Plane},
};
use crate::scene::V;
use crate::{
    play::surf::Hulls,
    scene::{add, dot, scale},
};

const UP: V = [0., 0., 1.];
fn floor(z: f32) -> Plane {
    Plane {
        point: [0., 0., z],
        normal: UP,
    }
}

#[derive(Default, Clone, Copy)]
pub struct Guide {
    pub label: &'static str,
    pub skid: Option<super::Skid>,
    pub time: f32,
    pub feet: [Option<Plane>; 2],
}

/// The lab supplies analytic surfaces to the *same* solver. A whole flight,
/// including touchdown compression, fits in one loop and can be paused.
pub fn demonstrate(p: &mut Pose, surface: usize, t: f32, carry: bool, ducked: bool) -> Guide {
    let mut c = Contact {
        carry,
        upright: if ducked { 0. } else { 1. },
        ..Default::default()
    };
    let mut lift = 0.;
    let label = match surface {
        1 => {
            c.ground = 1.;
            c.feet = [Some(floor(7.)), Some(floor(-2.))];
            "Uneven steps"
        }
        2 | 3 => {
            let side = if surface == 2 { 1. } else { -1. };
            let angle = 1.02 + 0.09 * (t * 1.5).sin();
            c.ramp = 1.;
            c.side = side * 0.45;
            c.feet = [Some(Plane {
                point: [0.; 3],
                normal: [0., -side * angle.sin(), angle.cos()],
            }); 2];
            if side > 0. {
                "Left carve"
            } else {
                "Right carve"
            }
        }
        4 => {
            let u = (t / 2.45).fract() * 1.5;
            c.air = (u.min(1. - u) * 7.).clamp(0., 1.);
            c.ground = 1. - c.air;
            c.vertical = (0.5 - u) * 900.;
            // Show both strafe directions in a single, scrubbable jump.
            c.strafe = (std::f32::consts::TAU * u).sin();
            c.side = -c.strafe * 0.42;
            c.orbit = 4. * (1. - (std::f32::consts::TAU * u).cos());
            c.landing = if (1.0..1.32).contains(&u) {
                ((u - 1.) / 0.32 * std::f32::consts::PI).sin()
            } else {
                0.
            };
            lift = 32. * (u * (1. - u)).max(0.);
            if u < 0.36 {
                "Launch"
            } else if u < 0.65 {
                "Apex"
            } else if u < 1. {
                "Descent"
            } else {
                "Touchdown"
            }
        }
        _ => return Guide::default(),
    };
    let skid =
        contact::apply(p, &c).and_then(|marks| super::Skid::new(marks, [700., 0., 0.], 1., 0));
    for joint in p {
        joint.p[2] += lift;
    }
    Guide {
        label,
        skid,
        time: t,
        feet: c.feet,
    }
}

/// How fast a posture is changing. It gathers pace and settles again: nobody
/// snaps from one stance into the next.
#[derive(Default)]
struct Pace(f32);
impl Pace {
    /// `rate`: some four of its parts of a second until nearly there.
    fn step(&mut self, value: &mut f32, goal: f32, rate: f32, dt: f32) {
        if dt == 0. {
            (*value, self.0) = (goal, 0.);
            return;
        }
        let off = *value - goal;
        let gain = (self.0 + rate * off) * dt;
        let keep = (-rate * dt).exp();
        self.0 = (self.0 - rate * gain) * keep;
        let next = goal + (off + gain) * keep;
        // Never past it, however short the change before.
        *value = if (next - goal) * off < 0. { goal } else { next };
        if (*value - goal).abs() < 0.02 {
            (*value, self.0) = (goal, 0.);
        }
    }
}

#[derive(Default)]
pub struct Tracker {
    last: Option<f32>,
    /// Of air, ramp and upright.
    pace: [Pace; 3],
    next: f32,
    last_root: V,
    last_facing: (f32, f32),
    planes: [Option<Plane>; 2], // world-space samples, reprojected between probes
    state: Contact,
    stride: super::rig::stride::Stride,
    reverse: bool,
    leading: f32,
    airborne: f32,
    impact: f32,
    falling: f32,
}

fn sample_ground(surf: &Hulls, pose: &Pose, root: V, s: f32, c: f32) -> [Option<Plane>; 2] {
    // Two short boot casts at walking cadence. Standing on an edge can leave
    // one boot unsupported; never snap that one onto a different floor below.
    let mut planes = [3, 6].map(|i| {
        let [x, y, _] = pose[i].pos();
        let at = add(root, [c * x - s * y, s * x + c * y, 0.]);
        let (point, normal) =
            surf.visual_contact(add(at, [0., 0., 14.]), add(at, [0., 0., -42.]))?;
        if normal[2] < 0.12 {
            return None;
        }
        // The movement hull rests on the uphill corner, not on its origin.
        // Compare signed normal distance with the hull's horizontal support.
        let gap =
            dot(add(root, scale(point, -1.)), normal) - 16. * (normal[0].abs() + normal[1].abs());
        let walk = normal[2] >= 0.7;
        let reach = if walk { 10. } else { 5. };
        (gap.abs() <= reach).then_some(Plane { point, normal })
    });
    // A steep face may sit far below both boots in Z. A short hull sweep also
    // handles an edge under the player's heel, and pre-expanded legacy maps.
    if planes.iter().any(Option::is_none)
        && let Some((point, normal)) = surf.rider_support(root)
        && (normal[2] < 0.7 || planes.iter().all(Option::is_none))
    {
        // A steep ramp may fall outside one boot's vertical probe. Confirm
        // it with the wider cast, without replacing a valid independent hit.
        for plane in &mut planes {
            plane.get_or_insert(Plane { point, normal });
        }
    }
    planes
}

/// The local mover knows the exact bank and airborne bit. Room riders
/// infer both from their interpolated position and our map queries.
#[derive(Clone, Copy, Default)]
pub struct Footing {
    /// Right-positive local command. Ghosts have travel, not key data.
    pub strafe: Option<f32>,
    pub grounded: Option<bool>,
    /// In the look frame, from the feet.
    pub bank: Option<Plane>,
}
pub(super) struct Step {
    pub feet: V,
    pub yaw: (f32, f32),
    pub velocity: V,
    pub carry: bool,
    pub ducked: bool,
    pub footing: Footing,
}
impl Tracker {
    /// The hand that leans on a bank: 1 the left one, -1 the right one.
    #[cfg(feature = "rooms")]
    pub fn braced(&self) -> f32 {
        self.state.brace.unwrap_or(0.) * self.state.ramp
    }
    /// Too fast to run: 1 all the way down in a slide.
    #[cfg(feature = "rooms")]
    pub fn sliding(&self) -> f32 {
        self.stride.slide()
    }
    /// How much of the weight a floor carries.
    #[cfg(feature = "rooms")]
    pub fn planted(&self) -> f32 {
        self.state.ground
    }
    pub fn conform(
        &mut self,
        pose: &mut Pose,
        step: Step,
        t: f32,
        surf: Option<&Hulls>,
    ) -> Option<contact::Scrape> {
        let dt = self.last.map_or(0., |last| t - last);
        if !(0.0..0.24).contains(&dt) {
            *self = Self::default();
        }
        let first = self.last.is_none();
        self.last = Some(t);
        let (s, c) = step.yaw;
        let feet = step.feet;
        let footing = step.footing;
        let [x, y, vz] = step.velocity;
        let speed = x * x + y * y;
        let ground = footing.grounded.unwrap_or_else(|| {
            if first || surf.is_none() {
                speed < 345. * 345. && vz.abs() < 105.
            } else {
                self.state.ground > 0.5
            }
        });
        self.stride.step(
            pose,
            feet,
            s.atan2(c).to_degrees(),
            ground && footing.bank.is_none(),
            t,
            step.carry,
        );
        let moved = add(feet, scale(self.last_root, -1.));
        if footing.bank.is_some() || footing.grounded == Some(false) {
            self.next = t;
            self.planes = [None; 2];
        } else if first
            || t >= self.next
            || dot(moved, moved) > 36. * 36.
            || s * self.last_facing.0 + c * self.last_facing.1 < 0.985
        {
            self.last_facing = step.yaw;
            self.last_root = feet;
            self.planes = surf.map_or([None; 2], |h| sample_ground(h, pose, feet, s, c));
            let hz = if speed > 320. * 320. || vz.abs() > 80. {
                40.
            } else if speed > 1. {
                24.
            } else {
                8.
            };
            self.next = t + 1. / hz;
        }
        let local = |[x, y, z]: V| [c * x + s * y, c * y - s * x, z];
        let mut samples = self.planes.map(|p| {
            p.map(|p| Plane {
                point: local(add(p.point, scale(feet, -1.))),
                normal: local(p.normal),
            })
        });
        if let Some(bank) = footing.bank {
            samples = [Some(bank); 2];
            // A local plane is exact and already in the current look frame.
            // Smoothing it against last frame's yaw can push the free leg
            // into the bank. Blend the posture, not the mover's support.
            self.state.feet = samples;
        }
        let mut ramp = 0f32;
        let mut supported = false;
        for p in samples.iter().flatten() {
            // Same boundary as the mover. A shallow surfable bank must
            // reach a full plant too; the tracker handles the crossfade.
            if p.normal[2] < 0.70 {
                ramp = 1.;
            }
            // Ignore the brief overlap on takeoff. A ramp has its own normal
            // speed; ascending along it is not a jump.
            supported |= dot(local(step.velocity), p.normal) < 140.;
        }
        if footing.grounded.is_some() || surf.is_none() {
            supported = ground || footing.bank.is_some();
        }
        self.state.carry = step.carry;
        let goal = if step.ducked { 0. } else { 1. };
        let since = if first { 0. } else { dt };
        self.pace[2].step(&mut self.state.upright, goal, 14., since);
        self.state.slide = self.stride.slide();
        let Some(marks) = self.update(
            pose,
            samples,
            supported,
            ramp,
            [
                c * y - s * x,
                vz,
                footing
                    .strafe
                    .unwrap_or_else(|| (s * x - c * y) / speed.sqrt().max(160.)),
            ],
            if first { 0. } else { dt },
        ) else {
            return self.slid(pose, supported);
        };
        // The pose eases off a seam. Hot metal must not continue throwing
        // sparks into empty space while that visual blend completes.
        let on_face = |point| {
            samples.iter().flatten().any(|p| {
                p.normal[2] < 0.70
                    && dot(p.normal, marks.normal) > 0.97
                    && dot(p.normal, add(point, scale(p.point, -1.))).abs() < 1.25
            })
        };
        if !supported || !on_face(marks.boot) {
            return None;
        }
        Some(contact::Scrape {
            second_boot: marks.second_boot.filter(|&v| on_face(v)),
            hand: marks.hand.filter(|&v| on_face(v)),
            ..marks
        })
    }

    /// Where boots that slide over a floor touch it.
    fn slid(&self, pose: &Pose, supported: bool) -> Option<contact::Scrape> {
        let s = &self.state;
        if !supported || s.slide < 0.5 || s.ground < 0.5 {
            return None;
        }
        let front = self.stride.front();
        let normal = s.feet[front].map_or(UP, |f| f.normal);
        let sole = |i: usize| add(pose[[3, 6][i]].pos(), scale(normal, -4.));
        Some(contact::Scrape {
            slide: true,
            hand: None,
            boot: sole(1 - front),
            second_boot: Some(sole(front)),
            normal,
        })
    }

    fn update(
        &mut self,
        pose: &mut Pose,
        samples: [Option<Plane>; 2],
        supported: bool,
        ramp: f32,
        [side, vz, strafe]: V,
        dt: f32,
    ) -> Option<contact::Scrape> {
        let mix = if dt == 0. { 1. } else { 1. - (-16. * dt).exp() };
        let state = &mut self.state;
        if supported {
            if self.airborne > 0.075 && self.falling > 90. {
                self.impact = (self.falling / 490.).min(1.) * (1. - ramp);
            }
            self.falling = 0.;
            self.airborne = 0.;
            for (old, next) in state.feet.iter_mut().zip(samples) {
                *old = match (*old, next) {
                    (Some(a), Some(b)) => {
                        let lerp = |u, v| add(scale(u, 1. - mix), scale(v, mix));
                        let n = lerp(a.normal, b.normal);
                        let h = dot(a.normal, a.point) * (1. - mix) + dot(b.normal, b.point) * mix;
                        // Blending two contact points along the surface would
                        // introduce drift. Blend plane distance and normal.
                        Some(Plane {
                            point: scale(n, h / dot(n, n).max(0.05)),
                            normal: n,
                        })
                    }
                    (_, next) => next,
                };
            }
        } else {
            self.airborne += dt;
            self.falling = self.falling.max(-vz);
        }
        // A rider first seen mid-flight has no seam to debounce.
        let flight =
            if !supported && (dt == 0. || self.airborne >= 0.032 || vz > 140. || state.air > 0.9) {
                1.
            } else {
                0.
            };
        let bank = if supported { ramp } else { 0. };
        // Settle promptly even on short ramps instead of waiting for the
        // asymptotic tail. Entering from air must still respect its weight.
        self.pace[0].step(&mut state.air, flight, 20., dt);
        self.pace[1].step(&mut state.ramp, bank, 20., dt);
        if bank == 1. && state.ramp > 0.96 {
            state.ramp = 1.;
            if state.air < 0.04 {
                state.air = 0.;
            }
        }
        state.ramp = state.ramp.min(1. - state.air);
        if state.ramp == 0. {
            state.brace = None;
        } else if supported && ramp > 0. {
            // Keep the same hand through near head-on jitter. Transfer
            // the load only on a real side change.
            let lateral = -0.5 * samples.iter().flatten().map(|p| p.normal[1]).sum::<f32>();
            if state.brace.is_none() || lateral.abs() > 0.12 {
                self.leading = if lateral < 0. { -1. } else { 1. };
            }
            let hand = state.brace.get_or_insert(self.leading);
            *hand += (self.leading - *hand).clamp(-8. * dt, 8. * dt);
        }
        state.ground = 1. - state.air - state.ramp;
        state.vertical += (vz - state.vertical) * mix;
        state.side += (side / 550. - state.side) * mix;
        state.side = state.side.clamp(-1., 1.);
        if state.air + state.ramp > 0. {
            // Change angular speed, never phase, on A/D reversal. Ignore
            // stick noise at centre but keep a gentle orbit with no input.
            let input = strafe.clamp(-1., 1.);
            let follow = if dt == 0. {
                1.
            } else {
                1. - (-12.43 * dt).exp()
            };
            state.strafe += (input - state.strafe) * follow;
            if state.strafe.abs() > 0.07 {
                self.reverse = state.strafe < 0.;
            }
            let rate = 3.4 + 7.5 * state.strafe.abs();
            let angle = dt * if self.reverse { -rate } else { rate };
            state.orbit = (state.orbit + angle).rem_euclid(std::f32::consts::TAU);
        } else {
            state.strafe = 0.;
        }
        state.landing += (self.impact - state.landing) * mix;
        self.impact *= (-11. * dt).exp();
        if state.landing < 0.001 {
            state.landing = 0.;
        }
        contact::apply(pose, state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_covers_two_edges_and_a_whole_flight() {
        let pose = rig::sample([0.; 3]);
        let mut a = pose;
        let mut b = pose;
        demonstrate(&mut a, 2, 0., false, true);
        demonstrate(&mut b, 3, 0., false, true);
        assert!(a[3].p[2] > a[6].p[2] && b[6].p[2] > b[3].p[2]);
        let phases = [0.3, 0.85, 1.4, 1.79]
            .map(|t| demonstrate(&mut pose.clone(), 4, t, false, false).label);
        assert_eq!(phases, ["Launch", "Apex", "Descent", "Touchdown"]);
    }
    #[cfg(feature = "rooms")]
    #[test]
    fn a_short_bank_settles_then_releases() {
        let mut track = Tracker::default();
        let normal = [0., -0.8, 0.6];
        let bank = Plane {
            normal,
            point: [0., 16., 0.],
        };
        let pose = rig::sample([0.; 3]);
        let mut tick = |plane: Plane, ramp| {
            track.update(
                &mut pose.clone(),
                [Some(plane); 2],
                true,
                ramp,
                [0.; 3],
                1. / 120.,
            )
        };
        assert!(tick(floor(0.), 0.).is_none());
        assert!(tick(bank, 1.).is_none());
        for _ in 0..32 {
            tick(bank, 1.);
        }
        assert!(tick(bank, 1.).unwrap().hand.is_some());
        assert!(tick(floor(0.), 0.).is_none());
    }
    #[cfg(feature = "rooms")]
    #[test]
    fn first_seen_at_apex_does_not_dip_back_toward_the_floor() {
        let mut track = Tracker::default();
        for dt in [0., 0.008, 0.008, 0.008, 0.008] {
            let mut p = rig::sample([0.; 3]);
            track.update(&mut p, [None; 2], false, 0., [0.; 3], dt);
            assert_eq!(track.state.air, 1.);
        }
    }
    #[test]
    fn local_air_to_bank_eases_before_standing_and_ducking() {
        let mut track = Tracker::default();
        let face = Plane {
            normal: [0., -0.8, 0.6],
            point: [0., 10., -8.],
        };
        let mut last = 0.;
        for i in 0..=150 {
            let mut pose = rig::animate([7., 34., 0.], 0., 0., 0., false);
            track.conform(
                &mut pose,
                Step {
                    feet: [0.; 3],
                    yaw: (0., 1.),
                    velocity: [450., 0., 0.],
                    carry: false,
                    ducked: i >= 80,
                    footing: Footing {
                        strafe: None,
                        grounded: Some(false),
                        bank: (i > 0).then_some(face),
                    },
                },
                i as f32 / 120.,
                None,
            );
            if i == 0 {
                assert_eq!(track.state.air, 1.);
            }
            if i == 1 {
                assert!(track.state.air > 0.8 && track.state.ramp > 0. && track.state.ramp < 0.2);
            }
            if i == 79 {
                assert!(track.state.ramp > 0.99 && track.state.upright > 0.99);
            }
            if i == 80 {
                assert!(track.state.upright > 0.8 && track.state.upright < 1.);
            }
            if i > 0 {
                assert!(
                    (pose[10].p[2] - last).abs() < 5.,
                    "abrupt head change at {i}: {last} to {}",
                    pose[10].p[2]
                );
            }
            last = pose[10].p[2];
        }
        assert!(track.state.upright < 0.001);
    }

    #[test]
    fn turning_on_a_bank_only_marks_the_second_heel_when_ducked() {
        for side in [1., -1.] {
            let mut track = Tracker::default();
            for i in 0..=150 {
                // Turn on a stationary world plane. Its rider-space normal
                // rotates every frame and must not lag behind the mesh.
                let t = i as f32 / 120.;
                let (s, c) = (0.7 * (10. * t).sin()).sin_cos();
                let normal = [-s * side * 0.8, -c * side * 0.8, 0.6];
                let face = Plane {
                    normal,
                    point: scale(normal, -12.8),
                };
                let mut pose = rig::sample([0.; 3]);
                let ducked = (40..100).contains(&i);
                let marks = track
                    .conform(
                        &mut pose,
                        Step {
                            feet: [0.; 3],
                            yaw: (s, c),
                            velocity: [450., 0., 0.],
                            carry: false,
                            ducked,
                            footing: Footing {
                                strafe: None,
                                grounded: Some(false),
                                bank: Some(face),
                            },
                        },
                        t,
                        None,
                    )
                    .unwrap();
                let (loaded, free) = if side > 0. { (3, 6) } else { (6, 3) };
                let gap = |v| dot(v, normal) + 12.8;
                assert!(gap(marks.hand.unwrap()).abs() < 0.001);
                assert!((gap(pose[loaded].pos()) - 4.).abs() < 0.001);
                let clearance = gap(pose[free].pos()) - 4.;
                if !ducked {
                    // Standing up again begins gently.
                    assert!(clearance > 1. || (100..112).contains(&i), "{i} {clearance}");
                    assert!(marks.second_boot.is_none());
                } else if i >= 92 {
                    assert!(clearance.abs() < 0.001);
                    assert!(gap(marks.second_boot.unwrap()).abs() < 0.001);
                }
            }
        }
    }

    #[test]
    fn a_head_on_run_keeps_the_same_glove_and_boot_until_the_bank_changes() {
        for direction in [1., -1.] {
            let mut track = Tracker::default();
            for k in 0..72 {
                let y: f32 = if k >= 30 {
                    0.8
                } else if k % 2 != 0 {
                    0.025
                } else {
                    -0.025
                };
                let normal = [direction * (0.75 - y * y).sqrt(), y, 0.5];
                let plane = Plane {
                    point: scale(normal, -12.),
                    normal,
                };
                let mut pose = rig::sample([0.; 3]);
                let dt = if k == 0 { 0. } else { 1. / 120. };
                let marks = track.update(&mut pose, [Some(plane); 2], true, 1., [0.; 3], dt);
                if k < 30 || k > 60 {
                    let marks = marks.unwrap();
                    assert!(marks.hand.is_some(), "{direction}, {k}");
                    let loaded = if k < 30 { 3 } else { 6 };
                    let d = add(marks.boot, scale(pose[loaded].pos(), -1.));
                    assert!(dot(d, d) < 64.);
                }
            }
        }
    }

    #[test]
    fn balance_reverses_continuously_on_input_even_at_constant_velocity() {
        use std::f32::consts::{PI, TAU};
        let mut track = Tracker::default();
        let rest = rig::sample([0.; 3]);
        let mut previous = rest;
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        for i in 0..=192 {
            let mut pose = rest;
            let phase = track.state.orbit;
            let side = if i < 96 { -1. } else { 1. };
            track.conform(
                &mut pose,
                Step {
                    feet: [i as f32 * 2., 0., 50.],
                    yaw: (0., 1.),
                    velocity: [240., 0., 0.],
                    carry: false,
                    ducked: false,
                    footing: Footing {
                        strafe: Some(side),
                        grounded: Some(false),
                        bank: None,
                    },
                },
                i as f32 / 120.,
                None,
            );
            let angle = (track.state.orbit - phase + PI).rem_euclid(TAU) - PI;
            if i > 0 {
                assert!(angle.abs() < 0.092);
                if !(96..136).contains(&i) {
                    assert!(angle * side > 0.08);
                }
                for j in [13, 16] {
                    let d = add(pose[j].pos(), scale(previous[j].pos(), -1.));
                    assert!(dot(d, d) < 4., "wrist popped at {i}: {d:?}");
                }
            }
            if i < 96 {
                for axis in 0..3 {
                    min[axis] = min[axis].min(pose[13].p[axis]);
                    max[axis] = max[axis].max(pose[13].p[axis]);
                }
            }
            previous = pose;
        }
        // Fore/aft as well as up/down, not just a bank or a static spread.
        assert!(max[0] - min[0] > 6. && max[2] - min[2] > 4.);
    }

    #[test]
    fn no_launch_at_a_seam_and_one_compression_per_landing() {
        let mut track = Tracker::default();
        let mut tick = |ground: bool, v| {
            let mut p = rig::sample([0.; 3]);
            track.update(
                &mut p,
                [ground.then_some(floor(0.)); 2],
                ground,
                0.,
                [0., v, 0.],
                1. / 120.,
            );
            (track.state.air, track.state.landing)
        };
        for _ in 0..2 {
            assert_eq!(tick(false, 0.), (0., 0.));
        }
        assert_eq!(tick(true, 0.), (0., 0.));
        for _ in 0..80 {
            tick(false, -510.);
        }
        assert!(tick(false, -510.).0 > 0.99);
        for _ in 0..6 {
            tick(true, 0.);
        }
        assert!(tick(true, 0.).1 > 0.3);
        for _ in 0..150 {
            tick(true, 0.);
        }
        assert_eq!(tick(true, 0.), (0., 0.));
    }
}

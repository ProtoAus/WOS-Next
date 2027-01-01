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
            c.side = 0.42;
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

#[derive(Default)]
pub struct Tracker {
    last: Option<f32>,
    next: f32,
    last_root: V,
    last_facing: (f32, f32),
    planes: [Option<Plane>; 2], // world-space samples, reprojected between probes
    state: Contact,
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
pub(super) struct Step {
    pub feet: V,
    pub yaw: (f32, f32),
    pub velocity: V,
    pub carry: bool,
    pub ducked: bool,
    pub grounded: Option<bool>,
    pub bank: Option<Plane>,
}
impl Tracker {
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
        let [x, y, vz] = step.velocity;
        let speed = x * x + y * y;
        let moved = add(feet, scale(self.last_root, -1.));
        if step.bank.is_some() || step.grounded == Some(false) {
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
        if let Some(bank) = step.bank {
            samples = [Some(bank); 2];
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
        if let Some(grounded) = step.grounded {
            supported = grounded || step.bank.is_some();
        }
        self.state.carry = step.carry;
        let goal = if step.ducked { 0. } else { 1. };
        self.state.upright +=
            (goal - self.state.upright) * if first { 1. } else { 1. - (-21. * dt).exp() };
        if (goal - self.state.upright).abs() < 0.001 {
            self.state.upright = goal;
        }
        let marks = self.update(
            pose,
            samples,
            supported,
            ramp,
            [c * y - s * x, vz],
            if first { 0. } else { dt },
        )?;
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
            hand: marks.hand.filter(|&v| on_face(v)),
            ..marks
        })
    }

    fn update(
        &mut self,
        pose: &mut Pose,
        samples: [Option<Plane>; 2],
        supported: bool,
        ramp: f32,
        [side, vz]: [f32; 2],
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
        state.air += (flight - state.air) * mix;
        if state.air < 0.001 {
            state.air = 0.;
        }
        state.ramp += ((if supported { ramp } else { 0. }) - state.ramp) * mix;
        // Settle promptly even on short ramps instead of waiting for the
        // asymptotic tail. Entering from air must still respect its weight.
        if supported && ramp == 1. && state.ramp > 0.975 {
            state.ramp = 1.;
            if state.air < 0.025 {
                state.air = 0.;
            }
        } else if state.ramp < 0.001 {
            state.ramp = 0.;
        }
        state.ramp = state.ramp.min(1. - state.air);
        state.ground = 1. - state.air - state.ramp;
        state.vertical += (vz - state.vertical) * mix;
        state.side += (side / 550. - state.side) * mix;
        state.side = state.side.clamp(-1., 1.);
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
                [0., 0.],
                1. / 120.,
            )
        };
        assert!(tick(floor(0.), 0.).is_none());
        assert!(tick(bank, 1.).is_none());
        for _ in 0..26 {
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
            track.update(&mut p, [None; 2], false, 0., [0., 0.], dt);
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
                    grounded: Some(false),
                    bank: (i > 0).then_some(face),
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
    fn no_launch_at_a_seam_and_one_compression_per_landing() {
        let mut track = Tracker::default();
        let mut tick = |ground: bool, v| {
            let mut p = rig::sample([0.; 3]);
            track.update(
                &mut p,
                [ground.then_some(floor(0.)); 2],
                ground,
                0.,
                [0., v],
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

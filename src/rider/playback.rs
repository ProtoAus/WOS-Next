// SPDX-License-Identifier: GPL-2.0-or-later
//! Pose transitions are visual only. Separate clocks prevent refresh-rate
//! dependent strides, whole-room synchronized blinking, or blending over cuts.
use super::{
    Instance, cycle,
    gear::Palette,
    rig::{self, Pose},
};

fn smooth(t: f32) -> f32 {
    let x = t.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn shutter(elapsed: f32) -> f32 {
    1. - smooth(elapsed / 0.045) + smooth((elapsed - 0.110) / 0.055)
}
pub fn aperture(t: f32, id: u32) -> f32 {
    // Alternating complementary intervals in [5,7] keep this stateless.
    let noise = id.wrapping_mul(0x9e3779b9);
    let clock = (t + ((noise >> 16) as f32) * (12. / 65536.) + 0.65).rem_euclid(12.);
    let second = 5. + (noise & 65535) as f32 * (2. / 65536.);
    shutter(if clock < second {
        clock
    } else {
        clock - second
    })
}

pub fn preview_keys(stance: usize, t: f32) -> [f32; 3] {
    match stance {
        1 => cycle(1, t * 10.),
        2 => [7., 34., 0.12 * (1. + (t * 2.3).sin())],
        3 => [9., 9., 0.],
        4 => cycle(28, t * 6.5),
        5 => cycle(16, t * 9.),
        6 => cycle(10, t * 7.),
        7 => [8., 8., 0.],
        _ => [0.; 3],
    }
}
fn clip(k: f32) -> u8 {
    match k as u32 {
        1..=6 => 1,
        10..=15 => 10,
        16..=21 => 16,
        22..=27 => 22,
        28..=33 => 28,
        _ => k as u8,
    }
}
#[derive(Default)]
pub struct Motion {
    last: Option<(f32, u8)>,
    start: f32,
    from: Pose,
    pose: Pose,
    lean: f32,
}
impl Motion {
    pub fn evaluate(&mut self, keys: [f32; 3], t: f32, pitch: f32, lean: f32, gear: u8) -> Pose {
        let state = clip(keys[0]) | (gear & 1) << 7;
        let prev = self
            .last
            .filter(|(time, _)| (0.0..0.24).contains(&(t - *time)));
        if let Some((last, mode)) = prev {
            if mode != state {
                self.from = self.pose;
                self.start = t;
            }
            // A fast spring for directional changes, not an average of positions.
            self.lean += (lean - self.lean) * (1. - (-16. * (t - last)).exp());
        } else {
            self.lean = lean;
            self.start = t - 1.;
        }
        let goal = rig::animate(keys, t, pitch, self.lean, gear & 1 != 0);
        let u = (t - self.start) / 0.125;
        self.pose = if u < 1. {
            rig::blend(&self.from, &goal, smooth(u))
        } else {
            goal
        };
        self.last = Some((t, state));
        self.pose
    }
}

#[derive(Default)]
pub struct Studio {
    pub time: f32,
    last: Option<f32>,
    motion: Motion,
    crash: super::crash::PreviewCrash,
    replay: u32,
}
impl Studio {
    pub fn show(&mut self, input: Option<super::Request>) -> Option<super::Preview> {
        let Some(input) = input else {
            // A menu redraw (or opening Players) mustn't replay the last crash.
            self.last = None;
            self.crash = Default::default();
            return None;
        };
        let dt = self.last.map_or(0., |t| (input.now - t).clamp(0., 0.1));
        self.last = Some(input.now);
        let controls = input.controls;
        if !controls.paused {
            self.time += dt;
        } else {
            // Changing pose/gear while paused must display the new pose now.
            self.motion.last = None;
        }
        let t = self.time;
        let surface = if controls.lab { controls.surface } else { 0 };
        let keys = preview_keys(input.stance, t);
        let mut pose = self.motion.evaluate(
            keys,
            t,
            controls.pitch as f32,
            if input.stance == 2 {
                0.48 * (t * 1.7).sin()
            } else {
                0.
            },
            input.gear,
        );
        let mut sample = super::terrain::demonstrate(
            &mut pose,
            surface,
            t,
            input.gear & 1 != 0,
            matches!(input.stance, 3 | 6),
        );
        if !input.particles {
            sample.skid = None;
        }
        let mut light = aperture(t, 0);
        let mut cue = None;
        if controls.crash != self.replay {
            self.replay = controls.crash;
            cue = Some(self.crash.start(&pose, t, input.physics, input.breakage));
        }
        if !controls.lab {
            self.crash = Default::default();
        }
        let fallen = self.crash.apply(&mut pose, t, &mut light);
        let gear = if fallen { input.gear & 2 } else { input.gear };
        let w = input.rect[2];
        let (mut center, mut unit) = super::preview_frame(input.rect, gear, surface);
        let mut yaw = input.yaw;
        if fallen {
            sample = Default::default();
            // Follow the fallen body in the viewer only. Never move a live
            // collider or let the avatar spill onto the adjacent controls.
            let (s, c) = input.yaw.to_radians().sin_cos();
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for j in &pose {
                let y = s * j.p[0] + c * j.p[1];
                lo = lo.min(y);
                hi = hi.max(y);
            }
            let centre = (lo + hi) * 0.5;
            unit = unit.min(w / (hi - lo + 31.));
            for j in &mut pose {
                j.p[0] -= s * centre;
                j.p[1] -= c * centre;
            }
        }
        let palette = Palette::new(pose, gear);
        if !fallen && matches!(surface, 2 | 3) {
            // Look along the contacted arm from the outside of either bank.
            // Keep manual rotation relative to this angle. Reframe the camera,
            // not the joints: the grid, sparks and picking ray share its origin.
            yaw += if surface == 2 { -16. } else { 62. };
            let (s, c) = yaw.to_radians().sin_cos();
            let mut lo = f32::MAX;
            let mut hi = f32::MIN;
            let mut include = |[x, y, _]: [f32; 3], radius| {
                let u = s * x + c * y;
                lo = lo.min(u - radius);
                hi = hi.max(u + radius);
            };
            for j in pose {
                include(j.pos(), 9.);
            }
            if gear & 1 != 0 {
                include(palette.grip.transform(super::gear::TIP), 3.);
            }
            if gear & 2 != 0 {
                include(palette.pack.pos(), 11.);
            }
            unit = unit.min((w - 24.) / (hi - lo + 5.));
            center[0] += 0.5 * (lo + hi) * unit;
            center[1] -= 8.5 * unit;
        }
        let mut instance = Instance::preview(center, input.screen, yaw, unit, input.paint);
        instance.pose(0, gear);
        instance.light(1., if controls.closed { 0. } else { light });
        Some(super::Preview {
            instance,
            palette,
            center,
            gear,
            rect: input.rect,
            mode: controls.mode,
            lab: controls.lab,
            crash: self.crash.label(),
            flash: if input.particles {
                self.crash.flash(&pose, t)
            } else {
                None
            },
            cue,
            sample,
            unit,
            marks: 0,
        })
    }
}

#[cfg(feature = "rooms")]
#[derive(Default)]
pub struct PlayerMotion {
    identity: Option<(u32, u64)>,
    motion: Motion,
    sampled: f32,
    gear: u8,
    final_pose: Pose,
    terrain: super::terrain::Tracker,
    turn: super::stride::Turn,
    pub scrape: Option<rig::contact::Scrape>,
}
#[cfg(feature = "rooms")]
impl PlayerMotion {
    pub fn sample(
        &mut self,
        ghost: surf_rooms::Ghost,
        instance: Instance,
        t: f32,
        surf: Option<&crate::play::surf::Hulls>,
    ) -> Pose {
        let key = Some((ghost.id, ghost.segment));
        if self.identity != key {
            self.identity = key;
            self.motion.last = None;
            self.terrain = Default::default();
            self.turn = Default::default();
        } else if self.gear == ghost.gear && (0.0..1. / 144.).contains(&(t - self.sampled)) {
            return self.final_pose;
        }
        self.gear = ghost.gear;
        self.sampled = t;
        let [a, b, phase, s] = instance.motion;
        let lean = (instance.origin[3] * ghost.velocity[1] - s * ghost.velocity[0]) / 550.;
        self.final_pose = self.motion.evaluate(
            [a, b, phase],
            t + (ghost.id % 227) as f32 * 0.073,
            ghost.pose.pitch,
            lean.clamp(-1., 1.),
            ghost.gear,
        );
        self.turn.step(
            &mut self.final_pose,
            ghost.pose.yaw,
            ghost.velocity[0].hypot(ghost.velocity[1]) < 8. && ghost.velocity[2].abs() < 12.,
            t,
        );
        self.scrape = surf.and_then(|surf| {
            self.terrain.conform(
                &mut self.final_pose,
                super::terrain::Step {
                    feet: ghost.pose.feet,
                    velocity: ghost.velocity,
                    yaw: (s, instance.origin[3]),
                    ducked: ghost.pose.ducked,
                    carry: ghost.gear & 1 != 0,
                    grounded: None,
                    bank: None,
                },
                t,
                Some(surf),
            )
        });
        self.final_pose
    }
}

#[test]
fn blinks_close_completely_and_are_not_in_lockstep() {
    assert_eq!(shutter(0.), 1.);
    assert_eq!(shutter(0.08), 0.);
    assert!((shutter(0.165) - 1.).abs() < 0.001);
    for id in 0..32 {
        let samples = (0..12000)
            .map(|ms| aperture(ms as f32 / 1000., id))
            .collect::<Vec<_>>();
        assert!(samples.iter().all(|x| (0.0..=1.).contains(x)));
        assert!((128..=132).contains(&samples.iter().filter(|&&x| x == 0.).count()));
        assert!(
            samples
                .iter()
                .enumerate()
                .any(|(i, &x)| x == 0. && aperture(i as f32 / 1000., id + 1) == 1.)
        );
    }
}

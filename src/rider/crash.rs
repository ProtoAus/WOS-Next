// SPDX-License-Identifier: GPL-2.0-or-later
//! A short-lived cosmetic copy. Never touch the movement hull, prediction,
//! the player's camera or timer. No contact or solver work while inactive.
use super::{
    Instance,
    rig::{self, Joint, Pose},
};
use crate::{
    console::Console,
    play::Game,
    scene::{V, add, dot, scale},
};

#[derive(Default)]
pub struct PreviewCrash {
    active: Option<Box<Fall>>,
}
struct Fall {
    start: f32,
    pose: Pose,
    #[cfg(feature = "box3d")]
    solver: Option<super::doll::Doll>,
    #[cfg(feature = "box3d")]
    frame: u32,
}
impl Fall {
    fn new(
        pose: &Pose,
        t: f32,
        physics: bool,
        velocity: V,
        floor: f32,
        wall: Option<(V, V)>,
    ) -> Self {
        #[cfg(not(feature = "box3d"))]
        let _ = (physics, velocity, floor, wall);
        Self {
            start: t,
            pose: *pose,
            #[cfg(feature = "box3d")]
            solver: physics
                .then(|| super::doll::Doll::new(pose, velocity, floor, wall))
                .flatten(),
            #[cfg(feature = "box3d")]
            frame: 0,
        }
    }
    fn advance(&mut self, t: f32) -> (Pose, f32) {
        let age = (t - self.start).max(0.);
        let visor = if age < 0.18 && (age * 102.).cos() > 0. {
            1.
        } else {
            0.
        };
        #[cfg(feature = "box3d")]
        if let Some(solver) = self.solver.as_mut() {
            let goal = (age * 60.) as u32;
            for _ in 0..goal.saturating_sub(self.frame).min(2) {
                self.pose = solver.step();
            }
            self.frame = goal;
            return (self.pose, visor);
        }
        // Cheap fallback: tip backwards around the feet, settle with one
        // damped bounce. Rigid transformation preserves all animated offsets.
        let u = (age / 0.37).min(1.);
        let mut half = -std::f32::consts::FRAC_PI_4 * u * u;
        if age > 0.37 {
            let dt = age - 0.37;
            half += 0.16 * (-7. * dt).exp() * (dt * 21.).sin().abs();
        }
        let (s, c) = half.sin_cos();
        let root = Joint::new([0., s, 0., c], [26. * s * s, 0., 6.5 * u]);
        (self.pose.map(|j| root.concat(j)), visor)
    }
}
impl PreviewCrash {
    pub fn label(&self) -> Option<&'static str> {
        #[cfg(feature = "box3d")]
        if self
            .active
            .as_ref()
            .is_some_and(|fall| fall.solver.is_some())
        {
            return Some("Crash  /  Box3D");
        }
        self.active.as_ref().map(|_| "Crash  /  Light")
    }
    pub fn start(&mut self, pose: &Pose, t: f32, physics: bool) {
        self.active = None;
        self.active = Some(Box::new(Fall::new(
            pose,
            t,
            physics,
            [-18., 4., 12.],
            0.,
            None,
        )));
    }
    pub fn apply(&mut self, pose: &mut Pose, t: f32, light: &mut f32) -> bool {
        let Some(fall) = self.active.as_mut() else {
            return false;
        };
        if t - fall.start > 2.4 {
            self.active = None;
            return false;
        }
        (*pose, *light) = fall.advance(t);
        true
    }
}

#[derive(Default)]
pub struct Crashes {
    last_tick: u64,
    last_event: Option<f32>,
    wreck: Option<Box<Wreck>>,
}
struct Wreck {
    fall: Fall,
    base: Instance,
    impact: V,
    normal: V,
    cut: i32,
}
#[derive(Clone, Copy)]
pub struct Debris {
    pub instance: Instance,
    pub pose: Pose,
    pub impact: V,
    pub normal: V,
    pub age: f32,
}
fn abrupt(before: V, after: V) -> bool {
    let speed = dot(before, before);
    speed > 520. * 520.
        && dot(after, after) < speed * 0.32
        && before[0] * before[0] + before[1] * before[1] > 380. * 380.
}
impl Crashes {
    pub fn observe(&mut self, g: &Game, c: &Console, now: f32) {
        if self.last_tick == g.ticks {
            return;
        }
        let continuous = g.ticks == self.last_tick.saturating_add(1);
        self.last_tick = g.ticks;
        let (p, b) = (g.player, g.prev);
        if !continuous
            || !abrupt(b.vel, p.vel)
            || p.teleports != b.teleports
            || g.noclip
            || g.watching()
            || !c.on("rider_crash")
            || self.last_event.is_some_and(|t| now - t < 2.5)
        {
            return;
        }
        let delta = add(p.pos, scale(b.pos, -1.));
        if dot(delta, delta) > (dot(b.vel, b.vel) * g.cmd.dt * g.cmd.dt + 16.) * 2. {
            return;
        }
        let Some(map) = g.surf.as_ref() else { return };
        // Only a verified vertical obstruction in front of the old trajectory.
        // A high speed turn, landing or lost ramp contact isn't a crash.
        let at = add(p.pos, [0., 0., 26.]);
        let toward = scale(b.vel, 1. / dot(b.vel, b.vel).sqrt());
        let Some((impact, n)) = map.visual_contact(at, add(at, scale(toward, 36.))) else {
            return;
        };
        if n[2].abs() > 0.16 || dot(toward, n) > -0.65 {
            return;
        }
        let Some((floor, up)) = map.visual_contact(at, add(at, [0., 0., -152.])) else {
            return;
        };
        if up[2] < 0.98 {
            return;
        }
        let yaw = (-n[1]).atan2(-n[0]);
        let (s, co) = yaw.sin_cos();
        let local = |v: V| [co * v[0] + s * v[1], co * v[1] - s * v[0], v[2]];
        let pose = rig::animate(
            if p.ducked != 0 {
                [9., 9., 0.]
            } else {
                [7., 34., 0.25]
            },
            now,
            p.pitch,
            0.,
            false,
        );
        let wall = (local(add(impact, scale(p.pos, -1.))), local(n));
        let fall = Fall::new(
            &pose,
            now,
            c.num("rider_crash") == 2.,
            local(scale(b.vel, 0.16)),
            floor[2] - p.pos[2],
            Some(wall),
        );
        let base = Instance::new(p.pos, (s, co), [0.; 3], super::paint(c), 1.);
        self.last_event = Some(now);
        self.wreck = Some(Box::new(Wreck {
            fall,
            base,
            impact,
            normal: n,
            cut: p.teleports,
        }));
    }
    pub fn frame(&mut self, now: f32, g: &Game, c: &Console, eye: V) -> Option<Debris> {
        let wreck = self.wreck.as_mut()?;
        let age = now - wreck.fall.start;
        if !(0.0..2.0).contains(&age)
            || g.noclip
            || g.watching()
            || g.player.teleports != wreck.cut
            || !c.on("rider_crash")
        {
            self.wreck = None;
            return None;
        }
        let (pose, visor) = wreck.fall.advance(now);
        let [x, y, z, co] = wreck.base.origin;
        let s = wreck.base.motion[3];
        let [u, v, w] = pose[0].pos();
        let centre = [x + co * u - s * v, y + s * u + co * v, z + w];
        let d = add(centre, scale(eye, -1.));
        let fade = ((dot(d, d).sqrt() - 46.) / 64.).clamp(0., 1.) * ((2. - age) * 3.).min(1.);
        let mut instance = wreck.base;
        instance.light(fade, visor);
        Some(Debris {
            instance,
            pose,
            impact: wreck.impact,
            normal: wreck.normal,
            age,
        })
    }
}

#[test]
fn crashes_need_a_major_horizontal_loss_and_expire() {
    assert!(!abrupt([0., 0., -900.], [0.; 3]));
    assert!(!abrupt([700., 0., 0.], [0., 600., 0.]));
    assert!(abrupt([700., 0., 0.], [15., 0., 0.]));
    let mut state = PreviewCrash::default();
    let mut pose = rig::sample([0.; 3]);
    let mut light = 1.;
    state.start(&pose, 0., false);
    assert!(state.apply(&mut pose, 0.8, &mut light));
    assert!(pose[10].p[2] < 20. && light == 0.);
    assert!(!state.apply(&mut pose, 3., &mut light));
}

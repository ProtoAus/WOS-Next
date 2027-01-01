// SPDX-License-Identifier: GPL-2.0-or-later
//! A cosmetic copy. Never touch the movement hull, prediction, player view
//! angles or timer. No contact or solver work while inactive.
use super::{
    Instance,
    breakup::{Breaks, Flash},
    camera::ImpactView,
    oil::Spill,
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
#[derive(Default)]
struct Impact {
    velocity: V,
    floor: f32,
    wall: Option<(V, V)>,
    #[cfg(feature = "box3d")]
    mesh: Vec<[V; 3]>,
    breaks: Breaks,
}
struct Fall {
    start: f32,
    breaks: Breaks,
    pose: Pose,
    #[cfg(feature = "box3d")]
    solver: Option<super::doll::Doll>,
    #[cfg(feature = "box3d")]
    previous: Pose,
    #[cfg(feature = "box3d")]
    frame: u32,
}
impl Fall {
    fn new(pose: &Pose, t: f32, physics: bool, impact: Impact) -> Self {
        #[cfg(feature = "box3d")]
        let solver = if physics {
            let mut mesh = impact.mesh;
            super::doll::Doll::launch(
                pose,
                impact.velocity,
                impact.floor,
                impact.wall,
                &mut mesh,
                impact.breaks.mask(),
            )
        } else {
            None
        };
        #[cfg(feature = "box3d")]
        let full = solver.is_some();
        #[cfg(not(feature = "box3d"))]
        let full = {
            let _ = (physics, impact.velocity, impact.floor, impact.wall);
            false
        };
        Self {
            start: t,
            pose: *pose,
            breaks: if full {
                impact.breaks
            } else {
                Breaks::default()
            },
            #[cfg(feature = "box3d")]
            solver,
            #[cfg(feature = "box3d")]
            previous: *pose,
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
            // Bracket render time with two fixed poses, even on a frame with
            // no new tick. Catch up through a quarter-second hitch, not an
            // unbounded backlog after e.g. returning from another window.
            let clock = age * 60.;
            let goal = clock.ceil() as u32;
            for _ in 0..goal.saturating_sub(self.frame).min(16) {
                self.previous = self.pose;
                self.pose = solver.step();
            }
            self.frame = goal;
            let pose = if clock.fract() == 0. {
                self.pose
            } else {
                // Raw model-space nlerp: gait blending would reattach debris.
                rig::mix(&self.previous, &self.pose, clock.fract())
            };
            return (pose, visor);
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
    pub fn flash(&self, pose: &Pose, t: f32) -> Option<Flash> {
        let f = self.active.as_ref()?;
        f.breaks.flash(pose, t - f.start, |p| p)
    }
    pub fn start(&mut self, pose: &Pose, t: f32, physics: bool, breakage: bool) -> bool {
        self.active = None;
        self.active = Some(Box::new(Fall::new(
            pose,
            t,
            physics,
            Impact {
                velocity: [-18., 4., 12.],
                breaks: Breaks::impact(pose, if breakage { 1250. } else { 0. }, true),
                ..Default::default()
            },
        )));
        self.active.as_ref().is_some_and(|f| f.breaks.mask() != 0)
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
    pub(super) boom: super::camera::Boom,
    last_event: Option<f32>,
    wreck: Option<Box<Wreck>>,
}
struct Wreck {
    fall: Fall,
    base: Instance,
    impact: V,
    normal: V,
    view: ImpactView,
    settled: bool,
    spill: Option<Spill>,
}
#[derive(Clone, Copy)]
pub struct Debris {
    pub instance: Instance,
    pub(super) centre: V,
    pub(super) view: ImpactView,
    visor: f32,
    pub pose: Pose,
    pub impact: V,
    pub normal: V,
    pub age: f32,
    pub flash: Option<Flash>,
    pub spill: Option<Spill>,
}
impl Debris {
    pub(super) fn opacity(&mut self, eye: V, held: bool) {
        let d = add(self.centre, scale(eye, -1.));
        let fade = if held {
            ((dot(d, d).sqrt() - 44.) / 22.).clamp(0., 1.)
        } else {
            ((dot(d, d).sqrt() - 46.) / 64.).clamp(0., 1.) * ((2. - self.age) * 3.).clamp(0., 1.)
        };
        self.instance.light(fade, self.visor);
    }
}
fn abrupt(before: V, after: V) -> bool {
    let speed = dot(before, before);
    speed > 520. * 520.
        && dot(after, after) < speed * 0.32
        && before[0] * before[0] + before[1] * before[1] > 380. * 380.
}
impl Crashes {
    /// One audio cue on the impact tick, never on each rendered frame.
    pub fn observe(&mut self, g: &Game, c: &Console, now: f32) -> Option<bool> {
        if self.last_tick == g.ticks {
            return None;
        }
        let continuous = g.ticks == self.last_tick.saturating_add(1);
        self.last_tick = g.ticks;
        let (p, b) = (g.player, g.prev);
        if !continuous
            || c.chase.crashed()
            || !abrupt(b.vel, p.vel)
            || p.teleports != b.teleports
            || g.noclip
            || g.watching()
            || !c.on("rider_crash")
            || self.last_event.is_some_and(|t| now - t < 2.5)
        {
            return None;
        }
        let delta = add(p.pos, scale(b.pos, -1.));
        if dot(delta, delta) > (dot(b.vel, b.vel) * g.cmd.dt * g.cmd.dt + 16.) * 2. {
            return None;
        }
        let map = g.scenery()?;
        // Only a verified vertical obstruction in front of the old trajectory.
        // A high speed turn, landing or lost ramp contact isn't a crash.
        let at = add(p.pos, [0., 0., 26.]);
        let toward = scale(b.vel, 1. / dot(b.vel, b.vel).sqrt());
        let (impact, n) = map.visual_contact(at, add(at, scale(toward, 36.)))?;
        if n[2].abs() > 0.16 || dot(toward, n) > -0.65 {
            return None;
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
        let physics = c.num("rider_crash") == 2.;
        #[cfg(feature = "box3d")]
        let mut mesh = if physics {
            map.wreck_mesh(p.pos)
        } else {
            vec![]
        };
        #[cfg(feature = "box3d")]
        for v in mesh.iter_mut().flatten() {
            *v = local(*v);
        }
        #[cfg(feature = "box3d")]
        let mapped = !mesh.is_empty();
        #[cfg(not(feature = "box3d"))]
        let mapped = false;
        // Only the two-plane fallback needs a level floor. A real wall may
        // overhang a drop or rise from a steep surf ramp.
        let floor = if mapped {
            0.
        } else {
            let (floor, up) = map.visual_contact(at, add(at, [0., 0., -152.]))?;
            if up[2] < 0.98 {
                return None;
            }
            floor[2] - p.pos[2]
        };
        let loss = -dot(add(b.vel, scale(p.vel, -1.)), n);
        let breaks = if c.on("rider_breakage") {
            Breaks::impact(&pose, loss, local(b.vel)[1] >= 0.)
        } else {
            Breaks::default()
        };
        let fall = Fall::new(
            &pose,
            now,
            physics,
            Impact {
                velocity: local(scale(b.vel, 0.16)),
                floor,
                wall: Some(wall),
                breaks,
                #[cfg(feature = "box3d")]
                mesh,
            },
        );
        let broken = fall.breaks.mask() != 0;
        let spill = if broken && c.on("r_drawparticles") {
            let side = if local(b.vel)[1] >= 0. { 1. } else { -1. };
            Spill::on_map(map, at, add(scale(n, 22.), scale([-s, co, 0.], side * 34.)))
        } else {
            None
        };
        let base = Instance::new(p.pos, (s, co), [0.; 3], super::paint(c), 1.);
        self.last_event = Some(now);
        self.wreck = Some(Box::new(Wreck {
            fall,
            base,
            impact,
            normal: n,
            view: ImpactView::new(g),
            settled: false,
            spill,
        }));
        Some(broken)
    }
    pub fn frame(&mut self, now: f32, g: &Game, c: &Console, eye: V) -> Option<Debris> {
        let wreck = self.wreck.as_mut()?;
        let age = now - wreck.fall.start;
        let held = c.chase.crashed();
        if age < 0.
            || (!held && (age >= 2. || !wreck.view.current(g)))
            || g.noclip
            || g.watching()
            || !c.on("rider_crash")
        {
            self.wreck = None;
            return None;
        }
        // The camera may stay for minutes. Don't keep a live solver or
        // integrate a falling piece indefinitely past the presentation cut.
        let (pose, visor) = if wreck.settled {
            (wreck.fall.pose, 0.)
        } else {
            let frame = wreck.fall.advance(now.min(wreck.fall.start + 2.));
            if age >= 2. {
                wreck.fall.pose = frame.0;
                #[cfg(feature = "box3d")]
                {
                    wreck.fall.solver = None;
                }
                wreck.settled = true;
            }
            frame
        };
        let [x, y, z, co] = wreck.base.origin;
        let s = wreck.base.motion[3];
        let world = |[u, v, w]: V| [x + co * u - s * v, y + s * u + co * v, z + w];
        let centre = world(pose[0].pos());
        let mut d = Debris {
            instance: wreck.base,
            centre,
            view: wreck.view,
            visor,
            pose,
            impact: wreck.impact,
            normal: wreck.normal,
            age,
            flash: wreck.fall.breaks.flash(&pose, age, world),
            spill: wreck.spill,
        };
        d.opacity(eye, held);
        Some(d)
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
    state.start(&pose, 0., false, true);
    assert!(state.apply(&mut pose, 0.8, &mut light));
    assert!(pose[10].p[2] < 20. && light == 0.);
    assert!(!state.apply(&mut pose, 3., &mut light));
}

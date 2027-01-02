// SPDX-License-Identifier: GPL-2.0-or-later
//! A local camera boom. Simulation, room poses and run recordings always
//! see the player's own eyes, even when the renderer is facing their visor.
use super::{Batch, Crashes, Instance, paint, playback, rig, terrain};
use crate::{
    console::Console,
    pack::Result,
    play::Game,
    scene::{Scene, V, add, scale},
    video::View,
};

#[derive(Clone, Copy)]
struct Angles {
    yaw: f32,
    pitch: f32,
}
#[derive(Default)]
pub struct Controls {
    third: bool,
    orbit: Option<Angles>,
    wreck: Option<Angles>,
}
impl Controls {
    pub fn command(&mut self, word: &str, arg: &str) -> Result<&'static str> {
        match (word, arg) {
            ("firstperson", "") | ("thirdperson", "0") => {
                self.third = false;
                self.orbit = None;
            }
            ("thirdperson", "" | "1") => {
                self.third = true;
                self.orbit = None;
            }
            ("freecam", "0") => self.orbit = None,
            ("freecam", "") if self.orbit.is_some() => self.orbit = None,
            ("freecam", "" | "1" | "front") => {
                self.orbit = Some(Angles {
                    yaw: if arg == "front" { 180. } else { 0. },
                    pitch: 9.,
                });
            }
            _ => return Err("Use firstperson, thirdperson [0|1] or freecam [0|1|front]".into()),
        }
        self.dismiss();
        Ok(if self.orbit.is_some() {
            "Freecam: mouse to orbit, freecam to return"
        } else if self.third {
            "Third person"
        } else {
            "First person"
        })
    }
    pub fn dismiss(&mut self) {
        self.wreck = None;
    }
    pub fn crashed(&self) -> bool {
        self.wreck.is_some()
    }
    pub fn following(&self) -> bool {
        self.third && !self.orbiting()
    }
    pub fn orbiting(&self) -> bool {
        self.crashed() || self.orbit.is_some()
    }
    pub fn listener_yaw(&self, rider: f32) -> f32 {
        // Freecam is a relative orbit. Wrecks use a different camera and
        // audition only crash sounds (no ramp pan).
        rider + self.orbit.map_or(0., |a| a.yaw)
    }
    pub fn orbit(&mut self, [x, y]: [f32; 2], [sensitivity, yaw, pitch]: [f32; 3]) {
        if let Some(a) = self.wreck.as_mut().or(self.orbit.as_mut()) {
            let next = [
                (a.yaw - x * sensitivity * yaw) % 360.,
                a.pitch + y * sensitivity * pitch,
            ];
            if next.iter().all(|v| v.is_finite()) {
                a.yaw = next[0];
                a.pitch = next[1].clamp(-75., 80.);
            }
        }
    }
}

#[test]
fn orbit_pan_is_relative_to_the_riders_look_direction() {
    let mut controls = Controls::default();
    assert_eq!(controls.listener_yaw(130.), 130.);
    controls.command("freecam", "front").unwrap();
    assert_eq!(controls.listener_yaw(130.), 310.);
    controls.orbit([30., 0.], [1., 1., 1.]);
    assert_eq!(controls.listener_yaw(130.), 280.);
}

#[derive(Clone, Copy)]
pub struct Local {
    pub skid: Option<super::Skid>,
    instance: Instance,
    pose: rig::Pose,
    gear: u8,
    #[cfg(feature = "rooms")]
    footing: Option<terrain::Footing>,
}
impl Local {
    /// Cosmetic tournament shot. Use the normal skinned batch without
    /// introducing a second physics actor or changing the player's chase cvars.
    #[cfg(feature = "rooms")]
    pub(crate) fn podium(
        feet: V,
        yaw: f32,
        colours: [u32; 2],
        gear: u8,
        age: f32,
        broken: bool,
    ) -> Self {
        let mut pose = rig::animate([0.; 3], age, 0., 0., gear & 1 != 0);
        let mut instance = Instance::new(feet, yaw.to_radians().sin_cos(), [0.; 3], colours, 1.);
        if broken {
            // A short, deterministic knockout. Joint transforms are absolute
            // model-space values; move each limb as one rigid part.
            let u = age.clamp(0., 1.);
            for (i, j) in pose.iter_mut().enumerate() {
                let (x, y, delay) = match i {
                    1..=3 => (-16., -21., 0.04),
                    4..=6 => (-19., 19., 0.06),
                    9..=10 => (18., 6., 0.11),
                    11..=13 => (6., -37., 0.02),
                    14..=16 => (9., 38., 0.08),
                    _ => (0., 0., 0.),
                };
                let phase = ((u - delay) * 1.6).clamp(0., 1.);
                let bounce = (phase * std::f32::consts::PI).sin();
                j.p[0] += x * phase;
                j.p[1] += y * phase;
                j.p[2] += (5. - j.p[2]) * phase * phase + 15. * bounce;
            }
            instance.light(((1.6 - age) * 3.).clamp(0., 1.), 1. - u);
        }
        Self {
            skid: None,
            instance,
            pose,
            gear: if broken { 0 } else { gear },
            footing: None,
        }
    }
    /// The same rider in a match, where it has a bat in its hands.
    #[cfg(feature = "rooms")]
    pub(crate) fn own(&self, id: u32) -> super::arena::Own {
        super::arena::Own {
            id,
            fade: (self.instance.paint[2] as u32 & 255) as f32 / 255.,
            footing: self.footing,
        }
    }
    pub fn draw(&self, riders: &mut Batch) {
        riders.push(self.instance, self.pose, self.gear);
    }
}

type Cut = (u64, i32);
fn live_cut(g: &Game) -> Cut {
    (g.strafe_epoch, g.player.teleports)
}

// Capture on the impact tick: another tick in this very frame may already
// have teleported the player. Only the presentation uses this viewpoint.
#[derive(Clone, Copy)]
pub(super) struct ImpactView {
    eye: V,
    angles: Angles,
    cut: Cut,
}
impl ImpactView {
    pub(super) fn new(g: &Game) -> Self {
        let p = g.player;
        Self {
            eye: add(p.pos, [0., 0., p.eye]),
            angles: Angles {
                yaw: p.yaw,
                pitch: p.pitch,
            },
            cut: live_cut(g),
        }
    }
    pub(super) fn current(self, g: &Game) -> bool {
        self.cut == live_cut(g)
    }
}

#[derive(Default)]
pub(super) struct Boom {
    last: Option<(f32, Cut)>,
    mix: f32,
    reach: f32,
    pivot: V,
    last_centre: V,
    wreck: bool,
    settle: f32,
    yaw: f32,
    pitch: f32,
    motion: playback::Motion,
    terrain: terrain::Tracker,
}
fn blend(a: V, b: V, f: f32) -> V {
    add(scale(a, 1. - f), scale(b, f))
}
fn turn(a: f32, b: f32, f: f32) -> f32 {
    a + ((b - a + 180.).rem_euclid(360.) - 180.) * f
}

impl Crashes {
    /// Start in the tick that emitted the impact. A key later in the same
    /// input batch can still dismiss it before the next presentation.
    pub fn impact_camera(&mut self, c: &mut Console) {
        if !c.captured() && c.on("rider_crashcam") {
            c.chase.wreck = Some(Angles {
                yaw: 19.,
                pitch: 20.,
            });
        }
    }
    /// `own`: the picture is from the player's own eyes, so it may be pulled
    /// back from them. Not in a replay, or while watching somebody else.
    pub fn present(
        &mut self,
        g: &Game,
        c: &mut Console,
        view: &mut View,
        scene: &mut Scene,
        own: bool,
    ) {
        if !c.on("rider_crashcam") {
            c.chase.dismiss();
        }
        if g.watching() || g.finder.observing() || c.level.is_empty() || !own {
            c.chase.dismiss();
            *self = Self::default();
            scene.local_rider(None);
            scene.debris(None);
            return;
        }
        let mut debris = self.frame(view.t, g, c, view.eye);
        if debris.is_none() {
            c.chase.dismiss();
        }
        let wreck = debris.as_ref().filter(|_| c.chase.crashed());
        let local = self.boom.place(g, c, view, wreck);
        // A released camera shows the living rider, never a second local
        // model on top of the wreck. Keep the one-shot wall FX playing.
        if let Some(d) = &mut debris {
            if c.chase.crashed() {
                d.opacity(view.eye, true);
            } else if local.is_some() {
                d.instance.light(0., 0.);
            }
        }
        scene.local_rider(local);
        scene.debris(debris);
    }
}

/// A visual-only rider. Use the guide clock for all motion (including
/// blinking); neither pause nor a change of camera advances the stride.
#[derive(Default)]
pub struct Guide {
    motion: playback::Motion,
    last: Option<(f32, Local)>,
    terrain: terrain::Tracker,
}
impl Guide {
    pub fn animate(&mut self, d: wosnext::labfeed::Dot, cursor: f32, c: &Console) -> Local {
        use wosnext::labfeed::{BOARD, CUT, DUCK, GROUND};
        let t = cursor * 0.015;
        let gear = c.num("rider_gear") as u8;
        if let Some((last, local)) = self.last {
            if last == t && local.gear == gear {
                return local;
            }
            let dt = t - last;
            if !(0. ..0.24).contains(&dt) || d.flags & CUT != 0 {
                *self = Self::default();
            }
        }
        let facing = d.yaw.to_radians().sin_cos();
        let ducked = d.flags & DUCK != 0;
        // The compact guide stream carries a board bit but no plane. Don't
        // invent a side for its carve or emit sparks without real support.
        let pose = if d.flags & BOARD != 0 {
            self.terrain = Default::default();
            self.motion.evaluate(2, t, d.pitch, 0., gear)
        } else {
            let mut pose = self.motion.base(ducked, t, d.pitch, gear);
            self.terrain.conform(
                &mut pose,
                terrain::Step {
                    feet: d.pos,
                    yaw: facing,
                    velocity: d.vel,
                    carry: gear & 1 != 0,
                    ducked,
                    footing: terrain::Footing {
                        grounded: Some(d.flags & GROUND != 0),
                        ..Default::default()
                    },
                },
                t,
                None,
            );
            pose
        };
        let mut instance = Instance::new(d.pos, facing, [0.; 3], paint(c), 0.94);
        instance.light(0.94, playback::aperture(t, 0));
        let local = Local {
            skid: None,
            instance,
            pose,
            gear,
            #[cfg(feature = "rooms")]
            footing: None,
        };
        self.last = Some((t, local));
        local
    }
}
impl Boom {
    fn place(
        &mut self,
        g: &Game,
        c: &Console,
        v: &mut View,
        wreck: Option<&super::Debris>,
    ) -> Option<Local> {
        let active = c.chase.third || c.chase.orbiting();
        if !active && self.mix == 0. {
            self.last = None;
            return None;
        }
        // A warp cuts the live boom only. Keep both ends of the pullback
        // at the wreck, and cut straight to the new location on dismissal.
        let cut = if let Some(w) = wreck {
            v.eye = w.view.eye;
            v.yaw = w.view.angles.yaw;
            v.pitch = w.view.angles.pitch;
            w.view.cut
        } else {
            live_cut(g)
        };
        let before = self.last.filter(|&(_, previous)| previous == cut);
        let limit = if wreck.is_some() { 0.25 } else { 0.12 };
        let dt = before.map_or(0., |(last, _)| (v.t - last).clamp(0., limit));
        let first = before.is_none();
        self.last = Some((v.t, cut));
        let eye = v.eye;
        let body_yaw = v.yaw;
        let was_wreck = self.wreck;
        self.wreck = wreck.is_some();
        let target = if let (Some(w), Some(a)) = (wreck, c.chase.wreck) {
            let centre = add(w.centre, [0., 0., 8.]);
            if first {
                self.pivot = centre;
            } else if dt > 0. {
                // Exact exponential follow of a linearly moving target. A long
                // frame mustn't give its final sample the whole frame's weight.
                let from = if was_wreck { self.last_centre } else { centre };
                let k = 18. * dt;
                let weight = -(-k).exp_m1();
                for i in 0..3 {
                    self.pivot[i] += (from[i] - self.pivot[i]) * weight
                        + (centre[i] - from[i]) * (1. - weight / k);
                }
            }
            self.last_centre = centre;
            Angles {
                yaw: (-w.normal[1]).atan2(-w.normal[0]).to_degrees() + a.yaw,
                pitch: a.pitch,
            }
        } else {
            if let Some(a) = c.chase.orbit {
                Angles {
                    yaw: body_yaw + a.yaw,
                    pitch: a.pitch,
                }
            } else {
                Angles {
                    yaw: body_yaw,
                    pitch: (9. + v.pitch * 0.74).clamp(-65., 79.),
                }
            }
        };
        // Third-person players are already pulled back. Ease their switch of
        // target and direction too, without adding look lag during normal play.
        if was_wreck != self.wreck && !first {
            self.settle = 0.20;
        }
        if first {
            self.settle = 0.;
            self.mix = if active && !self.wreck { 1. } else { 0. };
            self.reach = c.num("cam_idealdist");
            self.terrain = Default::default();
            self.motion = Default::default();
        }
        let catch_up = if self.settle > 0. {
            (dt / self.settle).min(1.)
        } else {
            1.
        };
        self.settle = (self.settle - dt).max(0.);
        if !self.wreck {
            // From the eye down: in a match a correction moves both a little.
            let feet = add(eye, [0., 0., -g.eye_height(g.render_alpha)]);
            let rider = blend(feet, eye, 0.57);
            self.pivot = blend(self.pivot, rider, catch_up);
        }
        if active {
            self.yaw = turn(self.yaw, target.yaw, catch_up);
            self.pitch += (target.pitch - self.pitch) * catch_up;
            self.mix = (self.mix + dt / 0.19).min(1.);
        } else {
            self.mix = (self.mix - dt / 0.15).max(0.);
        }
        if self.mix == 0. {
            return None;
        }
        let u = self.mix * self.mix * (3. - 2. * self.mix);
        let pivot = blend(eye, self.pivot, u);
        v.yaw = turn(v.yaw, self.yaw, u);
        v.pitch += (self.pitch - v.pitch) * u;
        let (sp, cp) = v.pitch.to_radians().sin_cos();
        let (s, co) = v.yaw.to_radians().sin_cos();
        let back = [-cp * co, -cp * s, sp];
        let ideal = c.num("cam_idealdist");
        let end = add(pivot, scale(back, ideal));
        let clear = g.scenery().map_or(1., |map| map.camera_reach(pivot, end)) * ideal;
        // Never ease through geometry. Ease only when pulling back out of it.
        self.reach = if first || clear < self.reach {
            clear
        } else {
            self.reach + (clear - self.reach) * (1. - (-13. * dt).exp())
        };
        let radius = self.reach.min(ideal * u);
        v.eye = add(pivot, scale(back, radius));
        if self.wreck || radius <= 18. {
            return None;
        }
        let fade = ((radius - 18.) / 22.).min(1.);
        Some(self.animate(g, c, v.t, body_yaw, fade))
    }
    fn animate(&mut self, g: &Game, c: &Console, time: f32, body_yaw: f32, fade: f32) -> Local {
        let feet = g.feet(g.render_alpha);
        let p = g.player;
        let facing = body_yaw.to_radians().sin_cos();
        let gear = c.num("rider_gear") as u8;
        let mut pose = self.motion.base(p.ducked != 0, time, p.pitch, gear);
        let mut skid = None;
        #[cfg(feature = "rooms")]
        let mut known = None;
        if !g.noclip {
            let carry = gear & 1 != 0;
            let footing = terrain::Footing {
                strafe: Some(g.cmd.side / 450.),
                grounded: Some(p.grounded != 0 && p.boarding == 0),
                bank: super::skid::support(g, facing, carry).and_then(|c| c.feet[0]),
            };
            #[cfg(feature = "rooms")]
            known.replace(footing);
            let contacts = self.terrain.conform(
                &mut pose,
                terrain::Step {
                    feet,
                    yaw: facing,
                    velocity: p.vel,
                    ducked: p.ducked != 0,
                    carry,
                    footing,
                },
                time,
                g.scenery(),
            );
            // Draw sparks at the *visible* contacts, not a second pose
            // already at the end of its duck or facing the other way.
            if p.teleports == g.prev.teleports && c.on("r_drawparticles") {
                skid = contacts.and_then(|marks| {
                    super::Skid::world(marks, feet, facing, p.vel, fade * 0.8, 0)
                });
            }
        }
        let mut instance = Instance::new(feet, facing, [0.; 3], paint(c), fade);
        instance.light(fade, playback::aperture(time, 0));
        Local {
            skid,
            instance,
            pose,
            gear,
            #[cfg(feature = "rooms")]
            footing: known,
        }
    }
}

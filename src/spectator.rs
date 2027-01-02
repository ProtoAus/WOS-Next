// SPDX-License-Identifier: GPL-2.0-or-later
//! Live room cameras. Ghosts are already sampled at presentation time; never
//! drive the mover, publish a camera pose or replay network interpolation here.
use crate::{
    console::Console,
    play::{Game, look_settings, watch::Camera},
    scene::{V, add, dot, scale},
    video::View,
};
use std::time::Instant;
use surf_rooms::Ghost;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    First,
    Third,
    Free,
}

#[derive(Default)]
pub(crate) struct Controls {
    started: bool,
    mode: Mode,
    switches: i32,
    mouse: [f32; 2],
}
impl Controls {
    pub fn jump(&mut self) {
        self.mode = match self.mode {
            Mode::First => Mode::Third,
            Mode::Third => Mode::Free,
            Mode::Free => Mode::First,
        };
        self.mouse = [0.; 2];
    }
    pub fn switch(&mut self, next: bool) {
        self.switches = self.switches.saturating_add(if next { 1 } else { -1 });
        if self.mode == Mode::Free {
            self.mode = Mode::First;
        }
    }
    pub fn look(&mut self, dx: f32, dy: f32) {
        if self.mode == Mode::Free {
            self.mouse[0] += dx;
            self.mouse[1] += dy;
        }
    }
    pub fn release(&mut self) {
        self.switches = 0;
        self.mouse = [0.; 2];
    }
}

#[derive(Default)]
pub struct Director {
    mode: Mode,
    target: Option<(u32, u64)>,
    name: String,
    last: Option<(Instant, Camera)>,
    height: f32,
    reach: f32,
    velocity: V,
}
impl Director {
    pub fn update(
        &mut self,
        c: &mut Console,
        g: &Game,
        view: &mut View,
        subjects: &[(&str, Ghost)],
        now: Instant,
    ) {
        let Some(input) = &mut c.spectator else {
            return;
        };
        if !input.started {
            *self = Self::default();
            input.started = true;
        }
        let mode = input.mode;
        let switches = input.switches;
        let mouse = input.mouse;
        input.release();
        let elapsed = self.last.map_or(0., |(t, previous)| {
            // Free flight and an empty room hold the last rendered viewpoint,
            // not the local player's (possibly still interpolating) eyes.
            view.eye = previous.eye;
            view.yaw = previous.yaw;
            view.pitch = previous.pitch;
            now.saturating_duration_since(t).as_secs_f32()
        });
        let dt = elapsed.min(0.1);
        let selected = if subjects.is_empty() {
            None
        } else {
            let index = subjects
                .iter()
                .position(|(_, ghost)| self.target.is_some_and(|t| t.0 == ghost.id))
                .unwrap_or(0);
            let next = (index as i64 + switches as i64).rem_euclid(subjects.len() as i64);
            Some(subjects[next as usize])
        };
        let target = selected.map(|(_, ghost)| (ghost.id, ghost.segment));
        let name = selected.map_or("Waiting for players", |(name, _)| name);
        if self.name != name {
            name.clone_into(&mut self.name);
        }
        if mode == Mode::Free {
            if c.captured() || elapsed > 0.25 {
                self.velocity = [0.; 3];
            } else {
                self.fly(c, view, mouse, dt);
            }
        } else if let Some((_, ghost)) = selected {
            let cut = self.target != target || self.mode == Mode::Free || elapsed > 0.25;
            let p = ghost.pose;
            // Only posture is discrete on the wire. Do not damp first-person
            // position or angles: a second filter would add steering latency.
            let eye = if p.ducked { 47. } else { 64. };
            let height = if mode == Mode::First { eye } else { eye * 0.6 };
            if cut || (self.mode != mode && mode == Mode::First) {
                self.height = height;
            } else {
                self.height += (height - self.height) * ease(35., dt);
            }
            let pivot = add(p.feet, [0., 0., self.height]);
            if mode == Mode::First {
                view.yaw = p.yaw;
                view.pitch = p.pitch;
                view.eye = pivot;
            } else {
                let weight = if cut { 1. } else { ease(20., dt) };
                let turn = (p.yaw - view.yaw + 180.).rem_euclid(360.) - 180.;
                view.yaw = (view.yaw + turn * weight) % 360.;
                view.pitch += ((9. + p.pitch * 0.74).clamp(-65., 79.) - view.pitch) * weight;
                let ideal = c.num("cam_idealdist");
                if cut {
                    self.reach = ideal;
                } else {
                    if self.mode != Mode::Third {
                        self.reach = 0.;
                    }
                    self.reach += (ideal - self.reach) * ease(13., dt);
                }
                self.reach = pullback(g, view, pivot, self.reach);
            }
        }
        if mode != Mode::Free {
            self.velocity = [0.; 3];
        }
        self.mode = mode;
        self.target = target;
        self.last = Some((
            now,
            Camera {
                eye: view.eye,
                yaw: view.yaw,
                pitch: view.pitch,
            },
        ));
    }

    fn fly(&mut self, c: &Console, view: &mut View, [dx, dy]: [f32; 2], dt: f32) {
        let axis = |a, b| (c.down(a) as i32 - c.down(b) as i32) as f32;
        let [sensitivity, yaw, pitch] = look_settings(c);
        let turn = axis("+left", "+right") * c.num("cl_yawspeed") * dt;
        view.yaw = (view.yaw + turn - dx * sensitivity * yaw) % 360.;
        view.pitch = (view.pitch + dy * sensitivity * pitch).clamp(-89., 89.);
        let (s, co) = view.yaw.to_radians().sin_cos();
        let (sp, cp) = view.pitch.to_radians().sin_cos();
        let mut wish = add(
            scale([co * cp, s * cp, -sp], axis("+forward", "+back")),
            scale([s, -co, 0.], axis("+moveright", "+moveleft")),
        );
        wish[2] += axis("+moveup", "+movedown");
        if c.down("+duck") {
            wish[2] -= 1.;
        }
        let speed = if c.down("+speed") { 2400. } else { 800. };
        let goal = scale(wish, speed / dot(wish, wish).sqrt().max(1.));
        // Integrate exponential acceleration exactly for a constant key state.
        let delta = scale(add(goal, scale(self.velocity, -1.)), ease(16., dt));
        self.velocity = add(self.velocity, delta);
        view.eye = add(view.eye, add(scale(goal, dt), scale(delta, -1. / 16.)));
    }

    pub fn hidden(&self) -> Option<u32> {
        self.target
            .filter(|_| self.mode == Mode::First)
            .map(|(id, _)| id)
    }

    pub fn label(&self) -> String {
        let mode = match self.mode {
            Mode::First => "First person",
            Mode::Third => "Third person",
            Mode::Free => "Freecam · WASD + mouse · Shift boost",
        };
        format!("{} · {mode} · Jump: camera · M1/M2: player", self.name)
    }
}

fn ease(rate: f32, dt: f32) -> f32 {
    -(-rate * dt).exp_m1()
}

// Ease outward only. The very frame a wall moves in, keep the near plane clear.
fn pullback(g: &Game, view: &mut View, pivot: V, distance: f32) -> f32 {
    let (s, co) = view.yaw.to_radians().sin_cos();
    let (sp, cp) = view.pitch.to_radians().sin_cos();
    let back = [-cp * co, -cp * s, sp];
    let clear = g.scenery().map_or(distance, |map| {
        distance * map.camera_reach(pivot, add(pivot, scale(back, distance)))
    });
    view.eye = add(pivot, scale(back, clear));
    clear
}

pub fn orbit(g: &Game, view: &mut View, feet: V, seconds: f32) {
    view.yaw = (seconds * 18.) % 360.;
    view.pitch = 12.;
    pullback(g, view, add(feet, [0., 0., 38.]), 180.);
}

#[cfg(test)]
mod tests;

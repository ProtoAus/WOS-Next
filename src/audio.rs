// SPDX-License-Identifier: GPL-2.0-or-later
//! Cosmetic local effects. Only completed movement ticks can emit one-shots;
//! the renderer is free to present any number of times between them.
#[cfg(feature = "rooms")]
pub(crate) mod arena;
mod pcm;
#[cfg(test)]
mod tests;
use crate::{
    console::Console,
    course::Course,
    material::Footing,
    mounts::sounds,
    play::{Cmd, Game, Player},
    rider::{RUN, SLIDE},
};
use std::{ffi::c_void, ptr::NonNull};

#[repr(C)]
struct Clip {
    samples: *const f32,
    frames: usize,
}
unsafe extern "C" {
    fn sound_open(clips: *const Clip, count: usize) -> *mut c_void;
    fn sound_submit(sound: *mut c_void, gain: u8, speed: u16, cues: u16, surfaces: u64, surf: u8);
    fn sound_close(sound: *mut c_void);
    fn SDL_GetKeyboardFocus() -> *mut c_void;
}

// Bits 0..8 are pending one-shots. The rest are levels (audio.c).
const TAKEOFF: u16 = 1;
const LAND: u16 = 2;
const IMPACT: u16 = 4;
const WARP: u16 = 8;
const SPLIT: u16 = 16;
const FINISH: u16 = 32;
const CRASH: u16 = 64;
const BREAK: u16 = 128;
const STEP: u16 = 256;
const RIDING: u16 = 512;
const OUTSIDE: u16 = 1024;

// WOS SurfSfx_StrafeOf: warn as a push approaches net speed loss. Use the
// velocity entering the command, before AirAccelerate fills the projection.
fn strafe_level(p: &Player, cmd: &Cmd) -> f32 {
    const AIR_CAP: f32 = 30.;
    const THRESHOLD: f32 = 0.35;
    let speed = p.speed();
    let wish = cmd.forward.hypot(cmd.side);
    if speed <= 100. || wish <= 0. || cmd.airaccelerate <= 0. {
        return 0.;
    }
    let (sin, cos) = p.yaw.to_radians().sin_cos();
    let [x, y, z] = p.vel;
    let projection = (x * (cos * cmd.forward + sin * cmd.side)
        + y * (sin * cmd.forward - cos * cmd.side))
        / wish;
    let wish_speed = wish.min(cmd.maxspeed);
    let cap = AIR_CAP.min(wish_speed);
    let grip = if z > 0. && z <= 140. { 0.25 } else { 1. };
    let push = (cmd.airaccelerate * wish_speed * cmd.dt * grip).min(cap - projection);
    if push <= 0. || cap <= 0. {
        return 0.;
    }
    let grade = (0.5 - (projection + 0.5 * push) / (2. * cap)).min(1.);
    if grade <= THRESHOLD {
        return 0.;
    }
    (0.05 + 0.30 * ((grade - THRESHOLD) / (1. - THRESHOLD)).sqrt())
        * ((speed - 100.) / 300.).min(1.)
        * (push / AIR_CAP).min(1.)
}

#[derive(Default)]
struct Movement {
    pending: u16,
    last: Option<(u64, i32)>,
    speed: u16,
    riding: bool,
    /// Too fast over a floor to run on it, as in rider/rig/stride.rs.
    sliding: bool,
    stride: f32,
    foot_delay: f32,
    ramp_delay: f32,
    strafe: f32,
    ramp_normal: [f32; 2],
    yaw: f32,
    impact_delay: f32,
    takeoff_sound: Footing,
    land_sound: Footing,
    step_sound: Footing,
    impact_sound: Footing,
    ramp_sound: Footing,
    ramp_sample_in: f32,
}

impl Movement {
    fn observe(&mut self, g: &Game) -> bool {
        // A rewind clears pending bits inside tick, including a previous
        // occurrence of a cue which is emitted again at the new position.
        let prior = match self.last {
            Some((n, _)) if n.checked_add(1) == Some(g.ticks) => self.pending,
            _ => 0,
        };
        if !self.tick(g.ticks, &g.prev, &g.player, &g.cmd) {
            return false;
        }
        self.contacts(g, self.pending & !prior);
        true
    }

    /// Read the live plane for pan, but only query materials on contact or cadence.
    /// Bind a pending jump to the old floor before airborne motion can move
    /// the rider onto a different material in this same render batch.
    fn contacts(&mut self, g: &Game, emitted: u16) {
        let normal = if self.sliding {
            Some([0., 0., 1.])
        } else if self.riding {
            g.ramp_normal()
        } else {
            None
        };
        if let Some([x, y, _]) = normal {
            self.ramp_normal = [x, y];
        }
        if self.riding {
            self.ramp_sample_in -= g.cmd.dt;
        }
        let sample_ramp = self.riding && self.ramp_sample_in <= 0.;
        if !sample_ramp && emitted & (STEP | TAKEOFF | LAND | IMPACT) == 0 {
            return;
        }
        let map = g.scenery();
        if emitted & (STEP | TAKEOFF | LAND) != 0 {
            let p = if emitted & TAKEOFF != 0 {
                &g.prev
            } else {
                &g.player
            };
            let surface = map.map(|h| h.foot_sound(p)).unwrap_or_default();
            if emitted & TAKEOFF != 0 {
                self.takeoff_sound = surface;
            }
            if emitted & LAND != 0 {
                self.land_sound = surface;
            }
            if emitted & STEP != 0 {
                self.step_sound = surface;
            }
        }
        if emitted & IMPACT != 0 {
            self.impact_sound = map
                .map(|h| h.impact_sound(&g.prev, &g.player, g.cmd.dt))
                .unwrap_or_default();
        }
        if sample_ramp {
            // Follow changes on long rides but hold through tiny brush gaps.
            self.ramp_sample_in = 0.08;
            let surface = if self.sliding {
                map.map(|h| h.foot_sound(&g.player))
            } else {
                map.and_then(|h| h.ramp_sound(&g.player, normal?))
            };
            if let Some(surface) = surface {
                self.ramp_sound = surface;
            }
        }
    }
    // Each pending sound owns its own byte, even if a stall batches a step,
    // takeoff and a ramp transition into the same submission. See audio.c.
    fn surfaces(&self) -> u64 {
        u64::from_le_bytes([
            self.takeoff_sound as u8,
            self.land_sound as u8,
            self.step_sound as u8,
            self.impact_sound as u8,
            self.ramp_sound as u8,
            0,
            0,
            0,
        ])
    }

    // A warning and ramp pan are mutually exclusive, so share one state byte.
    fn surf(&self, listener_yaw: f32) -> u8 {
        if self.riding {
            // The bank is opposite its outward normal. Project in the
            // listener frame at submit time, even while orbiting between ticks.
            let (sin, cos) = listener_yaw.to_radians().sin_cos();
            let [x, y] = self.ramp_normal;
            (127. + 127. * (y * cos - x * sin).clamp(-1., 1.)).round() as u8
        } else {
            (self.strafe * (255. / 0.35)).round() as u8
        }
    }

    fn foot(&mut self, cue: u16) {
        // A stride or hard landing followed by an immediate jump is one contact.
        if self.foot_delay <= 0. {
            self.pending |= cue;
            self.foot_delay = 0.12;
        }
    }

    fn tick(&mut self, tick: u64, a: &Player, b: &Player, cmd: &Cmd) -> bool {
        if let Some((last, _)) = self.last {
            if last == tick {
                return false;
            }
            if last.checked_add(1) != Some(tick) {
                // A practice rewind/placement starts a new local sound timeline.
                *self = Self::default();
            }
        }
        // The renderer can already have replaced prev with the destination.
        let warp = a.teleports != b.teleports || self.last.is_some_and(|(_, n)| n != b.teleports);
        if warp {
            *self = Self {
                pending: WARP,
                ..Self::default()
            };
        }
        self.last = Some((tick, b.teleports));
        let speed = b.speed();
        // The speed bed continues through ramp, air and floor transitions.
        self.speed = speed.hypot(b.vel[2]).min(4000.).ceil() as u16;
        // A moment on the floor between two jumps is no slide.
        let least = if self.sliding { RUN } else { SLIDE };
        self.sliding = a.grounded != 0 && b.grounded != 0 && speed > least;
        self.riding = self.sliding || b.boarding != 0 && b.grounded == 0;
        self.yaw = b.yaw;
        if warp {
            return true;
        }
        self.impact_delay -= cmd.dt;
        self.foot_delay -= cmd.dt;
        // Match the mover's 80 ms ramp hold across brush seams (motion/tick.c).
        if a.boarding != 0 {
            self.ramp_delay = 0.08;
        }
        self.ramp_delay -= cmd.dt;
        let off_ramp = a.boarding == 0 && self.ramp_delay <= 0.;
        if self.riding && off_ramp && !self.sliding {
            self.ramp_sound = Footing::default();
            self.ramp_sample_in = 0.;
            self.ramp_normal = [0.; 2];
        }
        self.strafe = if b.grounded == 0 && !self.riding && self.ramp_delay < 0. {
            strafe_level(a, cmd)
        } else {
            0.
        };
        if a.grounded != 0 && b.grounded == 0 && b.vel[2] > 100. && cmd.jump != 0 {
            self.foot(TAKEOFF);
        } else if a.grounded == 0 && b.grounded != 0 {
            // CS:S fall-punch threshold, above the normal ~302 u/s jump.
            if a.vel[2] < -350. && b.boarding == 0 && off_ramp {
                self.foot(LAND);
            }
        } else if a.grounded == b.grounded
            && a.boarding == 0
            && b.boarding == 0
            && self.impact_delay <= 0.
        {
            // Only estimate wall/ceiling hits away from contact transitions:
            // floor snaps and ramp exits can also clip horizontal speed.
            let old = a.speed();
            if old - speed > 85f32.max(old * 0.10) || (a.vel[2] > 120. && b.vel[2] <= 0.) {
                self.pending |= IMPACT;
                self.impact_delay = 0.14;
            }
        }
        if a.grounded != 0
            && b.grounded != 0
            && !self.sliding
            && speed > 30.
            && (cmd.forward.abs() > 10. || cmd.side.abs() > 10.)
        {
            // About 80 units between steps, bounded even when landing at surf speed.
            self.stride += cmd.dt * (speed / 80.).clamp(1.25, 3.5);
            if self.stride >= 1. {
                self.stride = self.stride.fract();
                self.foot(STEP);
            }
        } else {
            self.stride = 0.;
        }
        true
    }
}

pub struct Audio {
    device: NonNull<c_void>,
    // The mixer borrows these buffers until sound_close joins the SDL callback.
    _samples: [Vec<f32>; sounds::COUNT],
    #[cfg(feature = "rooms")]
    _arena: arena::Bank,
    movement: Movement,
}

impl Audio {
    pub fn open() -> Option<Self> {
        let samples = sounds::load(pcm::decode);
        let clips = samples.each_ref().map(|s| Clip {
            samples: s.as_ptr(),
            frames: s.len(),
        });
        let Some(device) = NonNull::new(unsafe { sound_open(clips.as_ptr(), clips.len()) }) else {
            eprintln!("Audio unavailable; continuing without sound.");
            return None;
        };
        eprintln!(
            "Audio: {}/{} Steam movement effects in memory",
            clips.iter().filter(|c| c.frames > 0).count(),
            clips.len()
        );
        Some(Self {
            device,
            _samples: samples,
            #[cfg(feature = "rooms")]
            _arena: arena::Bank::open(device.as_ptr()),
            movement: Movement::default(),
        })
    }

    pub fn silence(&mut self) {
        self.movement = Movement::default();
        unsafe { sound_submit(self.device.as_ptr(), 0, 0, 0, 0, 0) };
    }

    pub fn tick(&mut self, g: &Game, before: Option<(usize, bool)>) {
        if g.cmd.noclip != 0 || g.camera.is_some() {
            self.movement = Movement::default();
            return;
        }
        if !self.movement.observe(g) {
            return;
        }
        if let (Some((prior, false)), Some((current, finished))) =
            (before, g.course.as_ref().map(Course::progress))
        {
            if finished {
                self.movement.pending |= FINISH;
            } else if current > prior {
                self.movement.pending |= SPLIT;
            }
        }
    }

    pub fn crash(&mut self, broken: bool) {
        // Preserve the mounted wall hit under the mechanical break layer;
        // a Rig Lab preview is filtered to just CRASH/BREAK in submit.
        self.movement.pending |= if broken { BREAK } else { CRASH };
    }

    pub fn submit(&mut self, c: &Console, audition: bool) {
        // Only the explicit Rig Lab crash can make a sound in the menu.
        let silent = (!audition && c.captured())
            || c.watch.open
            || unsafe { SDL_GetKeyboardFocus().is_null() };
        let gain = if silent {
            0
        } else {
            (c.num("volume") * 255.).round() as u8
        };
        let m = &mut self.movement;
        let (speed, cues, surf) = if audition {
            (0, m.pending & (CRASH | BREAK), 0)
        } else {
            let mut cues = m.pending;
            if m.riding {
                cues |= RIDING;
            }
            if c.chase.following() || c.chase.orbiting() {
                cues |= OUTSIDE;
            }
            (m.speed, cues, m.surf(c.chase.listener_yaw(m.yaw)))
        };
        unsafe { sound_submit(self.device.as_ptr(), gain, speed, cues, m.surfaces(), surf) };
        m.pending = 0;
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        unsafe { sound_close(self.device.as_ptr()) };
    }
}

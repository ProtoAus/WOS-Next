// SPDX-License-Identifier: GPL-2.0-or-later
//! The native player ABI and the order of operations for one timed step.
use crate::{V, course::Course};

#[repr(C)]
#[derive(Default, Copy, Clone, Debug, PartialEq)]
pub struct Player {
    pub pos: V,
    pub vel: V,
    pub pitch: f32,
    pub yaw: f32,
    pub grounded: i32,
    pub ducked: i32,
    pub eye: f32,
    pub normal: V,
    pub incoming: V,
    pub boarding: i32,
    pub teleports: i32,
}
impl Player {
    /// Height-equivalent energy, including vertical motion, for HUD and replays.
    pub fn mechanical_energy(&self, gravity: f32) -> f32 {
        let [x, y, z] = self.vel;
        self.pos[2] + (x * x + y * y + z * z) / (2. * gravity.max(1.))
    }

    pub fn speed(&self) -> f32 {
        let [x, y, _] = self.vel;
        (x * x + y * y).sqrt()
    }

    /// After motion_restart, place the feet one unit above the named target.
    pub fn at_destination(&mut self, pos: V, pitch: f32, yaw: f32) {
        self.pos = pos;
        self.pos[2] += 1.;
        self.pitch = pitch;
        self.yaw = yaw;
    }
}

/// Native movement parameters. Never read this struct from a recording or wire.
#[repr(C)]
#[derive(Default, Copy, Clone, PartialEq)]
pub struct Cmd {
    pub dt: f32,
    pub forward: f32,
    pub side: f32,
    pub up: f32,
    pub jump: i32,
    pub duck: i32,
    pub walk: i32,
    pub noclip: i32,
    pub version: i32,
    pub gravity: f32,
    pub airaccelerate: f32,
    pub accelerate: f32,
    pub friction: f32,
    pub stopspeed: f32,
    pub maxspeed: f32,
    pub maxvelocity: f32,
    pub noclipspeed: f32,
}
// Mirror the compile-time ABI checks in motion/adapter.c.
const _: () = {
    assert!(size_of::<Player>() == 76 && std::mem::offset_of!(Player, teleports) == 72);
    assert!(size_of::<Cmd>() == 68 && std::mem::offset_of!(Cmd, version) == 32);
};

unsafe extern "C" {
    fn motion_defaults(c: *mut Cmd);
    fn motion_step_observed(p: *mut Player, c: *const Cmd, before: *mut Player) -> i32;
}

impl Cmd {
    pub fn native_defaults() -> Self {
        let mut cmd = Self::default();
        // Writes the output only. No active world required.
        unsafe { motion_defaults(&mut cmd) };
        cmd
    }
}

/// Integrate, apply map events, account for takeoff, then advance the course.
/// `before` is the optional pre-event observation, never a position correction.
/// Returns first jump of the leg, or any accepted jump without a timer.
///
/// # Safety
/// The caller must own the active single-player native world on this thread,
/// have initialized its player and provide finite, valid movement parameters.
#[inline]
pub unsafe fn step(
    player: &mut Player,
    cmd: &Cmd,
    course: Option<&mut Course>,
    before: Option<&mut Player>,
) -> bool {
    let prev = *player;
    let out = before.map_or(std::ptr::null_mut(), std::ptr::from_mut);
    let jumped = unsafe { motion_step_observed(player, cmd, out) != 0 };
    if cmd.noclip != 0 {
        return false;
    }
    let Some(course) = course else {
        return jumped;
    };
    let first = jumped && course.first_jump(prev.pos);
    course.tick(&prev, player, cmd.dt);
    first
}

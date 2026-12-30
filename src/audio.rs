// SPDX-License-Identifier: GPL-2.0-or-later
//! Cosmetic local effects. Only completed movement ticks can emit one-shots;
//! the renderer is free to present any number of times between them.
use crate::{console::Console, course::Course, play::Game};
use std::{ffi::c_void, ptr::NonNull};

unsafe extern "C" {
    fn sound_open() -> *mut c_void;
    fn sound_submit(sound: *mut c_void, gain: u8, speed: u8, cues: u8);
    fn sound_close(sound: *mut c_void);
    fn SDL_GetKeyboardFocus() -> *mut c_void;
}

// Keep the ordering in sync with the six mixer voices in audio.c.
const TAKEOFF: u8 = 1;
const LAND: u8 = 2;
const BOARD: u8 = 4;
const WARP: u8 = 8;
const SPLIT: u8 = 16;
const FINISH: u8 = 32;

pub struct Audio {
    device: NonNull<c_void>,
    pending: u8,
    last: Option<u64>,
    speed: u8,
}

impl Audio {
    pub fn open() -> Option<Self> {
        let Some(device) = NonNull::new(unsafe { sound_open() }) else {
            eprintln!("Audio unavailable; continuing without sound.");
            return None;
        };
        Some(Self {
            device,
            pending: 0,
            last: None,
            speed: 0,
        })
    }

    pub fn silence(&mut self) {
        self.last = None;
        self.speed = 0;
        self.pending = 0;
        unsafe { sound_submit(self.device.as_ptr(), 0, 0, 0) };
    }

    pub fn tick(&mut self, g: &Game, before: Option<(usize, bool)>) {
        let tick = g.ticks;
        if self.last == Some(tick) {
            return;
        }
        if self.last.is_some_and(|last| last + 1 != tick) {
            // A practice rewind/placement starts a new local sound timeline.
            self.pending = 0;
        }
        self.last = Some(tick);
        if g.cmd.noclip != 0 || g.camera.is_some() {
            self.speed = 0;
            return;
        }
        let (a, b) = (&g.prev, &g.player);
        self.speed = ((b.vel[0].hypot(b.vel[1]) - 300.) * 0.10) as u8;
        if a.teleports != b.teleports {
            self.pending |= WARP;
        } else if a.grounded != 0 && b.grounded == 0 && b.vel[2] > 100. && g.cmd.jump != 0 {
            self.pending |= TAKEOFF;
        } else if a.grounded == 0 && b.grounded != 0 && a.vel[2] < -160. {
            self.pending |= LAND;
        } else if a.boarding == 0 && b.boarding != 0 {
            self.pending |= BOARD;
        }
        if let (Some((prior, false)), Some((current, finished))) =
            (before, g.course.as_ref().map(Course::progress))
        {
            if finished {
                self.pending |= FINISH;
            } else if current > prior {
                self.pending |= SPLIT;
            }
        }
    }

    pub fn submit(&mut self, c: &Console) {
        let silent = c.captured() || c.watch.open || unsafe { SDL_GetKeyboardFocus().is_null() };
        let gain = if silent {
            0
        } else {
            (c.num("volume") * 255.).round() as u8
        };
        unsafe { sound_submit(self.device.as_ptr(), gain, self.speed, self.pending) };
        self.pending = 0;
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        unsafe { sound_close(self.device.as_ptr()) };
    }
}

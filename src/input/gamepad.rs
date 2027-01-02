// SPDX-License-Identifier: GPL-2.0-or-later
use crate::video::Event;

unsafe extern "C" {
    fn gpu_gamepad_init() -> i32;
}

#[derive(Default)]
struct Stick {
    raw: [f32; 2],
    value: [f32; 2],
    blocked: bool,
}

impl Stick {
    fn axis(&mut self, axis: usize, sample: f32, captured: bool) {
        const DEAD: f32 = 0.18;
        self.raw[axis] = sample / if sample < 0. { 32768. } else { 32767. };
        let [x, y] = self.raw;
        let radius = (x * x + y * y).sqrt();
        // A stick held across a menu/focus change must return to neutral
        // before small changes on either axis can start movement again.
        self.blocked = radius > DEAD && (self.blocked || captured);
        self.value = if radius <= DEAD || self.blocked {
            [0.; 2]
        } else {
            let scale = (radius.min(1.) - DEAD) / (1. - DEAD) / radius;
            [x * scale, y * scale]
        };
    }

    fn release(&mut self) {
        self.blocked |= self.value != [0.; 2];
        self.value = [0.; 2];
    }
}

#[derive(Default)]
pub struct Gamepad {
    sticks: [Stick; 2],
    buttons: [bool; 2],
    pub(crate) taps: [bool; 2],
    pub(super) unfocused: bool,
}

impl Gamepad {
    pub fn init() -> bool {
        // Called only by the interactive main thread after Video::new.
        unsafe { gpu_gamepad_init() != 0 }
    }

    pub fn movement(&self) -> [f32; 2] {
        self.sticks[0].value
    }

    pub fn look(&self) -> [f32; 2] {
        self.sticks[1].value
    }

    pub fn buttons(&self) -> [bool; 2] {
        self.buttons
    }

    pub(crate) fn release(&mut self) {
        for stick in &mut self.sticks {
            stick.release();
        }
        self.buttons = [false; 2];
        self.taps = [false; 2];
    }

    pub(crate) fn loading_event(&mut self, e: &Event) {
        self.event(e, true);
    }

    pub(super) fn event(&mut self, e: &Event, captured: bool) {
        let blocked = captured || self.unfocused;
        let key = e.key as usize;
        match e.kind {
            9 => {
                self.unfocused = true;
                self.release();
            }
            10 => self.unfocused = false,
            11 if key < 4 && (-32768.0..=32767.0).contains(&e.dx) => {
                self.sticks[key / 2].axis(key % 2, e.dx, blocked);
            }
            12 | 13 if key < 2 => {
                let pressed = e.kind == 12 && !blocked;
                if wosnext::SURF_TRIAL && pressed && !self.buttons[key] {
                    self.taps[key] = true;
                }
                self.buttons[key] = pressed;
            }
            14 => {
                self.sticks = Default::default();
                self.release();
            }
            _ => {}
        }
    }
}

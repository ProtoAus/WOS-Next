// SPDX-License-Identifier: GPL-2.0-or-later
//! Menu limits apply to drags, arrow keys and exact entry. Existing console
//! values outside the tracks are left alone until the player edits them.
use super::{Bindings, Event, Mode, Rect};
use crate::console::window::TEXT;

pub struct Setting {
    pub var: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub min: f32,
    pub max: f32,
    /// Slider and arrow-key increments per unit. Exact entry ignores this.
    scale: f32,
}
pub const SETTINGS: [Setting; 2] = [
    Setting {
        var: "sensitivity",
        label: "Sensitivity",
        unit: "Mouse multiplier",
        min: 0.,
        max: 1.,
        scale: 100.,
    },
    Setting {
        var: "cl_yawspeed",
        label: "Turn speed",
        unit: "Degrees / second",
        min: 20.,
        max: 420.,
        scale: 1.,
    },
];

impl Setting {
    pub fn fraction(&self, value: f32) -> f32 {
        ((value - self.min) / (self.max - self.min)).clamp(0., 1.)
    }
}

pub struct Slider {
    pub row: Rect,
    pub track: Rect,
    pub number: Rect,
}
impl Slider {
    pub const RADIUS: f32 = 11.;
    pub fn span(&self) -> (f32, f32) {
        (
            self.track[0] + Self::RADIUS,
            self.track[2] - 2. * Self::RADIUS,
        )
    }
}

#[derive(PartialEq)]
pub struct Number {
    pub text: String,
    /// None selects the entire number on entry, so typing replaces it.
    pub cursor: Option<usize>,
}
impl Number {
    pub fn value(&self, setting: &Setting) -> Option<f32> {
        self.text
            .parse()
            .ok()
            .filter(|n| (setting.min..=setting.max).contains(n))
    }
    fn insert(&mut self, input: &str) {
        let old = if self.cursor.is_none() {
            ""
        } else {
            &self.text
        };
        if input.is_empty()
            || old.len() + input.len() > 16
            || !input.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            || old.matches('.').count() + input.matches('.').count() > 1
        {
            return;
        }
        let at = *self.cursor.get_or_insert_with(|| {
            self.text.clear();
            0
        });
        self.text.insert_str(at, input);
        self.cursor = Some(at + input.len());
    }
    pub(super) fn input(&mut self, e: &Event, name: &str) {
        let end = self.text.len();
        let mut at = self.cursor.unwrap_or(end);
        match (e.kind, name) {
            (2, "a") if e.ctrl & 1 != 0 => {
                self.cursor = None;
                return;
            }
            (2, "home") => at = 0,
            (2, "end") => at = end,
            (2, "left") => at = self.cursor.unwrap_or(0).saturating_sub(1),
            (2, "right") => at = (at + 1).min(end),
            (2, "backspace" | "delete") if self.cursor.is_none() => {
                self.text.clear();
                at = 0;
            }
            (2, "backspace") if at > 0 => {
                at -= 1;
                self.text.remove(at);
            }
            (2, "delete") if at < end => {
                self.text.remove(at);
            }
            (4, _) => return self.insert(name),
            (2, "v") if e.ctrl & 1 != 0 => return self.insert(crate::video::paste().trim()),
            _ => return,
        }
        self.cursor = Some(at);
    }
}

impl Bindings {
    pub fn slider(&self, i: usize) -> Slider {
        let [x, top, w, _] = self.layout.list;
        let h = 2. * self.layout.row;
        let y = top - 24. + h * i as f32;
        let right = x + w - TEXT;
        let left = x + 162.;
        let number = [right - 126., y + h * 0.5 - 19., 126., 38.];
        Slider {
            row: [x, y + 2., w, h - 4.],
            track: [left, y + 4., number[0] - left - 16., h - 8.],
            number,
        }
    }
    pub(super) fn edit_number(&mut self, i: usize) {
        self.focus = Some(i);
        self.mode = Mode::Number(Number {
            text: self.values[i].to_string(),
            cursor: None,
        });
        self.touch();
    }
    pub(super) fn finish_number(&mut self) -> bool {
        let Mode::Number(edit) = &self.mode else {
            return true;
        };
        let i = self.focus.unwrap();
        let s = &SETTINGS[i];
        let Some(value) = edit.value(s) else {
            self.note = format!("Enter a number from {} to {}.", s.min, s.max);
            self.touch();
            return false;
        };
        self.adjust(i, value);
        self.browse();
        true
    }
    fn adjust(&mut self, i: usize, value: f32) {
        if value != self.values[i] {
            self.values[i] = value;
            self.touch();
        }
    }
    pub(super) fn slide(&mut self, i: usize, x: f32) {
        let (start, width) = self.slider(i).span();
        let frac = ((x - start) / width.max(1.)).clamp(0., 1.);
        let s = &SETTINGS[i];
        let value = s.min + frac * (s.max - s.min);
        self.adjust(i, (value * s.scale).round() / s.scale);
    }
    pub(super) fn nudge(&mut self, i: usize, direction: f32) {
        let s = &SETTINGS[i];
        let step = (self.values[i] * s.scale).round() + direction;
        self.adjust(i, (step / s.scale).clamp(s.min, s.max));
    }
}

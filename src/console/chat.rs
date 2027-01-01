// SPDX-License-Identifier: GPL-2.0-or-later
//! The room wire format is one printable ASCII line. Byte offsets are glyph
//! boundaries; hit testing and drawing share the proportional text viewport.
use super::{picker::Rect, window::contains};
use crate::{
    ui::text::{caret, input_range},
    video::{self, Event},
};
use std::ops::Range;

pub const FONT: f32 = 16.;
pub const LIMIT: usize = 96;
#[derive(Default)]
pub struct Draft {
    pub text: String,
    pub cursor: usize,
    anchor: usize,
    dragging: bool,
    pub scroll: usize,
}

pub struct Panel {
    pub frame: Rect,
    pub input: Rect,
    pub send: Rect,
    pub close: Rect,
    pub visible: Range<usize>,
}

pub enum Action {
    Edit,
    Send,
    Close,
}
impl Draft {
    fn column(&self, p: Panel, x: f32) -> usize {
        p.visible.start + caret(&self.text[p.visible], FONT, x - p.input[0] - 10.)
    }
    pub fn panel(&self, [w, h]: [f32; 2]) -> Panel {
        let x = (w * 0.025).clamp(8., 34.);
        let width = (w * 0.41).clamp(465., 670.).min(w - x * 2.);
        let height = (h * 0.36).clamp(215., 380.).min(h - 20.);
        let y = (h * 0.77 - height).max(10.);
        let input = [x + 12., y + height - 48., width - 106., 36.];
        Panel {
            frame: [x, y, width, height],
            input,
            send: [x + width - 86., input[1], 74., input[3]],
            close: [x + width - 38., y + 5., 30., 28.],
            visible: input_range(&self.text, self.cursor, FONT, input[2] - 22.),
        }
    }
    pub fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }
    fn jump(&mut self, at: usize, extend: bool) {
        self.cursor = at;
        if !extend {
            self.anchor = at;
        }
    }
    fn replace(&mut self, value: &str) {
        let range = self.selection();
        let available = LIMIT - (self.text.len() - range.len());
        let plain: String = value
            .chars()
            .take_while(|&c| c != '\n' && c != '\r')
            .filter(|&c| c.is_ascii_graphic() || c == ' ')
            .take(available)
            .collect();
        if !value.is_empty() && plain.is_empty() {
            return;
        }
        let end = range.start + plain.len();
        self.text.replace_range(range, &plain);
        self.jump(end, false);
    }
    fn step(&self, right: bool, word: bool) -> usize {
        let bytes = self.text.as_bytes();
        let mut i = self.cursor;
        if right {
            if !word {
                return (i + 1).min(bytes.len());
            }
            while i < bytes.len() && bytes[i] != b' ' {
                i += 1;
            }
            while i < bytes.len() && bytes[i] == b' ' {
                i += 1;
            }
        } else {
            if !word {
                return i.saturating_sub(1);
            }
            while i > 0 && bytes[i - 1] == b' ' {
                i -= 1;
            }
            while i > 0 && bytes[i - 1] != b' ' {
                i -= 1;
            }
        }
        i
    }
    pub fn input(&mut self, e: &Event, key: &str, screen: [f32; 2]) -> Action {
        let ctrl = e.ctrl & 1 != 0;
        let shift = e.ctrl & 2 != 0;
        let range = self.selection();
        match (e.kind, key) {
            (9, _) | (2, "escape") => return Action::Close,
            (2, "return" | "keypadenter") => return Action::Send,
            (2, "a") if ctrl => {
                self.anchor = 0;
                self.cursor = self.text.len();
            }
            (2, "c" | "x") if ctrl && !range.is_empty() => {
                video::copy(&self.text[range]);
                if key == "x" {
                    self.replace("");
                }
            }
            (2, "v") if ctrl => self.replace(&video::paste()),
            (2, "home" | "end") => {
                self.jump(if key == "home" { 0 } else { self.text.len() }, shift)
            }
            (2, "left" | "right") => {
                let right = key == "right";
                let to = if shift || range.is_empty() {
                    self.step(right, ctrl)
                } else if right {
                    range.end
                } else {
                    range.start
                };
                self.jump(to, shift);
            }
            (2, "backspace" | "delete") => {
                if range.is_empty() {
                    self.anchor = self.step(key == "delete", ctrl);
                }
                self.replace("");
            }
            (4, _) if !ctrl => self.replace(&e.name()),
            (8, _) => {
                self.scroll = self
                    .scroll
                    .saturating_add_signed((e.dy * 3.) as isize)
                    .min(128)
            }
            (7, _) if e.key == 1 => self.dragging = false,
            (6, _) if e.key == 1 => {
                let p = self.panel(screen);
                if contains(p.close, e.x, e.y) {
                    return Action::Close;
                }
                if contains(p.send, e.x, e.y) {
                    return Action::Send;
                }
                if contains(p.input, e.x, e.y) {
                    self.jump(self.column(p, e.x), shift);
                    self.dragging = true;
                    if e.clicks >= 3 {
                        self.anchor = 0;
                        self.cursor = self.text.len();
                    } else if e.clicks == 2 {
                        self.anchor = self.text[..self.cursor].rfind(' ').map_or(0, |i| i + 1);
                        self.cursor += self.text[self.cursor..]
                            .find(' ')
                            .unwrap_or(self.text.len() - self.cursor);
                    }
                }
            }
            (5, _) if self.dragging => {
                let p = self.panel(screen);
                self.cursor = self.column(p, e.x);
            }
            _ => (),
        }
        Action::Edit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_selection_words_and_bounded_paste() {
        let mut d = Draft::default();
        d.replace("first second");
        let key = |d: &mut Draft, k: &str, mods| {
            let mut e = Event::sample(0, 2, k);
            e.ctrl = mods;
            d.input(&e, k, [1280., 720.]);
        };
        key(&mut d, "left", 3);
        assert_eq!(&d.text[d.selection()], "second");
        d.replace("third\nquit");
        assert_eq!(d.text, "first third");
        key(&mut d, "home", 0);
        key(&mut d, "delete", 1);
        assert_eq!(d.text, "third");
        key(&mut d, "a", 1);
        d.replace(&"W".repeat(200));
        assert_eq!(d.text.len(), LIMIT);
        let screen = [800., 600.];
        let p = d.panel(screen);
        let mut e = Event::sample(0, 6, "");
        e.key = 1;
        e.x = p.input[0] + p.input[2] - 6.;
        e.y = p.input[1] + 6.;
        d.input(&e, "", screen);
        e.kind = 5;
        e.x = p.input[0];
        d.input(&e, "", screen);
        assert_eq!(d.selection(), p.visible);
    }
}

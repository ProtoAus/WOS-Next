// SPDX-License-Identifier: GPL-2.0-or-later
//! A glyph is rasterized once for its exact output size. Every bitmap lands on
//! integer pixels; use those same advances when measuring or picking a caret.
use super::{Colour, Ui};
use crate::video::{ATLAS_H, ATLAS_W, Glyph};
use std::sync::OnceLock;

static ADVANCES: OnceLock<Vec<f32>> = OnceLock::new();
pub(super) fn install(glyphs: &[Glyph]) {
    if !cfg!(test) {
        ADVANCES.get_or_init(|| glyphs.iter().take(27 * 96).map(|g| g.advance).collect());
    }
}
fn index(row: usize, b: u8) -> usize {
    row * 96
        + if (32..127).contains(&b) {
            (b - 32) as usize
        } else {
            31
        }
}
fn regular(size: f32) -> usize {
    size.round().clamp(12., 38.) as usize - 12
}
fn display(px: f32) -> usize {
    42 + px.round().clamp(16., 120.) as usize - 16
}
fn advance(row: usize, b: u8) -> f32 {
    ADVANCES
        .get()
        .map_or_else(|| super::cell((row + 12) as f32), |a| a[index(row, b)])
}
pub(crate) fn prompt_width(size: f32) -> f32 {
    advance(regular(size), b'>') + (size * 0.25).round().max(4.)
}
pub(crate) fn input_range(
    text: &str,
    cursor: usize,
    size: f32,
    width: f32,
) -> std::ops::Range<usize> {
    let row = regular(size);
    let mut used = 0.;
    let mut start = cursor;
    let mut end = cursor;
    while start > 0 {
        let w = advance(row, text.as_bytes()[start - 1]);
        if used + w > width {
            break;
        }
        start -= 1;
        used += w;
    }
    while end < text.len() {
        let w = advance(row, text.as_bytes()[end]);
        if used + w > width {
            break;
        }
        end += 1;
        used += w;
    }
    start..end
}
pub(crate) fn caret(text: &str, size: f32, mut x: f32) -> usize {
    let row = regular(size);
    for (i, b) in text.bytes().enumerate() {
        let w = advance(row, b);
        if x < w * 0.5 {
            return i;
        }
        x -= w;
    }
    text.len()
}
impl Ui {
    fn run_width(&self, row: usize, text: &str) -> f32 {
        text.bytes()
            .map(|b| self.glyphs[index(row, b)].advance)
            .sum()
    }
    pub(super) fn width(&self, size: f32, text: &str) -> f32 {
        self.run_width(regular(size), text)
    }
    /// Of the narrow letters of the big readouts.
    pub(super) fn display_width(&self, px: f32, text: &str) -> f32 {
        self.run_width(display(px), text)
    }
    fn run(&mut self, xy: [f32; 2], row: usize, c: Colour, s: &str, center: bool) {
        let mut pen = (xy[0]
            - if center {
                self.run_width(row, s) * 0.5
            } else {
                0.
            })
        .round();
        let y = xy[1].round();
        for b in s.bytes() {
            let g = self.glyphs[index(row, b)];
            if g.w > 0. {
                self.quad(
                    [pen + g.x, y + g.y, g.w, g.h],
                    [
                        g.u / ATLAS_W as f32,
                        g.v / ATLAS_H as f32,
                        g.w / ATLAS_W as f32,
                        g.h / ATLAS_H as f32,
                    ],
                    c,
                    [0.; 4],
                );
            }
            pen += g.advance;
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn text(
        &mut self,
        x: f32,
        y: f32,
        px: f32,
        c: Colour,
        s: &str,
        display: bool,
        center: bool,
    ) {
        let row = if display {
            self::display(px)
        } else {
            regular(px)
        };
        self.run([x, y], row, c, s, center);
    }
    pub(super) fn title(&mut self, xy: [f32; 2], px: f32, c: Colour, s: &str, center: bool) {
        self.run(
            xy,
            27 + px.round().clamp(14., 28.) as usize - 14,
            c,
            s,
            center,
        );
    }
    pub(super) fn title_width(&self, px: f32, s: &str) -> f32 {
        self.run_width(27 + px.round().clamp(14., 28.) as usize - 14, s)
    }
    // Google Sans Code rows cover the mono readouts and window chrome.
    pub(super) fn mono(&mut self, xy: [f32; 2], px: f32, c: Colour, s: &str, right: bool) {
        let row = 27 + px.round().clamp(14., 28.) as usize - 14;
        let left = if right {
            xy[0] - self.run_width(row, s)
        } else {
            xy[0]
        };
        self.run([left, xy[1]], row, c, s, false);
    }
    pub(super) fn clipped(&mut self, xy: [f32; 2], size: f32, c: Colour, s: &str, max: f32) {
        let mut x = 0.;
        let end = s
            .char_indices()
            .find(|(_, ch)| {
                x += self.glyphs
                    [index(regular(size), if ch.is_ascii() { *ch as u8 } else { b'?' })]
                .advance
                    * ch.len_utf8() as f32;
                x > max
            })
            .map_or(s.len(), |(i, _)| i);
        self.label(xy[0], xy[1], size, c, &s[..end]);
    }
    pub(super) fn align_right(&mut self, right: f32, y: f32, size: f32, col: Colour, s: &str) {
        self.label(right - self.width(size, s), y, size, col, s);
    }
}

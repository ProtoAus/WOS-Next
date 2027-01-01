// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared chrome. Layout and input use the same physical-pixel rectangles.
//! Titles use the code font, everything else the text font.
use super::{CARD, Colour, ICE, INK, PANEL, Ui, WELL, alpha};
use crate::console::{
    Console,
    picker::Rect,
    window::{self, CLOSE, HEADER, INSET, TEXT},
};

pub(super) const HOVER: Colour = [0.143, 0.169, 0.23, 1.];
pub(super) const SELECTED: Colour = [0.14, 0.23, 0.34, 1.];
pub(super) const MINT: Colour = [0.478, 0.87, 0.75, 1.];
/// Corner radius of rows, buttons and key cells. Wells and HUD cards use CARD.
pub(super) const ITEM: f32 = 6.;
pub(super) const BODY: f32 = 16.;
pub(super) const SMALL: f32 = 15.;

/// Opacity, corner radius and blur: the console's settings, for every window.
pub(super) type Look = [f32; 3];
pub(super) fn look(c: &Console) -> Look {
    [
        c.num("scr_conalpha"),
        c.num("con_radius"),
        c.num("scr_conblur"),
    ]
}

impl Ui {
    pub(super) fn button(&mut self, [x, y, w, h]: Rect, text: &str, bg: Colour, fg: Colour) {
        self.rect(x, y, w, h, ITEM, bg);
        self.text(x + w / 2., y + h / 2. + 5.5, SMALL, fg, text, false, true);
    }
    /// No texture coordinates on chrome: use the first component for the
    /// title band. Keep hover masks, blur and the 64-byte quad unchanged.
    pub(super) fn chrome(
        &mut self,
        r: Rect,
        header: f32,
        hover: u8,
        [opacity, radius, blur]: Look,
    ) {
        self.quad(
            r,
            [header.round(), 0., 0., 0.],
            alpha(PANEL, opacity),
            [2., radius, hover as f32, u8::from(blur != 0.) as f32],
        );
    }
    pub(super) fn window(
        &mut self,
        r: Rect,
        title: &str,
        (note, colour): (&str, Colour),
        hover: u8,
        look: Look,
    ) {
        let [x, y, w, _] = r;
        self.chrome(r, HEADER, hover, look);
        let cy = y + HEADER / 2.;
        self.rect(x + 20., cy - 5., 10., 10., 5., ICE);
        self.title([x + 44., cy + 6.], 19., INK, title, false);
        let left = x + 44. + self.title_width(19., title) + 16.;
        self.clipped([left, cy + 6.], BODY, colour, note, x + w - 202. - left);
        self.button(
            window::close(r),
            "X",
            if hover == CLOSE {
                [0.75, 0.24, 0.31, 1.]
            } else {
                WELL
            },
            INK,
        );
    }
    /// The dark box for typed text, with its prompt.
    pub(super) fn well(&mut self, [x, y, w, h]: Rect, base: f32, size: f32) {
        self.rect(x, y, w, h, CARD, WELL);
        self.label(x + TEXT, base, size, ICE, ">");
    }
    /// Background of one list row.
    pub(super) fn row(&mut self, [x, y, w, h]: Rect, selected: bool, hovered: bool) {
        if selected || hovered {
            self.rect(x, y, w, h, ITEM, if selected { SELECTED } else { HOVER });
        }
        if selected {
            self.rect(x, y + 4., 3., h - 8., 1.5, ICE);
        }
    }
    pub(super) fn scrollbar(
        &mut self,
        [x, _, w, _]: Rect,
        (top, height): (f32, f32),
        hovered: bool,
    ) {
        self.rect(
            x + w / 2. - 2.,
            top,
            4.,
            height,
            2.,
            alpha(ICE, if hovered { 1. } else { 0.52 }),
        );
    }
    /// One line at the bottom left. Shrink a long question before cutting it.
    pub(super) fn footer(&mut self, [x, y, _, h]: Rect, right: f32, col: Colour, text: &str) {
        let left = x + INSET + TEXT;
        let room = right - 16. - left;
        let mut size = SMALL;
        while size > 12. && self.width(size, text) > room {
            size -= 1.;
        }
        self.clipped([left, y + h - 19.], size, col, text, room);
    }
}

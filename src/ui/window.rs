// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared chrome. Layout and input use the same physical-pixel rectangles.
use super::{Colour, DIM, ICE, INK, PANEL, Ui, WELL, alpha};
use crate::console::{
    picker::Rect,
    window::{self, CLOSE, HEADER},
};

pub(super) const HOVER: Colour = [0.143, 0.169, 0.23, 1.];
pub(super) const SELECTED: Colour = [0.14, 0.23, 0.34, 1.];
pub(super) const MINT: Colour = [0.478, 0.87, 0.75, 1.];

impl Ui {
    pub(super) fn button(&mut self, [x, y, w, h]: Rect, text: &str, bg: Colour, fg: Colour) {
        self.rect(x, y, w, h, 7., bg);
        self.title([x + w / 2., y + h / 2. + 6.], 17., fg, text, true);
    }
    pub(super) fn window(
        &mut self,
        r: Rect,
        title: &str,
        hover: u8,
        opacity: f32,
        radius: f32,
        blur: bool,
    ) {
        let [x, y, _, _] = r;
        self.quad(
            r,
            [0.; 4],
            alpha(PANEL, opacity),
            [2., radius, hover as f32, u8::from(blur) as f32],
        );
        let cy = y + HEADER / 2.;
        self.rect(x + 20., cy - 5., 10., 10., 5., ICE);
        self.title([x + 44., cy + 6.], 19., INK, title, false);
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
    pub(super) fn scrollbar(
        &mut self,
        [x, y, w, h]: Rect,
        (top, height): (f32, f32),
        hovered: bool,
    ) {
        self.rect(x + w / 2. - 2., y, 4., h, 2., WELL);
        self.rect(
            x + w / 2. - 3.,
            top,
            6.,
            height,
            3.,
            alpha(ICE, if hovered { 1. } else { 0.57 }),
        );
    }
    pub(super) fn footer(&mut self, [x, y, w, h]: Rect) {
        self.rect(x + 26., y + h - 128., w - 52., 1., 0., alpha(DIM, 0.25));
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Both menus: title bar, one tool line, rows, one footer line. The insets are
//! the console's, so all three windows line up.
use super::{DEFAULT, HEADER, Rect, close, extra, hud};

/// Edge of wells, rows and buttons, from the window's edge.
pub const INSET: f32 = 12.;
/// Text inside those, from their own edge.
pub const TEXT: f32 = 11.;
const ROW: f32 = 26.;
/// Key bindings: taller rows, so the key cells look like buttons.
const KEY_ROW: f32 = 30.;
const FOOTER: f32 = 48.;
const TAB: f32 = 82.;
const GAP: f32 = 6.;

#[derive(Clone, Copy)]
pub struct Layout {
    pub panel: Rect,
    pub list: Rect,
    pub row: f32,
    pub rows: usize,
    pub track: Rect,
    pub close: Rect,
    pub extra: Rect,
    /// The map picker's second title bar button.
    pub hud: Rect,
    pub search: Rect,
    pub clear: Rect,
    pub apply: Rect,
    pub cancel: Rect,
    pub col: [f32; 3],
    pub width: f32,
}
impl Layout {
    pub fn new(panel: Rect, keys: bool) -> Self {
        let [x, y, w, h] = panel;
        let top = y + HEADER + if keys { 28. } else { 48. };
        let height = (y + h - FOOTER - top).max(1.);
        let rows = ((height / if keys { KEY_ROW } else { ROW }).floor() as usize).max(1);
        let left = x + INSET;
        let right = x + w - INSET;
        let list = [left, top, w - 2. * INSET - 14., height];
        let width = ((list[2] - 210.) / 3. - GAP).floor().clamp(96., 126.);
        let col =
            std::array::from_fn(|i| left + list[2] - TEXT + GAP - (3 - i) as f32 * (width + GAP));
        let search = [left, y + HEADER + 8., right - left - 3. * (TAB + GAP), 32.];
        let button = y + h - 39.;
        Self {
            panel,
            list,
            row: height / rows as f32,
            rows,
            track: [right - 11., top, 16., height],
            close: close(panel),
            extra: extra(panel),
            hud: hud(panel),
            search,
            clear: [search[0] + search[2] - 28., search[1] + 5., 22., 22.],
            apply: [right - 104., button, 104., 30.],
            cancel: [right - 104. - GAP - 88., button, 88., 30.],
            col,
            width,
        }
    }
    pub fn tab(&self, i: usize) -> Rect {
        let [x, y, w, h] = self.search;
        [x + w + GAP + (TAB + GAP) * i as f32, y, TAB, h]
    }
    pub fn thumb(&self, first: usize, n: usize) -> (f32, f32) {
        let [_, top, _, height] = self.track;
        let h = (height * self.rows as f32 / n.max(self.rows) as f32)
            .max(30.)
            .min(height);
        let last = n.saturating_sub(self.rows).max(1);
        (top + (height - h) * first as f32 / last as f32, h)
    }
}
impl Default for Layout {
    fn default() -> Self {
        Self::new(DEFAULT, false)
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
use super::{DEFAULT, Rect, bindings, close};

#[derive(Clone, Copy)]
pub struct Layout {
    pub panel: Rect,
    pub list: Rect,
    pub row: f32,
    pub rows: usize,
    pub track: Rect,
    pub close: Rect,
    pub bindings: Rect,
    pub search: Rect,
    pub clear: Rect,
    pub apply: Rect,
    pub cancel: Rect,
    pub defaults: Rect,
    pub col: [f32; 3],
    pub width: f32,
}
impl Layout {
    pub fn new(panel: Rect, keys: bool) -> Self {
        let [x, y, w, h] = panel;
        let top = y + if keys { 100. } else { 192. };
        let height = (y + h - 142. - top).max(1.);
        let target = if keys { 40. } else { 47. };
        let rows = ((height / target).floor() as usize).max(1);
        let list = [x + 26., top, w - 72., height];
        let right = x + w - 26.;
        let width = ((w - 366.) / 3.).floor().clamp(96., 196.);
        let col = std::array::from_fn(|i| right - 32. - (3 - i) as f32 * (width + 10.) + 10.);
        Self {
            panel,
            list,
            row: height / rows as f32,
            rows,
            track: [x + w - 44., top, 24., height],
            close: close(panel),
            bindings: bindings(panel),
            search: [x + 26., y + 66., w - 52., 54.],
            clear: [right - 44., y + 76., 34., 34.],
            apply: [right - 192., y + h - 76., 192., 52.],
            cancel: [right - 364., y + h - 76., 156., 52.],
            defaults: [x + 26., y + h - 76., 218., 52.],
            col,
            width,
        }
    }
    pub fn tab(&self, i: usize) -> Rect {
        [
            self.panel[0] + 26. + 144. * i as f32,
            self.panel[1] + 136.,
            136.,
            38.,
        ]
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

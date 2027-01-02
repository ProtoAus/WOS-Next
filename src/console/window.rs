// SPDX-License-Identifier: GPL-2.0-or-later
//! All three tools use physical framebuffer pixels. The picker and its key
//! editor are two pages of the same window, not two independent popups.
use super::{Console, bindings::Mode, picker::Rect};
use crate::video::Event;
mod layout;
#[cfg(test)]
mod tests;
pub use layout::{INSET, Layout, TEXT};

pub const HEADER: f32 = 46.;
pub const DEFAULT: Rect = [600., 320., 720., 560.];
const MIN_MENU: [f32; 2] = [600., 360.];
const MOVE: u8 = 16;
pub const CLOSE: u8 = 32;

#[derive(Clone, Copy)]
pub struct Windows {
    pub size: [f32; 2],
    pub menu: Rect,
    restore: [Option<Rect>; 2],
    drag: Option<(u8, [f32; 2], Rect)>,
}
impl Default for Windows {
    fn default() -> Self {
        Self {
            size: [1920., 1200.],
            menu: DEFAULT,
            restore: [None; 2],
            drag: None,
        }
    }
}

pub fn contains([x, y, w, h]: Rect, a: f32, b: f32) -> bool {
    (x..x + w).contains(&a) && (y..y + h).contains(&b)
}
pub fn close([x, y, w, _]: Rect) -> Rect {
    [x + w - 46., y + 9., 30., 28.]
}
/// The menus' one title bar button: "Key bindings" or "Restore defaults".
pub fn extra([x, y, w, _]: Rect) -> Rect {
    [x + w - 194., y + 9., 140., 28.]
}

/// The map picker's second one: "Edit HUD".
pub fn hud(r: Rect) -> Rect {
    let [x, y, _, h] = extra(r);
    [x - 118., y, 112., h]
}

fn fit([x, y, w, h]: Rect, [sw, sh]: [f32; 2]) -> Rect {
    let (w, h) = (w.round().min(sw), h.round().min(sh));
    [
        x.round().clamp(0., sw - w),
        y.round().clamp(0., sh - h),
        w,
        h,
    ]
}

fn target(r: Rect, a: f32, b: f32, buttons: &[Rect]) -> u8 {
    let [x, y, w, h] = r;
    if !contains([x - 5., y - 5., w + 10., h + 10.], a, b) {
        return 0;
    }
    let edge = u8::from(a < x + 7.)
        | (2 * u8::from(a >= x + w - 7.))
        | (4 * u8::from(b < y + 7.))
        | (8 * u8::from(b >= y + h - 7.));
    if edge != 0 || b >= y + HEADER {
        return edge;
    }
    if contains(close(r), a, b) {
        return CLOSE;
    }
    if buttons.iter().any(|&button| contains(button, a, b)) {
        return 0;
    }
    MOVE
}

impl Console {
    pub fn screen(&self) -> [f32; 2] {
        self.windows.size
    }
    pub fn resize(&mut self, size: [f32; 2]) {
        if self.screen() == size {
            return;
        }
        let centered = self.windows.menu
            == fit(
                [
                    ((self.screen()[0] - DEFAULT[2]) * 0.5).round(),
                    ((self.screen()[1] - DEFAULT[3]) * 0.5).round(),
                    DEFAULT[2],
                    DEFAULT[3],
                ],
                self.screen(),
            );
        let maximized = self.windows.restore.map(|w| w.is_some());
        self.windows.size = size;
        for (name, n) in ["vid_width", "vid_height"].into_iter().zip(size) {
            self.vars
                .insert(name.into(), super::Value::new(n.to_string()));
        }
        // Preserve double-click restore through a change of output size.
        for other in self.windows.restore.iter_mut().flatten() {
            *other = fit(*other, size);
        }
        self.windows.drag = None;
        self.selecting = false;
        self.picker.release_pointer();
        self.bindings.release();
        self.board.release();
        self.hud.release();
        let menu = if centered {
            [
                (size[0] - DEFAULT[2]) * 0.5,
                (size[1] - DEFAULT[3]) * 0.5,
                DEFAULT[2],
                DEFAULT[3],
            ]
        } else {
            self.windows.menu
        };
        let [w, h] = size;
        let full = [0., 0., w, h];
        self.place_menu(if maximized[0] { full } else { fit(menu, size) });
        if maximized[1] {
            self.place_console(full);
        }
        self.hud_revision = self.hud_revision.wrapping_add(1);
    }
    pub fn rect(&self) -> Rect {
        fit(
            [
                self.num("con_x"),
                self.num("con_y"),
                self.num("con_width"),
                self.num("con_height"),
            ],
            self.screen(),
        )
    }
    pub(super) fn cancel_drag(&mut self) {
        self.windows.drag = None;
    }
    fn place_menu(&mut self, rect: Rect) {
        self.windows.menu = rect;
        self.picker.layout(rect);
        self.bindings.layout(rect);
        if self.board.open {
            self.board.layout(rect);
        }
        if self.lab.open {
            self.lab.layout(rect);
        }
    }
    fn place(&mut self, r: Rect) {
        let r = fit(r, self.screen());
        if !self.visible {
            if self.windows.menu != r {
                self.place_menu(r);
            }
        } else if self.rect() != r {
            self.place_console(r);
        }
    }
    fn place_console(&mut self, r: Rect) {
        for (k, v) in ["con_x", "con_y", "con_width", "con_height"]
            .into_iter()
            .zip(r)
        {
            self.vars.insert(k.into(), super::Value::new(v.to_string()));
        }
        self.dirty = true;
    }
    pub(super) fn window_pointer(&mut self, e: &Event) -> bool {
        let (a, b) = (e.x, e.y);
        self.mouse = [a, b];
        if self.selecting
            || self.picker.drag.is_some()
            || self.bindings.drag.is_some()
            || self.board.drag.is_some()
            || (self.bindings.open && self.bindings.mode != Mode::Browse)
            || (self.visible
                && self.windows.drag.is_none()
                && self.menu().is_some_and(|m| m.hit(self.mouse).is_some()))
        {
            return false;
        }
        let r = if self.visible {
            self.rect()
        } else {
            self.windows.menu
        };
        let id = usize::from(self.visible);
        let buttons = [extra(r), hud(r)];
        let buttons = match (
            self.visible || self.board.pinned || self.lab.open,
            self.picker.open,
        ) {
            (true, _) => &[][..],
            (_, true) => &buttons[..],
            _ => &buttons[..1],
        };
        let tabs = [0, 1].map(|i| self.bindings.tab(i));
        let tabs = self.bindings.open
            && self.bindings.page.style.is_some()
            && tabs.iter().any(|&r| contains(r, a, b));
        if tabs && self.windows.drag.is_none() {
            return false;
        }
        let hit = target(r, a, b, buttons);
        let release = e.kind == 7 && e.key == 1;
        let hover = self.windows.drag.map_or(hit, |d| d.0);
        if hover != self.hover {
            self.hover = hover;
            crate::video::cursor(hover);
        }
        if e.kind == 6 && e.key == 1 && self.windows.drag.is_none() {
            if hit == CLOSE {
                if self.visible {
                    self.toggle();
                    return true;
                }
                return false; // page handles cancel / unsaved draft
            }
            if hit == MOVE && e.clicks >= 2 {
                let [w, h] = self.screen();
                let next = self.windows.restore[id].take().unwrap_or_else(|| {
                    self.windows.restore[id] = Some(r);
                    [0., 0., w, h]
                });
                self.place(next);
                return true;
            }
            if hit != 0 {
                self.windows.drag = Some((hit, [a, b], r));
            }
        }
        let Some((edge, [ax, ay], [x, y, w, h])) = self.windows.drag else {
            return false;
        };
        if e.kind == 5 || release {
            let [sw, sh] = self.screen();
            let [mw, mh] = if self.visible {
                [440f32, 220f32]
            } else {
                MIN_MENU
            };
            let (mw, mh) = (mw.min(sw), mh.min(sh));
            let (dx, dy) = ((a - ax).round(), (b - ay).round());
            let mut next = [x, y, w, h];
            if edge == MOVE {
                next = [x + dx, y + dy, w, h];
            }
            if edge & 1 != 0 {
                next[0] = (x + dx).clamp(0., x + w - mw);
                next[2] = w + x - next[0];
            }
            if edge & 2 != 0 {
                next[2] = (w + dx).clamp(mw, sw - x);
            }
            if edge & 4 != 0 {
                next[1] = (y + dy).clamp(0., y + h - mh);
                next[3] = h + y - next[1];
            }
            if edge & 8 != 0 {
                next[3] = (h + dy).clamp(mh, sh - y);
            }
            if next != r {
                self.windows.restore[id] = None;
                self.place(next);
            }
            if release {
                self.windows.drag = None;
            }
        }
        true
    }
}

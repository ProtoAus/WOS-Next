// SPDX-License-Identifier: GPL-2.0-or-later
//! The picture of `hud_edit`: boxes around the parts and the menu on top.
use super::{
    Colour, DIM, GOLD, ICE, INK, Ui, WELL, alpha, panels,
    place::{PARTS, Part, Place},
    window::{BODY, HOVER, ITEM, Look, SMALL},
};
use crate::{
    console::{
        Console,
        hud::{Hit, Kind, Line, ROWS, View, row},
        picker::Rect,
        window::CLOSE,
    },
    play::Game,
};

/// Parts that are on but have nothing to show at the moment.
pub(super) type Empty = [bool; PARTS.len()];

fn name(part: Part) -> &'static str {
    match part {
        Part::Timer => "Timer",
        Part::Speed => "Speed",
        Part::Strafe => "Strafe bar",
        Part::Board => "Board rating",
        Part::Boarding => "Enter / leave speeds",
        Part::Keys => "Keys",
        Part::Mouse => "Mouse",
        Part::Fps => "FPS",
        Part::Net => "Net graph",
        Part::Frames => "Frame time",
        Part::Budget => "Frame budget",
        Part::Pipeline => "Render steps",
    }
}
impl Ui {
    pub(super) fn note_empty(&mut self, c: &Console, g: &Game, hud: bool) {
        let recent = |at: f32, life: &str| at > 0. && g.time() - at < c.num(life).max(0.1);
        let board = g.board.as_ref().map_or(0., |b| b.at);
        let leave = g.leave.map_or(0., |l| l.0);
        self.empty = PARTS.map(|part| match part {
            Part::Timer => !hud || g.course.is_none() || g.noclip,
            Part::Strafe => !hud || g.noclip,
            Part::Board => !hud || !recent(board, "hud_board_fade"),
            Part::Boarding => {
                let life = "hud_boarding_fade";
                !hud || !recent(board, life) && !recent(leave, life)
            }
            Part::Net | Part::Frames | Part::Budget | Part::Pipeline => false,
            _ => !hud,
        });
    }
    fn outline(&mut self, [x, y, w, h]: Rect, px: f32, colour: Colour) {
        for r in [
            [x, y, w, px],
            [x, y + h - px, w, px],
            [x, y + px, px, h - 2. * px],
            [x + w - px, y + px, px, h - 2. * px],
        ] {
            self.rect(r[0], r[1], r[2], r[3], 0., colour);
        }
    }
    pub(super) fn hud_editor(&mut self, c: &Console, look: Look) {
        let place = Place::new(c);
        let [sw, sh] = place.screen;
        let edit = &c.hud;
        for (i, &part) in PARTS.iter().enumerate() {
            if !c.hud_part(part) {
                continue;
            }
            let [x, y, w, h] = place.spot(part).rect.map(f32::round);
            let r = [x - 3., y - 3., w + 6., h + 6.];
            let live = !self.empty[i];
            let held = edit.dragged() == Some(part);
            let hot = match edit.hover {
                Hit::Part(p) => p == part,
                Hit::Row(k) | Hit::Switch(k) => k == row(part),
                _ => false,
            };
            if !live {
                self.rect(r[0], r[1], r[2], r[3], 0., alpha(WELL, 0.24));
            }
            let (px, colour) = match (held || hot, live) {
                (true, _) => (2., GOLD),
                (_, true) => (1., alpha(ICE, 0.55)),
                _ => (1., alpha(DIM, 0.4)),
            };
            self.outline(r, px, colour);
            if live && !held && !hot {
                continue;
            }
            // Inside an empty box; above a part, or below it at the top.
            let label = name(part);
            let wide = self.width(SMALL, label);
            let left = (x + (w - wide) * 0.5).clamp(4., (sw - wide - 4.).max(4.));
            let base = if !live && h >= 20. {
                y + h * 0.5 + 5.5
            } else if y > 26. {
                y - 9.
            } else {
                y + h + 20.
            };
            let ink = if held || hot { GOLD } else { DIM };
            self.label(left + 1., base + 1., SMALL, alpha(WELL, 0.9), label);
            self.label(left, base, SMALL, ink, label);
        }
        let [gx, gy] = edit.guides;
        if let Some(x) = gx {
            self.rect(x.round(), 0., 1., sh, 0., alpha(GOLD, 0.8));
        }
        if let Some(y) = gy {
            self.rect(0., y.round(), sw, 1., 0., alpha(GOLD, 0.8));
        }
        self.hud_menu(c, &c.hud_view(), look);
    }
    /// On or off by the place of its knob, not by colour alone.
    fn switch(&mut self, [x, y, w, h]: Rect, on: bool, hot: bool, usable: bool) {
        let fade = if usable { 1. } else { 0.35 };
        let back = match (on, hot) {
            (true, _) => ICE,
            (_, true) => [0.26, 0.31, 0.41, 1.],
            _ => [0.19, 0.225, 0.3, 1.],
        };
        self.rect(x, y, w, h, h * 0.5, alpha(back, fade));
        let d = h - 6.;
        let kx = if on { x + w - d - 3. } else { x + 3. };
        let knob = if on { WELL } else { DIM };
        self.rect(kx, y + 3., d, d, d * 0.5, alpha(knob, fade));
    }
    fn hud_menu(&mut self, c: &Console, view: &View, look: Look) {
        let edit = &c.hud;
        let close = if edit.hover == Hit::Close { CLOSE } else { 0 };
        self.window(view.rect, "Edit HUD", ("", DIM), close, look);
        let [x, _, w, h] = view.rect;
        let part = match edit.hover {
            Hit::Part(p) => Some(row(p)),
            _ => None,
        };
        for i in 0..view.shown {
            let r @ [lx, ly, lw, lh] = view.line(i);
            let base = ly + lh * 0.5 + 5.5;
            match view.lines[view.first + i] {
                Line::Row(k) => {
                    let on = c.hud_row(k);
                    let hot = matches!(edit.hover, Hit::Row(n) | Hit::Switch(n) if n == k)
                        || part == Some(k);
                    let open = edit.unfolded == Some(k);
                    if hot || open {
                        self.rect(lx, ly + 1., lw, lh - 2., ITEM, HOVER);
                    }
                    self.switch(View::switch(r), on, edit.hover == Hit::Switch(k), true);
                    let ink = if on { INK } else { DIM };
                    self.label(lx + 58., base, BODY, ink, ROWS[k].name);
                    if !ROWS[k].options.is_empty() {
                        let arrow = if open { "v" } else { ">" };
                        self.text(lx + lw - 16., base, SMALL, DIM, arrow, false, true);
                    }
                }
                Line::Opt(k, j) => {
                    let opt = &ROWS[k].options[j];
                    let usable = c.hud_usable(k, opt);
                    let ink = if usable { INK } else { alpha(DIM, 0.5) };
                    self.label(lx + 58., base, SMALL, ink, opt.name);
                    let hot = |side| usable && edit.hover == Hit::Opt(k, j, side);
                    let back = |hot| if hot { HOVER } else { WELL };
                    let r1 = View::control(r, opt.kind, 1);
                    match opt.kind {
                        Kind::Flag => {
                            self.switch(r1, c.hud_flag(opt), hot(1), usable);
                        }
                        Kind::Pick(_) => self.button(r1, &c.hud_value(opt), back(hot(1)), ink),
                        Kind::Step(..) => {
                            let r0 = View::control(r, opt.kind, -1);
                            self.button(r0, "-", back(hot(-1)), ink);
                            self.button(r1, "+", back(hot(1)), ink);
                            let mid = (r0[0] + r0[2] + r1[0]) * 0.5;
                            self.text(mid, base, SMALL, ink, &c.hud_value(opt), false, true);
                        }
                    }
                }
            }
        }
        if view.lines.len() > view.shown {
            let [_, top, _, _] = view.line(0);
            let track = view.shown as f32 * crate::console::hud::LINE;
            let unit = track / view.lines.len() as f32;
            let bar = [x + w - 7., top, 6., track];
            let thumb = (top + view.first as f32 * unit, view.shown as f32 * unit);
            self.scrollbar(bar, thumb, false);
        }
        let hint = if edit.dragged().is_some() {
            "Hold Shift to move freely"
        } else {
            "Drag to move, right-click to put back"
        };
        let base = view.rect[1] + h - 48.;
        self.clipped([x + 14., base], SMALL, DIM, hint, w - 28.);
        let hot = edit.hover == Hit::Reset;
        let (text, back, ink) = match (edit.sure, hot) {
            (true, _) => ("Sure?", panels::RED, WELL),
            (_, true) => ("Reset all", HOVER, INK),
            _ => ("Reset all", WELL, INK),
        };
        self.button(view.reset(), text, back, ink);
        let back = if edit.hover == Hit::Done { INK } else { ICE };
        self.button(view.done(), "Done", back, WELL);
    }
}

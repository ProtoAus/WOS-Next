// SPDX-License-Identifier: GPL-2.0-or-later
//! What a controller adds to the screen: the frame around what it points at,
//! the line that says what its buttons do here, and its key bindings page.
use super::{
    DIM, GOLD, ICE, INK, Ui, WELL, alpha,
    marks::Mark,
    window::{BODY, HOVER, ITEM, Look, MINT, SELECTED, SMALL},
};
use crate::console::{
    Console,
    bindings::{
        Bindings, Hit, Mode, ROWS,
        controller::{Line, Show, setting},
    },
    pad::{self, Screen, Style},
    window::TEXT,
};

/// The symbol on the button, where it is not a letter.
fn symbol(style: Style, key: i32) -> Option<Mark> {
    Some(match (style, key) {
        (_, 11) => Mark::PadUp,
        (_, 12) => Mark::PadDown,
        (_, 13) => Mark::PadLeft,
        (_, 14) => Mark::PadRight,
        (Style::PlayStation, pad::A) => Mark::Cross,
        (Style::PlayStation, pad::B) => Mark::Circle,
        (Style::PlayStation, pad::X) => Mark::Square,
        (Style::PlayStation, pad::Y) => Mark::Triangle,
        _ => return None,
    })
}

impl Ui {
    /// One button, `h` high, with its left edge at x. Returns its width.
    fn pad_button(&mut self, [x, cy]: [f32; 2], h: f32, style: Style, key: i32) -> f32 {
        const CAP: [f32; 4] = [0.21, 0.26, 0.35, 1.];
        let face = (0..4).contains(&key);
        let label = style.label(key);
        let size = (h * 0.66).round().max(12.);
        let w = if face || symbol(style, key).is_some() {
            h
        } else {
            (self.width(size, label) + h * 0.7).max(h)
        };
        let r = if face { h / 2. } else { h * 0.26 };
        self.rect(x, cy - h / 2., w, h, r, CAP);
        if let Some(mark) = symbol(style, key) {
            self.mark(mark, [x + w / 2., cy], h * 0.72, INK);
        } else {
            self.text(x + w / 2., cy + size * 0.35, size, INK, label, false, true);
        }
        w
    }
    fn pad_line_width(&self, h: f32, style: Style, hints: &[(i32, &str)]) -> f32 {
        let size = (h * 0.66).round().max(12.);
        hints
            .iter()
            .map(|&(key, text)| {
                let label = style.label(key);
                let button = if (0..4).contains(&key) || symbol(style, key).is_some() {
                    h
                } else {
                    (self.width(size, label) + h * 0.7).max(h)
                };
                button + h * 0.3 + self.width(size, text) + h * 0.8
            })
            .sum::<f32>()
            - h * 0.8
    }
    fn pad_line(&mut self, [mut x, cy]: [f32; 2], h: f32, style: Style, hints: &[(i32, &str)]) {
        let size = (h * 0.66).round().max(12.);
        for &(key, text) in hints {
            x += self.pad_button([x, cy], h, style, key) + h * 0.3;
            self.label(x, cy + size * 0.35, size, INK, text);
            x += self.width(size, text) + h * 0.8;
        }
    }
    /// Above every window. Nothing at all while the mouse is used.
    pub(super) fn pad_overlay(&mut self, c: &Console) {
        if !c.pad.active {
            return;
        }
        let screen = c.pad_screen();
        if screen == Screen::None {
            return;
        }
        if let Some([x, y, w, h]) = c.pad.focus {
            let t = (self.screen[1] / 800.).max(1.) * 2.;
            for [x, y, w, h] in [
                [x - t, y - t, w + 2. * t, t],
                [x - t, y + h, w + 2. * t, t],
                [x - t, y, t, h],
                [x + w, y, t, h],
            ] {
                self.rect(x, y, w, h, t * 0.5, MINT);
            }
        } else if screen == Screen::Hud {
            let [x, y] = c.pad.at;
            self.rect(x - 7., y - 7., 14., 14., 7., WELL);
            self.rect(x - 4., y - 4., 8., 8., 4., MINT);
        }
        let style = c.pad.style.unwrap_or_default();
        let hints = c.pad_hints();
        if hints.is_empty() {
            return;
        }
        let [sw, sh] = self.screen;
        // On a 7 inch screen this has to be read at arm's length.
        let mut h = (sh / 800. * 24.).clamp(20., 44.).round();
        while h > 16. && self.pad_line_width(h, style, &hints) > sw - 40. {
            h -= 1.;
        }
        let w = self.pad_line_width(h, style, &hints);
        let [x, cy] = match (screen, c.front_browser()) {
            (Screen::Browser, Some(b)) => {
                if !self.pad_footer {
                    return; // it says something more important
                }
                let [x, y, _, height] = b.layout.footer;
                [x, y + height / 2.]
            }
            _ => [((sw - w) / 2.).round(), sh - h * 0.5 - 12.],
        };
        if screen != Screen::Browser {
            let edge = h * 0.55;
            self.rect(
                x - edge,
                cy - h * 0.5 - 6.,
                w + 2. * edge,
                h + 12.,
                h * 0.5,
                alpha(WELL, 1.05),
            );
        }
        self.pad_line([x, cy], h, style, &hints);
    }

    /// The two pages of the key bindings, in their title bar.
    pub(super) fn pad_tabs(&mut self, b: &Bindings) {
        for (i, label) in ["Keyboard", "Controller"].into_iter().enumerate() {
            let on = b.page.open == (i == 1);
            let (bg, fg) = match (on, b.hover == Hit::Tab(i)) {
                (true, _) => (ICE, WELL),
                (_, true) => (HOVER, INK),
                _ => (WELL, INK),
            };
            self.button(b.tab(i), label, bg, fg);
        }
        if b.changed() {
            let [x, y, w, h] = b.tab(1);
            let room = b.layout.extra[0] - x - w - 24.;
            self.clipped(
                [x + w + 12., y + h / 2. + 5.5],
                SMALL,
                GOLD,
                "Unsaved changes",
                room,
            );
        }
    }
    pub(super) fn pad_page(&mut self, b: &Bindings, hover: u8, look: Look) {
        let l = b.layout;
        let p = &b.page;
        let style = p.style.unwrap_or_default();
        self.window(l.panel, "Key bindings", ("", GOLD), hover, look);
        self.pad_tabs(b);
        if b.mode == Mode::Browse {
            let bg = if b.hover == Hit::Defaults {
                HOVER
            } else {
                WELL
            };
            self.button(l.extra, "Restore defaults", bg, INK);
        }
        let editing = b.mode == Mode::Capture;
        for (i, &line) in p.lines.iter().enumerate().skip(p.first).take(b.rows()) {
            let [x, y, w, h] = b.slot(i);
            let (name, mid) = (x + TEXT, (y + h / 2.).round());
            let here = p.line == i;
            let hot = matches!(b.hover, Hit::Row(n) | Hit::Key(n, _) if n == i);
            match line {
                Line::Head(label) => {
                    self.label(name, mid + 6., SMALL, MINT, label);
                    let start = name + self.width(SMALL, label) + TEXT;
                    let rule = x + w - TEXT - start;
                    self.rect(start, mid, rule, 1., 0., alpha(MINT, 0.19));
                }
                Line::Value(n) => {
                    self.row([x, y + 1., w, h - 2.], here, hot);
                    let s = setting(n);
                    let v = p.values[n];
                    let [left, _, width, _] = b.bar(i);
                    self.clipped([name, mid + 6.], BODY, INK, s.label, left - name - 20.);
                    let tint = if here { MINT } else { ICE };
                    let right = x + w - TEXT;
                    if matches!(s.show, Show::Switch) {
                        let on = v != 0.;
                        let bg = if on { tint } else { WELL };
                        self.rect(left, mid - 10., 38., 20., 10., bg);
                        let knob = left + if on { 21. } else { 3. };
                        self.rect(knob, mid - 7., 14., 14., 7., if on { WELL } else { DIM });
                    } else {
                        let fill = s.fraction(v) * width;
                        self.rect(left, mid - 3., width, 6., 3., WELL);
                        self.rect(left, mid - 3., fill, 6., 3., tint);
                        self.rect(left + fill - 8., mid - 8., 16., 16., 8., tint);
                        self.rect(left + fill - 3., mid - 3., 6., 6., 3., WELL);
                    }
                    self.align_right(right, mid + 6., SMALL, tint, &s.text(v));
                }
                Line::Bind(n) => {
                    self.row([x, y + 1., w, h - 2.], here, hot);
                    let room = l.col[0] - name - 8.;
                    self.clipped([name, mid + 6.], BODY, INK, ROWS[n].0, room);
                    for j in 0..3 {
                        let [cx, cy, cw, ch] = b.cell(i, j);
                        let selected = here && p.col == j;
                        let key = p.slots[n][j].as_deref();
                        let label = if editing && selected {
                            "Press button"
                        } else {
                            key.map_or("-", |k| style.legend(k).unwrap_or(k))
                        };
                        let (bg, fg) = if selected && editing {
                            (GOLD, WELL)
                        } else if selected {
                            (ICE, WELL)
                        } else if b.hover == Hit::Key(i, j) {
                            (SELECTED, ICE)
                        } else if key.is_some() {
                            (WELL, INK)
                        } else {
                            (alpha(WELL, 0.46), alpha(DIM, 0.65))
                        };
                        self.rect(cx, cy + 3., cw, ch - 6., ITEM, bg);
                        let size = if self.width(SMALL, label) > cw - 10. {
                            13.
                        } else {
                            SMALL
                        };
                        self.text(cx + cw / 2., mid + 6., size, fg, label, false, true);
                    }
                }
            }
        }
        self.scrollbar(b.pad_track(), b.pad_thumb(), b.hover == Hit::Scroll);
        let (tip, colour) = if !b.note.is_empty() {
            (b.note.as_str(), GOLD)
        } else if editing {
            ("Press a button on the controller.", GOLD)
        } else {
            match p.at() {
                Line::Value(n) => (setting(n).tip, DIM),
                _ => ("One button does one thing. An action can have three.", DIM),
            }
        };
        self.footer(l.panel, l.cancel[0], colour, tip);
        let bg = if b.hover == Hit::Cancel { HOVER } else { WELL };
        self.button(l.cancel, "Cancel", bg, INK);
        if !editing {
            let text = match b.mode {
                Mode::Conflict(_) => "Move",
                Mode::Defaults => "Restore",
                _ => "Apply",
            };
            let bg = if b.hover == Hit::Apply { INK } else { ICE };
            self.button(l.apply, text, bg, WELL);
        }
    }
    /// Both sticks as they are right now, with what the settings make of them.
    /// Not cached: this is how a dead zone is found.
    pub(super) fn pad_sticks(&mut self, c: &Console) {
        let b = &c.bindings;
        if !b.page.open || !b.pictures() {
            return;
        }
        let [x, y, w, _] = b.layout.list;
        let v = |var: &str| {
            (0..b.page.values.len())
                .find(|&i| setting(i).var == var)
                .map_or(0., |i| b.page.values[i])
        };
        let r = 38.;
        let cy = y + 22.;
        let text = |ui: &mut Self, x: f32, lines: [&str; 3]| {
            ui.label(x, cy - 16., BODY, INK, lines[0]);
            ui.label(x, cy + 5., 14., DIM, lines[1]);
            ui.label(x, cy + 23., 14., DIM, lines[2]);
        };
        let [move_, look] = c.pad.sticks;
        // Left: what is a strafe, and where the brake is.
        let cx = x + TEXT + r;
        self.rect(cx - r, cy - r, 2. * r, 2. * r, r, WELL);
        let air = v("joy_airstrafe") != 0.;
        if air {
            let brake = v("joy_air_back") * 0.5;
            let side = v("joy_air_side");
            // Small dots instead of a shape: the engine draws only boxes.
            for i in 0..19 {
                for j in 0..19 {
                    let [a, d] = [i, j].map(|n| (n as f32 - 9.) / 9.);
                    let far = a.hypot(d);
                    if far > 0.94 {
                        continue;
                    }
                    let braking =
                        brake > 0. && far >= 0.5 && a.abs().atan2(d).to_degrees() <= brake;
                    let colour = if braking {
                        alpha(GOLD, 0.75)
                    } else if a.abs() >= side {
                        alpha(ICE, 0.42)
                    } else {
                        continue;
                    };
                    self.rect(cx + a * r - 1.5, cy + d * r - 1.5, 3., 3., 1.5, colour);
                }
            }
        } else {
            let dead = v("joy_deadzone_move") * r;
            self.rect(cx - dead, cy - dead, 2. * dead, 2. * dead, dead, HOVER);
        }
        self.stick_dot([cx, cy], r, move_);
        text(
            self,
            cx + r + 14.,
            if air {
                [
                    "Left stick in the air",
                    "Blue: full strafe",
                    "Yellow: brake",
                ]
            } else {
                ["Left stick", "Grey: dead zone", ""]
            },
        );
        // Right: dead zone only.
        let cx = x + w * 0.5 + r + 20.;
        self.rect(cx - r, cy - r, 2. * r, 2. * r, r, WELL);
        let dead = v("joy_deadzone_look") * r;
        self.rect(cx - dead, cy - dead, 2. * dead, 2. * dead, dead, HOVER);
        self.stick_dot([cx, cy], r, look);
        text(
            self,
            cx + r + 14.,
            ["Right stick", "Grey: dead zone", "Move both to try"],
        );
    }
    fn stick_dot(&mut self, [x, y]: [f32; 2], r: f32, [a, b]: [f32; 2]) {
        let far = a.hypot(b).max(1.);
        let (x, y) = (x + a / far * r, y + b / far * r);
        self.rect(x - 6., y - 6., 12., 12., 6., WELL);
        self.rect(x - 4.5, y - 4.5, 9., 9., 4.5, INK);
    }
}

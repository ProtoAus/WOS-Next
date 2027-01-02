// SPDX-License-Identifier: GPL-2.0-or-later
//! The controller's page of the key bindings. It is there while a controller
//! is connected, and shares the draft, Apply and Cancel with the keyboard's.
use super::{BINDS, Bindings, Binds, Drag, Event, Hit, Mode, ROWS, Rect, Slots, action, pairs};
use crate::console::{
    VARS,
    pad::{self, Style},
    window::{TEXT, contains},
};

pub enum Show {
    /// On or off.
    Switch,
    /// So many of a unit, after the number.
    Number(usize, &'static str),
    Percent,
}
pub struct Setting {
    pub var: &'static str,
    pub label: &'static str,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub show: Show,
    /// What is good to know while it is selected.
    pub tip: &'static str,
}
const fn set(
    var: &'static str,
    label: &'static str,
    [min, max, step]: [f32; 3],
    show: Show,
    tip: &'static str,
) -> Setting {
    Setting {
        var,
        label,
        min,
        max,
        step,
        show,
        tip,
    }
}
const SPEED: Show = Show::Number(0, " deg/s");
/// Section, and its settings.
pub const SECTIONS: [(&str, &[Setting]); 4] = [
    (
        "LOOKING",
        &[
            set(
                "joy_yaw",
                "Look speed",
                [20., 500., 5.],
                SPEED,
                "How fast the right stick turns you, pushed all the way.",
            ),
            set(
                "joy_pitch",
                "Up and down speed",
                [20., 500., 5.],
                SPEED,
                "How fast the right stick looks up and down.",
            ),
            set(
                "joy_curve",
                "Fine aim",
                [1., 3., 0.1],
                Show::Number(1, ""),
                "Higher: small pushes turn slower. 1 is a straight line.",
            ),
            set(
                "joy_deadzone_look",
                "Right stick dead zone",
                [0., 0.4, 0.01],
                Show::Percent,
                "Raise it if the view drifts on its own.",
            ),
            set(
                "joy_inverty",
                "Invert up and down",
                [0., 1., 1.],
                Show::Switch,
                "Push up to look down.",
            ),
        ],
    ),
    (
        "TURN BUTTONS",
        &[set(
            "joy_turnspeed",
            "Turn speed",
            [20., 420., 5.],
            SPEED,
            "How fast the turn buttons turn. The keyboard has its own speed.",
        )],
    ),
    (
        "STRAFING",
        &[
            set(
                "joy_airstrafe",
                "D-pad in the air",
                [0., 1., 1.],
                Show::Switch,
                "In the air, left and right are all or nothing, and forward is off.",
            ),
            set(
                "joy_air_side",
                "Strafe from",
                [0.1, 0.8, 0.05],
                Show::Percent,
                "How far to the side the stick must go to strafe.",
            ),
            set(
                "joy_air_back",
                "Brake zone",
                [0., 120., 5.],
                Show::Number(0, " deg"),
                "How wide the bottom middle is, where you brake. 0: never brake.",
            ),
            set(
                "joy_deadzone_move",
                "Left stick dead zone",
                [0., 0.4, 0.01],
                Show::Percent,
                "On the ground. Raise it if you walk on your own.",
            ),
        ],
    ),
    (
        "TRIGGERS",
        &[set(
            "joy_trigger",
            "Trigger point",
            [0.05, 0.95, 0.05],
            Show::Percent,
            "How far to pull a trigger before it counts.",
        )],
    ),
];
pub const SETTINGS: usize = 11;
pub fn setting(i: usize) -> &'static Setting {
    SECTIONS.iter().flat_map(|(_, s)| s.iter()).nth(i).unwrap()
}
impl Setting {
    pub fn text(&self, v: f32) -> String {
        match self.show {
            Show::Switch => if v == 0. { "Off" } else { "On" }.into(),
            Show::Percent => format!("{:.0}%", v * 100.),
            Show::Number(digits, unit) => format!("{v:.digits$}{unit}"),
        }
    }
    pub fn fraction(&self, v: f32) -> f32 {
        ((v - self.min) / (self.max - self.min)).clamp(0., 1.)
    }
    fn round(&self, v: f32) -> f32 {
        // Not a multiple of the step in binary: 0.35, never 0.35000002.
        let whole = (1. / self.step).round().max(1.);
        let n = (v / self.step).round();
        let v = if whole > 1. { n / whole } else { n * self.step };
        v.clamp(self.min, self.max)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line {
    Head(&'static str),
    Value(usize),
    /// An index into ROWS.
    Bind(usize),
}

#[derive(Default)]
pub struct Page {
    /// Shown, instead of the keyboard's.
    pub open: bool,
    pub style: Option<Style>,
    pub lines: Vec<Line>,
    pub line: usize,
    pub col: usize,
    pub first: usize,
    pub values: [f32; SETTINGS],
    pub original: [f32; SETTINGS],
    pub slots: Vec<Slots>,
}
/// Two round pictures of the sticks, above the list.
pub const STICKS: f32 = 112.;

impl Page {
    pub fn fill(&mut self, draft: &Binds) {
        self.slots = vec![Slots::default(); ROWS.len()];
        for (_, name, _) in pad::BUTTONS {
            if let Some(i) = draft.get(name).and_then(|cmd| action(cmd))
                && let Some(slot) = self.slots[i].iter_mut().find(|s| s.is_none())
            {
                *slot = Some(name.into());
            }
        }
    }
    pub fn begin(&mut self, style: Option<Style>, values: [f32; SETTINGS], draft: &Binds) {
        let mut lines = vec![];
        let mut n = 0;
        for (head, settings) in SECTIONS {
            lines.push(Line::Head(head));
            for _ in settings {
                lines.push(Line::Value(n));
                n += 1;
            }
        }
        lines.extend(ROWS.iter().enumerate().map(|(i, &(label, cmd))| {
            if cmd.is_empty() {
                Line::Head(label)
            } else {
                Line::Bind(i)
            }
        }));
        *self = Self {
            open: style.is_some(),
            style,
            lines,
            line: 1,
            values,
            original: values,
            ..Self::default()
        };
        self.fill(draft);
    }
    pub fn at(&self) -> Line {
        self.lines.get(self.line).copied().unwrap_or(Line::Head(""))
    }
}

impl Bindings {
    /// Plugged in or pulled out, with the window open or not.
    pub fn pad_changed(&mut self, style: Option<Style>) {
        if !self.open || self.page.style == style {
            return;
        }
        let new = self.page.style.is_none();
        self.page.style = style;
        if style.is_none() {
            self.page.open = false;
            self.browse();
        } else if new && self.mode == Mode::Browse {
            self.page.open = true;
        }
        self.touch();
    }
    pub fn tab(&self, i: usize) -> Rect {
        let [x, y, _, _] = self.layout.panel;
        [x + 188. + 96. * i as f32, y + 9., 92., 28.]
    }
    pub fn turn_tab(&mut self) {
        self.show_tab(!self.page.open);
    }
    pub(super) fn show_tab(&mut self, controller: bool) {
        self.page.open = controller && self.page.style.is_some();
        self.hover = Hit::None;
        self.browse();
    }
    pub fn ask_defaults(&mut self) {
        self.note = if self.page.open {
            "Reset the controller's settings and buttons?"
        } else {
            "Reset look settings and replace binds on default keys?"
        }
        .into();
        self.mode = Mode::Defaults;
        self.touch();
    }
    pub(super) fn reset_page(&mut self) {
        self.draft
            .retain(|key, cmd| !pad::is_button(key) || action(cmd).is_none());
        self.draft.extend(
            pairs(BINDS)
                .into_iter()
                .filter(|(key, _)| pad::is_button(key)),
        );
        let defaults = pairs(VARS);
        self.page.values =
            std::array::from_fn(|i| defaults[setting(i).var].parse().unwrap_or_default());
        self.page.fill(&self.draft);
        self.binds_changed = true;
    }

    fn list(&self) -> (Rect, f32, usize) {
        let l = self.layout;
        let [x, y, w, h] = l.list;
        // The pictures give way before the list gets too short to use.
        let top = if h > 300. { STICKS } else { 0. } - 20.;
        let rows = ((h - top) / l.row).floor().max(1.) as usize;
        ([x, y + top, w, h - top], (h - top) / rows as f32, rows)
    }
    pub fn pictures(&self) -> bool {
        self.list().0[1] > self.layout.list[1]
    }
    pub fn rows(&self) -> usize {
        self.list().2
    }
    pub fn slot(&self, line: usize) -> Rect {
        let ([x, y, w, _], row, _) = self.list();
        let edge = |i: usize| (y + (i - self.page.first) as f32 * row).round();
        [x, edge(line), w, edge(line + 1) - edge(line)]
    }
    /// The bar of a setting, without room for its knob at the ends.
    pub fn bar(&self, line: usize) -> Rect {
        let [x, y, w, h] = self.slot(line);
        let left = x + 250.;
        [left, y, (x + w - TEXT - 92. - left).max(60.), h]
    }
    pub fn cell(&self, line: usize, col: usize) -> Rect {
        let [_, y, _, h] = self.slot(line);
        [self.layout.col[col], y, self.layout.width, h]
    }
    pub fn pad_thumb(&self) -> (f32, f32) {
        let ([_, top, _, height], _, rows) = self.list();
        let n = self.page.lines.len().max(rows);
        let h = (height * rows as f32 / n as f32).max(30.).min(height);
        let last = (n - rows).max(1);
        (top + (height - h) * self.page.first as f32 / last as f32, h)
    }
    pub fn pad_track(&self) -> Rect {
        let [_, y, _, h] = self.list().0;
        [self.layout.track[0], y, self.layout.track[2], h]
    }
    fn last_page(&self) -> usize {
        self.page.lines.len().saturating_sub(self.rows())
    }
    pub(super) fn pad_select(&mut self, line: usize) {
        let p = &mut self.page;
        p.line = line.clamp(1, p.lines.len().max(2) - 1);
        let rows = self.rows();
        let p = &mut self.page;
        // Keep the heading of the first line in view.
        let top = if matches!(p.lines.get(p.line - 1), Some(Line::Head(_))) {
            p.line - 1
        } else {
            p.line
        };
        p.first = p.first.clamp((p.line + 1).saturating_sub(rows), top);
        self.hover = Hit::None;
    }
    fn pad_step(&mut self, by: isize) {
        let n = self.page.lines.len() - 1;
        let mut i = self.page.line.saturating_add_signed(by).clamp(1, n);
        if matches!(self.page.lines[i], Line::Head(_)) {
            i = i.saturating_add_signed(by.signum()).clamp(1, n);
        }
        self.pad_select(i);
    }
    fn change(&mut self, i: usize, v: f32) {
        let v = setting(i).round(v);
        if v != self.page.values[i] {
            self.page.values[i] = v;
            self.touch();
        }
    }
    fn nudge_pad(&mut self, i: usize, by: f32) {
        let s = setting(i);
        let v = self.page.values[i];
        self.change(
            i,
            if matches!(s.show, Show::Switch) {
                f32::from(by > 0.)
            } else {
                v + by * s.step
            },
        );
    }
    fn drag_to(&mut self, i: usize, line: usize, x: f32) {
        let [left, _, w, _] = self.bar(line);
        let s = setting(i);
        self.change(i, s.min + (s.max - s.min) * ((x - left) / w).clamp(0., 1.));
    }
    fn pad_hit(&self, x: f32, y: f32) -> Hit {
        let l = self.layout;
        for (r, hit) in [
            (l.close, Hit::Close),
            (l.extra, Hit::Defaults),
            (l.cancel, Hit::Cancel),
            (l.apply, Hit::Apply),
            (self.pad_track(), Hit::Scroll),
        ] {
            if contains(r, x, y) {
                return hit;
            }
        }
        let (list, _, rows) = self.list();
        if !contains(list, x, y) {
            return Hit::None;
        }
        for i in self.page.first..(self.page.first + rows).min(self.page.lines.len()) {
            if !contains(self.slot(i), x, y) {
                continue;
            }
            return match self.page.lines[i] {
                Line::Head(_) => Hit::None,
                Line::Value(_) => Hit::Row(i),
                Line::Bind(_) => (0..3)
                    .find(|&j| contains(self.cell(i, j), x, y))
                    .map_or(Hit::Row(i), |j| Hit::Key(i, j)),
            };
        }
        Hit::None
    }

    /// The next button, if one was asked for. True if this took it.
    pub fn pad_capture(&mut self, key: i32) -> bool {
        if !self.page.open || self.mode != Mode::Capture {
            return false;
        }
        let Line::Bind(row) = self.page.at() else {
            return false;
        };
        let style = self.page.style.unwrap_or_default();
        let Some(name) = pad::bind_name(key) else {
            return true;
        };
        if key == pad::START {
            // It always opens the menu, so here it is the way out.
            self.browse();
        } else if let Some(other) = self.draft.get(name)
            && !other.eq_ignore_ascii_case(ROWS[row].1)
        {
            let label = action(other).map_or("a custom command", |i| ROWS[i].0);
            self.note = format!("{} is bound to {label}. Move it?", style.label(key));
            self.mode = Mode::Conflict(name.into());
        } else {
            self.pad_assign(Some(name.into()));
            return true;
        }
        self.touch();
        true
    }
    pub(super) fn pad_assign(&mut self, key: Option<String>) {
        let Line::Bind(row) = self.page.at() else {
            return self.browse();
        };
        let old = self.page.slots[row][self.page.col].take();
        if old != key {
            if let Some(old) = &old {
                self.draft.remove(old);
            }
            if let Some(key) = &key {
                self.draft.insert(key.clone(), ROWS[row].1.into());
            }
            self.binds_changed = true;
            self.page.fill(&self.draft);
            // The cells stay in order, so the new one may be another.
            if let Some(key) = &key
                && let Some(j) = (self.page.slots[row].iter()).position(|s| s.as_ref() == Some(key))
            {
                self.page.col = j;
            }
        } else {
            self.page.slots[row][self.page.col] = old;
        }
        self.browse();
    }

    pub(super) fn pad_page_event(&mut self, e: &Event, name: &str) -> Hit {
        let state = |b: &Self| (b.page.first, b.page.line, b.page.col, b.hover);
        let old = state(self);
        let hit = self.pad_page_input(e, name);
        if old != state(self) {
            self.touch();
        }
        hit
    }
    fn pad_page_input(&mut self, e: &Event, name: &str) -> Hit {
        let enter = matches!(name, "return" | "enter" | "keypadenter" | "space");
        if e.kind == 2 && name == "escape" {
            if self.mode == Mode::Browse {
                return Hit::Cancel;
            }
            self.browse();
            return Hit::None;
        }
        let release = e.kind == 7 && e.key == 1;
        if matches!(e.kind, 5..=7) {
            if let Some(drag) = self.drag
                && (e.kind == 5 || release)
            {
                match drag {
                    Drag::Scroll(offset) => {
                        let track = self.pad_track();
                        let room = (track[3] - self.pad_thumb().1).max(1.);
                        let part = ((e.y - track[1] - offset) / room).clamp(0., 1.);
                        self.page.first = (part * self.last_page() as f32).round() as usize;
                    }
                    Drag::Slider(line) => {
                        if let Line::Value(i) = self.page.lines[line] {
                            self.drag_to(i, line, e.x);
                        }
                    }
                }
                if release {
                    self.drag = None;
                }
            }
            self.hover = self.pad_hit(e.x, e.y);
        }
        let click = e.kind == 6 && e.key == 1;
        if self.mode != Mode::Browse {
            if click && matches!(self.hover, Hit::Cancel | Hit::Close) {
                self.browse();
            } else if self.mode != Mode::Capture
                && (e.kind == 2 && e.clicks == 0 && enter || click && self.hover == Hit::Apply)
            {
                self.confirm();
            }
            return Hit::None;
        }
        match e.kind {
            2 => return self.pad_page_key(e, name, enter),
            8 if e.dy != 0. && self.drag.is_none() => {
                let by = (-3. * e.dy).round() as isize;
                let first = self.page.first.saturating_add_signed(by);
                self.page.first = first.min(self.last_page());
                let rows = self.rows();
                let line = self.page.line;
                let inside = line.clamp(self.page.first, self.page.first + rows - 1);
                if inside != line {
                    let first = self.page.first;
                    self.page.line = inside;
                    if matches!(self.page.at(), Line::Head(_)) {
                        self.pad_step(if inside > line { 1 } else { -1 });
                    }
                    self.page.first = first;
                }
                self.hover = Hit::None;
            }
            6 if click || e.key == 3 => match self.hover {
                Hit::Key(i, j) => {
                    (self.page.line, self.page.col) = (i, j);
                    if click {
                        self.mode = Mode::Capture;
                        self.touch();
                    } else {
                        self.pad_assign(None);
                    }
                }
                _ if !click => (),
                Hit::Row(line) => {
                    self.page.line = line;
                    if let Line::Value(i) = self.page.lines[line] {
                        if matches!(setting(i).show, Show::Switch) {
                            self.change(i, 1. - self.page.values[i]);
                        } else if e.x >= self.bar(line)[0] - 14. {
                            self.drag = Some(Drag::Slider(line));
                            self.drag_to(i, line, e.x);
                        }
                    }
                }
                Hit::Defaults => self.ask_defaults(),
                Hit::Scroll => {
                    let (top, h) = self.pad_thumb();
                    let rows = self.rows();
                    if e.y < top {
                        self.page.first = self.page.first.saturating_sub(rows);
                    } else if e.y >= top + h {
                        self.page.first = (self.page.first + rows).min(self.last_page());
                    } else {
                        self.drag = Some(Drag::Scroll(e.y - top));
                    }
                }
                hit => return hit,
            },
            _ => (),
        }
        Hit::None
    }
    fn pad_page_key(&mut self, e: &Event, name: &str, enter: bool) -> Hit {
        let repeat = e.clicks != 0;
        match (name, self.page.at()) {
            _ if enter && e.ctrl & 1 != 0 && !repeat => return Hit::Apply,
            ("up", _) => self.pad_step(-1),
            ("down", _) => self.pad_step(1),
            ("pageup", _) => self.pad_step(-(self.rows() as isize)),
            ("pagedown", _) => self.pad_step(self.rows() as isize),
            ("home", _) => self.pad_select(1),
            ("end", _) => self.pad_select(usize::MAX),
            ("left" | "right", Line::Value(i)) => {
                self.nudge_pad(i, if name == "left" { -1. } else { 1. });
            }
            ("left", Line::Bind(_)) => self.page.col = (self.page.col + 2) % 3,
            ("right", Line::Bind(_)) => self.page.col = (self.page.col + 1) % 3,
            ("delete" | "backspace", Line::Bind(_)) if !repeat => self.pad_assign(None),
            ("delete" | "backspace", Line::Value(i)) if !repeat => {
                let v = pairs(VARS)[setting(i).var].parse().unwrap_or_default();
                self.change(i, v);
            }
            (_, Line::Value(i)) if enter && !repeat => {
                if matches!(setting(i).show, Show::Switch) {
                    self.change(i, 1. - self.page.values[i]);
                }
            }
            (_, Line::Bind(_)) if enter && !repeat => {
                self.mode = Mode::Capture;
                self.touch();
            }
            _ => (),
        }
        Hit::None
    }

    /// What the buttons do in this window.
    pub fn pad_hints(&self) -> Vec<(i32, &'static str)> {
        match self.mode {
            Mode::Capture if self.page.open => return vec![(pad::START, "Cancel")],
            Mode::Browse => (),
            Mode::Capture | Mode::Number(_) => return vec![(pad::B, "Cancel")],
            _ => return vec![(pad::A, "Yes"), (pad::B, "No")],
        }
        let bind = !self.page.open && self.focus.is_none()
            || self.page.open && matches!(self.page.at(), Line::Bind(_));
        let mut out = vec![];
        if self.page.open && self.pictures() {
            out.push((pad::UP, "Choose"));
        }
        if bind {
            out.extend([(pad::A, "Change"), (pad::X, "Clear")]);
        } else {
            if self.page.open
                && matches!(self.page.at(), Line::Value(i) if matches!(setting(i).show, Show::Switch))
            {
                out.push((pad::A, "Switch"));
            }
            out.push((pad::X, "Default"));
        }
        out.extend([
            (pad::B, "Save and close"),
            (pad::Y, "Discard"),
            (
                pad::RB,
                if self.page.open {
                    "Keyboard"
                } else {
                    "Controller"
                },
            ),
            (pad::BACK, "Reset all"),
        ]);
        out
    }
}

#[test]
fn there_is_a_default_and_a_range_for_every_controller_setting() {
    let n: usize = SECTIONS.iter().map(|(_, s)| s.len()).sum();
    assert_eq!(n, SETTINGS);
    let defaults = pairs(VARS);
    for i in 0..SETTINGS {
        let s = setting(i);
        let v: f32 = defaults[s.var].parse().unwrap();
        assert!((s.min..=s.max).contains(&v), "{}", s.var);
        assert_eq!(s.round(v), v, "{} is not on a step", s.var);
        assert!(!crate::console::description(s.var).is_empty());
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! A draft of the console's bindings, not a second input dispatcher. Empty
//! commands are section headings. Each action has a primary and two alternates.
use super::{BINDS, Console, Event, pairs, picker::Rect};
use std::collections::BTreeMap;
pub mod controller;
#[cfg(test)]
mod tests;
mod tuning;
pub use tuning::{Number, SETTINGS, Slider};

// Each slider takes two key rows. Scroll the section as a unit so neither
// control can be clipped or partially clickable at the top of the list.
const TUNING_ROWS: usize = 2 * SETTINGS.len();

pub const ROWS: &[(&str, &str)] = &[
    ("MOVEMENT", ""),
    ("Move forward", "+forward"),
    ("Move backward", "+back"),
    ("Strafe left", "+moveleft"),
    ("Strafe right", "+moveright"),
    ("Jump", "+jump"),
    ("Duck", "+duck"),
    ("Walk", "+speed"),
    ("TURNING", ""),
    ("Turn left", "+left"),
    ("Turn right", "+right"),
    ("PRACTICE", ""),
    ("Toggle noclip", "noclip"),
    ("Restart", "restart"),
    ("Rewind", "rewind"),
    ("Return to main course", "main"),
    ("SAVES", ""),
    ("Save", "sl_save"),
    ("Load, hold to stay", "+sl_hold"),
    ("Next save", "sl_next"),
    ("Previous save", "sl_prev"),
    ("Remove save", "sl_del"),
    ("Save window", "save_menu"),
    ("DISPLAY", ""),
    ("Leaderboard", "+showscores"),
    ("Toggle zone outlines", "toggle zone_draw"),
    ("Cycle FPS display", "toggle cl_showfps 0 1 2"),
    ("Screenshot", "screenshot"),
    ("MENUS", ""),
    ("Map picker", "mapmenu"),
    ("SurfLab", "surflab"),
    ("Key bindings", "keybinds"),
    ("Edit HUD", "hud_edit"),
    ("Quit game", "quit"),
];
use super::{
    pad::is_button,
    window::{Layout, contains},
};

type Binds = BTreeMap<String, String>;
type Slots = [Option<String>; 3];
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    #[default]
    None,
    /// Keyboard or controller.
    Tab(usize),
    Hint,
    Slider(usize),
    Number(usize),
    Row(usize),
    Key(usize, usize),
    Scroll,
    Close,
    Defaults,
    Cancel,
    Apply,
}
#[derive(Default, PartialEq)]
pub enum Mode {
    #[default]
    Browse,
    Number(Number),
    Capture,
    Conflict(String),
    Defaults,
}
#[derive(Clone, Copy)]
pub(super) enum Drag {
    Scroll(f32),
    Slider(usize),
}
#[derive(Default)]
pub struct Bindings {
    pub open: bool,
    pub revision: u64,
    pub first: usize,
    pub tuning: bool,
    pub focus: Option<usize>,
    pub values: [f32; SETTINGS.len()],
    pub row: usize,
    pub col: usize,
    pub hover: Hit,
    pub mode: Mode,
    pub slots: Vec<Slots>,
    pub note: String,
    original_values: [f32; SETTINGS.len()],
    binds_changed: bool,
    from_picker: bool,
    pub(super) drag: Option<Drag>,
    pub layout: Layout,
    /// What a controller has instead, if there is one.
    pub page: controller::Page,
    draft: Binds,
}

fn action(cmd: &str) -> Option<usize> {
    ROWS.iter()
        .position(|&(_, s)| !s.is_empty() && s.eq_ignore_ascii_case(cmd))
}

impl Bindings {
    pub fn changed(&self) -> bool {
        self.binds_changed
            || self.original_values != self.values
            || self.page.original != self.page.values
    }
    fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    fn populate(&mut self, columns: &BTreeMap<String, usize>) {
        self.slots = vec![Slots::default(); ROWS.len()];
        // Explicitly selected columns survive writeconfig. Legacy configs
        // prefer the factory key order (Space before either wheel direction).
        for (key, &col) in columns {
            if let Some(i) = self.draft.get(key).and_then(|s| action(s)) {
                self.slots[i][col] = Some(key.clone());
            }
        }
        for key in BINDS
            .split_whitespace()
            .step_by(2)
            .chain(self.draft.keys().map(String::as_str))
            .filter(|key| !is_button(key))
        {
            if let Some(i) = self.draft.get(key).and_then(|s| action(s)) {
                let row = &mut self.slots[i];
                if !row.iter().flatten().any(|s| s == key)
                    && let Some(slot) = row.iter_mut().find(|s| s.is_none())
                {
                    *slot = Some(key.into());
                }
            }
        }
    }
    fn assign(&mut self, key: Option<String>) {
        let old = self.slots[self.row][self.col].take();
        if old != key {
            if let Some(k) = &old {
                self.draft.remove(k);
            }
            if let Some(k) = &key {
                if let Some(i) = self.draft.get(k).and_then(|v| action(v))
                    && let Some(j) = self.slots[i].iter().position(|s| s.as_ref() == Some(k))
                {
                    self.slots[i][j] = None;
                    // Moving a key inside its own row exchanges the two cells.
                    if i == self.row
                        && let Some(o) = old
                    {
                        self.draft.insert(o.clone(), ROWS[i].1.into());
                        self.slots[i][j] = Some(o);
                    }
                }
                self.draft.insert(k.clone(), ROWS[self.row].1.into());
            }
            self.binds_changed = true;
        }
        self.slots[self.row][self.col] = key;
        self.browse();
    }
    fn browse(&mut self) {
        self.note.clear();
        self.mode = Mode::Browse;
        self.drag = None;
        self.touch();
    }
    fn capture(&mut self, key: String) {
        let cmd = ROWS[self.row].1;
        if !super::valid_key(&key) || matches!(key.as_str(), "`" | "escape") {
            self.note = "Choose another key. Esc and ` are reserved.".into();
        } else if matches!(key.as_str(), "mwheelup" | "mwheeldown")
            && cmd.starts_with('+')
            && cmd != "+jump"
        {
            self.note = "This action needs a held key or mouse button.".into();
        } else if let Some(other) = self.draft.get(&key)
            && !other.eq_ignore_ascii_case(cmd)
        {
            let label = action(other).map_or("a custom command", |i| ROWS[i].0);
            self.note = format!("{} is bound to {label}. Move it?", key.to_ascii_uppercase());
            self.mode = Mode::Conflict(key);
        } else {
            self.assign(Some(key));
            return;
        }
        self.touch();
    }
    fn confirm(&mut self) {
        match std::mem::take(&mut self.mode) {
            Mode::Conflict(k) if self.page.open => self.pad_assign(Some(k)),
            Mode::Conflict(k) => self.assign(Some(k)),
            Mode::Defaults if self.page.open => {
                self.reset_page();
                self.browse();
            }
            Mode::Defaults => {
                // Keep unrelated macros and aliases, except those occupying
                // a factory key, which the confirmation explicitly mentions.
                self.draft
                    .retain(|key, cmd| is_button(key) || action(cmd).is_none());
                self.draft
                    .extend(pairs(BINDS).into_iter().filter(|(key, _)| !is_button(key)));
                let defaults = pairs(super::VARS);
                self.values = SETTINGS.map(|s| defaults[s.var].parse().unwrap());
                self.populate(&BTreeMap::new());
                self.binds_changed = true;
                self.browse();
            }
            _ => (),
        }
    }
    pub(super) fn release(&mut self) {
        if self.open {
            self.hover = Hit::None;
            self.browse();
        }
    }
    pub(super) fn layout(&mut self, rect: Rect) {
        self.layout = Layout::new(rect, true);
        self.drag = None;
        if self.focus.is_none() {
            self.select(self.row);
        }
        self.touch();
    }
    pub fn keys(&self) -> Layout {
        let mut l = self.layout;
        if self.tuning {
            let dy = l.row * TUNING_ROWS as f32;
            l.rows = l.rows.saturating_sub(TUNING_ROWS);
            l.list[1] += dy;
            l.list[3] -= dy;
        }
        l
    }
    pub fn hint(&self) -> Rect {
        let l = self.layout;
        [l.list[0], l.list[1] - 28., l.col[0] - l.list[0], 28.]
    }
    // Even when maximized, open on Movement with room to scroll up.
    fn offset(&self) -> usize {
        if self.tuning {
            0
        } else {
            TUNING_ROWS + self.first
        }
    }
    pub fn thumb(&self) -> (f32, f32) {
        self.layout
            .thumb(self.offset(), self.last() + self.layout.rows)
    }
    fn last(&self) -> usize {
        TUNING_ROWS + ROWS.len().saturating_sub(self.layout.rows)
    }
    fn hit(&self, x: f32, y: f32) -> Hit {
        let inside = |[l, t, w, h]: Rect| (l..l + w).contains(&x) && (t..t + h).contains(&y);
        let l = self.layout;
        for (r, h) in [
            (l.close, Hit::Close),
            (l.extra, Hit::Defaults),
            (l.cancel, Hit::Cancel),
            (l.apply, Hit::Apply),
            (l.track, Hit::Scroll),
        ] {
            if inside(r) {
                return h;
            }
        }
        if self.tuning {
            for i in 0..SETTINGS.len() {
                let s = self.slider(i);
                if inside(s.number) {
                    return Hit::Number(i);
                }
                if inside(s.track) {
                    return Hit::Slider(i);
                }
            }
        } else if self.first == 0 && inside(self.hint()) {
            return Hit::Hint;
        }
        let l = self.keys();
        if inside(l.list) && l.rows != 0 {
            let i = self.first + (((y - l.list[1]) / l.row) as usize).min(l.rows - 1);
            if i < ROWS.len() && !ROWS[i].1.is_empty() {
                for (j, left) in l.col.into_iter().enumerate() {
                    if (left..left + l.width).contains(&x) {
                        return Hit::Key(i, j);
                    }
                }
                return Hit::Row(i);
            }
        }
        Hit::None
    }
    fn select(&mut self, i: usize) {
        self.focus = None;
        self.row = i.clamp(1, ROWS.len() - 1);
        if self.row >= self.keys().rows {
            self.tuning = false;
        }
        self.first = self.first.clamp(
            (self.row + 1).saturating_sub(self.layout.rows),
            self.row.min(self.last() - TUNING_ROWS),
        );
        if self.row == 1 {
            self.first = 0;
        }
        self.hover = Hit::None;
    }
    fn scroll(&mut self, offset: usize) {
        self.tuning = offset < TUNING_ROWS / 2;
        if !self.tuning {
            self.focus = None;
        }
        self.first = offset.min(self.last()).saturating_sub(TUNING_ROWS);
        let last = (self.first + self.keys().rows.max(2) - 1).min(ROWS.len() - 1);
        self.row = self.row.clamp(self.first, last);
        if ROWS[self.row].1.is_empty() {
            self.row = if self.row == last {
                last - 1
            } else {
                self.row + 1
            };
        }
        self.hover = Hit::None;
    }
    fn navigate(&mut self, key: &str, ctrl: i32) -> Hit {
        if key == "home" || key == "pageup" && self.first == 0 {
            self.scroll(0);
            self.focus = Some(0);
            return Hit::None;
        }
        match key {
            "up" if self.focus.is_some() || self.row == 1 => {
                self.scroll(0);
                self.focus = Some(self.focus.unwrap_or(SETTINGS.len()).saturating_sub(1));
            }
            "down" | "tab" if self.focus.is_some() => {
                let i = self.focus.unwrap() + 1;
                if i < SETTINGS.len() {
                    self.focus = Some(i);
                } else {
                    self.select(1);
                }
            }
            "up" | "down" | "pageup" | "pagedown" => {
                let dir = if key.ends_with("up") { -1 } else { 1 };
                let n = if key.starts_with("page") {
                    self.layout.rows as isize
                } else {
                    1
                };
                let mut i = self
                    .row
                    .saturating_add_signed(dir * n)
                    .clamp(1, ROWS.len() - 1);
                if ROWS[i].1.is_empty() {
                    i = i.saturating_add_signed(dir);
                }
                self.select(i);
            }
            "end" => self.select(ROWS.len() - 1),
            "left" | "right" if self.focus.is_some() => {
                self.nudge(self.focus.unwrap(), if key == "left" { -1. } else { 1. });
            }
            "left" | "right" | "tab" => {
                self.col = (self.col
                    + if key == "left" || key == "tab" && ctrl & 2 != 0 {
                        2
                    } else {
                        1
                    })
                    % 3;
                self.hover = Hit::None;
            }
            "delete" | "backspace" if self.focus.is_none() => self.assign(None),
            "return" | "enter" | "keypadenter" | "space" => {
                if ctrl & 1 != 0 {
                    return Hit::Apply;
                }
                if let Some(i) = self.focus {
                    self.edit_number(i);
                } else {
                    self.mode = Mode::Capture;
                }
            }
            _ => (),
        }
        Hit::None
    }
    fn handle(&mut self, e: &Event, name: &str) -> Hit {
        if self.page.style.is_some() && matches!(e.kind, 5 | 6) && self.drag.is_none() {
            let tab = (0..2).find(|&i| contains(self.tab(i), e.x, e.y));
            let hover = tab.map_or(Hit::None, Hit::Tab);
            if let Some(i) = tab {
                if e.kind == 6 && e.key == 1 && matches!(self.mode, Mode::Browse) {
                    self.show_tab(i == 1);
                }
                if self.hover != hover {
                    self.hover = hover;
                    self.touch();
                }
                return Hit::None;
            }
        }
        if self.page.open {
            return self.pad_page_event(e, name);
        }
        if e.kind == 2
            && e.clicks != 0
            && !matches!(self.mode, Mode::Number(_))
            && (self.mode != Mode::Browse
                || !matches!(
                    name,
                    "up" | "down" | "pageup" | "pagedown" | "left" | "right"
                ))
        {
            return Hit::None;
        }
        let state = |b: &Self| (b.offset(), b.row, b.col, b.focus, b.hover);
        let old = state(self);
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
                        let track = self.layout.track;
                        let frac = (e.y - track[1] - offset) / (track[3] - self.thumb().1).max(1.);
                        self.scroll((frac * self.last() as f32).round() as usize);
                    }
                    Drag::Slider(i) => self.slide(i, e.x),
                }
                if release {
                    self.drag = None;
                }
            }
            self.hover = self.hit(e.x, e.y);
        }
        let click = e.kind == 6 && e.key == 1;
        let enter = e.kind == 2 && matches!(name, "return" | "enter" | "keypadenter");
        if let Mode::Number(edit) = &mut self.mode {
            if click && matches!(self.hover, Hit::Cancel | Hit::Close) {
                return self.hover;
            }
            if enter || e.kind == 2 && name == "tab" || click || e.kind == 8 {
                if !self.finish_number() {
                    return Hit::None;
                }
                if enter {
                    return if e.ctrl & 1 != 0 {
                        Hit::Apply
                    } else {
                        Hit::None
                    };
                }
            } else if matches!(e.kind, 2 | 4) {
                edit.input(e, name);
                self.note.clear();
                self.touch();
                return Hit::None;
            }
        }
        if self.mode != Mode::Browse {
            if click && matches!(self.hover, Hit::Cancel | Hit::Close) {
                self.browse();
            } else if self.mode == Mode::Capture {
                if matches!(e.kind, 2 | 6) || e.kind == 8 && e.dy != 0. {
                    self.capture(super::event_key(e, name));
                }
            } else if enter || click && self.hover == Hit::Apply {
                self.confirm();
            }
        } else if self.drag.is_some() && matches!(e.kind, 2 | 8) {
            return Hit::None;
        } else if e.kind == 2 {
            if self.navigate(name, e.ctrl) == Hit::Apply {
                return Hit::Apply;
            }
            if self.mode == Mode::Capture {
                self.touch();
            }
        } else if e.kind == 8 && e.dy != 0. {
            let offset = if self.first == 0 && e.dy > 0. {
                0
            } else if self.tuning {
                TUNING_ROWS
            } else {
                self.offset()
                    .saturating_add_signed((-3. * e.dy).round() as isize)
            };
            self.scroll(offset);
        } else if click || e.kind == 6 && e.key == 3 {
            match self.hover {
                Hit::Key(i, j) => {
                    self.focus = None;
                    self.row = i;
                    self.col = j;
                    if click {
                        self.mode = Mode::Capture;
                        self.touch();
                    } else {
                        self.assign(None);
                    }
                }
                _ if !click => (),
                Hit::Hint => self.scroll(0),
                Hit::Slider(i) => {
                    self.focus = Some(i);
                    self.drag = Some(Drag::Slider(i));
                    self.slide(i, e.x);
                }
                Hit::Number(i) => self.edit_number(i),
                Hit::Row(i) => self.select(i),
                Hit::Defaults => self.ask_defaults(),
                Hit::Scroll => {
                    let (top, h) = self.thumb();
                    if e.y < top {
                        self.scroll(self.offset().saturating_sub(self.layout.rows));
                    } else if e.y >= top + h {
                        self.scroll(self.offset() + self.layout.rows);
                    } else {
                        self.drag = Some(Drag::Scroll(e.y - top));
                    }
                }
                hit => return hit,
            }
        }
        if old != state(self) {
            self.touch();
        }
        Hit::None
    }
}

impl Console {
    // A bind already defines the action. Only save column exceptions that
    // actually change the displayed layout, never a duplicate list of keys.
    pub(super) fn write_slot_overrides(&self, out: &mut String) {
        if self.bind_columns.is_empty() {
            return;
        }
        let mut probe = Bindings {
            draft: self.binds.clone(),
            ..Default::default()
        };
        probe.populate(&self.bind_columns);
        let desired = std::mem::take(&mut probe.slots);
        let mut keep = self.bind_columns.clone();
        for (key, &col) in &self.bind_columns {
            keep.remove(key);
            probe.populate(&keep);
            if probe.slots != desired {
                keep.insert(key.clone(), col);
            }
        }
        for (key, col) in keep {
            out.push_str(&format!("bindslot {key} {}\n", col + 1));
        }
    }
    pub(super) fn open_bindings(&mut self) {
        self.release();
        self.board.close();
        let values = SETTINGS.map(|s| self.num(s.var));
        self.bindings = Bindings {
            open: true,
            revision: self.bindings.revision.wrapping_add(1),
            row: 1,
            original_values: values,
            values,
            from_picker: self.picker.open || self.picker.launch,
            draft: self.binds.clone(),
            ..Default::default()
        };
        self.bindings.layout(self.windows.menu);
        self.bindings.populate(&self.bind_columns);
        let values = std::array::from_fn(|i| self.num(controller::setting(i).var));
        let b = &mut self.bindings;
        b.page.begin(self.pad.style, values, &b.draft);
        self.picker.open = false;
        self.hud.close();
        self.visible = false;
    }
    pub(super) fn bindings_event(&mut self, e: &Event, name: &str) {
        let hit = self.bindings.handle(e, name);
        if !matches!(hit, Hit::Close | Hit::Apply | Hit::Cancel) {
            return;
        }
        if hit == Hit::Apply {
            for (i, setting) in SETTINGS.iter().enumerate() {
                let value = self.bindings.values[i];
                if value != self.bindings.original_values[i]
                    && let Err(e) = self.set(setting.var, &value.to_string(), true)
                {
                    self.bindings.note = e.to_string();
                    self.bindings.touch();
                    return;
                }
            }
            for i in 0..controller::SETTINGS {
                let value = self.bindings.page.values[i];
                if value != self.bindings.page.original[i]
                    && let Err(e) = self.set(controller::setting(i).var, &value.to_string(), true)
                {
                    self.bindings.note = e.to_string();
                    self.bindings.touch();
                    return;
                }
            }
        }
        let b = &mut self.bindings;
        if hit == Hit::Apply && b.binds_changed {
            self.binds = std::mem::take(&mut b.draft);
            self.bind_columns.clear();
            for slots in &b.slots {
                for (col, key) in slots.iter().enumerate() {
                    if let Some(key) = key {
                        self.bind_columns.insert(key.clone(), col);
                    }
                }
            }
            self.dirty = true;
        }
        self.picker.open = b.from_picker;
        self.bindings = Bindings {
            revision: b.revision,
            ..Default::default()
        };
        self.release();
    }
}

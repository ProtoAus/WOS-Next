// SPDX-License-Identifier: GPL-2.0-or-later
//! A draft of the console's bindings, not a second input dispatcher. Empty
//! commands are section headings. Each action has a primary and two alternates.
use super::{BINDS, Console, Event, pairs, picker::Rect};
use std::collections::BTreeMap;
#[cfg(test)]
mod tests;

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
use super::window::Layout;

type Binds = BTreeMap<String, String>;
type Slots = [Option<String>; 3];
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    #[default]
    None,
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
    Capture,
    Conflict(String),
    Defaults,
}
#[derive(Default)]
pub struct Bindings {
    pub open: bool,
    pub revision: u64,
    pub first: usize,
    pub row: usize,
    pub col: usize,
    pub hover: Hit,
    pub mode: Mode,
    pub slots: Vec<Slots>,
    pub note: String,
    pub changed: bool,
    from_picker: bool,
    pub(super) drag: Option<f32>,
    pub layout: Layout,
    draft: Binds,
}

fn action(cmd: &str) -> Option<usize> {
    ROWS.iter()
        .position(|&(_, s)| !s.is_empty() && s.eq_ignore_ascii_case(cmd))
}

impl Bindings {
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
            self.changed = true;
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
            Mode::Conflict(k) => self.assign(Some(k)),
            Mode::Defaults => {
                // Keep unrelated macros and aliases, except those occupying
                // a factory key, which the confirmation explicitly mentions.
                self.draft.retain(|_, cmd| action(cmd).is_none());
                self.draft.extend(pairs(BINDS));
                self.populate(&BTreeMap::new());
                self.changed = true;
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
        self.select(self.row);
        self.touch();
    }
    pub fn thumb(&self) -> (f32, f32) {
        self.layout.thumb(self.first, ROWS.len())
    }
    fn last(&self) -> usize {
        ROWS.len().saturating_sub(self.layout.rows)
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
        if inside(l.list) {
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
        self.row = i.clamp(1, ROWS.len() - 1);
        self.first = self.first.clamp(
            (self.row + 1).saturating_sub(self.layout.rows),
            self.row.min(self.last()),
        );
        if self.row == 1 {
            self.first = 0;
        }
        self.hover = Hit::None;
    }
    fn scroll(&mut self, first: usize) {
        self.first = first.min(self.last());
        let last = (self.first + self.layout.rows - 1).min(ROWS.len() - 1);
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
        match key {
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
            "home" => self.select(1),
            "end" => self.select(ROWS.len() - 1),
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
            "delete" | "backspace" => self.assign(None),
            "return" | "enter" | "keypadenter" | "space" => {
                if ctrl & 1 != 0 {
                    return Hit::Apply;
                }
                self.mode = Mode::Capture;
            }
            _ => (),
        }
        Hit::None
    }
    fn handle(&mut self, e: &Event, name: &str) -> Hit {
        if e.kind == 2
            && e.clicks != 0
            && (self.mode != Mode::Browse
                || !matches!(
                    name,
                    "up" | "down" | "pageup" | "pagedown" | "left" | "right"
                ))
        {
            return Hit::None;
        }
        let old = (self.first, self.row, self.col, self.hover);
        if e.kind == 2 && name == "escape" {
            if self.mode == Mode::Browse {
                return Hit::Cancel;
            }
            self.browse();
            return Hit::None;
        }
        let release = e.kind == 7 && e.key == 1;
        if matches!(e.kind, 5..=7) {
            if let Some(offset) = self.drag
                && (e.kind == 5 || release)
            {
                let track = self.layout.track;
                let frac = (e.y - track[1] - offset) / (track[3] - self.thumb().1).max(1.);
                self.scroll((frac * self.last() as f32).round() as usize);
                if release {
                    self.drag = None;
                }
            }
            self.hover = self.hit(e.x, e.y);
        }
        let click = e.kind == 6 && e.key == 1;
        let enter = e.kind == 2 && matches!(name, "return" | "enter" | "keypadenter");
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
        } else if e.kind == 2 {
            if self.navigate(name, e.ctrl) == Hit::Apply {
                return Hit::Apply;
            }
            if self.mode == Mode::Capture {
                self.touch();
            }
        } else if e.kind == 8 && e.dy != 0. {
            self.scroll(
                self.first
                    .saturating_add_signed((-3. * e.dy).round() as isize),
            );
        } else if click || e.kind == 6 && e.key == 3 {
            match self.hover {
                Hit::Key(i, j) => {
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
                Hit::Row(i) => self.select(i),
                Hit::Defaults => {
                    self.note =
                        "Restore defaults? Custom binds on default keys are replaced.".into();
                    self.mode = Mode::Defaults;
                    self.touch();
                }
                Hit::Scroll => {
                    let (top, h) = self.thumb();
                    if e.y < top {
                        self.scroll(self.first.saturating_sub(self.layout.rows));
                    } else if e.y >= top + h {
                        self.scroll(self.first + self.layout.rows);
                    } else {
                        self.drag = Some(e.y - top);
                    }
                }
                hit => return hit,
            }
        }
        if old != (self.first, self.row, self.col, self.hover) {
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
        self.bindings = Bindings {
            open: true,
            revision: self.bindings.revision.wrapping_add(1),
            row: 1,
            from_picker: self.picker.open || self.picker.launch,
            draft: self.binds.clone(),
            ..Default::default()
        };
        self.bindings.layout(self.windows.menu);
        self.bindings.populate(&self.bind_columns);
        self.picker.open = false;
        self.hud.close();
        self.visible = false;
    }
    pub(super) fn bindings_event(&mut self, e: &Event, name: &str) {
        let hit = self.bindings.handle(e, name);
        if !matches!(hit, Hit::Close | Hit::Apply | Hit::Cancel) {
            return;
        }
        let b = &mut self.bindings;
        if hit == Hit::Apply && b.changed {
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

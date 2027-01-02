// SPDX-License-Identifier: GPL-2.0-or-later
//! Installed names only. Never open a BSP, resolve assets or read thumbnails here.
use super::Console;
use crate::{maps, video::Event};

use super::window::Layout;
pub type Rect = [f32; 4];
pub const TABS: [&str; 3] = ["All", "Courses", "Free play"];

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Hit {
    Bindings,
    Hud,
    Close,
    Clear,
    Tab(usize),
    Row(usize),
    Scroll,
    Load,
    #[default]
    None,
}

pub struct Entry {
    pub name: String,
    search: String,
    pub native: bool,
    pub current: bool,
}

#[derive(Default)]
pub struct Picker {
    pub open: bool,
    pub preview: bool,
    pub launch: bool,
    pub error: Option<String>,
    pub revision: u64,
    pub query: String,
    pub filter: usize,
    pub first: usize,
    pub selected: usize,
    pub hover: Hit,
    pub matches: Vec<usize>,
    pub entries: Vec<Entry>,
    pub(super) drag: Option<f32>,
    pub layout: Layout,
    initialized: bool,
    leaving: Option<std::time::Instant>,
}
/// How long the first Esc counts.
const LEAVING: std::time::Duration = std::time::Duration::from_secs(4);

impl Picker {
    pub(super) fn layout(&mut self, rect: Rect) {
        self.layout = Layout::new(rect, false);
        self.release_pointer();
        self.select(self.selected);
        self.first = self
            .first
            .min(self.matches.len().saturating_sub(self.layout.rows));
        self.revision = self.revision.wrapping_add(1);
    }
    pub(super) fn release_pointer(&mut self) {
        self.drag = None;
        if self.hover != Hit::None {
            self.hover = Hit::None;
            self.revision = self.revision.wrapping_add(1);
        }
    }
    fn populate(&mut self, level: &str, names: impl Iterator<Item = String>) {
        self.entries = names
            .map(|name| Entry {
                current: name.eq_ignore_ascii_case(level),
                native: maps::compat::course(&name),
                search: name.to_ascii_lowercase(),
                name,
            })
            .collect();
        self.entries.sort_by(|a, b| {
            (!a.current, !a.native, &a.search).cmp(&(!b.current, !b.native, &b.search))
        });
        self.entries.dedup_by(|a, b| a.name == b.name);
        self.initialized = !self.entries.is_empty();
        self.refilter();
    }
    fn refilter(&mut self) {
        self.matches.clear();
        self.matches
            .extend(self.entries.iter().enumerate().filter_map(|(i, item)| {
                let show = match self.filter {
                    1 => item.native,
                    2 => !item.native,
                    _ => true,
                };
                (show && item.search.contains(&self.query)).then_some(i)
            }));
        self.first = 0;
        self.selected = 0;
        self.hover = Hit::None;
        self.drag = None;
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn entry(&self, index: usize) -> Option<&Entry> {
        self.matches.get(index).map(|&i| &self.entries[i])
    }
    pub fn thumb(&self) -> (f32, f32) {
        self.layout.thumb(self.first, self.matches.len())
    }
    pub(super) fn hit(&self, x: f32, y: f32) -> Hit {
        let inside = |[l, t, w, h]: Rect| (l..l + w).contains(&x) && (t..t + h).contains(&y);
        let l = self.layout;
        if inside(l.extra) {
            return Hit::Bindings;
        }
        if inside(l.hud) {
            return Hit::Hud;
        }
        if inside(l.close) {
            return Hit::Close;
        }
        if inside(l.clear) && !self.query.is_empty() {
            return Hit::Clear;
        }
        if inside(l.apply) && !self.matches.is_empty() {
            return Hit::Load;
        }
        if inside(l.track) && self.matches.len() > l.rows {
            return Hit::Scroll;
        }
        for i in 0..TABS.len() {
            if inside(l.tab(i)) {
                return Hit::Tab(i);
            }
        }
        if inside(l.list) {
            let i =
                self.first + ((y - l.list[1]) / l.row).floor().min((l.rows - 1) as f32) as usize;
            if i < self.matches.len() {
                return Hit::Row(i);
            }
        }
        Hit::None
    }
    fn select(&mut self, i: usize) {
        self.selected = i.min(self.matches.len().saturating_sub(1));
        self.first = self.first.clamp(
            (self.selected + 1).saturating_sub(self.layout.rows),
            self.selected,
        );
        self.hover = Hit::None;
    }
    fn scroll(&mut self, first: usize) {
        self.first = first.min(self.matches.len().saturating_sub(self.layout.rows));
        self.selected = self
            .selected
            .clamp(self.first, self.first + self.layout.rows - 1);
        self.hover = Hit::None;
    }
    fn append(&mut self, s: &str) {
        self.query.extend(
            s.bytes()
                .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                .take(128 - self.query.len())
                .map(|b| b.to_ascii_lowercase() as char),
        );
        self.refilter();
    }
    fn pointer(&mut self, e: &Event) -> Hit {
        let rows = self.layout.rows;
        let release = e.kind == 7 && e.key == 1;
        if let Some(offset) = self.drag
            && (e.kind == 5 || release)
        {
            let track = self.layout.track;
            let fraction = (e.y - track[1] - offset) / (track[3] - self.thumb().1).max(1.);
            self.scroll(
                (fraction * self.matches.len().saturating_sub(rows) as f32).round() as usize,
            );
            if release {
                self.drag = None;
            }
        }
        self.hover = self.hit(e.x, e.y);
        if e.kind != 6 || e.key != 1 {
            return Hit::None;
        }
        match self.hover {
            Hit::Scroll => {
                let (top, h) = self.thumb();
                if e.y < top {
                    self.scroll(self.first.saturating_sub(rows));
                } else if e.y >= top + h {
                    self.scroll(self.first + rows);
                } else {
                    self.drag = Some(e.y - top);
                }
            }
            Hit::Row(i) => {
                if self.selected == i && e.clicks >= 2 {
                    return Hit::Load;
                }
                self.select(i);
            }
            action => return action,
        }
        Hit::None
    }
    fn handle(&mut self, e: &Event, key: &str) -> Hit {
        let old = (self.first, self.selected, self.hover);
        match e.kind {
            2 => match key {
                "up" => self.select(self.selected.saturating_sub(1)),
                "down" => self.select(self.selected + 1),
                "pageup" => self.select(self.selected.saturating_sub(self.layout.rows)),
                "pagedown" => self.select(self.selected + self.layout.rows),
                "home" => self.select(0),
                "end" => self.select(self.matches.len()),
                "return" | "enter" | "keypadenter" if e.clicks == 0 => return Hit::Load,
                "f2" if e.clicks == 0 => return Hit::Bindings,
                "f3" if e.clicks == 0 => return Hit::Hud,
                "tab" if e.clicks == 0 => {
                    return Hit::Tab(
                        (self.filter + if e.ctrl & 2 == 0 { 1 } else { 2 }) % TABS.len(),
                    );
                }
                "backspace" if e.ctrl & 1 == 0 => {
                    self.query.pop();
                    self.refilter();
                }
                "backspace" | "delete" => return Hit::Clear,
                "v" if e.ctrl & 1 != 0 && e.clicks == 0 => self.append(&crate::video::paste()),
                _ => (),
            },
            4 => self.append(&e.name()),
            5..=7 => {
                let hit = self.pointer(e);
                if hit != Hit::None {
                    return hit;
                }
            }
            8 if e.dy != 0. => self.scroll(
                self.first
                    .saturating_add_signed((-3. * e.dy).round() as isize),
            ),
            _ => (),
        };
        if old != (self.first, self.selected, self.hover) {
            self.revision = self.revision.wrapping_add(1);
        }
        Hit::None
    }
}

#[cfg(test)]
mod tests;

fn playable(name: &str) -> bool {
    !wosnext::SURF_TRIAL || maps::compat::course(name)
}

#[test]
fn trial_picker_only_offers_reviewed_names() {
    assert!(playable("surf_demise"));
    assert_eq!(playable("local_map"), !wosnext::SURF_TRIAL);
}

impl Console {
    pub fn refresh_maps(&mut self) {
        self.map_names = None;
        self.picker.error = None;
        if let Some(browser) = self.browser.as_mut() {
            browser.changed();
            return;
        }
        match maps::catalog() {
            Ok(maps) => self.picker.populate(
                &self.level,
                maps.into_iter()
                    .map(|(name, _)| name)
                    .filter(|name| playable(name)),
            ),
            Err(err) => {
                self.picker.populate(&self.level, std::iter::empty());
                self.picker.error = Some(format!("Map list unavailable: {err}"));
            }
        }
        if self.picker.launch {
            eprintln!("Map picker: {} maps", self.picker.entries.len());
        }
    }
    pub(super) fn toggle_picker(&mut self) {
        self.release();
        self.board.close();
        self.hud.close();
        self.bindings.open = false;
        self.visible = false;
        if self.picker.open && self.picker.launch {
            // Esc leads out of every page. One too many must not end the game.
            let asked = self.picker.leaving.replace(std::time::Instant::now());
            let key = self.pad_menu_name().unwrap_or("Esc");
            if let Some(b) = self.browser.as_mut()
                && asked.is_none_or(|at| at.elapsed() > LEAVING)
            {
                b.note = format!("Press {key} again to quit");
                self.picker.revision = self.picker.revision.wrapping_add(1);
                return;
            }
            self.actions.push_back("quit".into());
            return;
        }
        self.picker.open = !self.picker.open;
        if self.picker.open && !self.picker.initialized {
            self.refresh_maps();
        }
    }
    pub(super) fn picker_event(&mut self, e: &Event, name: &str) {
        if e.kind == 2 && name == "f10" && e.clicks == 0 {
            self.actions.push_back("quit".into());
            return;
        }
        if e.kind == 2 && name == "f5" && e.clicks == 0 {
            self.refresh_maps();
            return;
        }
        if matches!(e.kind, 2 | 6) && self.picker.error.take().is_some() {
            self.picker.revision = self.picker.revision.wrapping_add(1);
        }
        match self.picker.handle(e, name) {
            Hit::Close => self.toggle_picker(),
            Hit::Bindings => self.open_bindings(),
            Hit::Hud => self.toggle_hud(),
            Hit::Clear => {
                self.picker.query.clear();
                self.picker.refilter();
            }
            Hit::Tab(filter) => {
                self.picker.filter = filter;
                self.picker.refilter();
            }
            Hit::Load => {
                let Some(map) = self.picker.entry(self.picker.selected) else {
                    return;
                };
                if !map.current {
                    // Only a selected catalog id goes through the normal validated map action.
                    self.actions.push_back(format!("map {}", map.name));
                }
                self.picker.open = false;
                self.release();
            }
            _ => (),
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Two views on the same mission UI. Next counts this installation's Clean
//! times. WOS displays an atomic public snapshot, never local estimates.
mod next;
mod public;
#[cfg(test)]
mod tests;

use super::{Browser, Connection, Hit, Map, Rect, inside, part, row};
use crate::play::{
    board::{in_window, week_start},
    record::{file::Time, now},
};
pub(super) use next::{History, history};
pub use public::Public;
#[cfg(feature = "menu-web")]
pub(crate) use public::{Request, Snapshot};
use std::time::{Duration, Instant};

pub const STORY: usize = 2;
pub const EVENTS: usize = 3;
pub(crate) fn start(track: usize) -> String {
    if track == 0 {
        "main".into()
    } else {
        format!("bonus {track}")
    }
}
pub const MEDALS: [&str; 5] = ["", "Bronze", "Silver", "Gold", "Platinum"];

pub struct Goal {
    pub points: usize,
    pub text: String,
    pub live: bool,
    pub under: Option<u64>,
}
#[derive(Default)]
pub struct Mission {
    pub number: usize,
    pub map: String,
    pub track: usize,
    pub goals: Vec<Goal>,
    pub timed: bool,
    pub fog: bool,
    pub window: Option<(u64, u64)>,
    pub earned: usize,
    pub finished: bool,
    pub best: Option<u64>,
}
impl Mission {
    pub fn active(&self, at: u64) -> bool {
        self.window.is_none_or(|(from, to)| in_window(at, from, to))
    }
}
pub struct Chapter {
    pub title: String,
    pub bar: usize,
    pub locked: bool,
    pub levels: Vec<Mission>,
}
pub struct Leader {
    pub who: String,
    pub name: String,
    pub points: usize,
}
#[derive(Default)]
pub struct Book {
    pub chapters: Vec<Chapter>,
    pub trophies: usize,
    pub chapter: usize,
    pub selected: usize,
    pub first: usize,
    pub leaders: Vec<Leader>,
    pub player: String,
    pub rank: Option<usize>,
}
impl Book {
    pub fn current(&self) -> Option<&Chapter> {
        self.chapters.get(self.chapter)
    }
    pub fn mission(&self) -> Option<&Mission> {
        self.current()?.levels.get(self.selected)
    }
    fn select(&mut self, i: usize, rows: usize) {
        let count = self.current().map_or(0, |c| c.levels.len());
        self.selected = i.min(count.saturating_sub(1));
        self.first = self
            .first
            .clamp((self.selected + 1).saturating_sub(rows), self.selected)
            .min(count.saturating_sub(rows));
    }
}

pub struct Story {
    local: [Book; 2],
    pub public: Public,
    pub wos: bool,
    /// An explicit WOS (web) selection may read the two original ladders
    /// without opting into catalogue, download, photo, or avatar requests.
    pub allow_public: bool,
    pub standings: bool,
    pub leader_first: usize,
    pub editing: bool,
    pub draft: String,
    pub at: u64,
    clock: Instant,
    pub(super) read_history: bool,
    pub(super) disk: bool,
    pub loading: bool,
    pub pending: Option<(String, usize)>,
}
impl Story {
    pub(super) fn new() -> Self {
        let at = now();
        Self {
            local: [next::story(), next::events(week_start(at))],
            public: Public::default(),
            wos: false,
            allow_public: false,
            standings: false,
            leader_first: 0,
            editing: false,
            draft: String::new(),
            at,
            clock: Instant::now(),
            read_history: true,
            disk: true,
            loading: true,
            pending: None,
        }
    }
    pub fn storage(&mut self, enabled: bool) {
        self.disk = enabled;
        self.loading = enabled;
    }
    pub(super) fn refresh(&mut self) {
        self.read_history = true;
        self.public.refresh();
    }
    fn advance(&mut self, at: u64) -> bool {
        let rollover = week_start(at) != week_start(self.at);
        if rollover {
            self.local[1] = next::events(week_start(at));
            self.read_history = true;
        }
        let minute = at / 60 != self.at / 60;
        self.at = at;
        rollover || minute
    }
    pub(super) fn merge(&mut self, scan: History) {
        if scan.week != week_start(self.at) {
            self.read_history = true;
            return;
        }
        for (map, time) in scan.times {
            for book in &mut self.local {
                book.improve(&map, time);
            }
        }
        self.loading = false;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Source(bool),
    Chapter(bool),
    Jump(usize),
    Level(usize),
    Standings,
    Leader(usize),
    OpenBoard,
    Edit,
    Apply,
    Clear,
}
impl Browser {
    pub fn missions(&self) -> bool {
        matches!(self.page, STORY | EVENTS)
    }
    pub fn book(&self) -> &Book {
        let i = usize::from(self.page == EVENTS);
        if self.story.wos {
            &self.story.public.books[i]
        } else {
            &self.story.local[i]
        }
    }
    fn book_mut(&mut self) -> &mut Book {
        let i = usize::from(self.page == EVENTS);
        if self.story.wos {
            &mut self.story.public.books[i]
        } else {
            &mut self.story.local[i]
        }
    }
    pub fn course_map(&self, mission: &Mission) -> Option<&Map> {
        self.maps
            .binary_search_by(|m| m.id.cmp(&mission.map))
            .ok()
            .map(|i| &self.maps[i])
    }
    pub(super) fn mission_target(&self) -> Result<&Map, &'static str> {
        let book = self.book();
        let m = book.mission().ok_or("No mission")?;
        if m.map.is_empty() {
            return Err("Coming soon");
        }
        if book.current().is_some_and(|c| c.locked) {
            return Err("Chapter locked");
        }
        if !m.active(self.story.at) {
            return Err("Event closed");
        }
        if !m.timed {
            return Err("Untimed mission");
        }
        // Public data is not a launch command. Resolve the exact map against
        // the local catalogue. Free play can preview a WOS main, not a bonus.
        self.course_map(m).ok_or("Not installed")
    }
    pub fn mission_map(&self) -> Result<&Map, &'static str> {
        let map = self.mission_target()?;
        if !map.installed {
            return Err("Not installed");
        }
        let m = self.book().mission().unwrap();
        if !(map.timed.contains(&(m.track, 0)) || self.story.wos && m.track == 0) {
            return Err("Timer unavailable");
        }
        match self.status {
            Connection::Online => Ok(map),
            Connection::Connecting => Err("Connecting..."),
            Connection::Disconnected => Err("Reconnect  F6"),
            Connection::Unavailable => Err("Room required"),
        }
    }
    pub fn mission_finish(&mut self, map: &str, time: Time) -> Option<String> {
        if time.leg.1 != 0 || time.kind != crate::course::Kind::Clean {
            return None;
        }
        let mut changed = self.story.advance(time.at);
        let mut news = Vec::new();
        for (book, name) in self.story.local.iter_mut().zip(["Story", "Weekly"]) {
            let before = book.trophies;
            if book.improve(map, time) {
                changed = true;
                if book.trophies > before {
                    let medal = book
                        .chapters
                        .iter()
                        .flat_map(|c| &c.levels)
                        .find(|m| m.map == map && m.track == time.leg.0)
                        .unwrap()
                        .earned;
                    news.push(format!(
                        "{name}: {} (+{})",
                        MEDALS[medal],
                        book.trophies - before
                    ));
                }
            }
        }
        // Invalidate in-flight snapshots even while the picker is closed.
        self.story.public.refresh();
        if changed {
            self.changed();
        }
        (!news.is_empty()).then(|| news.join("  /  "))
    }
    pub(super) fn mission_clock(&mut self, tick: Instant) {
        if tick >= self.story.clock {
            self.story.clock = tick + Duration::from_secs(1);
            if self.story.advance(now()) && self.missions() {
                self.changed();
            }
        }
    }
    pub(super) fn keep_mission(&mut self) {
        if self.missions() {
            let rows = self.layout.rows;
            let book = self.book_mut();
            book.select(book.selected, rows);
            self.story.leader_first = self
                .story
                .leader_first
                .min(self.book().leaders.len().saturating_sub(rows));
        }
    }
    pub fn practice_button(&self) -> Rect {
        let l = &self.layout;
        let [x, y, _, h] = l.board;
        [
            x + 15. * l.scale,
            y + h - 51. * l.scale,
            l.play[2],
            40. * l.scale,
        ]
    }
    pub fn chapter_links(&self) -> Option<Rect> {
        let l = &self.layout;
        let [x, y, w, h] = l.list;
        let height = 62. * l.scale;
        (!self.story.wos && self.page == STORY && l.rows >= 4).then_some([
            x + 7. * l.scale,
            y + h - height - 10. * l.scale,
            w - 14. * l.scale,
            height,
        ])
    }
    pub fn chapter_control(&self, right: bool) -> Rect {
        let [x, y, w, h] = self.layout.filters;
        [if right { x + w - h } else { x }, y, h, h]
    }
    pub(super) fn mission_hit(&self, at: [f32; 2]) -> Hit {
        let l = &self.layout;
        let book = self.book();
        let has = |r| inside(r, at);
        for right in [false, true] {
            if has(part(l.find, usize::from(right), 2)) {
                return Hit::Mission(Action::Source(right));
            }
            if !self.story.standings && has(self.chapter_control(right)) {
                return Hit::Mission(Action::Chapter(right));
            }
        }
        if self.story.wos {
            if has(l.installed) {
                return Hit::Mission(Action::Standings);
            }
            if has(l.play) {
                return Hit::Mission(Action::Edit);
            }
            if has(l.roster) {
                return Hit::Mission(if self.story.editing {
                    Action::Apply
                } else if self.story.public.profile.is_empty() {
                    Action::OpenBoard
                } else {
                    Action::Clear
                });
            }
        }
        if has(if self.story.wos {
            self.practice_button()
        } else {
            l.play
        }) {
            return if self.status == Connection::Disconnected {
                Hit::Retry
            } else {
                Hit::Load
            };
        }
        if let Some(r) = self.chapter_links() {
            for i in 0..book.chapters.len() {
                if has(part(r, i, book.chapters.len())) {
                    return Hit::Mission(Action::Jump(i));
                }
            }
        }
        for i in 0..l.rows {
            if !has(row(l.list, i, l.rows)) {
                continue;
            }
            if self.story.standings {
                let j = self.story.leader_first + i;
                if j < book.leaders.len() {
                    return Hit::Mission(Action::Leader(j));
                }
            } else if book
                .current()
                .is_some_and(|c| book.first + i < c.levels.len())
            {
                return Hit::Mission(Action::Level(book.first + i));
            }
        }
        Hit::None
    }
    pub(super) fn mission_text(&mut self, s: &str) {
        if self.story.editing {
            let s = s.trim();
            if let Some(id) = s
                .strip_prefix("https://proto.bar/ftesurf/board/#p=")
                .or_else(|| s.strip_prefix("https://proto.bar/ftesurf/board#p="))
                .and_then(|fragment| {
                    let mut fields = fragment.split('&');
                    let id = fields.next()?;
                    // The board appends its current profile filters. Discard
                    // them; only the public profile id may leave this function.
                    fields
                        .all(|field| matches!(field.split_once('='), Some(("cm" | "ct" | "cs", _))))
                        .then_some(id)
                })
                .filter(|id| id.len() == 12 && id.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                self.story.draft = id.to_ascii_lowercase();
                self.note.clear();
            } else if s.bytes().all(|b| b.is_ascii_hexdigit())
                && self.story.draft.len() + s.len() <= 12
            {
                self.story.draft.push_str(s);
                self.note.clear();
            } else {
                self.note = "Use a public WOS profile link or ID. Never paste Steam credentials or link codes.".into();
            }
            self.changed();
        }
    }
    pub(super) fn mission_key(&mut self, key: &str, repeat: bool, ctrl: bool) -> Hit {
        if self.story.editing {
            match key {
                "escape" => self.story.editing = false,
                "backspace" if !ctrl => {
                    self.story.draft.pop();
                }
                "delete" | "backspace" => self.story.draft.clear(),
                "return" | "keypadenter" | "enter" if !repeat => {
                    return Hit::Mission(Action::Apply);
                }
                "v" if ctrl => self.mission_text(&crate::video::paste()),
                _ => return Hit::None,
            }
            self.changed();
            return Hit::None;
        }
        match key {
            "left" | "right" => return self.act(Hit::Mission(Action::Chapter(key == "right")), 0),
            "up" => self.move_mission(-1),
            "down" => self.move_mission(1),
            "pageup" => self.move_mission(-(self.layout.rows as isize)),
            "pagedown" => self.move_mission(self.layout.rows as isize),
            "home" => self.move_mission(-200),
            "end" => self.move_mission(200),
            "tab" if !repeat => return self.act(Hit::Mission(Action::Source(!self.story.wos)), 0),
            "escape" if self.story.standings => {
                return self.act(Hit::Mission(Action::Standings), 0);
            }
            "escape" => self.go(0),
            "return" | "keypadenter" | "enter" if !repeat => {
                if self.story.standings {
                    return self.act(Hit::Mission(Action::Leader(self.story.leader_first)), 0);
                }
                return if self.status == Connection::Disconnected {
                    Hit::Retry
                } else {
                    Hit::Load
                };
            }
            _ => (),
        }
        Hit::None
    }
    pub(super) fn move_mission(&mut self, by: isize) {
        let rows = self.layout.rows;
        if self.story.standings {
            self.story.leader_first = self
                .story
                .leader_first
                .saturating_add_signed(by)
                .min(self.book().leaders.len().saturating_sub(rows));
        } else {
            let book = self.book_mut();
            book.select(book.selected.saturating_add_signed(by), rows);
        }
        self.changed();
    }
    pub(super) fn mission_action(&mut self, action: Action, clicks: i32) -> Hit {
        let rows = self.layout.rows;
        match action {
            Action::Source(wos) => {
                if wos && !self.web && !self.story.allow_public {
                    self.note =
                        "WOS web access is off. Start with --menu-web for public results.".into();
                } else {
                    self.story.wos = wos;
                    self.story.standings = false;
                    self.keep_mission();
                }
            }
            Action::Chapter(right) if !self.story.standings => {
                let i = self
                    .book()
                    .chapter
                    .saturating_add_signed(if right { 1 } else { -1 });
                return self.mission_action(Action::Jump(i), 0);
            }
            Action::Jump(i) => {
                let b = self.book_mut();
                if i != b.chapter && i < b.chapters.len() {
                    b.chapter = i;
                    b.select(0, rows);
                }
            }
            Action::Level(i) => {
                if clicks >= 2 && self.book().selected == i {
                    return Hit::Load;
                }
                self.book_mut().select(i, rows);
            }
            Action::Standings => {
                self.story.standings = !self.story.standings;
                self.story.leader_first = 0;
            }
            Action::Leader(i) => {
                if let Some(leader) = self.book().leaders.get(i) {
                    let who = leader.who.clone();
                    self.story.public.view(&who);
                    self.story.standings = false;
                }
            }
            Action::OpenBoard if self.story.wos && (self.web || self.story.allow_public) => {
                self.note = if crate::video::open_board() {
                    "Find your original WOS profile. Copy its address, then choose View profile and paste.".into()
                } else {
                    "Open https://proto.bar/ftesurf/board/ and copy your public profile link."
                        .into()
                };
            }
            Action::Edit => {
                self.note.clear();
                self.story.editing = true;
                self.story.draft.clear();
            }
            Action::Clear if self.story.public.visiting() => self.story.public.back(),
            Action::Apply | Action::Clear => return Hit::Mission(action),
            _ => (),
        }
        Hit::None
    }
}

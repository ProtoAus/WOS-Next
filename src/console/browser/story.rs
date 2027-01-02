// SPDX-License-Identifier: GPL-2.0-or-later
//! Only the published WOS ladders define missions, medals and unlocks.
mod public;
#[cfg(test)]
pub(super) mod tests;

use super::{Browser, Hit, Map, Rect, inside, part, row};
use crate::play::{board::in_window, medals, record::now};
pub use public::Public;
#[cfg(feature = "menu-web")]
pub(crate) use public::{Placement, Request, Snapshot};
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
    /// The published medals before the own times were added.
    pub published: Option<Published>,
}
pub struct Published {
    trophies: usize,
    locked: Vec<bool>,
    medals: Vec<(usize, bool)>,
}
impl Book {
    /// Adds what the times on this computer are worth. The same times twice
    /// change nothing, and nothing published is ever taken away.
    fn add_own(&mut self, best: &medals::Best) {
        let levels = || self.chapters.iter().flat_map(|c| &c.levels);
        let was = self.published.get_or_insert_with(|| Published {
            trophies: self.trophies,
            locked: self.chapters.iter().map(|c| c.locked).collect(),
            medals: levels().map(|m| (m.earned, m.finished)).collect(),
        });
        self.trophies = was.trophies;
        let mut published = was.medals.iter();
        for m in self.chapters.iter_mut().flat_map(|c| &mut c.levels) {
            (m.earned, m.finished) = *published.next().unwrap();
            // A dated event asks when it was, a special rule asks how.
            let Some(time) = best
                .get(&(m.map.clone(), m.track))
                .filter(|_| m.timed && !m.fog && m.window.is_none())
            else {
                continue;
            };
            m.finished = true;
            let goals = m.goals.iter().filter(|g| g.live);
            let own = goals
                .filter(|g| medals::reached(&g.text, *time))
                .map(|g| g.points)
                .max()
                .unwrap_or(0);
            self.trophies += own.saturating_sub(m.earned);
            m.earned = m.earned.max(own);
        }
        let mut open = true;
        for (i, (c, locked)) in self.chapters.iter_mut().zip(&was.locked).enumerate() {
            open &= i == 0 || c.bar <= self.trophies;
            c.locked = *locked && !open;
        }
    }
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
    pub public: Public,
    /// Opening a mission or account tab may read the original ladders
    /// without opting into catalogue, download, photo, or avatar requests.
    pub allow_public: bool,
    pub standings: bool,
    pub leader_first: usize,
    pub at: u64,
    clock: Instant,
    pub pending: Option<(String, usize)>,
    own: medals::Shelf,
}
impl Story {
    pub(super) fn new() -> Self {
        Self {
            public: Public::default(),
            allow_public: false,
            standings: false,
            leader_first: 0,
            at: now(),
            clock: Instant::now(),
            pending: None,
            own: Default::default(),
        }
    }
    pub(crate) fn refresh(&mut self) {
        self.public.refresh();
    }
    /// Medals of the own times. True when something looks different now.
    pub(super) fn own_medals(&mut self, now: Instant) -> bool {
        // Somebody else's page shows what that rider has.
        if self.public.visiting() {
            return false;
        }
        let books = &self.public.books;
        let changed = self.own.frame(now, || {
            let levels = books.iter().flat_map(|b| &b.chapters);
            let mut maps = levels
                .flat_map(|c| &c.levels)
                .filter(|m| m.timed && !m.map.is_empty())
                .map(|m| m.map.clone())
                .collect::<Vec<_>>();
            maps.sort_unstable();
            maps.dedup();
            maps
        });
        let mut any = changed;
        for book in &mut self.public.books {
            // A newly published page does not know them yet.
            if !book.chapters.is_empty() && (changed || book.published.is_none()) {
                book.add_own(&self.own.best);
                any = true;
            }
        }
        any
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Chapter(bool),
    Level(usize),
    Standings(bool),
    Leader(usize),
    Back,
    Clear,
}
impl Browser {
    pub fn missions(&self) -> bool {
        matches!(self.page, STORY | EVENTS)
    }
    pub fn ladders_enabled(&self) -> bool {
        self.story.allow_public || self.web
    }
    pub fn book(&self) -> &Book {
        &self.story.public.books[usize::from(self.page == EVENTS)]
    }
    fn book_mut(&mut self) -> &mut Book {
        &mut self.story.public.books[usize::from(self.page == EVENTS)]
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
    pub fn mission_map(&self, invited: bool) -> Result<&Map, &'static str> {
        let map = self.mission_target()?;
        if !map.installed {
            return Err("Not installed");
        }
        let m = self.book().mission().unwrap();
        if m.track != 0 && !map.timed.contains(&(m.track, 0)) {
            return Err("Timer unavailable");
        }
        self.play_access(invited)?;
        Ok(map)
    }
    pub(super) fn mission_clock(&mut self, tick: Instant) {
        if tick >= self.story.clock {
            self.story.clock = tick + Duration::from_secs(1);
            let old = std::mem::replace(&mut self.story.at, now());
            if self.missions()
                && (old / 60 != self.story.at / 60
                    || self
                        .book()
                        .mission()
                        .is_some_and(|m| m.active(old) != m.active(self.story.at)))
            {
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
    pub fn mission_button(&self) -> Rect {
        let l = &self.layout;
        let [x, y, _, h] = l.detail;
        [
            x + 15. * l.scale,
            y + h - 51. * l.scale,
            l.play[2],
            40. * l.scale,
        ]
    }
    pub fn mission_tab(&self, standings: bool) -> Rect {
        part(self.layout.filters, usize::from(standings), 2)
    }
    pub fn chapter_strip(&self) -> Rect {
        let [x, _, w, h] = self.layout.filters;
        [x, self.layout.find[1], w, h]
    }
    pub fn chapter_control(&self, right: bool) -> Rect {
        let [x, y, w, h] = self.chapter_strip();
        [if right { x + w - h } else { x }, y, h, h]
    }
    pub fn profile_button(&self) -> Option<(Action, Rect)> {
        let public = &self.story.public;
        let action = if public.visiting() {
            Action::Back
        } else if !public.profile.is_empty() {
            Action::Clear
        } else {
            return None;
        };
        let l = &self.layout;
        let [x, y, w, _] = l.left;
        let h = l.filters[3];
        let width = 95. * l.scale;
        Some((
            action,
            [
                x + w - width - 10. * l.scale,
                y + (l.header() - h) * 0.5,
                width,
                h,
            ],
        ))
    }
    pub(super) fn mission_hit(&self, at: [f32; 2]) -> Hit {
        let l = &self.layout;
        let book = self.book();
        let has = |r| inside(r, at);
        if let Some((action, r)) = self.profile_button()
            && has(r)
        {
            return Hit::Mission(action);
        }
        for right in [false, true] {
            if has(self.mission_tab(right)) {
                return Hit::Mission(Action::Standings(right));
            }
            if !self.story.standings && book.current().is_some() && has(self.chapter_control(right))
            {
                return Hit::Mission(Action::Chapter(right));
            }
        }
        if !self.story.standings && book.mission().is_some() && has(self.mission_button()) {
            return Hit::Load;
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
    pub(super) fn mission_key(&mut self, key: &str, repeat: bool) -> Hit {
        match key {
            "left" | "right" => return self.act(Hit::Mission(Action::Chapter(key == "right")), 0),
            "up" => self.move_mission(-1),
            "down" => self.move_mission(1),
            "pageup" => self.move_mission(-(self.layout.rows as isize)),
            "pagedown" => self.move_mission(self.layout.rows as isize),
            "home" => self.move_mission(-200),
            "end" => self.move_mission(200),
            "tab" if !repeat => {
                return self.act(Hit::Mission(Action::Standings(!self.story.standings)), 0);
            }
            "escape" if self.story.standings => {
                return self.act(Hit::Mission(Action::Standings(false)), 0);
            }
            "escape" if self.story.public.visiting() => {
                return self.act(Hit::Mission(Action::Back), 0);
            }
            "escape" => self.go(0),
            "return" | "keypadenter" | "enter" if !repeat => {
                if self.story.standings {
                    return self.act(Hit::Mission(Action::Leader(self.story.leader_first)), 0);
                }
                if self.book().mission().is_some() {
                    return Hit::Load;
                }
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
            Action::Chapter(right) if !self.story.standings => {
                let b = self.book_mut();
                let i = b.chapter.saturating_add_signed(if right { 1 } else { -1 });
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
            Action::Standings(show) => {
                self.story.standings = show;
                self.story.leader_first = 0;
            }
            Action::Leader(i) => {
                if let Some(leader) = self.book().leaders.get(i) {
                    let who = leader.who.clone();
                    self.story.public.view(&who);
                    self.story.standings = false;
                }
            }
            Action::Back => self.story.public.back(),
            Action::Clear => return Hit::Mission(action),
            _ => (),
        }
        Hit::None
    }
}

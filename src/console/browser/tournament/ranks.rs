// SPDX-License-Identifier: GPL-2.0-or-later
//! The server's rankings in the menu. Everything here is what it last said.
//! Only the name a guest is typing belongs to this page.
use super::{Browser, Event, Snapshot};
use std::sync::Arc;
use surf_rooms::cup::{
    Rider,
    ladder::{Entry, NAME, Racer, Standings, valid_alias},
};

#[derive(Default)]
pub struct Ranks {
    /// Absent on a server without rankings.
    pub standings: Option<Arc<Standings>>,
    pub open: bool,
    /// What has been typed so far.
    pub naming: Option<String>,
    /// For the connection to send and remember.
    pub rename: Option<String>,
    pub problem: String,
}
impl Ranks {
    pub(super) fn begin(&mut self) {
        let me = self.standings.as_ref().and_then(|s| s.me.as_ref());
        let old = me.map_or("", |e| stem(&e.name));
        // Starting over is easier than deleting a made-up name first.
        let old = if valid_alias(old) { old } else { "" };
        self.naming = Some(old.into());
        self.problem.clear();
    }
    /// True when something changed on the page.
    pub(super) fn typed(&mut self, key: &str, e: &Event) -> bool {
        let Some(name) = &mut self.naming else {
            return false;
        };
        match (e.kind, key) {
            (4, _) => {
                let allowed = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
                let room = NAME - name.len();
                name.extend(e.name().chars().filter(allowed).take(room));
            }
            (2, "backspace" | "delete") => {
                name.pop();
            }
            (2, "escape") => self.naming = None,
            (2, "return" | "keypadenter" | "enter") if e.clicks == 0 => {
                if name.is_empty() || valid_alias(name) {
                    self.rename = self.naming.take();
                } else {
                    self.problem = "Guest names are taken. Choose another.".into();
                }
            }
            _ => return false,
        }
        true
    }
}

fn stem(name: &str) -> &str {
    name.rsplit_once('-').map_or(name, |(s, _)| s)
}

impl Browser {
    pub fn cup_standings(&mut self, latest: Option<&Arc<Standings>>, refused: Option<&str>) {
        let r = &mut self.cup.ranks;
        let same = match (&r.standings, latest) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        r.standings = latest.cloned();
        refused.unwrap_or_default().clone_into(&mut r.problem);
        if r.standings.is_none() {
            r.naming = None;
        }
        self.cup_relayout();
        self.changed();
    }
    /// The rankings, while they are what the tournament page shows.
    pub fn cup_ranks(&self) -> Option<&Standings> {
        let r = &self.cup.ranks;
        let idle = |s: &Snapshot| s.room.is_none();
        r.standings
            .as_deref()
            .filter(|_| r.open && self.cup.snapshot.as_ref().is_some_and(idle))
    }
    pub fn cup_racer(&self, id: u32) -> Option<&Racer> {
        self.cup.ranks.standings.as_deref()?.racer(id)
    }
    /// The name people know from the rankings, where there are any.
    pub fn cup_name<'a>(&'a self, r: &'a Rider) -> &'a str {
        match self.cup_racer(r.id).and_then(|r| r.entry.as_ref()) {
            Some(e) => self.ranked_name(e),
            None => self.display_name(&r.name),
        }
    }
    /// Without the digits, unless they are needed to tell two people apart.
    pub fn ranked_name<'a>(&self, e: &'a Entry) -> &'a str {
        if e.guest && !valid_alias(stem(&e.name)) {
            return &e.name;
        }
        let top = self.cup.ranks.standings.iter().flat_map(|s| s.top.iter());
        super::super::display_alias(&e.name, top.map(|o| o.name.as_str()))
    }
}

pub fn ordinal(place: u8) -> &'static str {
    ["-", "1st", "2nd", "3rd", "4th", "5th", "6th", "7th", "8th"]
        .get(usize::from(place))
        .unwrap_or(&"-")
}
/// The change of a rating, or a dash when it did not count.
pub fn change(r: &Racer) -> String {
    r.change.map_or_else(|| "-".into(), |n| format!("{n:+}"))
}

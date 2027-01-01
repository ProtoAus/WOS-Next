// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    Account, Panel, TryRecvError, inside,
    profile::{Change, Job, Problem, Profile, Relation, Reply},
};

pub const TABS: usize = 5;
pub const EQUIP: usize = TABS + Tab::ALL.len();
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Records,
    Profile,
    Items,
    Friends,
}
impl Tab {
    pub const ALL: [Self; 4] = [Self::Records, Self::Profile, Self::Items, Self::Friends];
}

impl Account {
    pub fn profile(&self) -> Option<&Profile> {
        self.profile
            .as_ref()
            .filter(|p| self.enabled && self.linked.as_ref() == Some(&p.handle))
    }
    pub fn synced_profile(&self) -> Option<&str> {
        self.profile().map(|p| p.handle.as_str())
    }
    #[cfg_attr(not(feature = "rooms"), allow(dead_code))]
    pub fn is_friend(&self, handle: &str) -> bool {
        self.profile().is_some_and(|p| {
            p.friends
                .iter()
                .any(|f| f.handle == handle && f.relation == Relation::Accepted)
        })
    }
    #[cfg(any(feature = "rooms", test))]
    pub fn friend_for_seat(&self, label: &str) -> Option<&str> {
        let mut found = None;
        for f in &self.profile()?.friends {
            if f.relation == Relation::Accepted && f.seats.iter().any(|s| s == label) {
                if found.is_some_and(|other| other != f.handle.as_str()) {
                    return None;
                }
                found = Some(f.handle.as_str());
            }
        }
        found
    }
    pub fn count(&self) -> usize {
        match self.tab {
            Tab::Records => self.rows.len(),
            Tab::Profile => self.profile().map_or(0, |p| p.stats.len()),
            Tab::Items => self.profile().map_or(0, |p| p.items.len()),
            Tab::Friends => self.profile().map_or(0, |p| p.friends.len()),
        }
    }
    pub fn loading_profile(&self) -> bool {
        self.request_profile || self.profile_job.is_some()
    }
    pub fn changing(&self) -> bool {
        self.profile_job.as_ref().is_some_and(|job| job.changing)
    }
    pub(super) fn clear_profile(&mut self) {
        self.profile_job = None;
        self.profile = None;
        self.profile_problem = None;
        self.request_profile = false;
        self.selected_item = None;
        self.saved = false;
        if self.tab != Tab::Records {
            self.scroll.jump(0.);
            self.drag = None;
        }
    }
    fn request(&mut self, change: Option<Change>) {
        let Some(id) = self.linked.as_deref() else {
            return;
        };
        self.request_profile = false;
        self.saved = false;
        self.profile_job = Job::start(id, change);
        if self.profile_job.is_none() {
            self.receive(Err(Problem::Failed), false);
        }
    }
    fn receive(&mut self, reply: Reply, changing: bool) {
        self.profile_job = None;
        self.selected_item = None;
        match reply {
            Ok(profile) if self.linked.as_ref() == Some(&profile.handle) => {
                self.profile = Some(profile);
                self.profile_problem = None;
                self.saved = changing;
            }
            Err(problem) => {
                self.clear_profile();
                self.profile_problem = Some(problem);
            }
            _ => self.clear_profile(),
        }
    }
    pub(super) fn poll_profile(&mut self) -> bool {
        if self.request_profile && self.enabled && self.open && self.linked.is_some() {
            self.request(None);
            return true;
        }
        let Some(job) = &self.profile_job else {
            return false;
        };
        if self.linked.as_ref() != Some(&job.handle) || !self.enabled {
            self.clear_profile();
            return true;
        }
        let reply = match job.result.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(Problem::Failed),
        };
        self.receive(reply, job.changing);
        true
    }
    pub(super) fn switch_tab(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.scroll.jump(0.);
            self.drag = None;
            self.hover = None;
            self.selected_item = None;
            self.saved = false;
        }
    }
    pub(super) fn choice(&self) -> Option<Change> {
        if self.tab != Tab::Items || self.profile_job.is_some() || self.busy() || !self.enabled {
            return None;
        }
        let profile = self.profile()?;
        let item = profile.items.get(self.selected_item?)?;
        (item.can_change && profile.revision >= 0).then_some(Change {
            revision: profile.revision,
            id: item.id,
            on: !item.on,
        })
    }
    pub fn can_equip(&self) -> bool {
        self.choice().is_some()
    }
    pub fn equip_caption(&self) -> &'static str {
        if self.changing() {
            return "Saving...";
        }
        match self.choice() {
            Some(change) if change.on => "Equip",
            Some(_) => "Unequip",
            None if self.loading_profile() => "Loading...",
            None if self.count() == 0 => "Unavailable",
            None if self.selected_item.is_none() => "Select item",
            None if self.busy() => "Loading...",
            None => "Read only",
        }
    }
    pub(super) fn tab_input(
        &mut self,
        p: &Panel,
        key: Option<&str>,
        mouse: Option<usize>,
        click: bool,
        at: [f32; 2],
    ) -> bool {
        if self.linked.is_none() {
            return false;
        }
        let n = Tab::ALL.len();
        let tab = match key {
            Some("left") => Some(Tab::ALL[(self.tab as usize + n - 1) % n]),
            Some("right" | "tab") => Some(Tab::ALL[(self.tab as usize + 1) % n]),
            _ => mouse.and_then(|i| Tab::ALL.get(i.checked_sub(TABS)?).copied()),
        };
        if let Some(tab) = tab {
            self.switch_tab(tab);
            return true;
        }
        if self.tab != Tab::Items || self.changing() || self.count() == 0 {
            return false;
        }
        if mouse == Some(EQUIP) || matches!(key, Some("return" | "keypadenter")) {
            if let Some(change) = self.choice() {
                self.request(Some(change));
            }
            return true;
        }
        let first = self.scroll.first();
        let last = self.count() - 1;
        let current = self.selected_item.unwrap_or(first);
        let choice = match key {
            Some("home") => Some(0),
            Some("end") => Some(last),
            Some("up") => Some(current.saturating_sub(1)),
            Some("down") => Some(self.selected_item.map_or(first, |i| i + 1).min(last)),
            Some("pageup") => Some(current.saturating_sub(p.rows)),
            Some("pagedown") => Some((current + p.rows).min(last)),
            _ if click && inside(p.list, at) => self
                .scroll
                .range(self.count(), p.rows)
                .find(|&i| inside(self.scroll.row(p.list, p.rows, i), at)),
            _ => return false,
        };
        self.selected_item = choice;
        self.saved = false;
        if let Some(i) = choice {
            self.scroll.reveal(i, p.rows);
        }
        true
    }
}

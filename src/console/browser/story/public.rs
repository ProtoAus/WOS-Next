// SPDX-License-Identifier: GPL-2.0-or-later
//! Only public reads. The handle or lobby mark is a bookmark, not a login.
use super::Book;
#[cfg(feature = "menu-web")]
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Public {
    pub books: [Book; 2],
    pub profile: String,
    bookmark: String,
    pub status: [String; 2],
    generation: u64,
    #[cfg(feature = "menu-web")]
    sync: [Sync; 2],
}
impl Public {
    pub(crate) fn set(&mut self, profile: &str) {
        self.bookmark = profile.to_ascii_lowercase();
        self.view(profile);
    }
    /// A lobby mark isn't an avatar key. Use only the resolved public handle.
    pub fn avatar(&self) -> Option<&String> {
        #[cfg(feature = "menu-web")]
        if let Some(s) = self.sync.iter().find(|s| !s.who.is_empty()) {
            return Some(&s.who);
        }
        (self.profile.len() == 12).then_some(&self.profile)
    }
    /// Nobody's page was chosen here yet.
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    pub(crate) fn unmarked(&self) -> bool {
        self.bookmark.is_empty()
    }
    pub fn visiting(&self) -> bool {
        self.profile != self.bookmark
    }
    pub(in crate::console::browser) fn back(&mut self) {
        self.view(&self.bookmark.clone());
    }
    pub(super) fn view(&mut self, profile: &str) {
        if !self.profile.eq_ignore_ascii_case(profile) {
            self.profile = profile.to_ascii_lowercase();
            self.books = Default::default();
            self.status = Default::default();
            #[cfg(feature = "menu-web")]
            {
                self.sync = Default::default();
            }
        }
        self.refresh();
    }
    pub(super) fn refresh(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        #[cfg(feature = "menu-web")]
        for s in &mut self.sync {
            s.due = None;
            s.placement = None;
            s.retries = 0;
        }
    }
}

#[cfg(feature = "menu-web")]
#[derive(Default)]
struct Sync {
    due: Option<Instant>,
    retries: u32,
    at: u64,
    who: String,
    revision: String,
    placement: Option<(Placement, String)>,
}
#[cfg(feature = "menu-web")]
pub(crate) struct Placement {
    generation: u64,
    index: usize,
    pub map: String,
    pub track: u16,
    pub who: String,
}
#[cfg(feature = "menu-web")]
pub(crate) struct Request {
    generation: u64,
    pub index: usize,
    pub profile: String,
}
#[cfg(feature = "menu-web")]
pub(crate) struct Snapshot {
    pub book: Book,
    pub at: u64,
    pub who: String,
    pub revision: String,
    pub pending: bool,
}

// `at` dates the ladder computation, not the independently resolved mark.
// Protect a *resolved* rider on the other tab before clearing it. An empty
// tab must not hold up the first link. Ties allow changes within one second.
#[cfg(feature = "menu-web")]
fn fresh(incoming: u64, here: u64, other: u64, changed: bool, resolved: bool) -> bool {
    incoming >= here && (!changed || !resolved || incoming >= other)
}

#[cfg(feature = "menu-web")]
impl Public {
    pub fn map_result(&self, index: usize) -> Option<&str> {
        let m = self.books[index].mission()?;
        let (key, result) = self.sync[index].placement.as_ref()?;
        (key.map == m.map && usize::from(key.track) == m.track && key.who == self.sync[index].who)
            .then_some(result)
    }
    pub(crate) fn placement(&self, index: usize) -> Option<Placement> {
        let book = &self.books[index];
        let m = book.mission()?;
        let who = &self.sync[index].who;
        if !m.timed || who.is_empty() || book.player.is_empty() || self.map_result(index).is_some()
        {
            return None;
        }
        Some(Placement {
            generation: self.generation,
            index,
            who: who.clone(),
            map: m.map.clone(),
            track: m.track.try_into().ok()?,
        })
    }
    pub(crate) fn placed(&mut self, key: Placement, answer: Result<Option<(u32, u64)>, String>) {
        let s = &mut self.sync[key.index];
        if key.generation != self.generation || key.who != s.who {
            return;
        }
        let label = match answer {
            Ok(Some((rank, ms))) => format!(
                "Map #{rank}    /    {}",
                crate::play::saves::clock(ms as f64 / 1000.)
            ),
            Ok(None) => "No ranked map time".into(),
            Err(_) => "Map rank unavailable".into(),
        };
        s.placement = Some((key, label));
    }
    pub(crate) fn request(&self, index: usize, now: Instant) -> Option<Request> {
        if self.sync[index].due.is_some_and(|due| now < due) {
            return None;
        }
        Some(Request {
            generation: self.generation,
            index,
            profile: self.profile.clone(),
        })
    }
    pub(crate) fn accept(
        &mut self,
        req: Request,
        result: Result<Snapshot, String>,
        now: Instant,
        rows: usize,
    ) {
        if req.generation != self.generation || req.profile != self.profile {
            return;
        }
        let i = req.index;
        let other = 1 - i;
        let sibling = &self.sync[other];
        let resolved = !sibling.who.is_empty();
        let changed = req.profile.len() == 8 && result.as_ref().is_ok_and(|s| sibling.who != s.who);
        let status = match result {
            Err(_) => "WOS unavailable. Retrying...",
            Ok(s) if !fresh(s.at, self.sync[i].at, sibling.at, changed, resolved) => {
                "Waiting for newer results..."
            }
            Ok(mut s) => {
                // Only an admitted snapshot may invalidate the sibling tab.
                // Also wake it immediately on a first link or a real relink.
                if changed {
                    self.books[other] = Book::default();
                    self.sync[other] = Sync::default();
                    self.status[other].clear();
                }
                let sync = &mut self.sync[i];
                let old = &mut self.books[i];
                if !s.who.is_empty() && s.who != sync.who {
                    // A still-computing new profile shouldn't inherit the
                    // unresolved mark's (possibly 32 second) retry delay.
                    sync.retries = 0;
                }
                let status = if s.pending {
                    "Updating results..."
                } else if !req.profile.is_empty() && s.who.is_empty() {
                    "Waiting for account link..."
                } else if !req.profile.is_empty() && s.book.player.is_empty() {
                    "Waiting for public profile..."
                } else {
                    ""
                };
                // The first answer may seed a view; a provisional recompute
                // cannot roll back confirmed medals or remap level numbers.
                if !s.pending || sync.revision.is_empty() || sync.who != s.who {
                    if sync.revision == s.revision && sync.who == s.who {
                        s.book.chapter = old.chapter.min(s.book.chapters.len().saturating_sub(1));
                        s.book.first = old.first;
                        s.book.select(old.selected, rows);
                    }
                    if sync.who != s.who || sync.revision != s.revision {
                        sync.placement = None;
                    }
                    sync.at = s.at;
                    sync.revision = s.revision;
                    sync.who = s.who;
                    *old = s.book;
                }
                status
            }
        };
        self.status[i] = status.into();
        let sync = &mut self.sync[i];
        let delay = if status.is_empty() {
            sync.retries = 0;
            // A newly linked public directory may show a real player before
            // the ladder poller has attributed that player's earlier runs.
            if req.profile.is_empty() { 60 } else { 15 }
        } else {
            sync.retries = (sync.retries + 1).min(5);
            1 << sync.retries
        };
        sync.due = Some(now + Duration::from_secs(delay));
    }
}

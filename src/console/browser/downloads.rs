// SPDX-License-Identifier: GPL-2.0-or-later
//! One transfer independent of the thumbnail/leaderboard queue. A transfer
//! may outlive its menu selection; a request to join or play never may.
#[cfg(test)]
mod tests;
use super::{Browser, Connection, Map};
use crate::maps::{
    compat,
    install::{Job, Offer},
};

#[derive(PartialEq, Eq)]
struct MissionKey {
    chapter: usize,
    number: usize,
    track: usize,
    window: Option<(u64, u64)>,
}
#[derive(PartialEq, Eq)]
struct Intent {
    status: Connection,
    page: usize,
    id: String,
    offer: Offer,
    player: Option<String>,
    builds: Vec<[u8; 32]>,
    mission: Option<MissionKey>,
    #[cfg(feature = "rooms")]
    arena: Option<surf_rooms::arena::Mode>,
}
pub(super) struct Transfer {
    intent: Intent,
    launch: bool,
    timer_only: bool,
    job: Option<Job>,
    label: String,
    scanned: bool,
}
impl Browser {
    /// The player supplied an exact map on the lobby command line. Resolve
    /// against live offers only, never interpolate this argument into a URL.
    pub fn request_hosted(&mut self, raw: &str) -> bool {
        let id = raw.trim().to_ascii_lowercase();
        let id = id.strip_suffix(".bsp").unwrap_or(&id);
        if !self.web || !super::catalogue::valid(id) {
            return false;
        }
        self.requested = Some(id.to_owned());
        true
    }
    pub(super) fn requested_download(&mut self) {
        if self.requested.is_none() {
            return;
        }
        if self.status == Connection::Disconnected {
            self.requested = None;
            return;
        }
        if self.status != Connection::Online || !self.io.remote_ready {
            return;
        }
        let id = self.requested.take().unwrap();
        let Some(m) = self.maps.iter().find(|m| m.id == id && m.offer.is_some()) else {
            self.note = format!("{id} is not available for download. Choose a map");
            self.changed();
            return;
        };
        self.picks.insert(m.family().to_owned(), id.clone());
        if let Some(mode) = m.mode {
            self.mode = mode;
        }
        self.query = id.clone();
        self.go(1);
        if let Some(i) = self.visible.iter().position(|i| self.maps[*i].id == id) {
            self.select(i);
            if self.selected().is_some_and(|m| m.installed) {
                self.start_map = Some(id);
            } else {
                // Direct requests are admitted only through an online invitation.
                self.request_download(false, true);
            }
        }
        self.changed();
    }
    fn download_map(&self) -> Option<&Map> {
        if !self.web || self.cut_off() || self.drawer() || self.looking {
            return None;
        }
        #[cfg(feature = "rooms")]
        if let Some(mode) = self.arena_selection() {
            return match self.arena_action(mode) {
                super::arena::Action::Get | super::arena::Action::Join => self.arena_map(),
                _ => None,
            };
        }
        if self.missions() {
            if self.story.standings {
                return None;
            }
            let map = self.mission_target().ok()?;
            let track = self.book().mission()?.track;
            (compat::course(&map.id) || track == 0).then_some(map)
        } else if self.page < 2 {
            self.selected()
        } else {
            None
        }
    }
    fn downloadable(&self) -> Option<(&Map, &Offer)> {
        let m = self.download_map()?;
        let offer = m.offer.as_ref()?;
        #[cfg(feature = "rooms")]
        if self.arena_selection().is_some() && m.installed {
            return None;
        }
        if m.installed && !(m.missing_zone && m.timed.is_empty() && offer.zoned()) {
            return None;
        }
        Some((m, offer))
    }
    fn intent(&self) -> Option<Intent> {
        let m = self.download_map()?;
        let mut builds = Vec::new();
        let player = if self.page == 0 {
            self.target.clone()
        } else {
            None
        };
        #[cfg(feature = "rooms")]
        if let Some(mode) = self.arena_selection() {
            if let Some(name) = &player
                && !self.arena_players(mode).any(|p| &p.name == name)
            {
                return None;
            }
            builds.push(surf_rooms::arena::BUILD);
        }
        if self.page == 0 && builds.is_empty() {
            for peer in self.playing(m) {
                if player.as_ref().is_none_or(|name| *name == peer.name)
                    && !builds.contains(&peer.build)
                {
                    builds.push(peer.build);
                }
            }
            // An empty suggested lobby starts a new room. Never downgrade
            // an explicit player target to an untargeted start.
            if builds.is_empty() && player.is_some() {
                return None;
            }
            builds.sort_unstable();
        }
        let mission = if self.missions() {
            let book = self.book();
            let which = book.mission()?;
            Some(MissionKey {
                chapter: book.chapter,
                number: which.number,
                track: which.track,
                window: which.window,
            })
        } else {
            None
        };
        Some(Intent {
            // Alone it does not matter whether the lobby came or went meanwhile.
            status: match self.status {
                Connection::Connecting | Connection::Disconnected if self.solo() => {
                    Connection::Online
                }
                status => status,
            },
            page: self.page,
            id: m.id.clone(),
            offer: m.offer.clone()?,
            player,
            builds,
            mission,
            #[cfg(feature = "rooms")]
            arena: self.arena_selection(),
        })
    }
    pub fn download_button(&self, invited: bool) -> Option<String> {
        let (map, offer) = self.downloadable()?;
        if let Some(t) = &self.download {
            return Some(if t.intent.id != map.id {
                "Busy".into()
            } else if t.job.is_some() {
                "Cancel".into()
            } else {
                t.label.clone()
            });
        }
        Some(if map.installed {
            if self.play_access(invited).is_ok() {
                "Timer & play".into()
            } else {
                "Get timer".into()
            }
        } else if self.play_access(invited).is_ok() {
            "Get & play".into()
        } else {
            format!("Get {} MiB", offer.mib())
        })
    }
    pub fn download_hint(&self, invited: bool) -> Option<String> {
        if let Some(t) = &self.download {
            return Some(format!(
                "{}   {}   /   {}     F8  Cancel{}",
                t.intent.id,
                t.label,
                if t.timer_only {
                    "timer".into()
                } else {
                    format!("{} MiB", t.intent.offer.mib())
                },
                if t.launch { "     Play when ready" } else { "" }
            ));
        }
        let (m, offer) = self.downloadable()?;
        let size = if m.installed {
            "timer".into()
        } else if offer.zoned() {
            format!("{} MiB + timer", offer.mib())
        } else {
            format!("{} MiB", offer.mib())
        };
        Some(format!(
            "Enter   Download {size} from World of Surf{}",
            if self.play_access(invited).is_ok() {
                " and play"
            } else {
                ""
            }
        ))
    }
    pub fn download_progress(&self) -> Option<f32> {
        let t = self.download.as_ref()?;
        (t.intent.id == self.downloadable()?.0.id).then(|| t.job.as_ref().map_or(1., Job::fraction))
    }
    pub(super) fn request_download(&mut self, click: bool, invited: bool) -> bool {
        let Some((map, _)) = self.downloadable() else {
            return false;
        };
        if let Some(t) = &self.download {
            if click && t.intent.id == map.id {
                self.cancel_download();
            }
            return true;
        }
        let Some(intent) = self.intent() else {
            self.note = "Lobby changed. Choose a current racer".into();
            self.changed();
            return true;
        };
        let timer_only = map.installed;
        // A new install can add the first ordinary suggestion, but must not
        // steal focus from an explicitly requested arena on the rescan.
        #[cfg(feature = "rooms")]
        if let Some(mode) = intent.arena {
            self.arena = Some(mode);
        }
        let offer = intent.offer.clone();
        let job = if timer_only {
            offer.repair_timer(intent.builds.clone())
        } else {
            offer.start(intent.builds.clone())
        };
        match job {
            Ok(job) => {
                self.note.clear();
                self.download = Some(Transfer {
                    intent,
                    timer_only,
                    launch: self.play_access(invited).is_ok(),
                    job: Some(job),
                    label: "Starting".into(),
                    scanned: false,
                });
            }
            Err(e) => self.download_failed(&intent, &e),
        }
        self.changed();
        true
    }
    fn download_failed(&mut self, intent: &Intent, reason: &str) {
        self.note = format!("{}: {reason}", intent.id);
        // A timer repair must not trap an installed map behind the download
        // button. The next disk scan (F5) can offer it again.
        if let Some(m) = self.maps.iter_mut().find(|m| m.id == intent.id)
            && m.installed
            && m.missing_zone
            && m.offer.as_ref() == Some(&intent.offer)
        {
            m.missing_zone = false;
            self.note.push_str(". Play without timer or F5 to retry");
        }
    }
    pub(super) fn disarm(&mut self) {
        self.requested = None;
        if let Some(t) = self.download.as_mut()
            && t.launch
        {
            t.launch = false;
            self.changed();
        }
    }
    pub(super) fn check_intent(&mut self) {
        if let Some(t) = self.download.as_ref()
            && t.launch
            && self.intent().as_ref() != Some(&t.intent)
        {
            self.disarm();
        }
    }
    #[cfg(feature = "rooms")]
    pub fn downloading(&self) -> bool {
        self.download.is_some()
    }
    pub(super) fn cancel_download(&mut self) -> bool {
        let Some(t) = self.download.as_ref() else {
            return false;
        };
        if let Some(job) = &t.job {
            job.cancel()
        }
        self.disarm();
        true
    }
    pub(super) fn scanned_download(&mut self, ok: bool) {
        // Disregard a reply to an older, already in-flight scan.
        if !self.io.scan
            && let Some(t) = &mut self.download
            && t.job.is_none()
        {
            if ok {
                t.scanned = true;
            } else {
                self.download = None;
            }
        }
    }
    pub(super) fn poll_download(&mut self, names: &mut Option<Vec<String>>) -> bool {
        self.check_intent();
        let Some(t) = &mut self.download else {
            return false;
        };
        if let Some(job) = &mut t.job {
            match job.poll() {
                Some(Ok(())) => {
                    *names = None;
                    t.job = None;
                    t.label = "Installed".into();
                    self.io.scan = true;
                    self.changed();
                }
                Some(Err(reason)) => {
                    let failed = self.download.take().unwrap();
                    self.download_failed(&failed.intent, &reason);
                    self.changed();
                }
                None => {
                    let label = job.status();
                    if label != t.label {
                        t.label = label;
                        self.changed();
                    }
                }
            }
            return false;
        }
        if !t.scanned {
            return false;
        }
        let done = self.download.take().unwrap();
        self.changed();
        self.note = format!("Installed {}", done.intent.id);
        if self
            .maps
            .iter()
            .any(|m| m.id == done.intent.id && m.missing_zone)
        {
            self.download_failed(&done.intent, "Timer unavailable");
        }
        // Re-enter the regular Play handler. It checks admission, active
        // events, routes, player identity and room membership again.
        done.launch && self.download_map().is_some_and(|m| m.installed)
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! A match is a directory destination, not an edition of the Courtyard map.
use super::{Browser, Connection, Map, Player};
use surf_rooms::arena::{BUILD, LIMIT, MAP, Mode};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Unavailable,
    Full,
    Update,
    Missing,
    #[cfg(feature = "menu-web")]
    Get,
    Join,
    Resume,
}
impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unavailable => "Unavailable",
            Self::Full => "Full",
            Self::Update => "Update needed",
            Self::Missing => "Map missing",
            #[cfg(feature = "menu-web")]
            Self::Get => "Get map",
            Self::Join => "Join arena",
            Self::Resume => "Resume",
        }
    }
    pub fn reason(self) -> &'static str {
        match self {
            Self::Unavailable => "This arena is unavailable. Try another lobby.",
            Self::Full => "Arena full. Wait for a seat or choose another lobby.",
            Self::Update => "Different BSP. Install the approved surf_courtyard.bsp and press F5.",
            Self::Missing => "Install surf_courtyard.bsp in maps/ and press F5.",
            #[cfg(feature = "menu-web")]
            Self::Get => "Download the approved Courtyard build to join.",
            Self::Join | Self::Resume => "",
        }
    }
}

impl Player {
    pub fn in_arena(&self, mode: Mode) -> bool {
        self.map == mode.key() && self.build == BUILD
    }
}

impl Browser {
    pub fn arena_selection(&self) -> Option<Mode> {
        if self.arena_count() == 0 {
            return None;
        }
        // Don't persist a provisional focus while the first map scan is pending.
        self.arena
            .or_else(|| self.visible.is_empty().then_some(Mode::Battle))
    }
    pub(super) fn select_arena(&mut self, mode: Mode) {
        self.arena = Some(mode);
        self.reset_map();
        self.changed();
    }
    pub fn arena_map(&self) -> Option<&Map> {
        let i = self
            .maps
            .binary_search_by(|m| m.id.as_str().cmp(MAP))
            .ok()?;
        Some(&self.maps[i])
    }
    pub fn arena_players(&self, mode: Mode) -> impl Iterator<Item = &Player> {
        self.players.iter().filter(move |p| p.in_arena(mode))
    }
    pub fn arena_action(&self, mode: Mode) -> Action {
        let index = usize::from(mode == Mode::Bomb);
        if self.status != Connection::Online || !self.arena_available[index] {
            return Action::Unavailable;
        }
        if self.arena_current == Some(mode) {
            return Action::Resume;
        }
        if self.arena_players(mode).count() >= LIMIT {
            return Action::Full;
        }
        let Some(map) = self.arena_map() else {
            return Action::Missing;
        };
        if map.installed {
            return if map.arena_mismatch {
                Action::Update
            } else {
                Action::Join
            };
        }
        #[cfg(feature = "menu-web")]
        if self.web && map.offer.is_some() {
            return Action::Get;
        }
        Action::Missing
    }
}

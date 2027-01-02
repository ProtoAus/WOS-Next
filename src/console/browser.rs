// SPDX-License-Identifier: GPL-2.0-or-later
//! Native full-screen map menu. Discovery, room membership, and online
//! rankings are distinct: no remote display name becomes a console action.
pub(crate) mod account;
#[cfg(feature = "rooms")]
pub mod arena;
#[cfg(feature = "rooms")]
use surf_rooms::arena::Mode as Arena;
pub(crate) mod catalogue;
#[cfg(feature = "menu-web")]
mod downloads;
mod editions;
#[cfg(feature = "rooms")]
pub mod greeting;
mod io;
pub mod layout;
#[cfg(all(feature = "rooms", feature = "menu-web"))]
pub mod link;
mod scroll;
use scroll::Scroll;
pub mod story;
#[cfg(test)]
mod tests;
#[cfg(feature = "rooms")]
pub mod tournament;
use super::{Console, picker::Rect};
use crate::video::Event;
use catalogue::Map;
pub use catalogue::Mode;
use layout::{Layout, inside, part, row};
use std::time::{Duration, Instant};

pub const ACCOUNT: usize = 6;
pub const PAGES: [&str; 7] = [
    "Lobbies",
    "Maps",
    "Story Mode",
    "Events",
    "Tournaments",
    "Rider",
    "Account",
];
use crate::rider;
pub const TIERS: [&str; 12] = [
    "All", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "?",
];
pub const SOURCES: [&str; 3] = ["WOS", "CS:S", "Momentum"];
pub type Route = (u16, u16);
pub fn route_name((track, leg): Route, short: bool) -> String {
    match (track, leg, short) {
        (0, 0, true) => "M".into(),
        (0, 0, false) => "Main".into(),
        (0, s, true) => s.to_string(),
        (0, s, false) => format!("Stage {s}"),
        (t, 0, true) => format!("B{t}"),
        (t, 0, false) => format!("Bonus {t}"),
        (t, s, _) => format!("B{t}.{s}"),
    }
}
pub fn handle(s: &str) -> Option<String> {
    (s.len() == 12 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_ascii_lowercase())
}
/// The automatic directory's display stem is never a new identity. If two
/// players would look identical, show both complete aliases for safe targeting.
pub fn display_alias<'a, 'b>(raw: &'a str, roster: impl Iterator<Item = &'b str>) -> &'a str {
    fn stem(s: &str) -> &str {
        if let Some((label, suffix)) = s.rsplit_once('-')
            && (1..=10).contains(&label.len())
            && !label.eq_ignore_ascii_case("guest")
            && suffix.len() == 5
            && suffix
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            label
        } else {
            s
        }
    }
    let short = stem(raw);
    if short != raw
        && roster
            .into_iter()
            .any(|s| s != raw && stem(s).eq_ignore_ascii_case(short))
    {
        raw
    } else {
        short
    }
}

#[derive(Clone)]
pub struct Rank {
    pub recording: Option<crate::play::demoline::Recording>,
    pub rank: u32,
    pub ms: u64,
    pub name: String,
    pub avatar: Option<String>,
}
impl Rank {
    fn new(rank: u32, ms: u64, name: &str, avatar: Option<String>) -> Self {
        // Current engine atlas is ASCII: draw one fallback per unsupported
        // glyph, never interpret markup, control bytes or console language.
        let name = name
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .map(|c| if c.is_ascii() { c } else { '?' })
            .collect();
        Self {
            recording: None,
            rank,
            ms,
            name,
            avatar,
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Player {
    pub name: String,
    pub map: String,
    pub route: Option<Route>,
    pub avatar: Option<String>,
    pub friend: bool,
    pub build: [u8; 32],
}
impl Player {
    pub fn location(&self) -> &str {
        #[cfg(feature = "rooms")]
        if let Some(mode) = Arena::from_key(&self.map) {
            return mode.title();
        }
        if self.map.is_empty() {
            "In menu"
        } else {
            &self.map
        }
    }
    fn on_map(&self) -> bool {
        #[cfg(feature = "rooms")]
        if Arena::from_key(&self.map).is_some() {
            return false;
        }
        !self.map.is_empty()
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Hit {
    Mission(story::Action),
    #[cfg(feature = "rooms")]
    Cup(tournament::Button),
    #[cfg(feature = "rooms")]
    Arena(Arena),
    #[default]
    None,
    /// Linking Steam.
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    Link(link::Button),
    /// The answer to the question for a name.
    #[cfg(feature = "rooms")]
    Name(bool),
    Page(usize),
    Paint(usize, usize),
    Stance(usize),
    Lab,
    Gear(usize),
    Inspect(usize),
    Surface(usize),
    Pitch(usize),
    Freeze,
    Shutter,
    Crash,
    Turn(bool),
    Model,
    Mode(Mode),
    Tier(usize),
    Search,
    Installed,
    Players,
    Close,
    Friends(bool),
    Lookup,
    Person(usize),
    Map(usize),
    Edition(bool),
    Load,
    Retry,
    Roster,
    Source,
    Route(usize),
    Previous,
    Next,
    Back,
    Scroll,
}
#[derive(Default)]
struct View {
    #[cfg(feature = "rooms")]
    arena: Option<Arena>,
    id: String,
    family: String,
    index: usize,
    scroll: Scroll,
    route: Route,
    offset: usize,
    board_first: usize,
    roster: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "rooms"), allow(dead_code))]
pub enum Connection {
    Unavailable,
    Connecting,
    Online,
    Disconnected,
}
pub struct Browser {
    pub account: account::Account,
    pub story: story::Story,
    #[cfg(feature = "rooms")]
    pub cup: tournament::Menu,
    #[cfg(feature = "rooms")]
    pub greeting: greeting::Greeting,
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    pub link: link::Link,
    pub page: usize,
    pub layout: Layout,
    pub revision: u64,
    pub hover: Hit,
    pub stance: usize,
    pub controls: rider::Controls,
    rider_people: bool,
    pub yaw: f32,
    pub maps: Vec<Map>,
    /// Explicit Maps choices only. A filter or missing file never changes them.
    picks: std::collections::BTreeMap<String, String>,
    pub visible: Vec<usize>,
    pub scroll: Scroll,
    pub selected_index: usize,
    pub mode: Mode,
    pub tier: usize,
    pub query: String,
    pub installed: bool,
    pub classes: usize,
    pub players: Vec<Player>,
    // The wire alias is kept intact for joining, whispers, mutes and contacts.
    pub room_name: Option<String>,
    pub room_handle: Option<String>,
    /// The server ends every chosen name with digits of its own.
    pub short_names: bool,
    pub rail: bool,
    pub friends: bool,
    pub looking: bool,
    pub lookup: String,
    pub people: Vec<usize>,
    pub people_first: usize,
    pub target: Option<String>,
    pub status: Connection,
    pub current_build: Option<[u8; 32]>,
    pub start_map: Option<String>,
    #[cfg(feature = "rooms")]
    pub pending_join: Option<Join>,
    #[cfg(feature = "rooms")]
    pub arena_available: [bool; 2],
    /// Set only with the map action, never by focus or a pending download.
    #[cfg(feature = "rooms")]
    pub arena_join: Option<Arena>,
    #[cfg(feature = "rooms")]
    pub arena_current: Option<Arena>,
    /// The names in the match that is being played.
    #[cfg(feature = "rooms")]
    pub(crate) riders: Vec<String>,
    #[cfg(feature = "rooms")]
    arena: Option<Arena>,
    pub source: usize,
    pub roster: bool,
    pub routes: Vec<Route>,
    pub route: Route,
    pub route_first: usize,
    pub board_first: usize,
    pub offset: usize,
    pub key: Option<io::Key>,
    pub web: bool,
    #[cfg(feature = "menu-web")]
    download: Option<downloads::Transfer>,
    #[cfg(feature = "menu-web")]
    requested: Option<String>,
    pub note: String,
    io: io::Assets,
    views: [View; 2],
    drag: Option<f32>,
}
/// Pin the clicked player before polling presence again during map load.
#[cfg(feature = "rooms")]
pub enum Join {
    Occupied,
    Player(String, [u8; 32]),
}
impl Browser {
    pub fn new(web: bool) -> Self {
        Self {
            #[cfg(feature = "rooms")]
            greeting: Default::default(),
            #[cfg(all(feature = "rooms", feature = "menu-web"))]
            link: Default::default(),
            account: Default::default(),
            page: 0,
            stance: 0,
            controls: Default::default(),
            rider_people: false,
            yaw: 157.,
            layout: Layout::new([1920., 1080.], false, true, true),
            revision: 1,
            hover: Hit::None,
            maps: vec![],
            picks: Default::default(),
            visible: vec![],
            scroll: Scroll::default(),
            selected_index: 0,
            mode: Mode::Surf,
            tier: 0,
            query: String::new(),
            installed: false,
            classes: 0,
            players: vec![],
            room_name: None,
            room_handle: None,
            short_names: false,
            rail: true,
            friends: false,
            looking: false,
            lookup: String::new(),
            people: vec![],
            people_first: 0,
            target: None,
            story: story::Story::new(),
            #[cfg(feature = "rooms")]
            cup: tournament::Menu::new(),
            status: Connection::Unavailable,
            current_build: None,
            start_map: None,
            #[cfg(feature = "rooms")]
            pending_join: None,
            #[cfg(feature = "rooms")]
            arena_available: [false; 2],
            #[cfg(feature = "rooms")]
            arena_join: None,
            #[cfg(feature = "rooms")]
            arena_current: None,
            #[cfg(feature = "rooms")]
            riders: vec![],
            #[cfg(feature = "rooms")]
            arena: None,
            source: 0,
            roster: true,
            routes: vec![(0, 0)],
            route: (0, 0),
            route_first: 0,
            board_first: 0,
            offset: 0,
            key: None,
            web,
            #[cfg(feature = "menu-web")]
            download: None,
            #[cfg(feature = "menu-web")]
            requested: None,
            note: String::new(),
            io: io::Assets::new(web),
            views: [
                View {
                    roster: true,
                    ..View::default()
                },
                View::default(),
            ],
            drag: None,
        }
    }
    pub fn fitting(&self, c: &Console, t: f32) -> Option<rider::Request> {
        if self.account.open || self.page != rider::PAGE || self.drawer() {
            return None;
        }
        Some(rider::Request {
            rect: self.layout.fitting()[0],
            screen: self.layout.screen,
            yaw: self.yaw,
            stance: self.stance,
            now: t,
            paint: rider::paint(c),
            gear: c.num("rider_gear") as u8,
            controls: self.controls,
            physics: cfg!(feature = "box3d"),
            breakage: c.on("rider_breakage"),
            particles: c.on("r_drawparticles"),
        })
    }
    /// No directory is different from a lost connection. A classic single-map
    /// invitation also has no directory, but isn't a standalone session.
    pub fn play_access(&self, invited: bool) -> Result<(), &'static str> {
        match self.status {
            Connection::Online => Ok(()),
            Connection::Unavailable
                if !invited
                    && (self.page == 1 || self.missions())
                    && self.target.is_none()
                    && self.players.is_empty() =>
            {
                Ok(())
            }
            Connection::Unavailable => Err("Room required"),
            // The own map needs no server: surf on and meet the others later.
            _ if self.solo() => Ok(()),
            Connection::Connecting => Err("Connecting..."),
            Connection::Disconnected => Err("Reconnect  F6"),
        }
    }
    /// What can be played without the lobby server: a map, a mission. Not an
    /// arena, and not somebody else's lobby.
    fn solo(&self) -> bool {
        (self.page == 1 || self.missions()) && self.target.is_none()
    }
    /// Without the server there is nothing to do here but to reconnect.
    pub fn cut_off(&self) -> bool {
        self.status == Connection::Disconnected && !self.solo()
    }
    /// In an arena the server moves everybody: wait for it.
    fn stranded(&self) -> bool {
        #[cfg(feature = "rooms")]
        let arena = self.arena_current.is_some();
        #[cfg(not(feature = "rooms"))]
        let arena = false;
        arena
            && matches!(
                self.status,
                Connection::Connecting | Connection::Disconnected
            )
    }
    #[cfg(not(feature = "menu-web"))]
    pub fn download_button(&self, _invited: bool) -> Option<String> {
        None
    }
    #[cfg(not(feature = "menu-web"))]
    pub fn download_hint(&self, _invited: bool) -> Option<String> {
        None
    }
    pub fn loaded(&self) -> bool {
        self.io.loaded
    }
    pub fn tile(&self, m: &Map) -> Option<usize> {
        self.io.tile(m.tile?)
    }
    pub fn avatar(&self, id: &String) -> Option<usize> {
        self.io.avatar(id)
    }
    /// The display, media requests and late-reply check use exactly the same map.
    pub fn background(&self) -> Option<&Map> {
        #[cfg(feature = "rooms")]
        if self.arena_selection().is_some() {
            return self.arena_map();
        }
        if self.missions() {
            self.book()
                .mission()
                .and_then(|mission| self.course_map(mission))
        } else if self.page < 2 {
            self.selected()
        } else {
            None
        }
    }
    pub fn photo(&self, now: Instant) -> Option<(f32, f32)> {
        self.io.photo(self.photo_id()?, now)
    }
    pub fn board(&self) -> Option<&Result<io::Page, String>> {
        self.io.page(self.key.as_ref()?)
    }
    pub fn arena_count(&self) -> usize {
        if cfg!(feature = "rooms") && self.page == 0 && self.status != Connection::Unavailable {
            2
        } else {
            0
        }
    }
    pub fn welcome(&self) -> bool {
        self.page == 0 && self.visible.is_empty() && self.arena_count() == 0
    }
    pub fn resume_map(&self, name: &str, level: &str) -> bool {
        #[cfg(feature = "rooms")]
        if self.arena_current.is_some() {
            return false;
        }
        name.eq_ignore_ascii_case(level)
    }
    pub fn selected(&self) -> Option<&Map> {
        #[cfg(feature = "rooms")]
        if self.arena_selection().is_some() {
            return None;
        }
        self.visible
            .get(self.selected_index)
            .map(|i| &self.maps[*i])
    }
    pub fn visible_maps(&self) -> impl Iterator<Item = &Map> {
        self.scroll
            .range(self.visible.len(), self.layout.rows)
            .map(|i| &self.maps[self.visible[i]])
    }
    pub fn playing<'a>(&'a self, m: &'a Map) -> impl Iterator<Item = &'a Player> + Clone {
        self.players.iter().filter(|p| p.map == m.id && p.on_map())
    }
    pub fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.io.dirty = true;
    }
    // The fitting room uses the entire width, even on desktop. Its temporary
    // drawer must not disturb the saved roster layout on the other pages.
    pub fn people_open(&self) -> bool {
        if self.page == rider::PAGE {
            self.rider_people
        } else {
            self.rail
        }
    }
    pub fn tournament_page(&self) -> bool {
        #[cfg(feature = "rooms")]
        {
            self.page == tournament::PAGE && self.cup.snapshot.is_some()
        }
        #[cfg(not(feature = "rooms"))]
        {
            false
        }
    }
    pub fn drawer(&self) -> bool {
        (self.layout.small || self.page == rider::PAGE) && self.people_open()
    }
    pub fn routes_visible(&self) -> usize {
        self.layout.route_count.min(self.routes.len())
    }
    pub fn resize(&mut self, screen: [f32; 2]) {
        // An invitation can set Connecting before the first directory update,
        // even at the default resolution. The pinned rows need space immediately.
        if self.layout.screen == screen && (self.arena_count() > 0) == (self.layout.arenas[3] > 0.)
        {
            return;
        }
        let was = self.layout.small;
        self.layout = Layout::new(
            screen,
            self.page == 1 || self.missions(),
            self.rail,
            self.roster,
        );
        if was != self.layout.small {
            self.rail = !self.layout.small
        }
        if self.page == 0 {
            self.save();
            self.restore();
            return;
        }
        self.relayout();
        self.changed();
    }
    fn page_layout(&self) -> Layout {
        let layout = Layout::new(
            self.layout.screen,
            self.page == 1 || self.missions(),
            self.rail,
            self.roster,
        );
        #[cfg(feature = "rooms")]
        if self.page == 0 && !self.welcome() {
            let layout = if self.cup_strip() {
                layout.with_cup_strip()
            } else {
                layout
            };
            return layout.with_lobbies(self.arena_count());
        }
        layout
    }
    fn relayout(&mut self) {
        self.layout = self.page_layout();
        if self.build_switch().is_some() {
            self.layout.with_editions();
        }
        if self.welcome() {
            self.layout.play = self.layout.welcome_action();
        }
        #[cfg(feature = "rooms")]
        self.cup_relayout();
        self.keep_mission();
        self.scroll
            .clamp(self.visible.len().saturating_sub(self.layout.rows));
        self.people_first = self
            .people_first
            .min(self.people.len().saturating_sub(self.layout.people_rows));
        self.board_first = self
            .board_first
            .min(self.board_len().saturating_sub(self.layout.board_rows));
        self.keep_route();
    }
    fn board_len(&self) -> usize {
        #[cfg(feature = "rooms")]
        if let Some(mode) = self.arena_selection() {
            return self.arena_players(mode).count();
        }
        if self.roster {
            self.selected().map_or(0, |m| self.playing(m).count())
        } else {
            self.board()
                .and_then(|r| r.as_ref().ok())
                .map_or(0, |p| p.rows.len())
        }
    }
    fn keep_route(&mut self) {
        let i = self
            .routes
            .iter()
            .position(|&r| r == self.route)
            .unwrap_or(0);
        let n = self.routes_visible();
        self.route_first = self
            .route_first
            .clamp((i + 1).saturating_sub(n), i)
            .min(self.routes.len().saturating_sub(n));
    }
    fn merge_routes(&mut self, extra: &[Route]) {
        self.routes.extend(extra.iter().copied().take(2048));
        self.routes.sort_unstable();
        self.routes.dedup();
        self.keep_route();
    }
    fn save(&mut self) {
        if self.page < 2 {
            self.views[self.page] = View {
                #[cfg(feature = "rooms")]
                arena: self.arena,
                id: self.selected().map(|m| m.id.clone()).unwrap_or_default(),
                family: self
                    .selected()
                    .map(|m| m.family().to_owned())
                    .unwrap_or_default(),
                index: self.selected_index,
                scroll: self.scroll,
                route: self.route,
                offset: self.offset,
                board_first: self.board_first,
                roster: self.roster,
            }
        }
    }
    /// Keep every occupied build, then offer just enough empty maps to fill
    /// this screen. Rotate tiers and avoid suggesting siblings of a live BSP.
    fn lobby_picks(&mut self) {
        if self.status != Connection::Online {
            return;
        }
        let rows = self.page_layout().rows;
        let mut tiers = [1, 2, 3].map(|tier| {
            self.maps.iter().enumerate().filter(move |(_, m)| {
                if m.tier != tier || m.mode != Some(Mode::Surf) {
                    return false;
                }
                #[cfg(feature = "menu-web")]
                if m.public && m.offer.is_some() {
                    return true;
                }
                m.installed
            })
        });
        while self.visible.len() < rows {
            let old = self.visible.len();
            for tier in &mut tiers {
                if let Some((i, _)) = tier.find(|(_, m)| {
                    !self
                        .visible
                        .iter()
                        .any(|&j| self.maps[j].family() == m.family())
                }) {
                    self.visible.push(i);
                    if self.visible.len() == rows {
                        return;
                    }
                }
            }
            if old == self.visible.len() {
                break;
            }
        }
    }
    fn restore(&mut self) {
        self.visible.clear();
        #[cfg(feature = "rooms")]
        {
            self.arena = self.views.get(self.page).and_then(|v| v.arena);
        }
        self.route_first = 0;
        self.selected_index = 0;
        self.scroll = Scroll::default();
        self.route = (0, 0);
        self.board_first = 0;
        self.offset = 0;
        self.hover = Hit::None;
        if self.page < 2 {
            if self.page == 0 {
                // Occupied builds always lead, even above tier three.
                for p in &self.players {
                    if p.on_map()
                        && let Ok(i) = self.maps.binary_search_by(|m| m.id.cmp(&p.map))
                    {
                        self.visible.push(i)
                    }
                }
                self.visible.sort_unstable();
                self.visible.dedup();
                self.lobby_picks();
            } else {
                for i in 0..self.maps.len() {
                    if let Some(build) = self.listed_build(i) {
                        self.visible.push(build);
                    }
                }
                // Sort only the view. Keep the ID index intact for downloads and presence.
                self.visible.sort_unstable_by_key(|&i| {
                    let tier = self.maps[i].tier;
                    (tier == 0, tier, i)
                });
            }
            let v = &self.views[self.page];
            self.roster = v.roster;
            if let Some(i) = self.visible.iter().position(|&i| self.maps[i].id == v.id) {
                self.selected_index = i;
                self.scroll = v.scroll;
                self.route = v.route;
                self.offset = v.offset;
                self.board_first = v.board_first;
            } else if self.page == 1
                && !v.family.is_empty()
                && let Some(i) = self
                    .visible
                    .iter()
                    .position(|&i| self.maps[i].family() == v.family)
            {
                // The other edition may have different stages and pages.
                self.selected_index = i;
                self.scroll = v.scroll;
            }
            if self.page == 1 && self.selected_index != v.index && self.selected().is_some() {
                // A new edition, search, or refreshed tier can move a chosen map
                // to another group. Keep it at its old screen position if visible.
                let row = v.index as f32 - v.scroll.position;
                if (0.0..self.layout.rows as f32).contains(&row) {
                    self.scroll.jump((self.selected_index as f32 - row).max(0.));
                }
            }
        }
        self.refresh_key(true);
        self.relayout();
        self.changed();
    }
    fn refresh_key(&mut self, new_map: bool) {
        #[cfg(feature = "rooms")]
        if self.arena_selection().is_some() {
            self.roster = true;
        }
        self.key = self.selected().filter(|m| m.public).map(|m| io::Key {
            map: m.id.clone(),
            source: self.source,
            route: self.route,
            offset: self.offset,
        });
        if new_map {
            self.routes = self.selected().map_or_else(|| vec![(0, 0)], Map::routes);
            self.merge_routes(&[self.route]);
            self.include_activity();
        }
        if let Some(Ok(board)) = self.board() {
            let legs = board.routes.clone();
            self.merge_routes(&legs)
        }
        self.io.settle = Instant::now() + Duration::from_millis(155);
    }
    fn replace_maps(&mut self, maps: Vec<Map>) {
        self.save();
        self.maps = maps;
        #[cfg(feature = "rooms")]
        self.cup_catalogue();
        self.include_players();
        self.restore();
    }
    pub fn incompatible(&self, level: &str, p: &Player) -> bool {
        #[cfg(feature = "rooms")]
        if Arena::from_key(&p.map).is_some() {
            return p.build != surf_rooms::arena::BUILD;
        }
        p.map.eq_ignore_ascii_case(level)
            && self.current_build.is_some_and(|build| build != p.build)
    }
    // A private map can have live routes without any catalogue metadata.
    fn include_activity(&mut self) {
        let Some(m) = self.selected() else { return };
        let extra: Vec<_> = self
            .playing(m)
            .filter_map(|p| p.route)
            .filter(|r| self.routes.binary_search(r).is_err())
            .collect();
        if !extra.is_empty() {
            self.merge_routes(&extra)
        }
    }
    fn include_players(&mut self) {
        for p in &self.players {
            if p.on_map()
                && let Err(i) = self.maps.binary_search_by(|m| m.id.cmp(&p.map))
                && self.maps.len() < 65536
            {
                self.maps.insert(i, Map::new(&p.map))
            }
        }
    }
    pub fn room_avatar(&self, raw: &str) -> Option<&String> {
        if self.room_name.as_deref() == Some(raw)
            && let Some(id) = self.room_handle.as_ref().or(self.account.linked.as_ref())
            && raw
                .rsplit_once('-')
                .is_some_and(|(_, suffix)| suffix.len() == 5 && id.starts_with(suffix))
        {
            return Some(id);
        }
        self.players.iter().find(|p| p.name == raw)?.avatar.as_ref()
    }

    pub fn display_name<'a>(&self, raw: &'a str) -> &'a str {
        if !self.short_names {
            return raw;
        }
        display_alias(
            raw,
            self.players
                .iter()
                .map(|p| p.name.as_str())
                .chain(self.room_name.as_deref()),
        )
    }

    /// The player is in the middle of something in the menu.
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    pub fn occupied(&self) -> bool {
        self.looking
            || !self.query.is_empty()
            || self.downloading()
            || self.account.open
            || self.cup.ranks.naming.is_some()
            || self.greeting.open
            || self.link.open
            || self.start_map.is_some()
    }
    fn selected_player(&self, p: &Player) -> bool {
        #[cfg(feature = "rooms")]
        if let Some(mode) = self.arena_selection() {
            return p.in_arena(mode);
        }
        self.selected().is_some_and(|m| m.id == p.map)
    }
    #[cfg(any(feature = "rooms", test))]
    pub fn presence(&mut self, status: Connection, players: Vec<Player>) {
        if self.status == status && self.players == players {
            return;
        }
        // No re-filtering of the full map catalogue for a route-only update.
        let moved = self.status != status
            || self.players.len() != players.len()
            || self
                .players
                .iter()
                .zip(&players)
                .any(|(a, b)| a.map != b.map || a.name != b.name);
        if moved {
            self.save();
        }
        if let Some(name) = &self.target
            && !players
                .iter()
                .any(|p| p.name == *name && self.selected_player(p))
        {
            self.target = None;
            self.note = "Player moved. Choose their new lobby.".into();
        }
        if self.status != status && status == Connection::Online {
            self.note.clear();
        }
        self.status = status;
        // Room-only names aren't catalogue entries. Drop them when the last
        // occupant leaves, including on disconnect; never refilter on a split.
        let mut removed = false;
        if moved {
            for p in &self.players {
                if p.on_map()
                    && !players.iter().any(|next| next.map == p.map)
                    && let Ok(i) = self.maps.binary_search_by(|m| m.id.cmp(&p.map))
                    && !self.maps[i].installed
                    && !self.maps[i].public
                {
                    self.maps.remove(i);
                    removed = true;
                }
            }
        }
        self.players = players;
        if moved {
            let initial_len = self.maps.len();
            self.include_players();
            if self.page == 0 || removed || self.maps.len() != initial_len {
                self.restore();
            }
        }
        #[cfg(feature = "menu-web")]
        self.check_intent();
        self.include_activity();
        self.filter_players();
        self.changed();
    }
    fn filter_players(&mut self) {
        self.people.clear();
        for (i, p) in self.players.iter().enumerate() {
            if (!self.friends || p.friend)
                && (self.lookup.is_empty()
                    || p.name.to_ascii_lowercase().contains(&self.lookup)
                    || p.map.contains(&self.lookup))
            {
                self.people.push(i)
            }
        }
        self.people_first = self
            .people_first
            .min(self.people.len().saturating_sub(self.layout.people_rows));
    }
    /// Where Back has nowhere to go but out of the game.
    pub(super) fn at_root(&self) -> bool {
        !self.account.open && !self.drawer() && !self.looking && self.page < 2
    }
    pub(super) fn turn_page(&mut self, next: bool) {
        let n = PAGES.len();
        self.go((self.page + if next { 1 } else { n - 1 }) % n);
        self.changed();
    }
    /// The list row that Enter would start, for the controller.
    pub(super) fn selected_hit(&self) -> Option<Hit> {
        if self.drawer() || self.people_open() && self.looking {
            return None;
        }
        if self.missions() {
            let book = self.book();
            return (!self.story.standings && book.mission().is_some())
                .then_some(Hit::Mission(story::Action::Level(book.selected)));
        }
        if self.page > 1 || self.welcome() {
            return None;
        }
        #[cfg(feature = "rooms")]
        if let Some(mode) = self.arena_selection() {
            return Some(Hit::Arena(mode));
        }
        (self.selected_index < self.visible.len()).then_some(Hit::Map(self.selected_index))
    }
    /// Where typed letters go. The lobby list has no search of its own.
    pub(super) fn search_field(&mut self) -> Option<Rect> {
        if self.looking {
            return Some(self.layout.search);
        }
        if self.page != 1 {
            self.go(1);
            self.changed();
        }
        Some(self.layout.map_search())
    }
    /// Don't drop standalone players into an empty list of relay lobbies.
    pub(crate) fn start_maps(&mut self) {
        self.go(1);
    }
    fn go(&mut self, page: usize) {
        self.save();
        self.page = page;
        #[cfg(feature = "rooms")]
        {
            self.cup.focus = None;
        }
        if page == ACCOUNT && self.story.public.visiting() {
            self.story.public.back();
        }
        self.story.standings = false;
        self.rider_people = false;
        self.looking = false;
        self.target = None;
        self.drag = None;
        if self.layout.small {
            self.rail = false
        }
        self.restore();
    }
    fn reset_map(&mut self) {
        self.target = None;
        self.route = (0, 0);
        self.roster = self.page == 0;
        self.offset = 0;
        self.route_first = 0;
        self.board_first = 0;
        self.refresh_key(true);
        self.relayout();
    }
    fn select(&mut self, i: usize) {
        let i = i.min(self.visible.len().saturating_sub(1));
        if (self.arena_count() > 0 && self.selected().is_none()) || i != self.selected_index {
            #[cfg(feature = "rooms")]
            {
                self.arena = None;
            }
            self.selected_index = i;
            self.reset_map();
        }
        self.scroll.reveal(i, self.layout.rows);
        self.changed();
    }
    // Keyboard focus crosses the pinned rows and the independently scrolling maps.
    fn focus_row(&self) -> usize {
        #[cfg(feature = "rooms")]
        if let Some(mode) = self.arena_selection() {
            return usize::from(mode == Arena::Bomb);
        }
        self.arena_count() + self.selected_index
    }
    fn focus(&mut self, i: usize) {
        let i = i.min((self.arena_count() + self.visible.len()).saturating_sub(1));
        #[cfg(feature = "rooms")]
        if i < self.arena_count() {
            self.select_arena(Arena::BOTH[i]);
            return;
        }
        self.select(i - self.arena_count());
    }
    fn change_route(&mut self, i: usize) {
        if let Some(&next) = self.routes.get(i) {
            self.route = next;
            self.offset = 0;
            self.refresh_key(false);
            self.keep_route();
            self.changed()
        }
    }
    pub fn thumb(&self) -> Rect {
        let [x, y, w, h] = self.layout.list;
        let n = self.layout.rows;
        let size = (h * n as f32 / self.visible.len().max(n) as f32).clamp(18., h);
        [
            x + w + 2.,
            y + (h - size) * self.scroll.position
                / self.visible.len().saturating_sub(n).max(1) as f32,
            5.,
            size,
        ]
    }
    pub(super) fn hit(&self, at: [f32; 2]) -> Hit {
        let l = &self.layout;
        let has = |r| inside(r, at);
        if has(l.close) {
            return Hit::Close;
        }
        if has(l.toggle) {
            return Hit::Players;
        }
        for i in 0..PAGES.len() {
            if has(part(l.nav, i, PAGES.len())) {
                return Hit::Page(i);
            }
        }
        if self.page == rider::PAGE && !self.drawer() {
            if has(l.lab_toggle()) {
                return Hit::Lab;
            }
            if self.controls.lab {
                for i in 0..rider::SURFACES.len() {
                    if has(l.lab_row(4, i, rider::SURFACES.len())) {
                        return Hit::Surface(i);
                    }
                }
                for i in 0..4 {
                    if has(l.lab_row(0, i, 4)) {
                        return Hit::Gear(i);
                    }
                    if has(l.lab_row(1, i, 4)) {
                        return Hit::Inspect(i);
                    }
                }
                for (i, action) in [Hit::Freeze, Hit::Shutter, Hit::Crash]
                    .into_iter()
                    .enumerate()
                {
                    if has(l.lab_row(2, i, 3)) {
                        return Hit::Pitch(i);
                    }
                    if has(l.lab_row(3, i, 3)) {
                        return action;
                    }
                }
            } else {
                for row in 0..2 {
                    for i in 0..rider::FINISHES.len() {
                        if has(l.swatch(row, i)) {
                            return Hit::Paint(row, i);
                        }
                    }
                }
            }
            for right in [false, true] {
                if has(l.turn(right)) {
                    return Hit::Turn(right);
                }
            }
            for i in 0..rider::STANCES.len() {
                if has(l.stance(i)) {
                    return Hit::Stance(i);
                }
            }
            if has(l.model_switch()) {
                return Hit::Model;
            }
            return Hit::None;
        }
        if self.people_open() && has(l.social) {
            for i in 0..2 {
                if has(part(l.social_tabs, i, 2)) {
                    return Hit::Friends(i == 0);
                }
            }
            if has(l.search) {
                return Hit::Lookup;
            }
            for i in 0..l
                .people_rows
                .min(self.people.len().saturating_sub(self.people_first))
            {
                if has(row(l.people, i, l.people_rows)) {
                    return Hit::Person(i + self.people_first);
                }
            }
            return Hit::None;
        }
        if self.drawer() {
            return Hit::Players;
        }
        #[cfg(feature = "rooms")]
        if self.cup.snapshot.is_some() && matches!(self.page, 0 | tournament::PAGE) {
            for (button, rect) in self.cup_buttons() {
                if has(rect) {
                    return Hit::Cup(button);
                }
            }
            if self.page == tournament::PAGE {
                return Hit::None;
            }
        }
        if self.missions() {
            return self.mission_hit(at);
        }
        #[cfg(all(feature = "rooms", feature = "menu-web"))]
        if self.page == ACCOUNT && self.link_button().is_some_and(has) {
            return Hit::Link(link::Button::Open);
        }
        if self.page == ACCOUNT {
            for (i, page) in [story::STORY, story::EVENTS].into_iter().enumerate() {
                if has(self.progress_panel(i)) {
                    return Hit::Page(page);
                }
            }
            return Hit::None;
        }
        if self.page < 2
            && self.cut_off()
            && has(l.play)
            && (self.page == 0 || self.selected().is_some())
        {
            return Hit::Retry;
        }
        if self.page >= 2 || self.welcome() {
            let action = if self.page >= 2 {
                l.placeholder()[1]
            } else {
                l.play
            };
            return if has(action) { Hit::Back } else { Hit::None };
        }
        if self.page == 1 {
            for i in 0..12 {
                if has(part(l.filters, i, 12)) {
                    return Hit::Tier(i);
                }
            }
            for mode in [Mode::Surf, Mode::Bhop] {
                if has(l.mode(mode)) {
                    return Hit::Mode(mode);
                }
            }
            if has(l.map_search()) {
                return Hit::Search;
            }
            if has(l.installed) {
                return Hit::Installed;
            }
            if self.build_switch().is_some() {
                for next in [false, true] {
                    if has(l.edition(next)) {
                        return Hit::Edition(next);
                    }
                }
            }
        }
        let [x, y, w, h] = l.list;
        if self.visible.len() > l.rows && has([x + w, y, 10., h]) {
            return Hit::Scroll;
        }
        #[cfg(feature = "rooms")]
        if has(l.arenas) {
            for (i, mode) in Arena::BOTH.into_iter().enumerate() {
                if has(row(l.arenas, i, Arena::BOTH.len())) {
                    return Hit::Arena(mode);
                }
            }
        }
        if has(l.list) {
            for i in self.scroll.range(self.visible.len(), l.rows) {
                if has(self.scroll.row(l.list, l.rows, i)) {
                    return Hit::Map(i);
                }
            }
        }
        if has(l.play) && (self.arena_count() > 0 || self.selected().is_some()) {
            return Hit::Load;
        }
        if self.selected().is_none() {
            return Hit::None;
        }
        if has(l.roster) && (self.status == Connection::Online || self.roster) {
            return Hit::Roster;
        }
        if has(l.source) {
            return if self.roster {
                Hit::Roster
            } else {
                Hit::Source
            };
        }
        if !self.roster {
            for i in 0..self.routes_visible() {
                if has(l.route(i, self.routes_visible())) {
                    return Hit::Route(self.route_first + i);
                }
            }
            if let Some(Ok(b)) = self.board() {
                if has(self.page_button(false)) && self.offset > 0 {
                    return Hit::Previous;
                }
                if has(self.page_button(true)) && self.offset + b.rows.len() < b.total {
                    return Hit::Next;
                }
            }
        }
        Hit::None
    }
    pub fn page_button(&self, next: bool) -> Rect {
        let [x, y, w, h] = self.layout.live;
        [x + w - if next { 29. } else { 61. }, y + 2., 29., h - 4.]
    }
    fn wheel(&mut self, rows: f32, at: [f32; 2]) {
        let by = rows.round() as isize;
        let l = &self.layout;
        if self.people_open() && inside(l.social, at) {
            self.people_first = self
                .people_first
                .saturating_add_signed(by)
                .min(self.people.len().saturating_sub(l.people_rows))
        } else if self.drawer() || self.page == rider::PAGE {
            return;
        } else if self.tournament_page() {
            #[cfg(feature = "rooms")]
            self.cup_scroll(by);
        } else if self.missions() {
            self.move_mission(by);
        } else if inside(l.list, at) {
            self.scroll
                .by(rows, self.visible.len().saturating_sub(l.rows));
        } else if !self.roster && inside(l.routes, at) {
            self.route_first = self
                .route_first
                .saturating_add_signed(by)
                .min(self.routes.len().saturating_sub(self.routes_visible()))
        } else if inside(l.board, at) {
            self.board_first = self
                .board_first
                .saturating_add_signed(by)
                .min(self.board_len().saturating_sub(l.board_rows))
        } else {
            return;
        }
        self.hover = self.hit(at);
        self.changed()
    }
    // The saved view belongs to the previous filter. Retain the selected
    // map when possible, but don't leave Enter pointing at an off-screen row.
    fn refilter(&mut self) {
        self.save();
        self.restore();
        self.select(self.selected_index);
    }
    fn text(&mut self, input: &str, clear: bool, erase: bool) {
        if !self.looking && self.page != 1 {
            if erase || clear {
                return;
            }
            self.go(1)
        }
        let q = if self.looking {
            &mut self.lookup
        } else {
            &mut self.query
        };
        if clear {
            q.clear()
        } else if erase {
            q.pop();
        } else {
            q.extend(
                input
                    .bytes()
                    .filter(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                    .take(128 - q.len())
                    .map(|b| b.to_ascii_lowercase() as char),
            );
        }
        if self.looking {
            self.people_first = 0;
            self.filter_players();
            self.changed();
        } else {
            self.refilter()
        }
    }
    fn act(&mut self, hit: Hit, clicks: i32) -> Hit {
        self.looking = hit == Hit::Lookup;
        match hit {
            #[cfg(feature = "rooms")]
            Hit::Cup(button) => {
                if clicks <= 1 {
                    self.cup_act(button);
                }
            }
            Hit::Mission(action) => {
                let result = self.mission_action(action, clicks);
                self.changed();
                return result;
            }
            Hit::Page(page) => self.go(page),
            Hit::Paint(..) | Hit::Model | Hit::Gear(_) => return hit,
            Hit::Lab => {
                self.controls.lab = !self.controls.lab;
                if !self.controls.lab {
                    self.controls.paused = false;
                    self.controls.closed = false;
                    self.controls.pitch = 0;
                }
            }
            Hit::Inspect(i) => self.controls.mode = i,
            Hit::Surface(i) => self.controls.surface = i,
            Hit::Pitch(i) => self.controls.pitch = [-27, 0, 27][i],
            Hit::Freeze => self.controls.paused = !self.controls.paused,
            Hit::Shutter => self.controls.closed = !self.controls.closed,
            Hit::Crash => {
                self.controls.paused = false;
                self.controls.crash = self.controls.crash.wrapping_add(1);
            }
            Hit::Turn(right) => {
                self.yaw = (self.yaw + if right { 30. } else { -30. }).rem_euclid(360.);
            }
            Hit::Stance(i) => self.stance = i,
            Hit::Back => self.go(1),
            Hit::Players => {
                if self.page == rider::PAGE {
                    self.looking = false;
                    self.rider_people = !self.rider_people;
                } else {
                    self.rail = !self.rail;
                    self.relayout()
                }
            }
            Hit::Friends(f) => {
                self.friends = f;
                self.people_first = 0;
                self.filter_players()
            }
            Hit::Person(i) => {
                let p = &self.players[self.people[i]];
                #[cfg(feature = "rooms")]
                if let Some(mode) = Arena::from_key(&p.map) {
                    let name = p.name.clone();
                    let compatible = p.in_arena(mode);
                    if compatible {
                        self.go(0);
                        self.select_arena(mode);
                        self.target = Some(name);
                    } else {
                        self.note = "This player is on a different arena build.".into();
                    }
                    self.changed();
                    return Hit::None;
                }
                if p.on_map() {
                    let (id, name) = (p.map.clone(), p.name.clone());
                    self.go(0);
                    if let Some(i) = self.visible.iter().position(|&j| self.maps[j].id == id) {
                        self.select(i);
                        self.target = Some(name);
                        self.roster = true;
                        self.relayout()
                    }
                }
            }
            #[cfg(feature = "rooms")]
            Hit::Arena(mode) => {
                if self.arena_selection() == Some(mode) && clicks >= 2 {
                    return Hit::Load;
                }
                self.select_arena(mode);
            }
            Hit::Map(i) => {
                if self.selected().is_some() && self.selected_index == i && clicks >= 2 {
                    return Hit::Load;
                }
                self.select(i)
            }
            Hit::Installed => {
                self.installed = !self.installed;
                self.refilter()
            }
            Hit::Mode(mode) => {
                self.mode = mode;
                self.refilter()
            }
            Hit::Tier(i) => {
                self.tier = i;
                self.refilter()
            }
            Hit::Roster => {
                self.roster = !self.roster;
                self.board_first = 0;
                self.relayout()
            }
            Hit::Edition(next) => self.choose_build(next),
            Hit::Source => {
                self.source = (self.source + 1) % 3;
                self.offset = 0;
                self.board_first = 0;
                self.refresh_key(false)
            }
            Hit::Previous | Hit::Next => {
                self.offset =
                    self.offset
                        .saturating_add_signed(if hit == Hit::Next { 50 } else { -50 });
                self.board_first = 0;
                self.refresh_key(false)
            }
            Hit::Route(i) => self.change_route(i),
            Hit::Load | Hit::Close | Hit::Retry => return hit,
            _ => (),
        }
        self.changed();
        Hit::None
    }
    fn input(&mut self, e: &Event, key: &str, mouse: [f32; 2]) -> Hit {
        if (e.kind == 2 || e.kind == 6) && !self.note.is_empty() {
            self.note.clear();
            self.changed()
        }
        match e.kind {
            5..=7 => {
                let at = [e.x, e.y];
                let hit = self.hit(at);
                if self.hover != hit {
                    self.hover = hit;
                    self.changed()
                }
                if e.kind == 6 && e.key == 1 {
                    if hit != Hit::Scroll {
                        return self.act(hit, e.clicks);
                    }
                    let thumb = self.thumb();
                    self.drag = Some(if inside(thumb, at) {
                        at[1] - thumb[1]
                    } else {
                        thumb[3] * 0.5
                    });
                }
                if let Some(d) = self.drag {
                    let l = &self.layout;
                    let f = ((e.y - d - l.list[1]) / (l.list[3] - self.thumb()[3]).max(1.))
                        .clamp(0., 1.);
                    self.scroll
                        .jump(f * self.visible.len().saturating_sub(l.rows) as f32);
                    self.changed();
                    if e.kind == 7 {
                        self.drag = None
                    }
                }
            }
            8 => self.wheel(-3. * e.dy, mouse),
            #[cfg(feature = "rooms")]
            2 | 4 if self.tournament_page() && !self.looking && !self.drawer() => {
                self.cup_key(key, e)
            }
            4 if self.missions() && !self.looking => (),
            2 if self.missions() && !self.looking && !self.drawer() => {
                return self.mission_key(key, e.clicks != 0);
            }
            4 if (!self.drawer() && self.page != rider::PAGE) || self.looking => {
                self.text(&e.name(), false, false)
            }
            2 => match key {
                "escape" if self.drawer() => return self.act(Hit::Players, 0),
                "l" if self.page == rider::PAGE && !self.drawer() && e.clicks == 0 => {
                    return self.act(Hit::Lab, 0);
                }
                "b" | "p" | "k" | "h" | "t"
                    if self.page == rider::PAGE
                        && self.controls.lab
                        && !self.drawer()
                        && e.clicks == 0 =>
                {
                    let action = match key {
                        "b" => Hit::Shutter,
                        "t" => Hit::Surface((self.controls.surface + 1) % rider::SURFACES.len()),
                        "p" => Hit::Freeze,
                        "k" => Hit::Crash,
                        _ => Hit::Inspect((self.controls.mode + 1) % rider::MODES.len()),
                    };
                    return self.act(action, 0);
                }
                "left" | "right" if self.page == rider::PAGE && !self.drawer() => {
                    return self.act(Hit::Turn(key == "right"), 0);
                }
                "space" | "return" | "keypadenter" | "enter"
                    if self.page == rider::PAGE && !self.drawer() =>
                {
                    return self.act(Hit::Stance((self.stance + 1) % rider::STANCES.len()), 0);
                }
                "escape" if self.looking => {
                    self.looking = false;
                    self.changed()
                }
                "escape" if self.page >= 2 => self.go(0),
                "escape" => return Hit::Close,
                "f1" if self.page == 1 && !self.looking && !self.drawer() && e.clicks == 0 => {
                    let mode = match self.mode {
                        Mode::Surf => Mode::Bhop,
                        Mode::Bhop => Mode::Surf,
                    };
                    return self.act(Hit::Mode(mode), 0);
                }
                "tab" if e.clicks == 0 => {
                    if self.page != 1 {
                        self.go(1)
                    }
                    self.classes = (self.classes + if e.ctrl & 2 == 0 { 1 } else { 2 }) % 3;
                    self.refilter()
                }
                "backspace" | "delete" => self.text("", key == "delete" || e.ctrl & 1 != 0, true),
                "v" if e.ctrl & 1 != 0 => self.text(&crate::video::paste(), false, false),
                "return" | "keypadenter" | "enter" if e.clicks == 0 => {
                    if self.looking || self.drawer() {
                        if self.people_first < self.people.len() {
                            return self.act(Hit::Person(self.people_first), 0);
                        }
                    } else if self.cut_off() && self.page < 2 {
                        return Hit::Retry;
                    } else if self.page == ACCOUNT {
                        self.go(story::STORY)
                    } else if self.welcome() || self.page >= 2 {
                        self.go(1)
                    } else {
                        return Hit::Load;
                    }
                }
                "up" | "down" if self.looking || self.drawer() => self.wheel(
                    if key == "up" { -1. } else { 1. },
                    [self.layout.social[0] + 5., self.layout.social[1] + 8.],
                ),
                "up" | "down" | "pageup" | "pagedown" | "home" | "end"
                    if self.page == rider::PAGE => {}
                "up" => self.focus(self.focus_row().saturating_sub(1)),
                "down" => self.focus(self.focus_row() + 1),
                "pageup" => self.focus(self.focus_row().saturating_sub(self.layout.rows)),
                "pagedown" => self.focus(self.focus_row() + self.layout.rows),
                "home" if matches!(self.hover, Hit::Route(_)) => self.change_route(0),
                "end" if matches!(self.hover, Hit::Route(_)) => {
                    self.change_route(self.routes.len() - 1)
                }
                "home" => self.focus(0),
                "end" => self.focus(self.arena_count() + self.visible.len()),
                "left" | "right"
                    if e.ctrl & 1 != 0
                        && !self.drawer()
                        && !self.looking
                        && self.build_switch().is_some() =>
                {
                    return self.act(Hit::Edition(key == "right"), 0);
                }
                "left" | "right" if !self.roster => {
                    let i = self
                        .routes
                        .iter()
                        .position(|&r| r == self.route)
                        .unwrap_or(0);
                    self.change_route(if key == "left" {
                        i.saturating_sub(1)
                    } else {
                        i + 1
                    })
                }
                _ => (),
            },
            _ => (),
        }
        Hit::None
    }
}
// The game ignores `map <current level>` before canonicalising the BSP name.
// A different destination on the same BSP still needs full staging and admission.
fn travel(map: &str, level: &str) -> String {
    if map.eq_ignore_ascii_case(level) {
        format!("map {map}.bsp")
    } else {
        format!("map {map}")
    }
}

impl Console {
    pub fn invited(&self) -> bool {
        #[cfg(feature = "rooms")]
        {
            self.invited
        }
        #[cfg(not(feature = "rooms"))]
        {
            false
        }
    }
    #[cfg(feature = "rooms")]
    pub fn show_browser(&mut self) {
        self.release();
        self.picker.open = true;
        self.picker.revision = self.picker.revision.wrapping_add(1);
    }
    pub fn front_browser(&self) -> Option<&Browser> {
        if self.picker.open
            && !self.bindings.open
            && !self.hud.open
            && !self.visible
            && !self.board.open
        {
            self.browser.as_deref()
        } else {
            None
        }
    }
    #[cfg(feature = "menu-web")]
    pub fn photos_installed(&mut self) {
        self.map_names = None;
        if let Some(browser) = self.browser.as_mut() {
            browser.io.scan = true;
        } else {
            self.refresh_maps();
        }
    }
    pub fn browser_frame(&mut self) {
        if self.front_browser().is_none() {
            #[cfg(feature = "menu-web")]
            if let Some(b) = self.browser.as_mut() {
                b.disarm();
            }
            return;
        }
        let screen = self.screen();
        #[cfg(feature = "menu-web")]
        let invited = self.invited();
        if let Some(b) = self.browser.as_mut() {
            b.resize(screen);
            let now = Instant::now();
            if b.account.open {
                b.service_account(now);
                if b.account.animate(screen, now) {
                    b.changed();
                }
                return;
            }
            if b.page < 2 && b.scroll.advance(now) {
                b.hover = b.hit(self.mouse);
                b.changed();
            }
            b.service(now);
            if (b.missions() || b.page == ACCOUNT) && b.story.own_medals(now) {
                b.changed();
            }
            #[cfg(feature = "menu-web")]
            b.requested_download();
            #[cfg(feature = "menu-web")]
            if b.poll_download(&mut self.map_names) {
                // Resume would leave a repaired timer inactive until the next
                // map change. Re-enter the normal, fully checked level loader.
                if !b.missions()
                    && let Some(map) = b.selected()
                    && b.resume_map(&map.id, &self.level)
                    && !map.timed.is_empty()
                    && b.play_access(invited).is_ok()
                {
                    self.actions.push_back("reload_timer".into());
                    self.picker.open = false;
                    self.release();
                } else {
                    self.browser_action(Hit::Load);
                }
            }
        }
    }
    #[cfg(feature = "rooms")]
    fn retry_directory(&mut self) {
        let b = self.browser.as_mut().unwrap();
        if b.status == Connection::Disconnected {
            self.room_actions.push_back(crate::social::Action::Join);
            b.status = Connection::Connecting;
            b.note.clear();
            b.changed();
        }
    }
    pub(super) fn browser_event(&mut self, e: &Event, key: &str) {
        #[cfg(feature = "rooms")]
        if self.greeting_input(e, key) {
            self.picker.revision = self.picker.revision.wrapping_add(1);
            return;
        }
        #[cfg(all(feature = "rooms", feature = "menu-web"))]
        if self.link_input(e, key) {
            self.picker.revision = self.picker.revision.wrapping_add(1);
            return;
        }
        if self.account_input(e, key) {
            self.picker.revision = self.picker.revision.wrapping_add(1);
            return;
        }
        let screen = self.screen();
        #[cfg(feature = "menu-web")]
        if matches!(e.kind, 2 | 4 | 6 | 8) {
            let b = self.browser.as_mut().unwrap();
            b.requested = None;
            if e.kind == 2 && key == "f8" && b.cancel_download() {
                return;
            }
        }
        if (e.kind == 2 || e.kind == 6) && self.picker.error.take().is_some() {
            self.picker.revision = self.picker.revision.wrapping_add(1);
        }
        if e.kind == 2 && e.clicks == 0 {
            match key {
                "f2" => return self.open_bindings(),
                "f3" => return self.toggle_hud(),
                "f4" => {
                    self.browser.as_mut().unwrap().go(rider::PAGE);
                    return;
                }
                #[cfg(feature = "rooms")]
                "f6" if self.invited => {
                    self.retry_directory();
                    return;
                }
                "f10" => return self.actions.push_back("quit".into()),
                "f5" => {
                    let b = self.browser.as_mut().unwrap();
                    #[cfg(feature = "menu-web")]
                    b.disarm();
                    b.io.refresh(b.web);
                    b.story.refresh();
                    b.changed();
                    self.map_names = None;
                    return;
                }
                _ => (),
            }
        }
        if (5..=7).contains(&e.kind) {
            self.mouse = [e.x, e.y]
        }
        #[cfg(feature = "menu-web")]
        let invited = self.invited();
        let b = self.browser.as_mut().unwrap();
        b.resize(screen);
        let hit = b.input(e, key, self.mouse);
        #[cfg(feature = "menu-web")]
        {
            b.check_intent();
            if hit == Hit::Load && b.request_download(e.kind == 6 && e.clicks == 1, invited) {
                return;
            }
        }
        self.browser_action(hit);
    }
    pub(super) fn browser_action(&mut self, hit: Hit) {
        let invited = self.invited();
        let b = self.browser.as_mut().unwrap();
        match hit {
            action @ (Hit::Paint(..) | Hit::Model | Hit::Gear(_)) => {
                let (key, value) = match action {
                    Hit::Gear(i) => ("rider_gear", i as u32),
                    Hit::Paint(row, i) => (rider::VARS[row], rider::FINISHES[i].1),
                    _ => ("rider_model", (!self.on("rider_model")) as u32),
                };
                if let Err(error) = self.set(key, &value.to_string(), true) {
                    self.picker.error = Some(error.to_string());
                    self.browser.as_mut().unwrap().changed();
                }
            }
            Hit::Mission(story::Action::Clear) => {
                if let Err(e) = self.set("wos_profile", "", true) {
                    self.picker.error = Some(e.to_string());
                    self.browser.as_mut().unwrap().changed();
                }
            }
            Hit::Load if b.missions() => {
                let (map, timed) = match b.mission_map(invited) {
                    Ok(m) => (m.name.clone(), !m.timed.is_empty()),
                    Err(reason) => {
                        b.note = reason.into();
                        b.changed();
                        return;
                    }
                };
                let track = b.book().mission().unwrap().track;
                if b.resume_map(&map, &self.level) {
                    self.actions.push_back(if !timed {
                        "restart".into()
                    } else {
                        story::start(track)
                    });
                } else {
                    b.story.pending = timed.then(|| (map.clone(), track));
                    self.actions.push_back(travel(&map, &self.level));
                }
                b.start_map = None;
                self.picker.open = false;
                self.release();
            }
            #[cfg(feature = "rooms")]
            Hit::Retry if self.invited => self.retry_directory(),
            Hit::Close if b.stranded() && !self.picker.launch => {
                b.note =
                    "Waiting for the arena. F6 reconnects. Maps, Story and Events work without it."
                        .into();
                b.changed();
            }
            Hit::Close => self.toggle_picker(),
            #[cfg(feature = "rooms")]
            Hit::Load if b.arena_selection().is_some() => {
                let mode = b.arena_selection().unwrap();
                let action = b.arena_action(mode);
                if let Err(reason) = b.play_access(invited) {
                    b.note = reason.into();
                } else if action == arena::Action::Resume {
                    self.toggle_picker();
                    return;
                } else if action != arena::Action::Join {
                    b.note = action.reason().into();
                } else {
                    let target = b.target.as_ref().and_then(|name| {
                        b.arena_players(mode)
                            .find(|p| &p.name == name)
                            .map(|p| Join::Player(p.name.clone(), p.build))
                    });
                    if b.target.is_some() && target.is_none() {
                        b.note = "Player moved. Select their current lobby.".into();
                        b.target = None;
                    } else {
                        self.actions
                            .push_back(travel(surf_rooms::arena::MAP, &self.level));
                        b.arena_join = Some(mode);
                        b.pending_join = target;
                        b.start_map = None;
                        self.picker.open = false;
                        self.release();
                        return;
                    }
                }
                b.changed();
            }
            Hit::Load => {
                let Some(m) = b.selected() else { return };
                let target = b
                    .target
                    .as_ref()
                    .and_then(|name| b.playing(m).find(|p| &p.name == name));
                if !m.installed {
                    b.note = "Not installed. Add the trusted BSP to maps/ and press F5.".into()
                } else if let Err(reason) = b.play_access(invited) {
                    b.note = reason.into()
                } else if b.target.is_some() && target.is_none() {
                    b.note = "Player moved. Select their current lobby.".into();
                    b.target = None;
                } else if target.is_some_and(|p| b.incompatible(&self.level, p)) {
                    b.note = "Different BSP version. Install the same trusted map as that player."
                        .into();
                } else if b.resume_map(&m.name, &self.level) {
                    self.toggle_picker();
                    return;
                } else {
                    self.actions.push_back(travel(&m.name, &self.level));
                    #[cfg(feature = "rooms")]
                    {
                        b.pending_join = target
                            .map(|p| Join::Player(p.name.clone(), p.build))
                            .or_else(|| {
                                (b.page == 0 && b.playing(m).next().is_some())
                                    .then_some(Join::Occupied)
                            });
                        b.arena_join = None;
                    }
                    b.start_map = None;
                    self.picker.open = false;
                    self.release();
                    return;
                }
                b.changed();
            }
            _ => (),
        }
    }
}

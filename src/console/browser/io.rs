// SPDX-License-Identifier: GPL-2.0-or-later
//! Two independent workers, one in-flight command each. The render thread
//! never queues work behind a stale selection. No GPU state leaves the thread.
#[cfg(feature = "menu-web")]
mod cache;
use super::{
    Browser, Rank, Route,
    catalogue::{self, Map, Tile},
};
use crate::console::board::Board;
use std::{
    collections::VecDeque,
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Key {
    pub map: String,
    pub source: usize,
    pub route: Route,
    pub offset: usize,
}
pub struct Page {
    pub rows: Vec<Rank>,
    pub routes: Vec<Route>,
    pub total: usize,
    pub leader: Option<u64>,
}
type Answer = Result<Page, String>;

impl Key {
    fn ranked(&self, id: &str, leg: (usize, usize)) -> bool {
        self.source == 0
            && self.offset == 0
            && self.map == id
            && (usize::from(self.route.0), usize::from(self.route.1)) == leg
    }
}

#[cfg_attr(not(feature = "menu-web"), allow(dead_code))]
enum Command {
    Scan(Option<Vec<u8>>),
    #[cfg(feature = "menu-web")]
    Cache(Vec<cache::Item>),
    #[cfg(feature = "menu-web")]
    Ladder(super::story::Request),
    #[cfg(feature = "menu-web")]
    Placement(super::story::Placement),
    Tiles(Vec<Tile>),
    #[cfg(feature = "menu-web")]
    Catalogue,
    #[cfg(feature = "menu-web")]
    ArtIndex,
    Board(Key),
    Avatar(String),
    Photo(String),
}
#[cfg_attr(not(feature = "menu-web"), allow(dead_code))]
enum Reply {
    Scan(Result<Vec<Map>, String>, bool),
    #[cfg(feature = "menu-web")]
    Cache(Vec<cache::Hit>),
    #[cfg(feature = "menu-web")]
    Ladder(
        super::story::Request,
        Result<super::story::Snapshot, String>,
    ),
    Tiles(Vec<(Tile, Option<Vec<u8>>)>),
    #[cfg(feature = "menu-web")]
    Catalogue(Result<Vec<u8>, String>),
    #[cfg(feature = "menu-web")]
    ArtIndex(Result<std::collections::BTreeMap<String, String>, String>),
    #[cfg(feature = "menu-web")]
    Placement(
        super::story::Placement,
        Result<crate::menu_web::Board, String>,
    ),
    Board(Key, Answer),
    Avatar(String, Result<Vec<u8>, String>),
    Photo(String, Result<(u32, u32, Vec<u8>), String>),
}
#[cfg(feature = "menu-web")]
impl From<crate::menu_web::Board> for Page {
    fn from(b: crate::menu_web::Board) -> Self {
        Self {
            rows: b
                .rows
                .into_iter()
                .map(|r| Rank {
                    recording: r.recording,
                    ..Rank::new(r.rank, r.ms, &r.name, r.avatar)
                })
                .collect(),
            routes: b.routes,
            total: b.total,
            leader: b.leader,
        }
    }
}
#[cfg(feature = "menu-web")]
fn fetch(cmd: Command) -> Reply {
    use crate::menu_web as web;
    match cmd {
        Command::Catalogue => Reply::Catalogue(web::catalogue()),
        Command::ArtIndex => Reply::ArtIndex(web::photo_index()),
        Command::Ladder(req) => {
            let snapshot = web::story::fetch(&req);
            Reply::Ladder(req, snapshot)
        }
        Command::Placement(key) => {
            let answer = web::placement(&key.map, key.track, &key.who);
            Reply::Placement(key, answer)
        }
        Command::Board(key) => {
            let result = web::board(&key.map, key.route.0, key.route.1, key.source, key.offset)
                .map(Page::from);
            Reply::Board(key, result)
        }
        Command::Avatar(id) => {
            let reply = web::avatar(&id);
            Reply::Avatar(id, reply)
        }
        Command::Photo(id) => {
            let reply = web::photo(&id);
            Reply::Photo(id, reply)
        }
        _ => unreachable!(),
    }
}
fn retry(text: &str) -> Option<Duration> {
    let tail = text.strip_prefix("HTTP 429")?;
    let seconds = tail
        .strip_prefix(" Retry-After: ")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(60);
    Some(Duration::from_secs(seconds.clamp(60, 86400)))
}
struct Worker {
    tx: SyncSender<Command>,
    rx: Receiver<Reply>,
    busy: bool,
}
impl Worker {
    fn start(web: bool, _cache: bool) -> Option<Self> {
        let (tx, input) = mpsc::sync_channel(1);
        let (output, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name(if web { "menu-https" } else { "menu-assets" }.into())
            .spawn(move || {
                let mut atlas = catalogue::Atlas::default();
                let mut online = None;
                while let Ok(job) = input.recv() {
                    let done = match job {
                        Command::Scan(data) => {
                            if data.is_some() {
                                online = data
                            }
                            atlas = catalogue::Atlas::default();
                            Reply::Scan(catalogue::load(online.as_deref()), online.is_some())
                        }
                        #[cfg(feature = "menu-web")]
                        Command::Cache(items) => Reply::Cache(cache::read(items)),
                        Command::Tiles(mut ids) => {
                            ids.sort_unstable();
                            Reply::Tiles(ids.into_iter().map(|t| (t, atlas.tile(t))).collect())
                        }
                        #[cfg(feature = "menu-web")]
                        cmd => {
                            let reply = fetch(cmd);
                            if _cache {
                                cache::save(&reply);
                            }
                            reply
                        }
                        #[cfg(not(feature = "menu-web"))]
                        _ => break,
                    };
                    if output.send(done).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            tx,
            rx,
            busy: false,
        })
    }
    fn send(&mut self, cmd: Command) {
        if !self.busy {
            self.busy = self.tx.try_send(cmd).is_ok()
        }
    }
    fn poll(&mut self) -> Option<Reply> {
        if !self.busy {
            return None;
        }
        let r = self.rx.try_recv().ok()?;
        self.busy = false;
        Some(r)
    }
}

// GPU layers never move while referenced by a cached draw. On eviction the
// corresponding quad list must be rebuilt in the same frame as the upload.
unsafe extern "C" {
    fn gpu_menu_image(slot: i32, w: i32, h: i32, data: *const u8, len: u32) -> i32;
}
fn upload(slot: usize, w: u32, h: u32, data: &[u8]) -> bool {
    if cfg!(test) {
        return false;
    }
    // SAFETY: GPU copies this slice before returning; uploads run before drawing.
    unsafe {
        gpu_menu_image(
            slot as i32,
            w as i32,
            h as i32,
            data.as_ptr(),
            data.len() as u32,
        ) != 0
    }
}
struct Pool<T> {
    slots: Vec<(T, bool)>,
    hand: usize,
}
impl<T: PartialEq> Pool<T> {
    fn new() -> Self {
        Self {
            slots: Vec::with_capacity(128),
            hand: 0,
        }
    }
    fn contains(&self, id: &T) -> bool {
        self.slots.iter().any(|(v, _)| v == id)
    }
    fn find(&self, id: &T) -> Option<usize> {
        self.slots.iter().position(|(v, ok)| *ok && v == id)
    }
    fn put(&mut self, id: T, pixels: Option<Vec<u8>>, base: usize, w: u32, h: u32) {
        let i = self.hand;
        let valid = pixels.is_some_and(|bytes| upload(base + i, w, h, &bytes));
        if i == self.slots.len() {
            self.slots.push((id, valid))
        } else {
            self.slots[i] = (id, valid)
        }
        // Reserve slot 255 for the local Steam picture, even across F5.
        self.hand = (i + 1) % if base == 128 { 127 } else { 128 };
    }
}

#[cfg(test)]
mod background_tests;

struct Photo {
    id: String,
    aspect: f32,
    ready: Instant,
}

#[derive(Clone, Copy)]
enum Playing<'a> {
    Board {
        board: &'a Board,
        leg: (usize, usize),
    },
    /// A match: who is in it.
    #[cfg(feature = "rooms")]
    Riders,
}

pub(super) struct Assets {
    cache: bool,
    #[cfg(feature = "menu-web")]
    missed: std::collections::HashSet<cache::Item>,
    #[cfg(feature = "menu-web")]
    reading_cache: bool,
    #[cfg(feature = "menu-web")]
    bypass_cache: bool,
    disk: Option<Worker>,
    net: Option<Worker>,
    pub scan: bool,
    catalogue: Option<Vec<u8>>,
    pub loaded: bool,
    tiles: Pool<Tile>,
    avatars: Pool<String>,
    local_portrait: Option<String>,
    photo: Option<Photo>,
    failed_photo: Option<String>,
    photo_target: Option<String>,
    #[cfg(feature = "menu-web")]
    online_art: Option<std::collections::BTreeMap<String, String>>,
    pages: VecDeque<(Key, Instant, Answer)>,
    next_web: Instant,
    budget_at: Instant,
    prefer_portrait: bool,
    loaded_catalogue: bool,
    #[cfg(feature = "menu-web")]
    pub remote_ready: bool,
    pub settle: Instant,
    pub dirty: bool,
}
impl Assets {
    pub fn new(web: bool) -> Self {
        let now = Instant::now();
        Self {
            cache: false,
            #[cfg(feature = "menu-web")]
            missed: Default::default(),
            #[cfg(feature = "menu-web")]
            reading_cache: false,
            #[cfg(feature = "menu-web")]
            bypass_cache: false,
            disk: None,
            net: None,
            scan: true,
            catalogue: None,
            loaded: false,
            tiles: Pool::new(),
            avatars: Pool::new(),
            local_portrait: None,
            photo: None,
            failed_photo: None,
            photo_target: None,
            #[cfg(feature = "menu-web")]
            online_art: None,
            pages: VecDeque::new(),
            next_web: now,
            budget_at: now,
            prefer_portrait: true,
            loaded_catalogue: !web,
            #[cfg(feature = "menu-web")]
            remote_ready: false,
            settle: now,
            dirty: true,
        }
    }
    // The reverse proxy shares a 120/minute bucket (burst 30) across reads.
    // Spend at most 18 credits up front, then replenish below the sustained
    // limit. Keep one HTTPS request in flight; never queue a stale viewport.
    fn sent(&mut self, now: Instant) {
        const STEP: Duration = Duration::from_millis(700);
        self.budget_at = self.budget_at.max(now) + STEP;
        self.next_web = self
            .budget_at
            .checked_sub(STEP * 17)
            .unwrap_or(now)
            .max(now + Duration::from_millis(45));
    }
    pub fn page(&self, key: &Key) -> Option<&Answer> {
        self.pages
            .iter()
            .find(|(k, _, _)| k == key)
            .map(|(_, _, a)| a)
    }
    pub fn tile(&self, t: Tile) -> Option<usize> {
        self.tiles.find(&t)
    }
    pub fn avatar(&self, handle: &String) -> Option<usize> {
        if self.local_portrait.as_ref() == Some(handle) {
            Some(255)
        } else {
            self.avatars.find(handle).map(|i| 128 + i)
        }
    }
    fn has_portrait(&self, id: &String) -> bool {
        self.local_portrait.as_ref() == Some(id) || self.avatars.contains(id)
    }
    pub fn photo(&self, uuid: &str, now: Instant) -> Option<(f32, f32)> {
        let image = self.photo.as_ref().filter(|p| p.id == uuid)?;
        let elapsed = now.saturating_duration_since(image.ready).as_secs_f32();
        let t = (elapsed / 0.32).min(1.);
        Some((t * t * (3. - 2. * t), image.aspect))
    }
    pub fn refresh(&mut self, web: bool) {
        self.scan = true;
        self.loaded_catalogue = !web;
        self.pages.clear();
        self.photo = None;
        self.failed_photo = None;
        #[cfg(feature = "menu-web")]
        {
            self.online_art = None;
            // Explicit refresh must not immediately restore the old previews.
            self.bypass_cache = true;
        }
        self.avatars = Pool::new();
        self.dirty = true;
    }
}
impl Browser {
    pub(crate) fn enable_menu_cache(&mut self, enabled: bool) {
        self.io.cache = self.web && enabled;
    }
    fn nearby_maps(&self) -> impl Iterator<Item = &Map> {
        self.scroll
            .nearby(self.visible.len(), self.layout.rows)
            .map(|i| &self.maps[self.visible[i]])
    }
    fn mission_key_for_times(&self) -> Option<Key> {
        let mission = self.book().mission()?;
        if !self.web || !self.missions() || !mission.timed || !self.course_map(mission)?.public {
            return None;
        }
        Some(Key {
            map: mission.map.clone(),
            source: 0,
            route: (mission.track.try_into().ok()?, 0),
            offset: 0,
        })
    }
    pub fn mission_times(&self) -> Option<&Answer> {
        self.io.page(&self.mission_key_for_times()?)
    }
    #[cfg(test)]
    pub(super) fn fixture_times(&mut self) {
        let key = self.mission_key_for_times().unwrap();
        self.io.pages.push_back((
            key,
            Instant::now(),
            Ok(Page {
                rows: ["Piper", "Coast", "Tern"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| Rank::new(i as u32 + 1, 32459 + i as u64 * 204, name, None))
                    .collect(),
                routes: vec![],
                total: 3,
                leader: Some(32459),
            }),
        ));
    }
    // Ordinary unit tests intentionally disable uploads. Only the ignored
    // Vulkan screenshot fixture has a live Video on this thread.
    #[cfg(all(test, feature = "rooms"))]
    pub(super) fn fixture_portrait(&mut self, id: String, image: &[u8]) {
        assert_eq!(image.len(), 64 * 64 * 4);
        // SAFETY: gpu_menu_image copies the exact RGBA slice before returning.
        assert_ne!(
            unsafe { gpu_menu_image(255, 64, 64, image.as_ptr(), image.len() as u32) },
            0
        );
        self.io.local_portrait = Some(id);
    }
    #[cfg(feature = "rooms")]
    pub(crate) fn link_portrait(&mut self, id: String, pixels: Option<Vec<u8>>) {
        if pixels.is_some_and(|p| upload(255, 64, 64, &p)) {
            self.io.local_portrait = Some(id.clone());
        } else if self.io.local_portrait.as_ref() != Some(&id) {
            self.io.local_portrait = None;
        }
        self.room_handle = Some(id);
        self.changed();
    }
    pub(super) fn service_account(&mut self, now: Instant) {
        if self.web {
            self.service_inner(now, None);
        }
    }
    pub(super) fn service(&mut self, now: Instant) {
        self.mission_clock(now);
        if self.web && self.photo_id() != self.io.photo_target.as_deref() {
            self.io.photo_target = self.photo_id().map(str::to_owned);
            self.io.settle = now + Duration::from_millis(155);
        }
        self.service_inner(now, None);
    }

    pub(in crate::console) fn ranked_map(&self, id: &str) -> Option<&Map> {
        #[cfg(feature = "rooms")]
        if self.arena_current.is_some() {
            return None;
        }
        if !cfg!(feature = "menu-web") || !self.web {
            return None;
        }
        let i = self.maps.binary_search_by(|m| m.id.as_str().cmp(id)).ok()?;
        self.maps.get(i).filter(|m| m.public)
    }

    pub(in crate::console) fn ranked_page(
        &self,
        id: &str,
        leg: (usize, usize),
    ) -> Option<(Instant, &Answer)> {
        #[cfg(feature = "rooms")]
        if self.arena_current.is_some() {
            return None;
        }
        self.io
            .pages
            .iter()
            .find(|(k, _, _)| k.ranked(id, leg))
            .map(|(_, at, answer)| (*at, answer))
    }

    /// In play, share the browser's worker, cache, catalogue and rate limit,
    /// but never schedule jobs for the menu's hidden selection or artwork.
    pub(in crate::console) fn service_board(
        &mut self,
        now: Instant,
        board: &Board,
        leg: (usize, usize),
        refresh: bool,
    ) {
        let id = &board.map_id;
        if !cfg!(feature = "menu-web") || !self.web || id.is_empty() {
            return;
        }
        if refresh {
            self.io.pages.retain(|(k, _, _)| !k.ranked(id, leg));
        }
        self.service_inner(now, Some(Playing::Board { board, leg }));
    }

    /// In a match: the pictures of everybody in it (ui/combat.rs).
    #[cfg(feature = "rooms")]
    pub(crate) fn service_riders<'a>(
        &mut self,
        now: Instant,
        names: impl Iterator<Item = &'a str> + Clone,
    ) {
        if !self.web {
            return;
        }
        if !names.clone().eq(self.riders.iter().map(String::as_str)) {
            self.riders = names.map(str::to_owned).collect();
        }
        self.service_inner(now, Some(Playing::Riders));
    }

    fn play_job(&self, playing: Playing) -> Option<Command> {
        let (board, leg) = match playing {
            Playing::Board { board, leg } => (board, leg),
            #[cfg(feature = "rooms")]
            Playing::Riders => {
                let mut faces = self.riders.iter().filter_map(|n| self.room_avatar(n));
                let id = faces.find(|id| !self.io.has_portrait(id))?;
                return Some(Command::Avatar(id.clone()));
            }
        };
        let map = self.ranked_map(&board.map_id)?;
        let request = |(track, stage): (usize, usize)| {
            Command::Board(Key {
                map: map.id.clone(),
                source: 0,
                route: (track as u16, stage as u16),
                offset: 0,
            })
        };
        let missing = |(t, s)| t <= 63 && s <= 63 && self.ranked_page(&map.id, (t, s)).is_none();
        if missing(leg) {
            return Some(request(leg));
        }
        let portrait = || {
            if !board.ranked() {
                return None;
            }
            let page = self.ranked_page(&map.id, leg)?.1.as_ref().ok()?;
            // Have the podium ready on the first Tab press, then only the
            // visible rows. Never fetch an entire field of portraits.
            let (first, count) = if board.open {
                (board.list.first, board.list.rows)
            } else {
                (0, 3)
            };
            page.rows
                .iter()
                .skip(first)
                .take(count)
                .filter_map(|row| row.avatar.as_ref())
                .find(|id| !self.io.has_portrait(id))
                .map(|id| Command::Avatar(id.clone()))
        };
        let stage = || {
            board
                .legs
                .iter()
                .find(|r| r.ranked_best.is_none() && missing(r.leg))
                .map(|r| request(r.leg))
        };
        if board.open && self.io.prefer_portrait {
            portrait().or_else(stage)
        } else {
            stage().or_else(portrait)
        }
    }

    fn service_inner(&mut self, now: Instant, playing: Option<Playing>) {
        if self.io.disk.is_none() {
            self.io.disk = Worker::start(false, false);
            if self.io.disk.is_none() {
                self.note = "Could not start map worker".into();
                return;
            }
        }
        let online = self.web
            || (self.story.allow_public && (self.page == super::ACCOUNT || self.missions()));
        if online && self.io.net.is_none() {
            self.io.net = Worker::start(true, self.io.cache)
        }
        let replies = [
            self.io.disk.as_mut().and_then(Worker::poll),
            self.io.net.as_mut().and_then(Worker::poll),
        ];
        for reply in replies.into_iter().flatten() {
            let backoff = match &reply {
                #[cfg(feature = "menu-web")]
                Reply::Catalogue(Err(e))
                | Reply::Ladder(_, Err(e))
                | Reply::ArtIndex(Err(e))
                | Reply::Placement(_, Err(e)) => retry(e),
                Reply::Board(_, Err(e)) | Reply::Avatar(_, Err(e)) | Reply::Photo(_, Err(e)) => {
                    retry(e)
                }
                _ => None,
            };
            // A viewer lookup already contains the public route rows. Keep
            // only its personal result behind the profile generation check.
            #[cfg(feature = "menu-web")]
            let reply = match reply {
                Reply::Placement(req, answer) => {
                    let key = Key {
                        map: req.map.clone(),
                        source: 0,
                        route: (req.track, 0),
                        offset: 0,
                    };
                    if backoff.is_none() {
                        self.story.public.placed(
                            req,
                            answer.as_ref().map(|b| b.placement).map_err(Clone::clone),
                        );
                    }
                    Reply::Board(key, answer.map(Page::from))
                }
                other => other,
            };
            match reply {
                #[cfg(feature = "menu-web")]
                Reply::Cache(hits) => {
                    self.io.reading_cache = false;
                    if !self.io.bypass_cache {
                        self.apply_cache(hits);
                    }
                }
                #[cfg(feature = "menu-web")]
                Reply::ArtIndex(result) => {
                    if backoff.is_none() {
                        self.io.online_art = Some(result.unwrap_or_default());
                    }
                }
                #[cfg(feature = "menu-web")]
                Reply::Placement(..) => unreachable!(),
                #[cfg(feature = "menu-web")]
                Reply::Ladder(req, result) => {
                    self.story.public.accept(req, result, now, self.layout.rows);
                    self.keep_mission();
                }
                Reply::Scan(result, _online) => {
                    #[cfg(feature = "menu-web")]
                    {
                        self.scanned_download(result.is_ok());
                        if _online && !self.io.scan {
                            self.io.remote_ready = result.is_ok();
                            if result.is_err() {
                                self.requested = None;
                            }
                        }
                    }
                    self.io.loaded = true;
                    match result {
                        Ok(maps) => {
                            self.io.tiles = Pool::new();
                            #[cfg(feature = "menu-web")]
                            self.io.missed.clear();
                            self.replace_maps(maps)
                        }
                        Err(e) => self.note = e,
                    }
                }
                Reply::Tiles(data) => {
                    for (id, bytes) in data {
                        self.io.tiles.put(id, bytes, 0, 160, 96)
                    }
                }
                #[cfg(feature = "menu-web")]
                Reply::Catalogue(result) => match result {
                    Ok(bytes) => {
                        self.io.catalogue = Some(bytes);
                        self.io.scan = true
                    }
                    Err(_) => {
                        self.requested = None;
                        self.note = "Using local catalogue: directory unavailable".into();
                    }
                },
                Reply::Board(k, answer) => {
                    if self.key.as_ref() == Some(&k)
                        && let Ok(page) = &answer
                    {
                        self.merge_routes(&page.routes)
                    }
                    if k.offset == 0
                        && k.route == (0, 0)
                        && let Ok(i) = self.maps.binary_search_by(|m| m.id.cmp(&k.map))
                        && self.maps[i].public
                    {
                        self.maps[i].podium_checked[k.source] = backoff.is_none();
                        if let Ok(page) = &answer {
                            self.maps[i].podium[k.source] =
                                page.rows.iter().take(3).cloned().collect();
                        }
                    }
                    self.io.pages.retain(|(key, _, _)| *key != k);
                    if self.io.pages.len() >= 24 {
                        // Keep the inspected page even on maps with dozens of stages.
                        let pinned = self.io.pages.front().is_some_and(|(key, _, _)| {
                            playing.map_or_else(
                                || self.key.as_ref() == Some(key),
                                |p| match p {
                                    Playing::Board { board, leg } => key.ranked(&board.map_id, leg),
                                    #[cfg(feature = "rooms")]
                                    Playing::Riders => false,
                                },
                            )
                        });
                        self.io.pages.remove(usize::from(pinned));
                    }
                    self.io.pages.push_back((k, now, answer));
                    if !self.roster && self.board().is_some() {
                        self.board_first = self
                            .board_first
                            .min(self.board_len().saturating_sub(self.layout.board_rows));
                    }
                }
                Reply::Avatar(id, result) => {
                    if backoff.is_none() {
                        #[cfg(feature = "menu-web")]
                        if result.is_ok() {
                            self.io.missed.remove(&cache::Item::Avatar(id.clone()));
                        }
                        self.io.avatars.put(id, result.ok(), 128, 64, 64)
                    }
                }
                Reply::Photo(id, result) => {
                    if backoff.is_none() && self.photo_id() == Some(&id) {
                        match result {
                            Ok((w, h, bytes)) if upload(256, w, h, &bytes) => {
                                self.io.photo = Some(Photo {
                                    id,
                                    aspect: w as f32 / h as f32,
                                    ready: Instant::now(),
                                });
                            }
                            _ => self.io.failed_photo = Some(id),
                        }
                    }
                }
            }
            if let Some(delay) = backoff {
                self.io.next_web = now + delay;
            }
            self.changed();
        }
        if self.account.open {
            if online
                && now >= self.io.next_web
                && let Some(id) = self.account.linked.as_ref().or(self.room_handle.as_ref())
                && !self.io.has_portrait(id)
                && let Some(net) = self.io.net.as_mut().filter(|w| !w.busy)
            {
                net.send(Command::Avatar(id.clone()));
                self.io.sent(now);
            }
            return;
        }
        if self.io.scan
            && let Some(disk) = self.io.disk.as_mut().filter(|d| !d.busy)
        {
            disk.send(Command::Scan(self.io.catalogue.take()));
            self.io.scan = false;
        }
        #[cfg(feature = "menu-web")]
        if playing.is_none()
            && self.io.dirty
            && self.io.cache
            && !self.io.bypass_cache
            && self.io.disk.as_ref().is_some_and(|w| !w.busy)
        {
            let items = self.cache_items();
            if !items.is_empty() {
                // Selected full boards can load in parallel with preview batches.
                self.io.missed.extend(items.iter().cloned());
                self.io.reading_cache = true;
                self.io.disk.as_mut().unwrap().send(Command::Cache(items));
            }
        }
        if playing.is_none() && self.io.dirty && self.io.disk.as_ref().is_some_and(|w| !w.busy) {
            let mut tiles = Vec::new();
            let missions = self
                .book()
                .current()
                .into_iter()
                .flat_map(|c| &c.levels)
                .skip(self.book().first)
                .take(self.layout.rows)
                .filter(|_| self.missions())
                .filter_map(|m| self.course_map(m));
            #[cfg(feature = "rooms")]
            if self.page == super::tournament::PAGE
                && let Some(m) = self.cup.room()
            {
                for map in self.cup.settings(m).2 {
                    if let Some(tile) = self.cup_map(&map.id).and_then(|map| map.tile)
                        && !self.io.tiles.contains(&tile)
                        && !tiles.contains(&tile)
                    {
                        tiles.push(tile);
                    }
                }
            }
            for tile in self
                .background()
                .into_iter()
                .chain(missions)
                .chain(self.visible_maps().filter(|_| self.page < 2))
                .filter_map(|m| m.tile)
            {
                if !self.io.tiles.contains(&tile) && !tiles.contains(&tile) {
                    tiles.push(tile);
                    if tiles.len() >= 24 {
                        break;
                    }
                }
            }
            if !tiles.is_empty() {
                self.io.disk.as_mut().unwrap().send(Command::Tiles(tiles))
            }
            self.io.dirty = false;
        }
        if !online || now < self.io.next_web || self.io.net.as_ref().is_none_or(|w| w.busy) {
            return;
        }
        self.io.next_web = now + Duration::from_millis(50);
        #[cfg(feature = "menu-web")]
        if self.web && !self.io.loaded_catalogue {
            self.io.loaded_catalogue = true;
            self.io.net.as_mut().unwrap().send(Command::Catalogue);
            self.io.sent(now);
            return;
        }
        let job = if let Some(p) = playing {
            self.play_job(p)
        } else if now >= self.io.settle {
            self.web_job(now)
        } else {
            None
        };
        if let Some(job) = job {
            #[cfg(feature = "menu-web")]
            if self.io.reading_cache
                && playing.is_none()
                && match &job {
                    Command::Avatar(_) => true,
                    Command::Board(k) => self.page == 1 && self.key.as_ref() != Some(k),
                    _ => false,
                }
            {
                return;
            }
            self.io.prefer_portrait = !matches!(job, Command::Avatar(_));
            self.io.net.as_mut().unwrap().send(job);
            self.io.sent(now);
        }
    }
    pub(super) fn photo_id(&self) -> Option<&str> {
        let m = self.background().filter(|m| m.public)?;
        #[cfg(feature = "menu-web")]
        if m.photo.is_none()
            && let Some(index) = &self.io.online_art
        {
            return index
                .get(&m.id)
                .or_else(|| m.art_parent().and_then(|id| index.get(id)))
                .map(String::as_str);
        }
        m.photo.as_deref()
    }
    fn photo_job(&self) -> Option<Command> {
        #[cfg(feature = "menu-web")]
        if self.io.online_art.is_none()
            && self
                .background()
                .is_some_and(|m| m.public && m.photo.is_none() && m.tile.is_none())
        {
            return Some(Command::ArtIndex);
        }
        let uuid = self.photo_id()?;
        if self.io.photo.as_ref().is_some_and(|p| p.id == uuid)
            || self.io.failed_photo.as_deref() == Some(uuid)
        {
            return None;
        }
        Some(Command::Photo(uuid.to_owned()))
    }
    fn web_job(&self, now: Instant) -> Option<Command> {
        if self.page >= 2 {
            #[cfg(feature = "menu-web")]
            if self.page == super::ACCOUNT
                && !self.story.public.profile.is_empty()
                && let Some(req) = (0..2).find_map(|i| self.story.public.request(i, now))
            {
                return Some(Command::Ladder(req));
            }
            #[cfg(feature = "menu-web")]
            if self.missions()
                && let Some(req) = self
                    .story
                    .public
                    .request(self.page - super::story::STORY, now)
            {
                return Some(Command::Ladder(req));
            }
            if !self.web {
                return None;
            }
            if let Some(key) = self.mission_key_for_times() {
                #[cfg(feature = "menu-web")]
                if let Some(req) = self.story.public.placement(self.page - super::story::STORY) {
                    return Some(Command::Placement(req));
                }
                if self
                    .io
                    .pages
                    .iter()
                    .all(|(k, t, _)| *k != key || now.duration_since(*t) > Duration::from_secs(90))
                {
                    return Some(Command::Board(key));
                }
                if let Some(Ok(page)) = self.io.page(&key)
                    && let Some(id) = page
                        .rows
                        .iter()
                        .take(3)
                        .filter_map(|r| r.avatar.as_ref())
                        .find(|id| !self.io.has_portrait(id))
                {
                    return Some(Command::Avatar(id.clone()));
                }
            }
            if let Some(photo) = self.photo_job() {
                return Some(photo);
            }
            if (self.missions() || self.page == super::ACCOUNT)
                && let Some(id) = self.story.public.avatar()
                && !self.io.has_portrait(id)
            {
                return Some(Command::Avatar(id.clone()));
            }
            if self.missions()
                && self.story.standings
                && let Some(leader) = self
                    .book()
                    .leaders
                    .iter()
                    .skip(self.story.leader_first)
                    .take(self.layout.rows)
                    .find(|l| !l.who.is_empty() && !self.io.has_portrait(&l.who))
            {
                return Some(Command::Avatar(leader.who.clone()));
            }
            #[cfg(feature = "rooms")]
            if self.page == super::tournament::PAGE
                && let Some(m) = self.cup.room()
                && let Some(id) = self
                    .cup_panel()
                    .riders(m, self.cup.first)
                    .filter_map(|(_, r)| self.room_avatar(&r.name))
                    .find(|id| !self.io.has_portrait(id))
            {
                return Some(Command::Avatar(id.clone()));
            }
            // Only visible portraits; no unrelated map leaderboard requests.
            if self.people_open() {
                return self
                    .people
                    .iter()
                    .skip(self.people_first)
                    .take(self.layout.people_rows)
                    .filter_map(|&i| self.players[i].avatar.as_ref())
                    .find(|id| !self.io.has_portrait(id))
                    .map(|id| Command::Avatar(id.clone()));
            }
            return None;
        }
        if !self.roster
            && let Some(k) = &self.key
            && self
                .io
                .pages
                .iter()
                .all(|(key, t, _)| key != k || now.duration_since(*t) > Duration::from_secs(90))
        {
            return Some(Command::Board(k.clone()));
        }
        // Recompute from the current viewport, never enqueue a catalogue crawl.
        // Share the main-page response with both the full board and its podium.
        let podium = || {
            if self.page != 1 || self.drawer() {
                return None;
            }
            self.visible_maps()
                .find(|m| m.public && !m.podium_checked[self.source])
                .map(|m| {
                    Command::Board(Key {
                        map: m.id.clone(),
                        source: self.source,
                        route: (0, 0),
                        offset: 0,
                    })
                })
        };
        let missing = |id: &&String| !self.io.has_portrait(id);
        let faces = || {
            self.visible_maps()
                .flat_map(|m| &m.podium[self.source])
                .filter_map(|r| r.avatar.as_ref())
                .find(missing)
                .cloned()
                .map(Command::Avatar)
        };
        if self.page == 1 && !self.drawer() {
            if self.io.prefer_portrait
                && let Some(job) = faces()
            {
                return Some(job);
            }
            if let Some(job) = podium().or_else(faces) {
                return Some(job);
            }
        }
        if let Some(photo) = self.photo_job() {
            return Some(photo);
        }
        if !self.roster
            && let Some(Ok(board)) = self.board()
            && let Some(id) = board
                .rows
                .iter()
                .skip(self.board_first)
                .take(self.layout.board_rows)
                .filter_map(|r| r.avatar.as_ref())
                .find(missing)
        {
            return Some(Command::Avatar(id.clone()));
        }
        if let Some(id) = self
            .players
            .iter()
            .enumerate()
            .filter(|(index, p)| {
                self.rail
                    && self
                        .people
                        .iter()
                        .skip(self.people_first)
                        .take(self.layout.people_rows)
                        .any(|i| i == index)
                    || self.selected_player(p)
                    || self.visible_maps().any(|m| m.id == p.map)
            })
            .filter_map(|(_, p)| p.avatar.as_ref())
            .find(missing)
        {
            return Some(Command::Avatar(id.clone()));
        }
        if self.page == 1 && !self.drawer() {
            if let Some(m) = self
                .nearby_maps()
                .find(|m| m.public && !m.podium_checked[self.source])
            {
                return Some(Command::Board(Key {
                    map: m.id.clone(),
                    source: self.source,
                    route: (0, 0),
                    offset: 0,
                }));
            }
            if let Some(id) = self
                .nearby_maps()
                .filter(|m| m.public)
                .flat_map(|m| &m.podium[self.source])
                .filter_map(|r| r.avatar.as_ref())
                .find(missing)
            {
                return Some(Command::Avatar(id.clone()));
            }
        }
        None
    }
}

#[cfg(all(test, feature = "menu-web"))]
mod board_tests {
    use super::*;
    use crate::{
        console::{Console, board::Replay},
        course::{Kind, display_tests::fixture},
        play::{Game, board::tests::run},
        video::Event,
    };

    #[test]
    #[ignore = "read-only live catalogue, WOS stages and one public portrait; run in scratch directory"]
    fn live_map_preload_and_portrait() {
        let mut c = Console::new("surf_garden", false);
        let g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        c.browser = Some(Box::new(Browser::new(true)));
        let start = Instant::now();
        loop {
            c.board_frame(&g);
            assert!(!c.board.open && !c.picker.open);
            let browser = c.browser.as_ref().unwrap();
            if let Some((_, Ok(page))) = browser.ranked_page("surf_garden", (0, 0))
                && c.board
                    .legs
                    .iter()
                    .any(|r| r.leg == (0, 1) && r.ranked_best.flatten().is_some())
            {
                let id = page.rows.iter().find_map(|r| r.avatar.as_ref()).unwrap();
                std::thread::sleep(Duration::from_secs(1));
                assert_eq!(crate::menu_web::avatar(id).unwrap().len(), 64 * 64 * 4);
                std::thread::sleep(Duration::from_secs(1));
                assert!(
                    crate::menu_web::placement("surf_garden", 0, id)
                        .unwrap()
                        .placement
                        .is_some()
                );
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{} routes, {}",
                c.board.legs.len(),
                browser.note
            );
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    #[test]
    #[ignore = "read-only live catalogue and WOS public board; run in scratch directory"]
    fn live_preload_without_opening_maps() {
        let mut c = Console::new("surf_garden", false);
        let g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        c.browser = Some(Box::new(Browser::new(true)));
        let start = Instant::now();
        loop {
            c.board_frame(&g);
            assert!(!c.board.open && !c.picker.open);
            let browser = c.browser.as_ref().unwrap();
            if let Some((_, result)) = browser.ranked_page("surf_garden", (0, 0)) {
                let n = result.as_ref().unwrap().rows.len();
                c.run("+showscores");
                c.board_frame(&g);
                assert!(c.board.ranked());
                assert_eq!(c.board.lines.len(), n);
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "{}",
                browser.note
            );
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    // Both workers are channels only: no network, filesystem or timing assumptions.
    fn worker() -> (Worker, Receiver<Command>, SyncSender<Reply>) {
        let (tx, requests) = mpsc::sync_channel(1);
        let (answers, rx) = mpsc::sync_channel(1);
        (
            Worker {
                tx,
                rx,
                busy: false,
            },
            requests,
            answers,
        )
    }

    fn page() -> Answer {
        Ok(Page {
            rows: vec![
                Rank::new(1, 12000, "One", None),
                Rank::new(2, 12456, "Two", None),
            ],
            routes: vec![],
            total: 2,
            leader: Some(12000),
        })
    }

    fn frame(c: &mut Console, g: &Game) {
        c.browser.as_mut().unwrap().io.next_web = Instant::now();
        c.board_frame(g);
    }

    #[test]
    fn closed_browser_warms_exact_ranked_route_and_rejects_late_pages() {
        let mut c = Console::new("Surf_Test", false);
        let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        g.course = Some(fixture());
        g.course.as_mut().unwrap().arm(0, 1);
        let mut old = run(3, 11., Kind::Clean);
        old.start.map_bytes += 1;
        g.times.sample(
            "surf_test",
            vec![run(1, 32., Kind::Clean), run(2, 7., Kind::Segmented), old],
        );
        let (disk, scans, scanned) = worker();
        let (net, requests, answers) = worker();
        let mut b = Browser::new(true);
        b.io.disk = Some(disk);
        b.io.net = Some(net);
        b.source = 2;
        c.browser = Some(Box::new(b));
        frame(&mut c, &g);
        assert!(matches!(scans.try_recv(), Ok(Command::Scan(None))));
        assert!(matches!(requests.try_recv(), Ok(Command::Catalogue)));
        scanned
            .send(Reply::Scan(Ok(vec![Map::new("surf_test")]), false))
            .unwrap();
        answers.send(Reply::Catalogue(Ok(vec![1]))).unwrap();
        frame(&mut c, &g);
        assert!(matches!(scans.try_recv(), Ok(Command::Scan(Some(_)))));
        assert!(requests.try_recv().is_err(), "private name never leaves");
        let mut map = Map::new("surf_test");
        map.public = true;
        map.photo = Some("hidden".into());
        scanned.send(Reply::Scan(Ok(vec![map]), true)).unwrap();
        frame(&mut c, &g);
        assert!(!c.board.open && !c.picker.open);
        let Command::Board(stage) = requests.try_recv().unwrap() else {
            panic!()
        };
        assert!(stage.ranked("surf_test", (0, 1)));
        c.run("+showscores");
        frame(&mut c, &g);
        assert!(c.board.ranked() && c.board.lines.is_empty());
        c.board_event(&Event::sample(0, 2, "Left"), "left");
        answers.send(Reply::Board(stage, page())).unwrap();
        frame(&mut c, &g);
        assert!(c.board.lines.is_empty() && c.board.empty.contains("Loading"));
        let Command::Board(main) = requests.try_recv().unwrap() else {
            panic!()
        };
        assert!(main.ranked("surf_test", (0, 0)));
        let mut with_portrait = page().unwrap();
        with_portrait.rows[0].avatar = Some("123456abcdef".into());
        let recording = crate::play::demoline::Recording::Ranked {
            id: 112,
            parent: false,
            ticks: 800,
            ms: 12000,
        };
        with_portrait.rows[0].recording = Some(recording);
        answers
            .send(Reply::Board(main.clone(), Ok(with_portrait)))
            .unwrap();
        frame(&mut c, &g);
        let b = &c.board;
        assert_eq!(b.lines.len(), 2);
        assert!(matches!(b.lines[1].replay, Replay::Ranked(2)));
        assert_eq!(
            (&*b.lines[1].player, &*b.lines[1].time, &*b.lines[1].behind),
            ("Two", "0:12.456", "+0.456")
        );
        assert!(b.summary.contains("WR 0:12.000") && b.summary.contains("Local PB 0:32.000"));
        assert_eq!(b.lines[0].avatar.as_deref(), Some("123456abcdef"));
        assert_eq!(b.lines[0].recording, Some(recording));
        assert_eq!(b.lines[1].recording, None);
        let Command::Avatar(id) = requests.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(id, "123456abcdef");
        answers
            .send(Reply::Avatar(id, Err("missing".into())))
            .unwrap();
        frame(&mut c, &g);
        for leg in c
            .board
            .legs
            .iter()
            .skip(2)
            .map(|r| r.leg)
            .collect::<Vec<_>>()
        {
            let Command::Board(key) = requests.try_recv().unwrap() else {
                panic!()
            };
            assert!(key.ranked("surf_test", leg));
            answers.send(Reply::Board(key, page())).unwrap();
            frame(&mut c, &g);
            assert_eq!(c.board.leg, 0);
        }
        assert!(
            c.board
                .legs
                .iter()
                .all(|r| r.best.as_deref() == Some("0:12.000"))
        );
        assert!(requests.try_recv().is_err(), "no repeated requests");
        c.board_event(&Event::sample(0, 2, "Return"), "return");
        c.board.open_menu(0, [0., 0.]);
        let menu = c.board.menu.take().unwrap();
        assert_eq!(menu.offers, [crate::console::board::Offer::Show]);
        c.board.open_menu(1, [0., 0.]);
        assert!(c.board.menu.is_none() && c.actions.is_empty());
        assert!(c.board.note.as_ref().unwrap().contains("No recording"));
        for key in ["s", "s", "t", "w"] {
            c.event(&Event::sample(0, 2, key));
            frame(&mut c, &g);
            let b = &c.board;
            match key {
                "s" => assert!(
                    b.lines
                        .iter()
                        .all(|l| matches!(l.replay, Replay::Player(_)))
                ),
                "t" => assert!(b.tas && b.lines.is_empty()),
                _ => assert!(b.ranked() && b.lines.len() == 2),
            }
        }
        c.board_event(&Event::sample(0, 2, "F5"), "f5");
        frame(&mut c, &g);
        assert!(matches!(requests.try_recv(), Ok(Command::Board(k)) if k == main));
        assert!(c.board.lines.is_empty());
        c.enter_level("private", false);
        c.run("+showscores");
        answers.send(Reply::Board(main, page())).unwrap();
        frame(&mut c, &g);
        assert!(!c.board.has_ranked && requests.try_recv().is_err());
        assert!(
            c.board
                .lines
                .iter()
                .all(|l| matches!(l.replay, Replay::Player(_)))
        );
    }

    #[test]
    fn large_courses_keep_stage_summaries_after_full_pages_roll_out() {
        let mut c = Console::new("surf_test", false);
        let g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        let mut b = Browser::new(true);
        let (net, requests, answers) = worker();
        b.io.disk = Some(worker().0);
        b.io.net = Some(net);
        b.io.loaded_catalogue = true;
        b.io.scan = false;
        b.replace_maps(vec![Map {
            public: true,
            stages: Some(42),
            ..Map::new("surf_test")
        }]);
        c.browser = Some(Box::new(b));
        for i in 0..=42 {
            frame(&mut c, &g);
            let Command::Board(k) = requests.try_recv().unwrap() else {
                panic!()
            };
            assert!(k.ranked("surf_test", (0, i)));
            answers.send(Reply::Board(k, page())).unwrap();
        }
        c.run("+showscores");
        frame(&mut c, &g);
        assert!(requests.try_recv().is_err());
        assert_eq!(c.board.legs.len(), 43);
        assert!(c.board.legs.iter().all(|r| r.best.is_some()));
        assert_eq!(c.browser.as_ref().unwrap().io.pages.len(), 24);
    }

    #[test]
    fn podium_reads_follow_scroll_and_source_not_the_whole_catalogue() {
        let mut b = Browser::new(true);
        b.io.online_art = Some(Default::default());
        b.go(1);
        b.replace_maps(
            (0..60)
                .map(|i| Map {
                    public: i != 2,
                    ..Map::new(&format!("surf_{i:02}"))
                })
                .collect(),
        );
        let now = Instant::now();
        let selected = b.key.clone().unwrap();
        b.io.pages.push_back((selected.clone(), now, page()));
        b.maps[0].podium_checked[0] = true;
        let mut asked = Vec::new();
        while let Some(Command::Board(key)) = b.web_job(now) {
            assert!(
                b.visible_maps()
                    .chain(b.nearby_maps())
                    .any(|m| m.public && m.id == key.map)
            );
            if !b.visible_maps().any(|m| m.id == key.map) {
                assert!(b.visible_maps().all(|m| !m.public || m.podium_checked[0]));
            }
            assert!(key.route == (0, 0) && key.source == 0 && key.offset == 0);
            let i = b.maps.iter().position(|m| m.id == key.map).unwrap();
            assert!(!asked.contains(&i));
            b.maps[i].podium_checked[0] = true;
            asked.push(i);
        }
        assert_eq!(asked.len(), b.layout.rows);
        b.scroll.jump(23.5);
        assert!(matches!(b.web_job(now), Some(Command::Board(k)) if k.map == "surf_23"));
        b.source = 2;
        assert!(matches!(b.web_job(now), Some(Command::Board(k)) if k.source == 2));
        assert_eq!(b.key, Some(selected));
    }

    #[test]
    fn opening_burst_is_bounded_and_replenishes_without_a_stale_queue() {
        let mut io = Assets::new(true);
        let start = Instant::now();
        let mut now = start;
        let mut count = 0;
        while now < start + Duration::from_secs(60) {
            io.sent(now);
            assert!(io.next_web > now);
            count += 1;
            if count == 12 {
                assert!(now < start + Duration::from_secs(1));
            }
            now = io.next_web;
        }
        assert!((80..=110).contains(&count));
        io.sent(now + Duration::from_secs(60));
        assert!(io.next_web < now + Duration::from_secs(61));
    }
    #[test]
    fn exact_public_mission_route_uses_wos_even_without_a_rider() {
        use super::super::story::{EVENTS, STORY, tests::published};
        let mut b = Browser::new(true);
        b.replace_maps(
            ["surf_demise", "surf_garden"]
                .into_iter()
                .map(|id| Map {
                    public: true,
                    ..Map::new(id)
                })
                .collect(),
        );
        b.source = 2;
        published(&mut b);
        b.go(STORY);
        b.fixture_times();
        assert_eq!(b.mission_times().unwrap().as_ref().unwrap().rows.len(), 3);
        b.go(EVENTS);
        b.move_mission(1);
        assert!(b.mission_times().is_none());
        let key = b.mission_key_for_times().unwrap();
        assert_eq!(
            (key.map.as_str(), key.source, key.route, key.offset),
            ("surf_garden", 0, (2, 0), 0)
        );
        b.fixture_times();
        assert!(b.mission_times().unwrap().is_ok());
        b.maps[1].public = false;
        assert!(b.mission_key_for_times().is_none());
        b.maps[1].public = true;
        b.web = false;
        assert!(b.mission_key_for_times().is_none());
    }
    #[test]
    fn public_main_needs_no_local_timer_and_errors_never_become_local_times() {
        let mut c = Console::new("surf_test", false);
        let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        g.course = None;
        let mut b = Browser::new(true);
        let (disk, _, _) = worker();
        let (net, requests, answers) = worker();
        b.io.disk = Some(disk);
        b.io.net = Some(net);
        b.io.loaded_catalogue = true;
        b.io.scan = false;
        b.maps.push(Map {
            public: true,
            ..Map::new("surf_test")
        });
        c.browser = Some(Box::new(b));
        frame(&mut c, &g);
        let Command::Board(key) = requests.try_recv().unwrap() else {
            panic!()
        };
        assert!(key.ranked("surf_test", (0, 0)));
        answers
            .send(Reply::Board(key, Err("HTTP 429 Retry-After: 123".into())))
            .unwrap();
        c.run("+showscores");
        frame(&mut c, &g);
        assert!(
            c.board.ranked() && c.board.lines.is_empty() && c.board.empty.contains("unavailable")
        );
        c.board_event(&Event::sample(0, 2, "F5"), "f5");
        c.board_frame(&g);
        assert!(requests.try_recv().is_err(), "F5 respects Retry-After");
        c.board_event(&Event::sample(0, 2, "S"), "s");
        c.board_frame(&g);
        assert!(!c.board.ranked() && c.board.empty.contains("no local timer"));
    }

    #[cfg(feature = "rooms")]
    #[test]
    fn a_match_loads_the_portraits_of_who_is_in_it_and_nothing_else() {
        let (disk, _scans, _scanned) = worker();
        let (net, requests, answers) = worker();
        let mut b = Browser::new(true);
        b.io.disk = Some(disk);
        b.io.net = Some(net);
        b.io.loaded_catalogue = true;
        for (name, id) in [("One", "1"), ("Two", "2"), ("Away", "3")] {
            b.players.push(super::super::Player {
                name: name.into(),
                map: "arena_battlesurf".into(),
                route: None,
                avatar: Some(id.repeat(12)),
                friend: false,
                build: [1; 32],
            });
        }
        let names = ["One", "Guest", "Two"];
        for id in ["1", "2"] {
            b.io.next_web = Instant::now();
            b.service_riders(Instant::now(), names.into_iter());
            let Ok(Command::Avatar(asked)) = requests.try_recv() else {
                panic!("nothing asked for")
            };
            assert_eq!(asked, id.repeat(12));
            answers
                .send(Reply::Avatar(asked, Ok(vec![0; 2048])))
                .unwrap();
        }
        b.io.next_web = Instant::now();
        b.service_riders(Instant::now(), names.into_iter());
        assert!(requests.try_recv().is_err());
    }
}

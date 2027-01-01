// SPDX-License-Identifier: GPL-2.0-or-later
//! Two independent workers, one in-flight command each. The render thread
//! never queues work behind a stale selection. No GPU state leaves the thread.
use super::{
    Browser, Rank, Route,
    catalogue::{self, Map, Tile},
};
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
    History(u64),
    #[cfg(feature = "menu-web")]
    Ladder(super::story::Request),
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
    History(super::story::History),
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
    Board(Key, Answer),
    Avatar(String, Result<Vec<u8>, String>),
    Photo(String, Result<(u32, u32, Vec<u8>), String>),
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
        Command::Board(key) => {
            let result = web::board(&key.map, key.route.0, key.route.1, key.source, key.offset)
                .map(|b| Page {
                    rows: b
                        .rows
                        .into_iter()
                        .map(|r| Rank::new(r.rank, r.ms, &r.name, r.avatar))
                        .collect(),
                    routes: b.routes,
                    total: b.total,
                    leader: b.leader,
                });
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
    fn start(web: bool) -> Option<Self> {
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
                        Command::History(week) => Reply::History(super::story::history(week)),
                        Command::Tiles(mut ids) => {
                            ids.sort_unstable();
                            Reply::Tiles(ids.into_iter().map(|t| (t, atlas.tile(t))).collect())
                        }
                        #[cfg(feature = "menu-web")]
                        cmd => fetch(cmd),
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
        self.hand = (i + 1) % 128;
    }
}

#[cfg(test)]
mod background_tests;

struct Photo {
    id: String,
    aspect: f32,
    ready: Instant,
}

pub(super) struct Assets {
    disk: Option<Worker>,
    net: Option<Worker>,
    pub scan: bool,
    catalogue: Option<Vec<u8>>,
    pub loaded: bool,
    tiles: Pool<Tile>,
    avatars: Pool<String>,
    photo: Option<Photo>,
    failed_photo: Option<String>,
    photo_target: Option<String>,
    #[cfg(feature = "menu-web")]
    online_art: Option<std::collections::BTreeMap<String, String>>,
    pages: VecDeque<(Key, Instant, Answer)>,
    next_web: Instant,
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
            disk: None,
            net: None,
            scan: true,
            catalogue: None,
            loaded: false,
            tiles: Pool::new(),
            avatars: Pool::new(),
            photo: None,
            failed_photo: None,
            photo_target: None,
            #[cfg(feature = "menu-web")]
            online_art: None,
            pages: VecDeque::new(),
            next_web: now,
            loaded_catalogue: !web,
            #[cfg(feature = "menu-web")]
            remote_ready: false,
            settle: now,
            dirty: true,
        }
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
        self.avatars.find(handle).map(|i| 128 + i)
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
        }
        self.avatars = Pool::new();
        self.dirty = true;
    }
}
impl Browser {
    pub(super) fn service(&mut self, now: Instant) {
        self.mission_clock(now);
        if self.web && self.photo_id() != self.io.photo_target.as_deref() {
            self.io.photo_target = self.photo_id().map(str::to_owned);
            self.io.settle = now + Duration::from_millis(155);
        }
        self.service_inner(now, None);
    }

    pub(in crate::console) fn ranked_map(&self, id: &str) -> Option<&Map> {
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
        id: &str,
        leg: (usize, usize),
        refresh: bool,
    ) {
        if !cfg!(feature = "menu-web") || !self.web || id.is_empty() {
            return;
        }
        if refresh {
            self.io.pages.retain(|(k, _, _)| !k.ranked(id, leg));
        }
        self.service_inner(now, Some((id, leg)));
    }

    fn service_inner(&mut self, now: Instant, playing: Option<(&str, (usize, usize))>) {
        if self.io.disk.is_none() {
            self.io.disk = Worker::start(false);
            if self.io.disk.is_none() {
                self.note = "Could not start map worker".into();
                return;
            }
        }
        let online = self.web || (self.story.allow_public && self.story.wos && self.missions());
        if online && self.io.net.is_none() {
            self.io.net = Worker::start(true)
        }
        let replies = [
            self.io.disk.as_mut().and_then(Worker::poll),
            self.io.net.as_mut().and_then(Worker::poll),
        ];
        for reply in replies.into_iter().flatten() {
            let backoff = match &reply {
                #[cfg(feature = "menu-web")]
                Reply::Catalogue(Err(e)) | Reply::Ladder(_, Err(e)) | Reply::ArtIndex(Err(e)) => {
                    retry(e)
                }
                Reply::Board(_, Err(e)) | Reply::Avatar(_, Err(e)) | Reply::Photo(_, Err(e)) => {
                    retry(e)
                }
                _ => None,
            };
            match reply {
                Reply::History(scan) => self.story.merge(scan),
                #[cfg(feature = "menu-web")]
                Reply::ArtIndex(result) => {
                    if backoff.is_none() {
                        self.io.online_art = Some(result.unwrap_or_default());
                    }
                }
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
                        && let Ok(page) = &answer
                        && let Ok(i) = self.maps.binary_search_by(|m| m.id.cmp(&k.map))
                        && self.maps[i].public
                    {
                        self.maps[i].podium[k.source] = page.rows.iter().take(3).cloned().collect()
                    }
                    self.io.pages.retain(|(key, _, _)| *key != k);
                    if self.io.pages.len() >= 24 {
                        self.io.pages.pop_front();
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
        if self.io.scan
            && let Some(disk) = self.io.disk.as_mut().filter(|d| !d.busy)
        {
            disk.send(Command::Scan(self.io.catalogue.take()));
            self.io.scan = false;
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
        if playing.is_none()
            && self.story.read_history
            && self.story.disk
            && let Some(disk) = self.io.disk.as_mut().filter(|w| !w.busy)
        {
            disk.send(Command::History(crate::play::board::week_start(
                self.story.at,
            )));
            self.story.read_history = false;
        }
        if !online || now < self.io.next_web || self.io.net.as_ref().is_none_or(|w| w.busy) {
            return;
        }
        // One read per second across the origin including portraits; never
        // drain an old scroll queue.
        self.io.next_web = now + Duration::from_millis(100);
        #[cfg(feature = "menu-web")]
        if self.web && !self.io.loaded_catalogue {
            self.io.loaded_catalogue = true;
            self.io.net.as_mut().unwrap().send(Command::Catalogue);
            self.io.next_web = now + Duration::from_secs(1);
            return;
        }
        let job = if let Some((id, leg)) = playing {
            if leg.0 > 63 || leg.1 > 63 || self.ranked_page(id, leg).is_some() {
                return;
            }
            self.ranked_map(id).map(|m| {
                Command::Board(Key {
                    map: m.id.clone(),
                    route: (leg.0 as u16, leg.1 as u16),
                    source: 0,
                    offset: 0,
                })
            })
        } else if now >= self.io.settle {
            self.web_job(now)
        } else {
            None
        };
        if let Some(job) = job {
            self.io.net.as_mut().unwrap().send(job);
            self.io.next_web = now + Duration::from_secs(1);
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
            if self.missions()
                && self.story.wos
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
            if let Some(photo) = self.photo_job() {
                return Some(photo);
            }
            // Only visible portraits; no unrelated map leaderboard requests.
            if self.page == crate::rider::PAGE && self.drawer() || self.missions() && self.rail {
                return self
                    .people
                    .iter()
                    .skip(self.people_first)
                    .take(self.layout.people_rows)
                    .filter_map(|&i| self.players[i].avatar.as_ref())
                    .find(|id| !self.io.avatars.contains(id))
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
        if let Some(photo) = self.photo_job() {
            return Some(photo);
        }
        let missing = |id: &&String| !self.io.avatars.contains(id);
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
                    || self.selected().is_some_and(|m| m.id == p.map)
                    || self.visible_maps().any(|m| m.id == p.map)
            })
            .filter_map(|(_, p)| p.avatar.as_ref())
            .find(missing)
        {
            return Some(Command::Avatar(id.clone()));
        }
        if self.page == 1
            && let Some(id) = self
                .visible_maps()
                .flat_map(|m| &m.podium[self.source])
                .filter_map(|r| r.avatar.as_ref())
                .find(missing)
        {
            return Some(Command::Avatar(id.clone()));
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
        answers.send(Reply::Board(main.clone(), page())).unwrap();
        frame(&mut c, &g);
        let b = &c.board;
        assert_eq!(b.lines.len(), 2);
        assert!(matches!(b.lines[1].replay, Replay::Ranked(2)));
        assert_eq!(
            (&*b.lines[1].player, &*b.lines[1].time, &*b.lines[1].behind),
            ("Two", "0:12.456", "+0.456")
        );
        assert!(b.summary.contains("WR 0:12.000") && b.summary.contains("Local PB 0:32.000"));
        assert!(
            requests.try_recv().is_err(),
            "no artwork, avatars or repeated requests"
        );
        c.board_event(&Event::sample(0, 2, "Return"), "return");
        c.board.open_menu(0, [0., 0.]);
        assert!(c.board.menu.is_none() && c.actions.is_empty());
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
}

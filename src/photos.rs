// SPDX-License-Identifier: GPL-2.0-or-later
//! A dedicated photographer, not a console macro: no player, timer, demo,
//! admission, HUD or score submission is constructed on this code path.
mod camera;
pub(crate) mod sheet;
mod storage;
#[cfg(test)]
mod tests;
use crate::{
    maps,
    pack::{Files, Result, check},
    paths,
    scene::Scene,
    ui::Ui,
    video::{Event, Video},
};
use camera::{Camera, Rig};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(crate) struct Entry {
    pub(crate) id: String,
    name: String,
    #[cfg(feature = "menu-web")]
    offer: Option<maps::install::Offer>,
    pub(crate) local: bool,
    previous: Option<storage::Take>,
    pub(crate) done: bool,
}
fn slug(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
struct Options {
    #[cfg(feature = "menu-web")]
    web: bool,
    drafts: bool,
    map: Option<String>,
    list: bool,
    review: bool,
    validate: bool,
}
impl Options {
    fn parse(args: &[String]) -> Result<Self> {
        let mut map = None;
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--photo-queue" | "--list" | "--menu-web" | "--validate" | "--drafts"
                | "--review" => (),
                "--map" if map.is_none() => {
                    let id = iter
                        .next()
                        .ok_or("--map needs a map name")?
                        .to_ascii_lowercase();
                    let id = id.strip_suffix(".bsp").unwrap_or(&id);
                    check(
                        slug(id) && !id.starts_with('-'),
                        "Use a map name, not a path",
                    )?;
                    map = Some(id.to_owned());
                }
                "--texture-cache-mib"
                | "--light-cache-mib"
                | "--vtf-cache-mib"
                | "--load-threads" => {
                    iter.next()
                        .ok_or("Missing numeric argument")?
                        .parse::<usize>()?;
                }
                _ => {
                    return Err(
                        format!("Unexpected photo queue option: {arg}. See PHOTOS.md").into(),
                    );
                }
            }
        }
        let has = |name: &str| args.iter().any(|s| s == name);
        check(
            !has("--menu-web") || cfg!(feature = "menu-web"),
            "Rebuild with the menu-web feature for hosted maps",
        )?;
        check(
            !(has("--drafts") && has("--menu-web")),
            "Automatic drafts use installed maps only. Remove --menu-web",
        )?;
        Ok(Self {
            #[cfg(feature = "menu-web")]
            web: has("--menu-web"),
            drafts: has("--drafts"),
            map,
            list: has("--list"),
            review: has("--review"),
            validate: has("--validate"),
        })
    }
}
fn inventory(options: &Options, root: &Path) -> Result<Vec<Entry>> {
    #[cfg(feature = "menu-web")]
    let online = if options.web {
        Some(crate::menu_web::catalogue().map_err(|s| {
            format!("Cannot fetch the photo queue: {s}. Try without --menu-web for local maps")
        })?)
    } else {
        None
    };
    #[cfg(not(feature = "menu-web"))]
    let online: Option<Vec<u8>> = None;
    let mut entries = Vec::new();
    let local: std::collections::BTreeMap<_, _> = maps::catalog()?
        .into_iter()
        .map(|(id, path)| (id.to_ascii_lowercase(), path))
        .collect();
    for m in crate::console::browser::catalogue::load(online.as_deref())? {
        if !slug(&m.id) || options.map.as_ref().is_some_and(|id| *id != m.id) {
            continue;
        }
        #[cfg(feature = "menu-web")]
        let hosted = options.web && m.offer.is_some();
        #[cfg(not(feature = "menu-web"))]
        let hosted = false;
        if !m.installed && !hosted {
            continue;
        }
        let previous = storage::latest(&root.join(&m.id));
        let done = previous.as_ref().is_some_and(|t| {
            local
                .get(&m.id)
                .is_none_or(|p| storage::stamp(p).is_ok_and(|stamp| stamp == t.stamp))
        });
        entries.push(Entry {
            id: m.id,
            name: m.name,
            local: m.installed,
            previous,
            done,
            #[cfg(feature = "menu-web")]
            offer: m.offer,
        });
    }
    entries.sort_by_key(|m| !m.local);
    check(
        !entries.is_empty(),
        "No matching maps. Install trusted BSPs or try photos online (--menu-web for the CLI).",
    )?;
    Ok(entries)
}

struct Level {
    rig: Rig,
    scene: Scene,
    files: Files,
    digest: String,
    stamp: String,
    path: PathBuf,
}
impl Level {
    fn load(name: &str) -> Result<Self> {
        let path = maps::find(name)?.1;
        let stamp = storage::stamp(&path)?;
        let mut digest = [0; 32];
        let (mut files, _) = maps::load_identified(name, false, false, Some(&mut digest))?;
        check(storage::stamp(&path)? == stamp, "BSP changed while loading")?;
        let rig = Rig::load(&files)?;
        let scene = Scene::load(&files)?;
        files.retain(|k, _| matches!(k.as_str(), "1" | "5" | "10" | "@version"));
        let digest = digest.iter().map(|b| format!("{b:02x}")).collect();
        Ok(Self {
            rig,
            scene,
            files,
            digest,
            stamp,
            path,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Sheet,
    Resume,
    Jump(usize),
    Quit,
    Skip,
    Back,
    Retry,
    Shoot,
}
fn action(e: &Event) -> Option<Action> {
    match e.kind {
        1 => Some(Action::Quit),
        // SDL physical scancodes are stable across keyboard layouts and do
        // not depend on the display name or text input state of the window.
        2 if e.clicks == 0 => match e.key {
            43 => Some(Action::Sheet),      // Tab
            41 | 67 => Some(Action::Quit),  // Escape, F10
            66 | 40 => Some(Action::Shoot), // F9, Return
            17 => Some(Action::Skip),       // N
            42 => Some(Action::Back),       // Backspace
            62 => Some(Action::Retry),      // F5
            _ => None,
        },
        6 if e.key == 1 && e.clicks <= 1 => Some(Action::Shoot),
        _ => None,
    }
}
struct Events<'a> {
    gamepad: &'a mut crate::input::Gamepad,
    quit: &'a mut bool,
}
impl Events<'_> {
    fn next(&mut self, gpu: &Video) -> Option<Event> {
        let e = gpu.event()?;
        // Esc leaves the tool; closing the native window leaves the game.
        *self.quit |= e.kind == 1;
        self.gamepad.loading_event(&e);
        Some(e)
    }
}
struct Studio<'a> {
    gpu: &'a mut Video,
    ui: &'a mut Ui,
    events: Events<'a>,
    root: PathBuf,
    count: usize,
    done: usize,
    status: String,
    guides: bool,
    hidden: bool,
    drafts: bool,
    index: storage::Index,
}
impl Studio<'_> {
    fn status(&mut self, id: &str, text: &str) -> Result<()> {
        self.ui.resize(self.gpu.canvas());
        self.ui
            .photo_loading(id, text, &self.status, self.done, self.count);
        self.gpu.render_browser(true, &self.ui.verts)?;
        Ok(())
    }
    fn during_load(&mut self) -> Option<Action> {
        let mut action_requested = None;
        while let Some(e) = self.events.next(self.gpu) {
            match action(&e) {
                Some(Action::Quit) => return Some(Action::Quit),
                Some(a @ (Action::Skip | Action::Back | Action::Retry | Action::Sheet)) => {
                    action_requested = Some(a)
                }
                _ => (), // Never carry a shutter press through a map change.
            }
        }
        action_requested
    }
    fn error(&mut self, id: &str, reason: &str) -> Result<Action> {
        eprintln!("{id}: {reason}");
        if self.drafts {
            return Ok(Action::Skip);
        }
        loop {
            self.status(id, reason)?;
            if let Some(a) = self.during_load() {
                return Ok(a);
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    fn show(&mut self, entries: &mut [Entry], current: usize) -> Result<Action> {
        let item = &mut entries[current];
        let id = item.id.clone();
        let id = id.as_str();
        #[cfg(feature = "menu-web")]
        if !item.local {
            let offer = item
                .offer
                .clone()
                .ok_or("No approved download for this build")?;
            let size = offer.mib();
            let mut job = match offer.start(vec![]) {
                Ok(j) => j,
                Err(e) => return self.error(id, &e),
            };
            loop {
                if let Some(a) = self.during_load() {
                    job.cancel();
                    return Ok(a);
                }
                if let Some(result) = job.poll() {
                    if let Err(e) = result {
                        return self.error(id, &e);
                    }
                    item.local = true;
                    break;
                }
                self.status(
                    id,
                    &format!("Downloading   {}   /   {size} MiB", job.status()),
                )?;
                std::thread::sleep(Duration::from_millis(24));
            }
        }
        self.status(id, "Building scene")?;
        let loaded = std::thread::scope(|scope| -> Result<_> {
            let load = scope.spawn(|| Level::load(&item.name).map_err(|e| e.to_string()));
            let mut leave = None;
            while !load.is_finished() {
                if let Some(a) = self.during_load() {
                    leave = Some(a);
                    break;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            let result = load.join().map_err(|_| "Map loader stopped")?;
            Ok((result, leave))
        })?;
        if let Some(a) = loaded.1 {
            return Ok(a);
        }
        let mut level = match loaded.0 {
            Ok(level) => level,
            Err(reason) => return self.error(id, &reason),
        };
        if let Err(e) = self.gpu.replace(&mut level.scene) {
            return self.error(id, &e.to_string());
        }
        if let Some(a) = self.during_load() {
            return Ok(a);
        }
        let rig = &mut level.rig;
        let draft = if !self.drafts && item.previous.is_none() {
            storage::latest(
                &Path::new(paths::screenshots())
                    .join("photo-drafts")
                    .join(id),
            )
            .filter(|t| t.digest == level.digest)
        } else {
            None
        };
        if let Some(last) = item.previous.as_ref().or(draft.as_ref())
            && last.digest == level.digest
        {
            rig.camera = last.camera;
        }
        rig.hidden = self.hidden;
        rig.guides = self.guides;
        self.gpu.focus(self.drafts);
        let start = Instant::now();
        let mut last = start;
        let mut shown = false;
        let mut note = if self.drafts {
            "Automatic draft   /   not marked complete".into()
        } else if item.previous.is_some() {
            "Retake   /   earlier photos are kept".to_string()
        } else if draft.is_some() {
            "Draft camera   /   adjust or click to approve".into()
        } else {
            std::mem::take(&mut self.status)
        };
        eprintln!("Photo ready: {id}   {} / {} saved", self.done, self.count);
        let mut armed = start;
        loop {
            let now = Instant::now();
            let mut shoot =
                self.drafts && shown && now.duration_since(armed) >= Duration::from_millis(350);
            while let Some(e) = self.events.next(self.gpu) {
                match action(&e) {
                    Some(Action::Shoot) => {
                        shoot = shown && now.duration_since(armed) >= Duration::from_millis(250)
                    }
                    Some(Action::Retry) => (),
                    Some(Action::Sheet) => {
                        rig.pause();
                        match self.sheet(entries, Some(current))? {
                            Action::Jump(i) if i != current => return Ok(Action::Jump(i)),
                            Action::Quit => return Ok(Action::Quit),
                            _ => (),
                        }
                        shoot = false;
                        shown = false;
                        armed = Instant::now();
                    }
                    Some(a) => return Ok(a),
                    None if !self.drafts => rig.event(&e),
                    None => (),
                }
            }
            if !shoot {
                rig.advance(now.duration_since(last).as_secs_f32());
            }
            last = now;
            self.guides = rig.guides;
            self.hidden = rig.hidden;
            let view = rig.camera.view(start.elapsed().as_secs_f32() + 0.15);
            if shoot {
                let start_save = Instant::now();
                let photo = (|| -> Result<_> {
                    check(
                        storage::stamp(&level.path)? == level.stamp,
                        "Map changed on disk. Reload before saving",
                    )?;
                    self.gpu.photo_frame(&level.files, &mut level.scene, &view)
                })();
                let drawn = start_save.elapsed();
                let mut quit = false;
                let mut review = false;
                // Only one capture can be in flight. Keep pumping events while
                // lossless compression, verification and fsync run off-thread.
                let result = photo.and_then(|photo| {
                    let dir = self.root.join(id);
                    let stamp = &level.stamp;
                    let digest = &level.digest;
                    let camera = rig.camera;
                    let root = self.root.clone();
                    let index = &mut self.index;
                    std::thread::scope(|scope| -> Result<_> {
                        let worker = std::thread::Builder::new()
                            .name("photo-writer".into())
                            .spawn_scoped(scope, move || {
                                let take =
                                    storage::save(&dir, stamp, digest, camera, |master, tile| {
                                        photo.save(master, tile)
                                    })
                                    .map_err(|e| e.to_string())?;
                                index.insert(id.to_owned(), take.number);
                                if let Err(e) = storage::gallery(&root, index) {
                                    eprintln!("Review page update failed: {e}");
                                }
                                Ok::<_, String>(take)
                            })?;
                        while !worker.is_finished() {
                            while let Some(e) = self.events.next(self.gpu) {
                                match action(&e) {
                                    Some(Action::Quit) => quit = true,
                                    Some(Action::Sheet) => review = true,
                                    _ => (),
                                }
                            }
                            self.ui.resize(self.gpu.canvas());
                            self.ui.photo_loading(
                                id,
                                if quit {
                                    "Finishing save before exit"
                                } else {
                                    "Saving and verifying 4K PNG"
                                },
                                "",
                                self.done,
                                self.count,
                            );
                            self.gpu.render_browser(true, &self.ui.verts)?;
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Ok(worker.join().map_err(|_| "Photo writer stopped")??)
                    })
                });
                eprintln!(
                    "Photo capture: GPU and readback {:.1} ms, total {:.1} ms",
                    drawn.as_secs_f64() * 1000.,
                    start_save.elapsed().as_secs_f64() * 1000.
                );
                match result {
                    Ok(take) => {
                        let item = &mut entries[current];
                        if !item.done {
                            self.done += 1;
                        }
                        item.done = true;
                        self.status = format!("Saved {id}   /   Take {}", take.number);
                        eprintln!("{}   /   3840 x 2160", self.status);
                        item.previous = Some(take);
                        if quit {
                            return Ok(Action::Quit);
                        }
                        if review {
                            let action = self.sheet(entries, Some(current))?;
                            if action != Action::Resume {
                                return Ok(action);
                            }
                        }
                        return Ok(Action::Shoot);
                    }
                    Err(e) => {
                        if self.drafts || quit {
                            return Err(e);
                        }
                        note = format!("NOT SAVED: {e}");
                        eprintln!("{note}");
                        rig.hidden = false;
                        shown = false;
                        if let Some(a) = self.during_load() {
                            return Ok(a);
                        }
                    }
                }
            }
            self.ui.resize(self.gpu.canvas());
            self.ui.photo_strip(
                id,
                self.done,
                self.count,
                rig.camera.fov,
                rig.guides,
                rig.hidden,
                &note,
            );
            shown |= self.gpu.render(
                &level.files,
                &mut level.scene,
                &view,
                &self.ui.verts,
                None,
                None,
            )?;
        }
    }
}

fn reorder(queue: &mut VecDeque<usize>, entries: &[Entry], to: usize) {
    queue.clear();
    queue.push_back(to);
    queue.extend(
        (to + 1..entries.len())
            .chain(0..to)
            .filter(|&i| !entries[i].done),
    );
}

fn folder(drafts: bool) -> PathBuf {
    Path::new(paths::screenshots()).join(if drafts { "photo-drafts" } else { "map-photos" })
}

#[cfg(not(local_replay_only))]
pub(super) fn run(args: &[String], budget: usize) -> Result<()> {
    let options = Options::parse(args)?;
    let root = folder(options.drafts);
    let entries = inventory(&options, &root)?;
    let Some(session) = Session::prepare(options, root, entries)? else {
        return Ok(());
    };
    let mut gpu = Video::new(
        &mut Scene::menu(),
        session.options.validate,
        4,
        true,
        true,
        budget,
        false,
    )?;
    gpu.photo_begin();
    let mut ui = Ui::new(std::mem::take(&mut gpu.glyphs));
    session.play(
        &mut gpu,
        &mut ui,
        Events {
            gamepad: &mut Default::default(),
            quit: &mut false,
        },
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    Local,
    Online,
    Drafts,
}
impl Request {
    pub fn parse(arg: &str) -> Result<Self> {
        match arg.trim().to_ascii_lowercase().as_str() {
            "" | "local" => Ok(Self::Local),
            "online" if cfg!(feature = "menu-web") => Ok(Self::Online),
            "online" => {
                Err("Hosted maps need a menu-web build. Use photos for installed maps.".into())
            }
            "drafts" => Ok(Self::Drafts),
            _ => Err("Usage: photos [local | online | drafts]".into()),
        }
    }
    pub fn open(
        self,
        gpu: &mut Video,
        ui: &mut Ui,
        gamepad: &mut crate::input::Gamepad,
        quit: &mut bool,
    ) -> Result<()> {
        let options = Options {
            #[cfg(feature = "menu-web")]
            web: self == Self::Online,
            drafts: self == Self::Drafts,
            map: None,
            list: false,
            review: true,
            validate: false,
        };
        let root = folder(options.drafts);
        let mut events = Events { gamepad, quit };
        gpu.with_photos(|gpu| {
            gpu.focus(true);
            // Scanning the catalogue (including a network request only with
            // explicit opt-in) must not stall the window's event queue.
            let scan = std::thread::Builder::new()
                .name("photo-index".into())
                .spawn(move || {
                    inventory(&options, &root)
                        .map(|entries| (options, root, entries))
                        .map_err(|e| e.to_string())
                })?;
            while !scan.is_finished() {
                while let Some(e) = events.next(gpu) {
                    if matches!(action(&e), Some(Action::Quit | Action::Sheet)) {
                        // Read-only worker. No downloads or gallery writes can follow cancellation.
                        return Ok(());
                    }
                }
                ui.resize(gpu.canvas());
                ui.photo_loading("Map photos", "Reading catalogue", "", 0, 0);
                gpu.render_browser(true, &ui.verts)?;
                std::thread::sleep(Duration::from_millis(10));
            }
            let (options, root, entries) = scan.join().map_err(|_| "Photo scan stopped")??;
            if let Some(session) = Session::prepare(options, root, entries)? {
                session.play(gpu, ui, events)?;
            }
            Ok(())
        })
    }
}

struct Session {
    options: Options,
    entries: Vec<Entry>,
    root: PathBuf,
    queue: VecDeque<usize>,
    done: usize,
    index: storage::Index,
    _lock: fs::File,
}
impl Session {
    fn prepare(options: Options, root: PathBuf, entries: Vec<Entry>) -> Result<Option<Self>> {
        let count = entries.len();
        let done = entries.iter().filter(|e| e.done).count();
        let remote = entries.iter().filter(|e| !e.local && !e.done).count();
        let queue: VecDeque<_> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| (!e.done || options.map.is_some()).then_some(i))
            .collect();
        eprintln!(
            "Photo queue: {done}/{count} complete, {remote} to download. Review: {}/index.html",
            root.display()
        );
        if options.list {
            for e in entries {
                println!(
                    "{}\t{}",
                    if e.done {
                        "DONE"
                    } else if e.local {
                        "NEXT"
                    } else {
                        "GET"
                    },
                    e.id
                );
            }
            return Ok(None);
        }
        storage::directory(Path::new(paths::screenshots()))?;
        storage::directory(&root)?;
        let lock = paths::lock_file(&root)?;
        lock.try_lock()
            .map_err(|_| "This photo queue is already open")?;
        let index = storage::index(&root)?;
        storage::gallery(&root, &index)?;
        if queue.is_empty() && !options.review {
            return Ok(None);
        }
        Ok(Some(Self {
            options,
            entries,
            root,
            queue,
            done,
            index,
            _lock: lock,
        }))
    }
    fn play(self, gpu: &mut Video, ui: &mut Ui, events: Events<'_>) -> Result<()> {
        let Session {
            options,
            mut entries,
            root,
            mut queue,
            done,
            index,
            _lock,
        } = self;
        let count = entries.len();
        let mut studio = Studio {
            gpu,
            ui,
            events,
            root,
            count,
            done,
            status: String::new(),
            guides: false,
            hidden: false,
            drafts: options.drafts,
            index,
        };
        if options.review {
            match studio.sheet(&entries, None)? {
                Action::Jump(i) => reorder(&mut queue, &entries, i),
                _ => return Ok(()),
            }
        }
        let mut history = Vec::new();
        while let Some(i) = queue.pop_front() {
            let mut action = studio.show(&mut entries, i)?;
            if action == Action::Sheet {
                action = studio.sheet(&entries, Some(i))?;
            }
            match action {
                Action::Jump(to) => {
                    if to != i {
                        history.push(i);
                    }
                    reorder(&mut queue, &entries, to);
                }
                Action::Resume | Action::Sheet => queue.push_front(i),
                Action::Quit => break,
                Action::Retry => queue.push_front(i),
                Action::Back => {
                    queue.push_front(i);
                    if let Some(prev) = history.pop() {
                        queue.push_front(prev);
                    } else {
                        studio.status = "Already at the first map".into();
                    }
                }
                Action::Skip | Action::Shoot => {
                    if action == Action::Skip {
                        studio.status = format!("Skipped {}   /   still pending", entries[i].id);
                    }
                    history.push(i);
                }
            }
        }
        eprintln!(
            "Photo session: {} / {} complete. Review: {}/index.html",
            studio.done,
            count,
            studio.root.display()
        );
        Ok(())
    }
}

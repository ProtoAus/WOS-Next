// SPDX-License-Identifier: GPL-2.0-or-later
//! Hosted map installs. Only a live MAPDL row can make an offer. Room peers
//! can constrain the expected build, never choose a URL or filesystem path.
use crate::{course::Course, paths};
use std::{
    fs::{self, File},
    io::{Read, Seek},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
    thread::JoinHandle,
};
use wosnext::commands::Map;
mod https;
#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, String>;
const LIMIT: usize = 512 << 20;
const ZONE_LIMIT: usize = 1 << 20;
const SERVICE: &str = "https://play.proto.bar";

pub enum Hop {
    Body,
    Redirect(String),
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    stem: String,
    kib: usize,
    zoned: bool,
}
impl Offer {
    pub fn from_row(row: &[&str]) -> Option<Self> {
        // Modern rows carry enabled and mode-enabled bits. Do not turn an
        // old/local inventory, a disabled entry or a private lobby into a GET.
        if !matches!(row.len(), 14 | 15)
            || row[0] != "dl"
            || !matches!(row[2], "surf" | "bhop")
            || row[12..14] != ["1", "1"]
            || !matches!(row[3], "k" | "m" | "km" | "-")
            || row[11..].iter().any(|v| !matches!(*v, "0" | "1"))
            || row[1].len() > 64
            || !super::valid(row[1])
            || !row[1].as_bytes()[0].is_ascii_alphanumeric()
            || !row[5].bytes().all(|c| c.is_ascii_digit())
        {
            return None;
        }
        let kib = row[5].parse().ok()?;
        (2..=LIMIT / 1024).contains(&kib).then(|| Self {
            stem: row[1].into(),
            kib,
            zoned: row[11] == "1",
        })
    }
    pub fn zoned(&self) -> bool {
        self.zoned
    }
    pub fn mib(&self) -> usize {
        self.kib.div_ceil(1024)
    }
    pub fn start(self, builds: Vec<[u8; 32]>) -> Result<Job> {
        self.start_job(builds, false)
    }
    pub fn repair_timer(self, builds: Vec<[u8; 32]>) -> Result<Job> {
        self.start_job(builds, true)
    }
    fn start_job(self, builds: Vec<[u8; 32]>, timer_only: bool) -> Result<Job> {
        let progress = Arc::new(Progress::default());
        let worker = progress.clone();
        let thread = std::thread::Builder::new()
            .name("map-install".into())
            .spawn(move || {
                let id = self.stem.to_ascii_lowercase();
                let root = paths::install_maps();
                if root.starts_with("cache") {
                    directory(Path::new("cache"))?;
                }
                directory(&root)?;
                let existing = super::catalog()
                    .map_err(|_| "Cannot scan maps")?
                    .into_iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(&id))
                    .map(|(_, file)| file);
                if timer_only && existing.is_none() {
                    return Err("Local map disappeared. Refresh with F5".into());
                }
                self.install(
                    &root,
                    &paths::course_maps(&id),
                    existing.as_deref(),
                    &builds,
                    &worker,
                    https::get,
                )
            })
            .map_err(|_| "Cannot start map download")?;
        Ok(Job {
            progress,
            thread: Some(thread),
        })
    }

    fn install(
        &self,
        root: &Path,
        courses: &Path,
        existing: Option<&Path>,
        builds: &[[u8; 32]],
        progress: &Progress,
        mut get: impl FnMut(&str, &mut File, usize, &Progress) -> Result<Hop>,
    ) -> Result<()> {
        progress.check()?;
        let id = self.stem.to_ascii_lowercase();
        let pin = Map::named(&id).map(|m| m.hash);
        let stage = Stage::create(root)?;
        let temp = stage.0.join("map.part");
        let mut bsp = match existing {
            Some(path) => regular(path)?,
            None => create(&temp)?,
        };
        let map_url = format!("{SERVICE}/maps/{}.bsp", self.stem);
        let object = if existing.is_none() {
            let limit = self.kib * 1024;
            match get(&map_url, &mut bsp, limit, progress)? {
                Hop::Redirect(location) => {
                    let digest = object_digest(&location, "maps", "bsp")?;
                    if pin.is_some_and(|pin| pin != digest) {
                        return Err("Hosted build differs from this engine".into());
                    }
                    fetch_object(&location, &mut bsp, limit, progress, &mut get)?;
                    Some(digest.to_owned())
                }
                Hop::Body if pin.is_some() => None,
                Hop::Body => return Err("Map checksum unavailable. Try again later".into()),
                Hop::Missing => return Err("Map unavailable. Refresh with F5".into()),
            }
        } else {
            None
        };
        progress.check()?;
        progress.percent.store(100, Relaxed);
        let original = paths::version(&bsp).map_err(disk)?;
        let size = bsp.metadata().map_err(disk)?.len();
        if size.div_ceil(1024) != self.kib as u64 {
            return Err("Map size changed. Refresh with F5".into());
        }
        let mut header = [0; 8];
        bsp.rewind().map_err(disk)?;
        bsp.read_exact(&mut header).map_err(disk)?;
        if &header[..4] != b"VBSP"
            || !matches!(
                u32::from_le_bytes(header[4..].try_into().unwrap()),
                19..=21 | 25
            )
        {
            return Err("Unsupported BSP format".into());
        }
        bsp.rewind().map_err(disk)?;
        let digest = wosnext::digest_reader(&mut bsp, size as usize).map_err(disk)?;
        let hex = wosnext::digest_hex(digest);
        if object.as_ref().is_some_and(|want| want != &hex) || pin.is_some_and(|want| want != hex) {
            return Err("Map checksum mismatch. No files replaced".into());
        }
        if !builds.is_empty() && !builds.contains(&digest) {
            return Err("This lobby uses another map build".into());
        }
        if existing.is_none() {
            bsp.sync_all().map_err(disk)?;
        }
        progress.check()?;
        let rel = format!("zones/local/{id}.json");
        let staged = stage.0.join(&rel);
        let timer = root.join(&rel);
        let mut publish_timer = false;
        if pin.is_some() || self.zoned {
            if present(&courses.join(&rel))? {
                regular(&courses.join(&rel))?;
                if pin.is_some() && !super::compat::local_revision(courses, &id) {
                    Course::load(courses, &id)
                        .map_err(|_| "Existing timer differs; not replaced")?;
                }
            } else {
                progress.percent.store(101, Relaxed);
                // The rounded size, file name and lobby hash are not proof that
                // an existing BSP is the build this service has zones for. Read
                // only the gateway redirect, never redownload the map for repair.
                if existing.is_some() && pin.is_none() {
                    let mut probe = create(&temp)?;
                    let Hop::Redirect(url) = get(&map_url, &mut probe, 1024, progress)? else {
                        return Err("Cannot verify local build for timer".into());
                    };
                    if object_digest(&url, "maps", "bsp")? != hex {
                        return Err("Timer is for another map build".into());
                    }
                }
                progress.check()?;
                publish_timer = self.stage_timer(&stage, &id, pin.is_some(), progress, &mut get)?;
                if !publish_timer && existing.is_some() {
                    return Err("Timer unavailable".into());
                }
            }
        }
        progress.check()?;
        // Commit without a cancellation point between the two links. Publish
        // the BSP last; a racing install or local symlink always wins.
        if publish_timer {
            directory(&root.join("zones"))?;
            directory(&root.join("zones/local"))?;
            if let Some(path) = existing {
                // Do not attach a timer to a local map changed during the GET.
                if paths::path_version(path).map_err(disk)? != original {
                    return Err("Local map changed. Refresh with F5".into());
                }
            }
            publish(&staged, &timer)?;
        }
        if existing.is_none()
            && let Err(e) = publish(&temp, &root.join(format!("{id}.bsp")))
        {
            if publish_timer && same_file(&staged, &timer) {
                fs::remove_file(timer).map_err(disk)?;
            }
            return Err(e);
        }
        Ok(())
    }
    // Only an absent gateway entry permits free play without a timer. Neither
    // a failed transfer nor a broken object or pin is an absence signal.
    fn stage_timer(
        &self,
        stage: &Stage,
        id: &str,
        pinned: bool,
        progress: &Progress,
        get: &mut impl FnMut(&str, &mut File, usize, &Progress) -> Result<Hop>,
    ) -> Result<bool> {
        let staged = stage.0.join(format!("zones/local/{id}.json"));
        fs::create_dir_all(staged.parent().unwrap()).map_err(disk)?;
        let mut file = create(&staged)?;
        let url = format!("{SERVICE}/ftesurf/maps/zones/local/{}.json", self.stem);
        match get(&url, &mut file, ZONE_LIMIT, progress)? {
            Hop::Redirect(location) => {
                let expected = object_digest(&location, "zones", "json")?;
                fetch_object(&location, &mut file, ZONE_LIMIT, progress, get)?;
                let data = wosnext::bounded(&staged, ZONE_LIMIT)
                    .map_err(|_| "Cannot read downloaded timer")?;
                if wosnext::hash(&data) != expected {
                    return Err("Timer checksum mismatch".into());
                }
            }
            Hop::Body if pinned => (),
            Hop::Body => return Err("Timer checksum unavailable".into()),
            Hop::Missing if !pinned => return Ok(false),
            Hop::Missing => return Err("Timer unavailable".into()),
        }
        if pinned && !super::compat::local_revision(&stage.0, id) {
            // A valid R2 object alone never grants a reviewed course.
            Course::load(&stage.0, id).map_err(|_| "Timer does not match this engine")?;
        } else {
            Course::load_local(&stage.0, id).map_err(|_| "Invalid timer document")?;
        }
        file.sync_all().map_err(disk)?;
        Ok(true)
    }
}

fn present(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(disk(e)),
    }
}
fn same_file(a: &Path, b: &Path) -> bool {
    matches!((paths::path_version(a), paths::path_version(b)), (Ok(a), Ok(b)) if a.id == b.id)
}

// R2 object names are lowercase hashes of the raw files. Do not follow arbitrary
// links (even on the CDN), signed URLs, secondary redirects or compressed variants.
fn object_digest<'a>(location: &'a str, family: &str, ext: &str) -> Result<&'a str> {
    location
        .strip_prefix(&format!("https://maps.proto.bar/objects/{family}/"))
        .and_then(|tail| tail.strip_suffix(&format!(".{ext}")))
        .filter(|key| {
            key.len() == 64
                && key
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
        })
        .ok_or_else(|| "Unexpected map service redirect".into())
}
fn fetch_object(
    location: &str,
    file: &mut File,
    limit: usize,
    progress: &Progress,
    get: &mut impl FnMut(&str, &mut File, usize, &Progress) -> Result<Hop>,
) -> Result<()> {
    progress.check()?;
    file.set_len(0).map_err(disk)?;
    file.rewind().map_err(disk)?;
    match get(location, file, limit, progress)? {
        Hop::Body => Ok(()),
        Hop::Redirect(_) => Err("Unexpected second redirect".into()),
        Hop::Missing => Err("Hosted object missing. Refresh with F5".into()),
    }
}
fn disk(e: std::io::Error) -> String {
    format!("Map storage: {e}")
}
fn directory(path: &Path) -> Result<()> {
    if let Err(e) = fs::create_dir(path)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(disk(e));
    }
    if !paths::directory(&path.symlink_metadata().map_err(disk)?) {
        return Err("Map storage must be a local directory".into());
    }
    Ok(())
}
fn regular(path: &Path) -> Result<File> {
    if !path.symlink_metadata().map_err(disk)?.is_file() {
        return Err("Expected a regular file".into());
    }
    let mut options = File::options();
    #[cfg(windows)]
    paths::no_follow(&mut options);
    options.read(true).open(path).map_err(disk)
}
fn create(path: &Path) -> Result<File> {
    File::options()
        .create_new(true)
        .write(true)
        .read(true)
        .open(path)
        .map_err(disk)
}
fn publish(source: &Path, target: &Path) -> Result<()> {
    fs::hard_link(source, target).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            "Already installed; refresh with F5".into()
        } else {
            disk(e)
        }
    })
}
struct Stage(PathBuf);
impl Stage {
    fn create(root: &Path) -> Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = root.join(format!(
            ".install-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Relaxed)
        ));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&path)
                .map_err(disk)?;
        }
        #[cfg(windows)]
        fs::create_dir(&path).map_err(disk)?;
        Ok(Self(path))
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[derive(Default)]
pub struct Progress {
    stop: AtomicBool,
    percent: AtomicUsize,
}
impl Progress {
    fn check(&self) -> Result<()> {
        if self.stop.load(Relaxed) {
            Err("Download cancelled".into())
        } else {
            Ok(())
        }
    }
    pub fn cancel(&self) {
        self.stop.store(true, Relaxed);
    }
    pub fn percent(&self) -> usize {
        self.percent.load(Relaxed).min(100)
    }
    pub fn restart(&self) {
        self.percent.store(0, Relaxed);
    }
}
/// One HTTPS request, for the updater. Never follows a redirect by itself.
#[cfg(feature = "rooms")]
pub fn fetch(url: &str, out: &mut File, limit: usize, progress: &Progress) -> Result<Hop> {
    https::get(url, out, limit, progress)
}
pub struct Job {
    progress: Arc<Progress>,
    thread: Option<JoinHandle<Result<()>>>,
}
impl Job {
    pub fn cancel(&self) {
        self.progress.stop.store(true, Relaxed);
    }
    pub fn fraction(&self) -> f32 {
        self.progress.percent.load(Relaxed).min(100) as f32 / 100.
    }
    pub fn status(&self) -> String {
        if self.progress.stop.load(Relaxed) {
            return "Cancelling".into();
        }
        match self.progress.percent.load(Relaxed) {
            100 => "Verifying".into(),
            101 => "Timer".into(),
            n => format!("{n}%"),
        }
    }
    pub fn poll(&mut self) -> Option<Result<()>> {
        if !self.thread.as_ref()?.is_finished() {
            return None;
        }
        Some(
            self.thread
                .take()?
                .join()
                .unwrap_or_else(|_| Err("Download stopped".into())),
        )
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}

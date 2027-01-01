// SPDX-License-Identifier: GPL-2.0-or-later
//! Hosted map installs. Only a live MAPDL row can make an offer. Room peers
//! can constrain the expected build, never choose a URL or filesystem path.
use crate::{course::Course, paths};
use std::{
    fs::{self, File},
    io::{Read, Seek},
    os::unix::fs::DirBuilderExt,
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
const ZONE_LIMIT: usize = 16 << 10;
const SERVICE: &str = "https://play.proto.bar";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    stem: String,
    kib: usize,
}
impl Offer {
    pub fn from_row(row: &[&str]) -> Option<Self> {
        // Modern rows carry enabled and mode-enabled bits. Do not turn an
        // old/local inventory, a disabled entry or a private lobby into a GET.
        if !matches!(row.len(), 14 | 15)
            || row[0] != "dl"
            || row[2] != "surf"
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
        })
    }
    pub fn mib(&self) -> usize {
        self.kib.div_ceil(1024)
    }
    pub fn start(self, builds: Vec<[u8; 32]>) -> Result<Job> {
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
        mut get: impl FnMut(&str, &mut File, usize, &Progress) -> Result<Option<String>>,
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
        let object = if existing.is_none() {
            let url = format!("{SERVICE}/maps/{}.bsp", self.stem);
            fetch(
                &url,
                "maps",
                "bsp",
                &mut bsp,
                self.kib * 1024,
                pin,
                progress,
                &mut get,
            )?
        } else {
            None
        };
        progress.check()?;
        progress.percent.store(100, Relaxed);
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
        let hex = digest.iter().fold(String::with_capacity(64), |mut hex, b| {
            use std::fmt::Write;
            let _ = write!(hex, "{b:02x}");
            hex
        });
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
        if pin.is_some() {
            let rel = format!("zones/local/{id}.json");
            if courses.join(&rel).symlink_metadata().is_ok() {
                regular(&courses.join(&rel))?;
                Course::load(courses, &id).map_err(|_| "Existing timer differs; not replaced")?;
            } else {
                progress.percent.store(101, Relaxed);
                let staged = stage.0.join(&rel);
                fs::create_dir_all(staged.parent().unwrap()).map_err(disk)?;
                let mut file = create(&staged)?;
                let url = format!("{SERVICE}/ftesurf/maps/zones/local/{}.json", self.stem);
                fetch(
                    &url, "zones", "json", &mut file, ZONE_LIMIT, None, progress, &mut get,
                )?;
                // The game's zone parser verifies the pinned SHA-256, course
                // layout, stage count and limits. Never accept remote rules.
                Course::load(&stage.0, &id).map_err(|_| "Timer does not match this engine")?;
                file.sync_all().map_err(disk)?;
                progress.check()?;
                directory(&root.join("zones"))?;
                directory(&root.join("zones/local"))?;
                publish(&staged, &root.join(&rel))?;
            }
        }
        progress.check()?;
        // Publish the BSP last. A rescan cannot see a half-written file, and
        // even a concurrent install or a symlink at the destination wins.
        if existing.is_none() {
            publish(&temp, &root.join(format!("{id}.bsp")))?;
        }
        Ok(())
    }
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
#[allow(clippy::too_many_arguments)]
fn fetch(
    url: &str,
    family: &str,
    ext: &str,
    file: &mut File,
    limit: usize,
    pin: Option<&str>,
    progress: &Progress,
    get: &mut impl FnMut(&str, &mut File, usize, &Progress) -> Result<Option<String>>,
) -> Result<Option<String>> {
    let Some(location) = get(url, file, limit, progress)? else {
        // The gateway can serve a local NanoPi fallback without an object name.
        // Only accept that when we can independently verify the file.
        if family == "maps" && pin.is_none() {
            return Err("Map checksum unavailable. Try again later".into());
        }
        return Ok(None);
    };
    let digest = object_digest(&location, family, ext)?;
    if pin.is_some_and(|pin| pin != digest) {
        return Err("Hosted build differs from this engine".into());
    }
    progress.check()?;
    file.set_len(0).map_err(disk)?;
    file.rewind().map_err(disk)?;
    if get(&location, file, limit, progress)?.is_some() {
        return Err("Unexpected second redirect".into());
    }
    Ok(Some(digest.to_owned()))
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
    if !path.symlink_metadata().map_err(disk)?.is_dir() {
        return Err("Map storage must be a local directory".into());
    }
    Ok(())
}
fn regular(path: &Path) -> Result<File> {
    if !path.symlink_metadata().map_err(disk)?.is_file() {
        return Err("Expected a regular file".into());
    }
    File::open(path).map_err(disk)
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
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .map_err(disk)?;
        Ok(Self(path))
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[derive(Default)]
struct Progress {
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

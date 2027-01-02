// SPDX-License-Identifier: GPL-2.0-or-later
//! A single atomic slot per exact course and route. All calls are off-frame.
use super::{Archive, MAX_BYTES, decode, encode};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};
use wosnext::{Result, bounded, check, digest, digest_hex, labmemory::LOCAL_ID};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    Written,
    Kept,
    Loaded,
    Disabled,
    Unavailable,
}
impl Saved {
    pub fn label(self) -> &'static str {
        match self {
            Self::Written => "Saved locally.",
            Self::Kept => "Previous best kept.",
            Self::Loaded => "Saved guide replayed.",
            Self::Disabled => "",
            Self::Unavailable => "Couldn't save locally.",
        }
    }
}

fn root() -> Result<PathBuf> {
    let path = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    if env::var_os("WOS_SURFLAB_DIR").is_some() {
        return path("WOS_SURFLAB_DIR")
            .ok_or_else(|| "SurfLab needs an absolute storage directory.".into());
    }
    #[cfg(windows)]
    let base = path("LOCALAPPDATA");
    #[cfg(not(windows))]
    let base =
        path("XDG_STATE_HOME").or_else(|| path("HOME").map(|home| home.join(".local/state")));
    Ok(base.ok_or("No user state folder.")?.join("wosnext/surflab"))
}

pub struct Slot {
    root: PathBuf,
    key: [u8; 32],
}
impl Slot {
    // Native: reviewed BSP hash and pinned zone hash. Local: both mounted
    // digests. Starts and velocity limits come from those exact bytes.
    pub fn new(local: bool, name: &str, files: &str, route: &str) -> Result<Self> {
        let backend = if local { LOCAL_ID } else { "native" };
        let key = digest(
            format!(
                "v1/{}/{backend}/{}/{files}/{route}/standard-from-rest",
                env!("COURSE_ID"),
                name.to_ascii_lowercase()
            )
            .as_bytes(),
        );
        Ok(Self { root: root()?, key })
    }
    fn path(&self, ext: &str) -> PathBuf {
        self.root.join(digest_hex(self.key)).with_extension(ext)
    }
    fn lock(&self) -> Result<File> {
        let mut dirs = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dirs.mode(0o700);
        }
        dirs.recursive(true).create(&self.root)?;
        check(
            self.root.symlink_metadata()?.is_dir(),
            "Not a SurfLab directory.",
        )?;
        let path = self.root.join("writer.lock");
        if let Ok(meta) = path.symlink_metadata() {
            check(meta.is_file(), "Invalid guide lock.")?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        file.try_lock().map_err(|_| "SurfLab storage busy.")?;
        Ok(file)
    }
    fn read(&self) -> Result<Option<Archive>> {
        let path = self.path("slab");
        let meta = match path.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        check(
            meta.is_file() && meta.len() <= MAX_BYTES as u64,
            "Invalid guide file.",
        )?;
        let archive = decode(self.key, &bounded(path, MAX_BYTES)?)?;
        check(!archive.lines.is_empty(), "Empty saved guide.")?;
        Ok(Some(archive))
    }
    pub fn load(&self) -> Result<Archive> {
        self.read()?
            .ok_or_else(|| "No saved guide here. Find a line first.".into())
    }
    pub fn forget(&self, cancel: &AtomicBool) -> Result<()> {
        let _lock = self.lock()?;
        check(!cancel.load(Ordering::Acquire), "Cancelled.")?;
        match fs::remove_file(self.path("slab")) {
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            other => other?,
        }
        Ok(())
    }
    pub fn commit(&self, new: &Archive, resuming: bool, cancel: &AtomicBool) -> Result<Saved> {
        let Some(candidate) = new.lines.first() else {
            return Ok(Saved::Disabled);
        };
        let _lock = self.lock()?;
        let old = self.read()?;
        let mut tie = false;
        if let Some(old) = old.as_ref() {
            let last = &old.lines[0];
            // Preserve the exact incumbent on a tie but advance the restart
            // schedule, or a second Resume repeats precisely the same work.
            tie = resuming && last.finished && candidate == last;
            // Only an actual improvement replaces a verified incumbent. For
            // partials compare true clock boundaries, never time survived.
            if last.finished
                && !tie
                && (!candidate.finished
                    || last.inputs.len() - last.zero <= candidate.inputs.len() - candidate.zero)
                || (!candidate.finished
                    && ((last.stage, last.gates) > (candidate.stage, candidate.gates)
                        || (!resuming
                            && (last.stage, last.gates) == (candidate.stage, candidate.gates))))
            {
                return Ok(Saved::Kept);
            }
        }
        let generation = old.as_ref().map_or(0, |a| a.generation);
        if resuming && new.generation != generation {
            return Ok(Saved::Kept);
        }
        let retain = tie && new.lines.len() == 1;
        let lines = if retain {
            &old.as_ref().unwrap().lines
        } else {
            &new.lines
        };
        let bytes = encode(self.key, generation.saturating_add(1), lines)?;
        // Fixed scratch name under the writer lock. A previous crash is safe:
        // only the final .slab is readable; clean an orphan before reuse.
        let tmp = self.path("tmp");
        match fs::remove_file(&tmp) {
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            other => other?,
        }
        let write = || -> Result<()> {
            let mut options = OpenOptions::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.write(true).create_new(true).open(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            check(!cancel.load(Ordering::Acquire), "Cancelled.")?;
            fs::rename(&tmp, self.path("slab"))?;
            #[cfg(unix)]
            File::open(&self.root)?.sync_all()?;
            Ok(())
        };
        if let Err(e) = write() {
            let _ = fs::remove_file(tmp);
            return Err(e);
        }
        Ok(if tie { Saved::Kept } else { Saved::Written })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::finder::memory::tests::sample;
    #[test]
    fn durable_best_and_forget_are_scoped_to_the_route() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("wos-surf-slot-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let slot = Slot {
            root: dir.clone(),
            key: [2; 32],
        };
        let other = Slot {
            root: dir.clone(),
            key: [3; 32],
        };
        let cancel = AtomicBool::new(false);
        let line = |generation, n, finish| Archive {
            generation,
            lines: vec![sample(n, finish)],
        };
        assert_eq!(
            slot.commit(&line(0, 12, false), false, &cancel)?,
            Saved::Written
        );
        assert_eq!(
            slot.commit(&line(1, 11, true), true, &cancel)?,
            Saved::Written
        );
        assert_eq!(slot.commit(&line(2, 12, true), true, &cancel)?, Saved::Kept);
        assert_eq!(
            slot.commit(&line(0, 4, false), false, &cancel)?,
            Saved::Kept
        );
        assert!(other.load().is_err());
        assert!(
            slot.commit(&line(0, 5, true), false, &AtomicBool::new(true))
                .is_err()
        );
        assert_eq!(slot.load()?.lines[0], sample(11, true));
        assert_eq!(
            slot.commit(&line(0, 10, true), false, &cancel)?,
            Saved::Written
        );
        assert_eq!(slot.load()?.lines[0], sample(10, true));
        fs::write(slot.path("slab"), [0u8; 92])?;
        assert!(slot.load().is_err());
        slot.forget(&cancel)?;
        assert!(slot.read()?.is_none());
        fs::remove_file(dir.join("writer.lock"))?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}

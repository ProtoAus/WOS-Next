// SPDX-License-Identifier: GPL-2.0-or-later
//! Everything happens in cache/update, beside the files it is for:
//!   new/        the unpacked release, before it is swapped in
//!   old/        the files it replaced, until it has proven to start
//!   aside/      files Windows still has open after going back
//!   swapping    there while files move. Found at a start: put all of old/ back
//!   trial       "NUMBER STARTS" of a release that has not proven itself yet
//!   installed   the release whose files are in the game folder
//!   refused     a release that did not start. Never tried again
use super::{Result, release::Release};
use crate::paths;
use std::{
    ffi::{CStr, c_char, c_void},
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const ROOT: &str = "cache/update";
const PROGRAM: &str = if cfg!(windows) {
    "WOS-Next.exe"
} else {
    "wosnext-rooms"
};
/// What belongs to the player. A release that brings such a path is refused.
const PLAYERS: [&str; 9] = [
    "maps",
    "fonts",
    "cfg",
    "saves",
    "runs",
    "cache",
    "screenshots",
    "logs",
    "shots",
];
/// Starts without a proof before the old version comes back.
const STARTS: u32 = 2;

pub enum Boot {
    Play,
    /// The files changed. This process is the wrong version now.
    Again,
}

fn disk(e: std::io::Error) -> String {
    format!("cannot change the game files: {e}")
}
/// One folder of the game. The tests make their own.
pub(super) struct Folder {
    game: PathBuf,
    root: PathBuf,
}
pub(super) type Files = Vec<(String, Vec<u8>, bool)>;

impl Folder {
    pub(super) fn at(game: &Path) -> Self {
        Self {
            game: game.into(),
            root: game.join(ROOT),
        }
    }
    fn read(&self, name: &str) -> Option<String> {
        let bytes = wosnext::bounded(self.root.join(name), 256).ok()?;
        String::from_utf8(bytes).ok()
    }
    /// Whole or not at all, also when the power goes out.
    fn note(&self, name: &str, text: &str) -> Result<()> {
        let temp = self.root.join(format!("{name}.tmp"));
        let mut out = File::create(&temp).map_err(disk)?;
        out.write_all(text.as_bytes())
            .and_then(|()| out.sync_all())
            .map_err(disk)?;
        drop(out);
        paths::publish(&temp, &self.root.join(name)).map_err(disk)
    }
    fn forget(&self, name: &str) {
        let _ = fs::remove_file(self.root.join(name));
    }
    fn clear(&self, name: &str) {
        let _ = fs::remove_dir_all(self.root.join(name));
    }
    fn make(&self) -> Result<()> {
        let cache = self.game.join("cache");
        for dir in [&cache, &self.root] {
            if let Err(e) = fs::create_dir(dir)
                && e.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(disk(e));
            }
            if !paths::directory(&dir.symlink_metadata().map_err(disk)?) {
                return Err("cache/update is not a folder of its own".into());
            }
        }
        Ok(())
    }
    /// None while another window of the game is at it.
    pub(super) fn lock(&self) -> Result<Option<File>> {
        self.make()?;
        let file = paths::lock_file(&self.root).map_err(disk)?;
        Ok(file.try_lock().is_ok().then_some(file))
    }
    pub(super) fn trial(&self) -> Option<(u32, u32)> {
        let text = self.read("trial")?;
        let (number, starts) = text.trim_end().split_once(' ')?;
        Some((number.parse().ok()?, starts.parse().ok()?))
    }
    pub(super) fn installed(&self) -> Option<Release> {
        Release::parse(&self.read("installed")?)
    }
    pub(super) fn refused(&self) -> Option<u32> {
        self.read("refused")?.trim_end().parse().ok()
    }

    pub(super) fn boot(&self, own: &Release) -> Boot {
        if !self.root.is_dir() {
            return Boot::Play;
        }
        let Ok(Some(_lock)) = self.lock() else {
            return Boot::Play;
        };
        if self.root.join("swapping").exists() {
            eprintln!("An update was interrupted. Going back.");
            return self.back(None);
        }
        match self.trial() {
            Some((number, starts)) if number == own.number => {
                if starts >= STARTS {
                    eprintln!("{} did not start properly. Going back.", own.tag);
                    return self.back(Some(number));
                }
                let _ = self.note("trial", &format!("{number} {}", starts + 1));
            }
            // Somebody unpacked another version over it by hand, or all is well.
            other => {
                if other.is_some() {
                    self.forget("trial");
                }
                if self.installed().is_some_and(|r| r.number != own.number) {
                    self.forget("installed");
                }
                for dir in ["new", "old", "aside"] {
                    self.clear(dir);
                }
            }
        }
        Boot::Play
    }
    /// The new version runs: the old one is no longer needed.
    pub(super) fn settle(&self) {
        if self.trial().is_some() {
            self.forget("trial");
            self.clear("old");
            self.clear("aside");
        }
    }

    /// Unpack, and let the new program answer once before it may replace this.
    pub(super) fn prepare(&self, release: &Release, files: Files) -> Result<()> {
        self.clear("new");
        let new = self.root.join("new");
        fs::create_dir(&new).map_err(disk)?;
        let mut program = false;
        for (name, bytes, run) in files {
            if !safe(&name) {
                return Err(format!("unexpected file in the release: {name}"));
            }
            program |= name == PROGRAM;
            let path = new.join(&name);
            fs::create_dir_all(path.parent().unwrap_or(&new)).map_err(disk)?;
            let mut out = File::create_new(&path).map_err(disk)?;
            out.write_all(&bytes).map_err(disk)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = if run { 0o755 } else { 0o644 };
                out.set_permissions(fs::Permissions::from_mode(mode))
                    .map_err(disk)?;
            }
            let _ = run;
            // Names may reach the disk before contents do. Only what changes
            // is moved later, so only that has to wait for the disk.
            if self.differs(&name, &bytes) {
                out.sync_all().map_err(disk)?;
            }
        }
        if !program {
            return Err("the release has no game in it".into());
        }
        let answer = ask(&new.join(PROGRAM))?;
        if answer != release.report() {
            return Err(format!("the new version does not run here: {answer:?}"));
        }
        Ok(())
    }
    fn differs(&self, name: &str, bytes: &[u8]) -> bool {
        // The server people chose stays theirs, and so does its address.
        if name.starts_with("online/") && self.game.join("online").exists() {
            // Except a second way to that very server.
            let address = "online/address";
            let same = || {
                let new = fs::read(self.root.join("new").join(address)).ok()?;
                Some(fs::read(self.game.join(address)).ok()? == new)
            };
            return name == "online/host"
                && !self.game.join(name).exists()
                && same().unwrap_or(false);
        }
        wosnext::bounded(self.game.join(name), bytes.len()).map_or(true, |old| old != bytes)
    }

    pub(super) fn swap(&self, release: &Release) -> Result<()> {
        let new = self.root.join("new");
        let mut names = vec![];
        walk(&new, "", &mut names).map_err(disk)?;
        names.retain(|name| fs::read(new.join(name)).is_ok_and(|bytes| self.differs(name, &bytes)));
        // The program goes last: until then the old one still starts.
        names.sort_by_key(|name| name == PROGRAM);
        self.clear("old");
        self.clear("aside");
        fs::create_dir(self.root.join("old")).map_err(disk)?;
        self.forget("trial");
        self.note("swapping", &release.line())?;
        let moved = names
            .iter()
            .try_for_each(|name| self.put(&new, name, "old"))
            .and_then(|()| self.note("trial", &format!("{} 0", release.number)))
            .and_then(|()| self.note("installed", &release.line()));
        if let Err(e) = moved {
            self.back(None);
            return Err(e);
        }
        self.forget("swapping");
        self.clear("new");
        Ok(())
    }
    /// One file into the game folder, and the one it replaces out of the way.
    fn put(&self, from: &Path, name: &str, keep: &str) -> Result<()> {
        let (source, target) = (from.join(name), self.game.join(name));
        let kept = self.root.join(keep).join(name);
        for path in [&target, &kept] {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir).map_err(disk)?;
            }
        }
        if target.symlink_metadata().is_ok() {
            // With a second name for the old file there is no moment without
            // one. Windows cannot replace a program that runs, only rename it.
            let linked = cfg!(unix) && fs::hard_link(&target, &kept).is_ok();
            if !linked {
                patient(|| paths::publish(&target, &kept))?;
            }
        }
        patient(|| paths::publish(&source, &target))
    }
    /// Everything in old/ where it was. Doing it twice does no harm.
    fn back(&self, refused: Option<u32>) -> Boot {
        let old = self.root.join("old");
        let mut names = vec![];
        let _ = walk(&old, "", &mut names);
        names.sort_by_key(|name| name == PROGRAM);
        self.clear("aside");
        for name in &names {
            if let Err(e) = self.put(&old, name, "aside") {
                // Keep the note: the next start tries again.
                eprintln!("{name}: {e}");
                return Boot::Play;
            }
        }
        if let Some(number) = refused {
            let _ = self.note("refused", &number.to_string());
        }
        for name in ["trial", "installed", "swapping"] {
            self.forget(name);
        }
        self.clear("new");
        // Where nothing can be deleted, starting over would never end.
        if names.is_empty() || self.trial().is_some() || self.root.join("swapping").exists() {
            Boot::Play
        } else {
            Boot::Again
        }
    }
}

/// A virus scanner may hold a new file for a moment.
fn patient(mut f: impl FnMut() -> std::io::Result<()>) -> Result<()> {
    let tries = if cfg!(windows) { 20 } else { 1 };
    let mut last = f();
    for _ in 1..tries {
        if last.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        last = f();
    }
    last.map_err(disk)
}
fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_str().ok_or(std::io::ErrorKind::InvalidData)?;
        let name = format!("{prefix}{name}");
        if entry.file_type()?.is_dir() {
            walk(&entry.path(), &format!("{name}/"), out)?;
        } else {
            out.push(name);
        }
    }
    Ok(())
}
pub(super) fn safe(name: &str) -> bool {
    let part = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && !s.ends_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
    };
    let top = name.split('/').next().unwrap_or_default();
    name.len() <= 160
        && name.split('/').all(part)
        && !PLAYERS.iter().any(|p| top.eq_ignore_ascii_case(p))
}

fn ask(program: &Path) -> Result<String> {
    let fail = |e: std::io::Error| format!("the new version does not start: {e}");
    let mut cmd = Command::new(std::path::absolute(program).map_err(fail)?);
    cmd.arg("--release")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(fail)?;
    let end = Instant::now() + Duration::from_secs(30);
    while child.try_wait().map_err(fail)?.is_none() {
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the new version does not answer".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = child.wait_with_output().map_err(fail)?;
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().into())
}

/// Name, contents and whether it is a program, without the folder around all.
pub(super) fn unpack(package: &[u8]) -> Result<Files> {
    unsafe extern "C" {
        fn unpack(
            bytes: *const u8,
            size: usize,
            out: *mut c_void,
            push: unsafe extern "C" fn(*mut c_void, *const c_char, *const u8, usize),
        ) -> i32;
        fn gunzip(bytes: *const u8, size: usize, out: *mut u8, room: usize) -> usize;
    }
    unsafe extern "C" fn push(out: *mut c_void, name: *const c_char, data: *const u8, n: usize) {
        // SAFETY: the sink outlives the one call below, and libzip's name and
        // the exact-size contents are valid until this returns.
        unsafe {
            let name = CStr::from_ptr(name).to_string_lossy().into_owned();
            let data = std::slice::from_raw_parts(data, n).to_vec();
            (*out.cast::<Files>()).push((name, data, true));
        }
    }
    const BAD: &str = "the download cannot be unpacked";
    let mut files: Files = vec![];
    if package.starts_with(b"PK") {
        // SAFETY: the sink and the package live across this synchronous call.
        let ok = unsafe {
            unpack(
                package.as_ptr(),
                package.len(),
                (&raw mut files).cast(),
                push,
            )
        };
        if ok == 0 {
            return Err(BAD.into());
        }
        files.retain(|(name, ..)| !name.ends_with('/'));
    } else {
        let mut tar = vec![0; 256 << 20];
        // SAFETY: both buffers are live and as large as stated.
        let n = unsafe { gunzip(package.as_ptr(), package.len(), tar.as_mut_ptr(), tar.len()) };
        tar.truncate(n);
        files = untar(&tar).ok_or(BAD)?;
    }
    for (name, ..) in &mut files {
        *name = name.strip_prefix("WOS-Next/").ok_or(BAD)?.into();
    }
    Ok(files)
}
/// Just what our own packing writes with GNU tar: plain files and folders, and
/// a record of its own in front of a name over 100 characters.
pub(super) fn untar(mut tar: &[u8]) -> Option<Files> {
    fn text(field: &[u8]) -> Option<&str> {
        std::str::from_utf8(field.split(|c| *c == 0).next()?).ok()
    }
    fn octal(field: &[u8]) -> Option<usize> {
        usize::from_str_radix(text(field)?.trim(), 8).ok()
    }
    let mut files = vec![];
    let mut long = None;
    loop {
        let (head, rest) = tar.split_at_checked(512)?;
        if head.iter().all(|b| *b == 0) {
            return (!files.is_empty()).then_some(files);
        }
        let blank = |i| (148..156).contains(&i);
        let sum: usize = head
            .iter()
            .enumerate()
            .map(|(i, b)| if blank(i) { 32 } else { usize::from(*b) })
            .sum();
        if octal(&head[148..156])? != sum {
            return None;
        }
        let size = octal(&head[124..136])?;
        let data = rest.get(..size)?;
        match head[156] {
            b'L' => long = Some(text(data)?.to_owned()),
            b'0' | 0 => {
                let run = octal(&head[100..108])? & 0o100 != 0;
                let name = match long.take() {
                    Some(name) => name,
                    None => text(&head[..100])?.to_owned(),
                };
                files.push((name, data.to_vec(), run));
            }
            b'5' => long = None,
            _ => return None,
        }
        tar = rest.get(size.next_multiple_of(512)..)?;
    }
}

// The game runs in its own folder, see paths::init.
fn here() -> Folder {
    Folder::at(Path::new("."))
}
/// Only a folder that looks like a download, started by its own program.
pub fn possible() -> bool {
    paths::portable()
        && std::env::current_exe().is_ok_and(|p| p.file_name().is_some_and(|n| n == PROGRAM))
}
pub fn boot(own: &Release) -> Boot {
    if possible() {
        here().boot(own)
    } else {
        Boot::Play
    }
}
pub fn settle() {
    here().settle();
}
pub fn lock() -> Result<Option<File>> {
    here().lock()
}
pub fn on_trial() -> bool {
    here().trial().is_some()
}
pub fn installed() -> Option<Release> {
    here().installed()
}
pub fn refused() -> Option<u32> {
    here().refused()
}
pub fn part() -> Result<PathBuf> {
    let folder = here();
    folder.make()?;
    Ok(folder.root.join(format!("part.{}", std::process::id())))
}
pub fn prepare(release: &Release, package: &[u8]) -> Result<()> {
    here().prepare(release, unpack(package)?)
}
pub fn swap(release: &Release) -> Result<()> {
    here().swap(release)
}

pub fn launch(args: &[String]) -> String {
    let start = || -> std::io::Result<()> {
        // Not current_exe(): on Linux that follows the old file to old/.
        let mut cmd = Command::new(std::path::absolute(PROGRAM)?);
        cmd.args(args);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            Err(cmd.exec())
        }
        #[cfg(windows)]
        {
            cmd.spawn()?;
            std::process::exit(0)
        }
    };
    let Err(first) = start() else {
        return String::new();
    };
    let folder = here();
    let number = folder.trial().map(|t| t.0);
    if number.is_some() && matches!(folder.back(number), Boot::Again) {
        let _ = start();
    }
    format!("cannot start the new version: {first}")
}

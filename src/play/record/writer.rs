// SPDX-License-Identifier: GPL-2.0-or-later
//! One thread that writes recordings, in order. A finish or a save must never
//! cost a frame, and a long run is megabytes.
use super::{
    super::board::File as Listed,
    data::{self, Piece},
    file::{self, PARTS, Run},
};
use crate::pack;
use std::{
    collections::HashSet,
    fs::{self, File, TryLockError},
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread::JoinHandle,
    time::Duration,
};

pub enum Job {
    /// A run for the leaderboard. Without a folder it stays in memory.
    Keep(Run, Option<PathBuf>),
    /// The recording that belongs to a save.
    Save(Run, PathBuf),
    Remove(PathBuf),
    /// The run under way, in case the game crashes. None: it is over.
    Live(Option<Run>, PathBuf),
    /// Make a full piece of a recording under way smaller.
    Pack(Arc<Piece>),
    /// Pieces in this folder that belong to nothing: an earlier game was ended
    /// while it wrote.
    Sweep(PathBuf),
}

type Done = Result<Listed, String>;
#[derive(Default)]
pub struct Writer {
    work: Option<(Sender<Job>, Receiver<Done>, JoinHandle<()>)>,
}

fn keep(run: Run, dir: Option<PathBuf>) -> Done {
    let Some(dir) = dir else {
        return Ok(Listed::memory(run));
    };
    let name = file::name(&run, super::now());
    // Two within a second, or a clock set back: both stay.
    let path = (1..)
        .map(|n| match n {
            1 => dir.join(format!("{name}.run")),
            n => dir.join(format!("{name}-{n}.run")),
        })
        .find(|p| !p.exists())
        .unwrap();
    match run.write(&path) {
        Ok(()) => Ok(Listed::written(path, run)),
        Err(e) => Err(format!("run recording {}: {e}", path.display())),
    }
}

/// Of these pieces, remove the ones no recording in the folder needs.
fn release(dir: &Path, parts: Vec<String>) -> pack::Result<()> {
    if parts.is_empty() {
        return Ok(());
    }
    let mut used = HashSet::new();
    for e in fs::read_dir(dir)? {
        let path = e?.path();
        if path.extension().is_some_and(|e| e == "run") {
            // One that cannot be read may need any of them: then all stay.
            used.extend(Run::parts(&path)?);
        }
    }
    for name in parts.iter().filter(|p| !used.contains(*p)) {
        match fs::remove_file(dir.join(PARTS).join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    // Goes with its last piece.
    let _ = fs::remove_dir(dir.join(PARTS));
    Ok(())
}
fn sweep(dir: &Path) -> pack::Result<()> {
    const OLD: Duration = Duration::from_secs(3600);
    let mut parts = vec![];
    for e in fs::read_dir(dir.join(PARTS))? {
        let e = e?;
        let name = e.file_name().into_string().unwrap_or_default();
        let ours = data::named(name.strip_suffix(".tmp").unwrap_or(&name));
        // Another game may be writing right now.
        let old = e.metadata()?.modified()?.elapsed().is_ok_and(|t| t > OLD);
        if ours && old {
            parts.push(name);
        }
    }
    release(dir, parts)
}
/// Write or remove the file, then the pieces only it had.
fn change(path: &Path, act: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let mut parts = Run::parts(path).unwrap_or_default();
    act()?;
    if !parts.is_empty() {
        let still = Run::parts(path).unwrap_or_default();
        let still = still.into_iter().collect::<HashSet<_>>();
        parts.retain(|p| !still.contains(p));
    }
    if let Some(dir) = path.parent()
        && let Err(e) = release(dir, parts)
    {
        eprintln!("{}: {e}", dir.display());
    }
    Ok(())
}

fn remove(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("{}: {e}", path.display()))
        }
        _ => Ok(()),
    }
}

/// This folder's run under way belongs to this game as long as the file lives:
/// two games may play the same map. The system gives it back after a crash.
pub fn own(dir: &Path) -> Result<File, String> {
    let lock = File::open(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => Err("another game plays this map".into()),
        Err(TryLockError::Error(e)) => Err(format!("{}: {e}", dir.display())),
    }
}
/// The run under way, and whether it can be kept at all.
#[derive(Default)]
struct Live {
    lock: Option<File>,
    off: bool,
    /// Something else could not be written: this may be all there is of a run.
    only: bool,
}
impl Live {
    fn write(&mut self, run: Option<Run>, path: &Path) -> Result<(), String> {
        let only = std::mem::take(&mut self.only) && run.is_none();
        if self.off || only {
            return Ok(());
        }
        let done = self.try_write(run, path);
        // Said once, not every few seconds.
        self.off = done.is_err();
        done.map_err(|e| format!("a crash would lose this run: {e}"))
    }
    fn try_write(&mut self, run: Option<Run>, path: &Path) -> Result<(), String> {
        let dir = path.parent().unwrap_or(Path::new("."));
        if self.lock.is_none() {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            self.lock = Some(own(dir)?);
        }
        change(path, || match run {
            Some(run) => run.write(path).map_err(|e| e.to_string()),
            None => remove(path),
        })
    }
}

impl Writer {
    pub fn send(&mut self, job: Job) {
        let (jobs, ..) = self.work.get_or_insert_with(|| {
            let (jobs, todo) = channel();
            let (done, results) = channel();
            let thread = std::thread::spawn(move || {
                let mut live = Live::default();
                for job in todo {
                    let said = match job {
                        Job::Keep(run, dir) => {
                            let done = keep(run, dir);
                            live.only |= done.is_err();
                            Some(done)
                        }
                        Job::Save(run, path) => {
                            let done = change(&path, || {
                                let done = run.write(&path);
                                done.map_err(|e| format!("recording of a save: {e}"))
                            });
                            live.only |= done.is_err();
                            done.err().map(Err)
                        }
                        Job::Remove(path) => change(&path, || remove(&path)).err().map(Err),
                        Job::Live(run, path) => live.write(run, &path).err().map(Err),
                        Job::Pack(piece) => {
                            piece.pack();
                            None
                        }
                        Job::Sweep(dir) => {
                            if dir.join(PARTS).is_dir()
                                && let Err(e) = sweep(&dir)
                            {
                                eprintln!("{}: {e}", dir.display());
                            }
                            None
                        }
                    };
                    if let Some(said) = said {
                        // Nobody listens any more while the game ends.
                        let _ = done.send(said);
                    }
                }
            });
            (jobs, results, thread)
        });
        let _ = jobs.send(job);
    }

    pub fn done(&self) -> Option<Done> {
        self.work.as_ref()?.1.try_recv().ok()
    }

    /// Everything asked for so far is on the disk after this.
    pub fn finish(&mut self) {
        if let Some((jobs, _, thread)) = self.work.take() {
            drop(jobs);
            let _ = thread.join();
        }
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        // Quitting right after the finish must not lose the run.
        self.finish();
    }
}

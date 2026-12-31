// SPDX-License-Identifier: GPL-2.0-or-later
//! One thread that writes recordings, in order. A finish or a save must never
//! cost a frame, and a long run is megabytes.
use super::{
    super::{
        board::File as Listed,
        saves::{
            self, Line,
            file::{self as save, Head},
        },
    },
    data::{self, Piece},
    file::{self, PARTS, Run},
};
use crate::pack;
use std::{
    collections::{HashSet, VecDeque},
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
    Save(Box<ToSave>),
    /// Saves of this folder, by number and which name their recording has.
    Forget(PathBuf, Vec<(u32, bool)>),
    Remove(PathBuf),
    /// The run under way, in case the game crashes. None: it is over.
    Live(Option<Run>, PathBuf),
    /// Make a full piece of a recording under way smaller.
    Pack(Arc<Piece>),
    /// Pieces in this folder that belong to nothing: an earlier game was ended
    /// while it wrote.
    Sweep(PathBuf),
}

/// A save on its way to the disk. There it is whole or not at all.
pub struct ToSave {
    /// To find it again when it is written.
    pub ticket: u64,
    pub dir: PathBuf,
    pub id: u32,
    pub map: String,
    pub head: Head,
    pub line: Line,
    pub run: Option<Run>,
    /// Written over an older one, whose recording had this name.
    pub over: Option<bool>,
}

/// What became of a job.
pub enum Said {
    Kept(Box<Listed>),
    Saved(u64, Result<(), String>),
    Failed(String),
}
#[derive(Default)]
pub struct Writer {
    work: Option<(Sender<Job>, Receiver<Said>, JoinHandle<()>)>,
    /// Said before the thread was last stopped.
    rest: VecDeque<Said>,
}

fn keep(run: Run, dir: Option<PathBuf>) -> Result<Listed, String> {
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
        data::remove(name, &dir.join(PARTS).join(name))?;
    }
    // Goes with its last piece.
    let _ = fs::remove_dir(dir.join(PARTS));
    Ok(())
}
/// Another game may be writing right now.
fn old(e: &fs::DirEntry) -> std::io::Result<bool> {
    const OLD: Duration = Duration::from_secs(3600);
    Ok(e.metadata()?.modified()?.elapsed().is_ok_and(|t| t > OLD))
}
/// Recordings of saves that never came to be, or were just being replaced.
fn strays(dir: &Path) -> pack::Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let Some((id, spare)) = saves::of_tape(&e.path()) else {
            continue;
        };
        let owner = saves::path(dir, id);
        // One that cannot be read may still need it.
        let needed = owner.exists() && save::spare(&owner).is_none_or(|s| s == spare);
        if !needed && old(&e)? {
            change(&e.path(), || remove(&e.path()))?;
        }
    }
    Ok(())
}
fn sweep(dir: &Path) -> pack::Result<()> {
    let mut parts = vec![];
    for e in fs::read_dir(dir.join(PARTS))? {
        let e = e?;
        let name = e.file_name().into_string().unwrap_or_default();
        let ours = data::named(name.strip_suffix(".tmp").unwrap_or(&name));
        if ours && old(&e)? {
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

/// The recording first, then the file that names it, and only then is anything
/// of an older one taken away: whenever this stops, one of the two is whole.
fn save(s: ToSave) -> Result<(), String> {
    let path = saves::path(&s.dir, s.id);
    let tape = saves::tape_path(&s.dir, s.id, s.head.spare);
    let write = || -> pack::Result<()> {
        pack::check(s.over.is_some() || !path.exists(), "file name is taken")?;
        if let Some(run) = &s.run {
            run.write(&tape)?;
            let parts = s.dir.join(PARTS);
            if parts.is_dir() {
                file::settle(&parts)?;
            }
            file::settle(&s.dir)?;
        }
        save::write(&path, &s.map, &s.head, &s.line)?;
        Ok(file::settle(&s.dir)?)
    };
    let done = write().map_err(|e| e.to_string());
    let gone = match (&done, s.over) {
        (Ok(()), Some(spare)) => saves::tape_path(&s.dir, s.id, spare),
        (Err(_), _) if save::spare(&path) != Some(s.head.spare) => tape,
        _ => return done,
    };
    // What is left behind takes room, nothing worse.
    if let Err(e) = change(&gone, || remove(&gone)) {
        eprintln!("{e}");
    }
    done
}
/// First what names a recording, then the recordings, then their pieces: any
/// number of saves for the cost of one.
fn forget(dir: &Path, all: &[(u32, bool)]) -> Result<(), String> {
    let mut parts = vec![];
    for (id, _) in all {
        remove(&saves::path(dir, *id))?;
    }
    for (id, spare) in all {
        let tape = saves::tape_path(dir, *id, *spare);
        parts.extend(Run::parts(&tape).unwrap_or_default());
        remove(&tape)?;
    }
    release(dir, parts).map_err(|e| format!("{}: {e}", dir.display()))
}

fn remove(path: &Path) -> Result<(), String> {
    file::disk::step(path).map_err(|e| format!("{}: {e}", path.display()))?;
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
                            Some(done.map_or_else(Said::Failed, |f| Said::Kept(f.into())))
                        }
                        Job::Save(s) => {
                            let ticket = s.ticket;
                            let done = save(*s);
                            live.only |= done.is_err();
                            Some(Said::Saved(ticket, done))
                        }
                        Job::Forget(dir, all) => forget(&dir, &all).err().map(Said::Failed),
                        Job::Remove(path) => {
                            let done = change(&path, || remove(&path));
                            done.err().map(Said::Failed)
                        }
                        Job::Live(run, path) => live.write(run, &path).err().map(Said::Failed),
                        Job::Pack(piece) => {
                            // Whoever writes it packs it otherwise.
                            let _ = piece.pack();
                            None
                        }
                        Job::Sweep(dir) => {
                            let strays = dir.is_dir().then(|| strays(&dir));
                            let pieces = dir.join(PARTS).is_dir().then(|| sweep(&dir));
                            for done in strays.into_iter().chain(pieces) {
                                if let Err(e) = done {
                                    eprintln!("{}: {e}", dir.display());
                                }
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

    pub fn done(&mut self) -> Option<Said> {
        let said = self.rest.pop_front();
        said.or_else(|| self.work.as_ref()?.1.try_recv().ok())
    }

    /// Everything asked for so far is on the disk after this.
    pub fn finish(&mut self) {
        if let Some((jobs, said, thread)) = self.work.take() {
            drop(jobs);
            let _ = thread.join();
            self.rest.extend(said.try_iter());
        }
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        // Quitting right after the finish must not lose the run.
        self.finish();
    }
}

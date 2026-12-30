// SPDX-License-Identifier: GPL-2.0-or-later
//! One thread that writes recordings, in order. A finish or a save must never
//! cost a frame, and a long run is megabytes.
use super::{
    super::board::File,
    data::{self, Piece},
    file::{self, PARTS, Run},
};
use crate::pack;
use std::{
    collections::HashSet,
    fs,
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
    /// Make a full piece of a recording under way smaller.
    Pack(Arc<Piece>),
    /// Pieces in this folder that belong to nothing: an earlier game was ended
    /// while it wrote.
    Sweep(PathBuf),
}

type Done = Result<File, String>;
#[derive(Default)]
pub struct Writer {
    work: Option<(Sender<Job>, Receiver<Done>, JoinHandle<()>)>,
}

fn keep(run: Run, dir: Option<PathBuf>) -> Done {
    let Some(dir) = dir else {
        return Ok(File::memory(run));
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
        Ok(()) => Ok(File::written(path, run)),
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
    let parts = Run::parts(path).unwrap_or_default();
    act()?;
    if let Some(dir) = path.parent()
        && let Err(e) = release(dir, parts)
    {
        eprintln!("{}: {e}", dir.display());
    }
    Ok(())
}

impl Writer {
    pub fn send(&mut self, job: Job) {
        let (jobs, ..) = self.work.get_or_insert_with(|| {
            let (jobs, todo) = channel();
            let (done, results) = channel();
            let thread = std::thread::spawn(move || {
                for job in todo {
                    let said = match job {
                        Job::Keep(run, dir) => Some(keep(run, dir)),
                        Job::Save(run, path) => change(&path, || {
                            let done = run.write(&path);
                            done.map_err(|e| format!("recording of a save: {e}"))
                        })
                        .err()
                        .map(Err),
                        Job::Remove(path) => change(&path, || match fs::remove_file(&path) {
                            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                                Err(format!("{}: {e}", path.display()))
                            }
                            _ => Ok(()),
                        })
                        .err()
                        .map(Err),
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

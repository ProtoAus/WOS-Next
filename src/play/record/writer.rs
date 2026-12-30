// SPDX-License-Identifier: GPL-2.0-or-later
//! One thread that writes recordings, in order. A finish or a save must never
//! cost a frame, and a long run is megabytes.
use super::{
    super::board::File,
    file::{self, Run},
};
use std::{
    fs,
    path::PathBuf,
    sync::mpsc::{Receiver, Sender, channel},
    thread::JoinHandle,
};

pub enum Job {
    /// A run for the leaderboard. Without a folder it stays in memory.
    Keep(Run, Option<PathBuf>),
    /// The recording that belongs to a save.
    Save(Run, PathBuf),
    Remove(PathBuf),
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

impl Writer {
    pub fn send(&mut self, job: Job) {
        let (jobs, ..) = self.work.get_or_insert_with(|| {
            let (jobs, todo) = channel();
            let (done, results) = channel();
            let thread = std::thread::spawn(move || {
                for job in todo {
                    let said = match job {
                        Job::Keep(run, dir) => keep(run, dir),
                        Job::Save(run, path) => match run.write(&path) {
                            Ok(()) => continue,
                            Err(e) => Err(format!("recording of a save: {e}")),
                        },
                        Job::Remove(path) => match fs::remove_file(&path) {
                            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                                Err(format!("{}: {e}", path.display()))
                            }
                            _ => continue,
                        },
                    };
                    // Nobody listens any more while the game ends.
                    let _ = done.send(said);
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

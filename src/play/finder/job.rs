// SPDX-License-Identifier: GPL-2.0-or-later
//! One local process owns its own native collision world. Its only output to
//! the desktop is a bounded visual preview; never an input or a snapshot.
use std::{
    io::BufReader,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};
use wosnext::{Result, check, commands::Map, labfeed::Batch};

pub(super) struct Job {
    child: Child,
    stream: Receiver<Batch>,
    final_frame: Option<Batch>,
    since: Instant,
}

impl Job {
    pub(super) fn start(map: &Map, target: super::Target) -> Result<Self> {
        let root = crate::paths::course_maps(map.name);
        // A game can mount the BSP and zones from different roots, but the
        // offline checker needs one canonical pair. Never show a guide for
        // another file with a matching name in a shadowed installation.
        let (_, playing) = crate::maps::find(map.name)?;
        let expected = root.join(format!("{}.bsp", map.name));
        check(
            expected.is_file() && playing.canonicalize()? == expected.canonicalize()?,
            "Use the original lowercase BSP beside the course zones for this guide.",
        )?;
        Self::spawn(
            Command::new(std::env::current_exe()?)
                .current_dir(root)
                .arg("--surf-worker")
                .arg(map.name)
                .arg(target.token()),
        )
    }

    pub(super) fn local(
        name: &str,
        target: super::Target,
        files: super::LocalFiles,
    ) -> Result<Self> {
        Self::spawn(
            Command::new(std::env::current_exe()?)
                .arg("--surf-local-worker")
                .arg(name)
                .arg(target.token())
                .arg(files.token()),
        )
    }

    fn spawn(command: &mut Command) -> Result<Self> {
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let (tx, stream) = mpsc::sync_channel(2);
        let job = Self {
            child,
            stream,
            final_frame: None,
            since: Instant::now(),
        };
        thread::Builder::new()
            .name("surf-line".into())
            .spawn(move || {
                // Late previews can be dropped. A terminal packet must never be
                // dropped or followed by more data. EOF alone isn't a success.
                while let Ok(Some(frame)) = Batch::read_from(&mut reader) {
                    if frame.final_line() {
                        if matches!(Batch::read_from(&mut reader), Ok(None)) {
                            let _ = tx.send(frame);
                        }
                        break;
                    }
                    if let Err(mpsc::TrySendError::Disconnected(_)) = tx.try_send(frame) {
                        break;
                    }
                }
            })?;
        Ok(job)
    }

    pub(super) fn poll(&mut self) -> Result<Option<Batch>> {
        check(
            self.since.elapsed() < Duration::from_secs(90),
            "Search timed out. Try a different stage.",
        )?;
        let mut latest = None;
        for _ in 0..3 {
            match self.stream.try_recv() {
                Ok(frame) if frame.final_line() => self.final_frame = Some(frame),
                Ok(frame) => latest = Some(frame),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    check(
                        self.final_frame.is_some(),
                        "No line found. Check the map and zones or try another stage.",
                    )?;
                    if let Some(status) = self.child.try_wait()? {
                        check(status.success(), "Practice search failed on replay.")?;
                        return Ok(self.final_frame.take());
                    }
                    break;
                }
            }
        }
        Ok(latest)
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        // A map switch, a replacement request and closing the game all come
        // through here. Reap even a cancelled worker. Never wait for a solve.
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Each headless game owns one native collision world. Only the worker thread
//! touches its pipes. No asset access, waiting, or simulation on the QUIC loop.
//!
//! Inputs are numbered in 15 ms slots since GO. A late batch is still the same
//! batch, and a skipped slot only means the game did not simulate then. So a
//! stall, a freeze or a new connection never ends the sequence.
use super::BATCH;
use std::{
    collections::VecDeque,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command as Process, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
pub(super) const FRAME: Duration = Duration::from_millis(15);
/// Racers one relay judges at a time, over all its tournaments.
pub(super) const LIMIT: usize = 8;
// Loading a large map takes a small server far longer than a desktop.
const OPENING: Duration = Duration::from_secs(90);
// A whole catch-up burst is a few milliseconds of work. This is a hung world.
const HUNG: Duration = Duration::from_secs(3);
// Two clocks drift apart by tens of milliseconds over a long round.
const EARLY: Duration = Duration::from_millis(500);
const QUEUE: usize = 8192;

pub(super) struct Config {
    executable: PathBuf,
    pub(super) maps: PathBuf,
    contract: [u8; 16],
    count: Arc<AtomicUsize>,
}
impl Config {
    pub(super) fn new(exe: &Path, root: &Path, contract: [u8; 16]) -> crate::Result<Self> {
        let executable = exe.canonicalize()?;
        let maps = root.canonicalize()?;
        if !executable.is_file() || !maps.is_dir() {
            return Err("Invalid cup checker or map root".into());
        }
        Ok(Self {
            executable,
            maps,
            contract,
            count: Default::default(),
        })
    }
    /// Cheap, and enough to refuse most maps before anybody votes on them.
    /// The caller has validated the name.
    pub(super) fn has(&self, map: &str) -> bool {
        self.maps.join(format!("{map}.bsp")).is_file()
    }
}
struct Permit(Arc<AtomicUsize>);
impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

type Frames = Vec<[u8; 24]>;
// Validate before writing the worker pipe. Bad client input is not a checker
// outage and must not cause other racers' results to be thrown away.
fn valid_input(f: &[u8; 24]) -> bool {
    let axis = |i: usize| f32::from_le_bytes(f[i * 4..i * 4 + 4].try_into().unwrap());
    axis(0).abs() <= 32_000.
        && axis(1).abs() <= 32_000.
        && matches!(axis(2), -450. | 0. | 450.)
        && axis(3).abs() <= 89.
        && axis(4).abs() <= 360.
        && f[20] < 8
        && f[21] <= 2
        && f[22..] == [0, 0]
}
#[derive(Clone, Copy, Debug)]
pub(super) enum Event {
    Loaded([u8; 32]),
    Tick {
        received: Instant,
        slot: u32,
        phase: u8,
        elapsed: u64,
        progress: Option<u16>,
    },
}
enum Record {
    Loaded([u8; 32]),
    Tick(u8, u64, Option<u16>),
}
/// The process died, hung, or never opened the map.
#[derive(Debug)]
pub(super) struct Fault;

struct ProcessSlot(Arc<Mutex<Option<Child>>>);
impl Drop for ProcessSlot {
    fn drop(&mut self) {
        if let Some(p) = self.0.lock().unwrap().as_mut() {
            let _ = p.kill();
        }
    }
}
/// Bounded by both simulation ticks and arrival times. No client clock fields.
pub(super) struct Judge {
    input: mpsc::SyncSender<Frames>,
    output: mpsc::Receiver<Record>,
    pending: VecDeque<(Instant, u32)>,
    /// First slot not received yet. The client resends from here.
    pub next: u32,
    /// The simulated rider is not where the real one is. Skip everything up
    /// to the next restart at the main start, which puts both there.
    pub waiting: bool,
    opened: Instant,
    pub build: Option<[u8; 32]>,
    _slot: ProcessSlot,
}
impl Judge {
    /// None while earlier processes are still closing. Try again later.
    pub fn spawn(config: &Config, map: &str, now: Instant) -> Option<Self> {
        let permit = Permit(config.count.clone());
        if config.count.fetch_add(1, Ordering::Relaxed) > 2 * LIMIT {
            return None;
        }
        let mut cmd = Process::new(&config.executable);
        cmd.env_clear()
            .args(["--cup"])
            .arg(&config.maps)
            .arg(map)
            .arg(std::str::from_utf8(&config.contract).ok()?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let (input, rx) = mpsc::sync_channel::<Frames>(QUEUE / 4);
        let (tx, output) = mpsc::channel();
        let slot = ProcessSlot(Arc::default());
        let worker = slot.0.clone();
        std::thread::Builder::new()
            .name("cup-simulation".into())
            .spawn(move || {
                let _permit = permit;
                let Ok(mut child) = cmd.spawn() else {
                    return;
                };
                let mut writer = child.stdin.take().unwrap();
                let mut reader = child.stdout.take().unwrap();
                {
                    let mut guard = worker.lock().unwrap();
                    if Arc::strong_count(&worker) == 1 {
                        drop(guard);
                        let _ = child.kill();
                        let _ = child.wait();
                        return;
                    }
                    *guard = Some(child);
                }
                let _ = (|| -> Option<()> {
                    let mut head = [0; 36];
                    reader.read_exact(&mut head).ok()?;
                    if &head[..4] != b"JDG1" {
                        return None;
                    }
                    tx.send(Record::Loaded(head[4..].try_into().ok()?)).ok()?;
                    while let Ok(batch) = rx.recv() {
                        writer.write_all(batch.as_flattened()).ok()?;
                        for _ in batch {
                            let mut record = [0; 11];
                            reader.read_exact(&mut record).ok()?;
                            let progress = u16::from_le_bytes(record[9..].try_into().ok()?);
                            tx.send(Record::Tick(
                                record[0],
                                u64::from_le_bytes(record[1..9].try_into().ok()?),
                                (progress <= 1000).then_some(progress),
                            ))
                            .ok()?;
                        }
                    }
                    Some(())
                })();
                let child = worker.lock().unwrap().take();
                if let Some(mut p) = child {
                    let _ = p.kill();
                    let _ = p.wait();
                }
            })
            .ok()?;
        Some(Self {
            input,
            output,
            pending: Default::default(),
            next: 0,
            waiting: true,
            opened: now,
            build: None,
            _slot: slot,
        })
    }
    /// Returns how far behind the race clock this batch is. An error drops the
    /// batch and waits for a restart; it never blocks the batches after it.
    pub fn push(
        &mut self,
        go: Instant,
        now: Instant,
        mut first: u32,
        mut frames: Frames,
        allowed: Duration,
    ) -> Result<Duration, &'static str> {
        let end = first
            .checked_add(frames.len() as u32)
            .filter(|_| (1..=BATCH).contains(&frames.len()))
            .ok_or("Invalid input sequence")?;
        let time = now.saturating_duration_since(go);
        let late = time.saturating_sub(FRAME * end);
        // Sent again after a reconnect. The part already simulated counts once.
        let known = self.next.saturating_sub(first) as usize;
        if known >= frames.len() {
            return Ok(late);
        }
        frames.drain(..known);
        first += known as u32;
        if FRAME * end > time + EARLY {
            self.waiting = true;
            return Err("Run not counted: your game is ahead of the race clock. Restart.");
        }
        self.next = end;
        if late > allowed {
            self.waiting = true;
            return Err("Run not counted: too far behind the race clock. Restart.");
        }
        if !frames.iter().all(valid_input) {
            self.waiting = true;
            return Err("Run not counted: invalid movement controls. Restart.");
        }
        if self.build.is_none() {
            self.waiting = true;
            return Ok(late);
        }
        if self.waiting {
            let Some(start) = frames.iter().position(|f| f[21] == 2) else {
                return Ok(late);
            };
            frames.drain(..start);
            first += start as u32;
        }
        let count = frames.len() as u32;
        if self.pending.len() + frames.len() > QUEUE || self.input.try_send(frames).is_err() {
            self.waiting = true;
            return Err("Run not counted: the server is busy. Restart.");
        }
        self.waiting = false;
        self.pending
            .extend((first..first + count).map(|slot| (now, slot)));
        Ok(late)
    }
    pub fn poll(&mut self, now: Instant) -> Result<Option<Event>, Fault> {
        match self.output.try_recv() {
            Ok(Record::Loaded(hash)) => {
                self.build = Some(hash);
                Ok(Some(Event::Loaded(hash)))
            }
            Ok(Record::Tick(phase, elapsed, progress)) => {
                let (received, slot) = self.pending.pop_front().ok_or(Fault)?;
                Ok(Some(Event::Tick {
                    received,
                    slot,
                    phase,
                    elapsed,
                    progress,
                }))
            }
            Err(mpsc::TryRecvError::Disconnected) => Err(Fault),
            Err(_) if self.build.is_none() && now.duration_since(self.opened) > OPENING => {
                Err(Fault)
            }
            Err(_)
                if self
                    .pending
                    .front()
                    .is_some_and(|(at, _)| now.duration_since(*at) > HUNG) =>
            {
                Err(Fault)
            }
            Err(_) => Ok(None),
        }
    }
    pub fn pending_through(&self, until: Instant) -> bool {
        self.pending.front().is_some_and(|&(t, _)| t <= until)
    }
    /// Everything accepted so far has been judged.
    pub fn drained(&self) -> bool {
        self.pending.is_empty()
    }
}

#[test]
fn malformed_controls_do_not_reach_the_checker() {
    let mut frame = [0; 24];
    assert!(valid_input(&frame));
    frame[12..16].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(!valid_input(&frame));
    frame = [0; 24];
    frame[22] = 1;
    assert!(!valid_input(&frame));
}

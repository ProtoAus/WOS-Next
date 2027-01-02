// SPDX-License-Identifier: GPL-2.0-or-later
//! Off-frame supervisor. Only previews and the final verified outcome reach
//! the renderer. A killed child never publishes its work to the guide store.
use super::{
    LocalFiles, Target,
    memory::{Archive, PROTOCOL, Saved, Slot},
};
use std::{
    io::{BufReader, Read},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};
use wosnext::{
    Result, check,
    commands::Map,
    labfeed::Batch,
    labmemory::{Mode, Stop},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Search(Mode),
    Deep,
    Forget,
}
impl Action {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "find" => Self::Search(Mode::Fresh),
            "cold" => Self::Search(Mode::Off),
            "deep" => Self::Deep,
            "load" => Self::Search(Mode::Watch),
            "resume" => Self::Search(Mode::Resume),
            "forget" => Self::Forget,
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Search(Mode::Watch) => "Loading",
            Self::Search(Mode::Resume) => "Resuming",
            Self::Forget => "Forgetting",
            Self::Deep => "Deep search:",
            _ => "Searching",
        }
    }
}

pub(super) struct Report {
    pub mode: Mode,
    pub storage: Saved,
    pub stop: Stop,
    pub resumed: u32,
    pub gates: usize,
    pub stage: usize,
    pub approaches: usize,
}
impl Report {
    pub fn fresh(&self) -> bool {
        matches!(self.mode, Mode::Fresh | Mode::Off)
    }
}
pub(super) enum Event {
    Preview(Batch),
    Done(Batch, Report),
    Forgotten,
}
type Message = std::result::Result<Event, String>;

#[derive(Default)]
struct Control {
    cancelled: AtomicBool,
    child: Mutex<Option<Child>>,
}
impl Control {
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
    // Never hold the lock while waiting on a solve, a pipe or disk IO.
    fn reap(&self, abort: bool) -> Result<()> {
        if abort {
            self.cancel();
        }
        loop {
            {
                let mut slot = self.child.lock().unwrap();
                if let Some(status) = slot.as_mut().unwrap().try_wait()? {
                    *slot = None;
                    return check(
                        status.success(),
                        "Guide replay failed. Check map and timer, or find a fresh line.",
                    );
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

pub(super) struct Job {
    pub action: Action,
    control: Arc<Control>,
    stream: Receiver<Message>,
    since: Instant,
}

impl Job {
    pub fn start(
        name: &str,
        target: Target,
        local: Option<LocalFiles>,
        action: Action,
    ) -> Result<Self> {
        let control = Arc::new(Control::default());
        let supervisor = control.clone();
        let (tx, stream) = mpsc::sync_channel(2);
        let name = name.to_owned();
        thread::Builder::new()
            .name("surf-line".into())
            .spawn(move || {
                let result = run(&name, target, local, action, &supervisor, &tx);
                let _ = tx.send(result.map_err(|e| e.to_string()));
            })?;
        Ok(Self {
            action,
            control,
            stream,
            since: Instant::now(),
        })
    }
    pub fn poll(&mut self) -> Result<Option<Event>> {
        check(
            self.since.elapsed()
                < Duration::from_secs(if self.action == Action::Deep { 900 } else { 90 }),
            "Search timed out. Try a different stage.",
        )?;
        let mut latest = None;
        for _ in 0..3 {
            match self.stream.try_recv() {
                Ok(Ok(event @ Event::Preview(_))) => latest = Some(event),
                Ok(Ok(event)) => return Ok(Some(event)),
                Ok(Err(e)) => return Err(e.into()),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Err("Guide worker stopped.".into()),
            }
        }
        Ok(latest)
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.control.cancel();
    }
}

/// Use the same job, route checks and save transaction as the desktop. No
/// renderer, public TAS client, login, or special trust for a saved result.
pub(crate) fn headless(args: &[String]) -> Result<()> {
    let [_, verb, name, token] = args else {
        return Err("--surf-search find|deep|cold|load|resume|forget MAP main|N|bN".into());
    };
    let action = Action::parse(verb).ok_or("Unknown SurfLab action.")?;
    let target = Target::parse(token, true, (0, 1))?;
    check(target.token() == *token, "Use a canonical SurfLab route.")?;
    let (id, path) = crate::maps::find(name)?;
    let canonical = id.to_ascii_lowercase();
    let root = crate::paths::course_maps(&canonical);
    let files = if !crate::maps::compat::course(&canonical)
        || crate::maps::compat::local_revision(&root, &canonical)
    {
        let mut bsp = [0; 32];
        crate::maps::read_bsp(&id, &path, false, true, Some(&mut bsp))?;
        let zone = wosnext::course::Course::local_identified(&root, &canonical)
            .ok()
            .map(|(_, z)| z);
        Some(LocalFiles::new(bsp, zone))
    } else {
        None
    };
    let mut job = Job::start(&id, target, files, action)?;
    let start = Instant::now();
    loop {
        match job.poll()? {
            Some(Event::Forgotten) => {
                println!("SurfLab {id} {token}: forgotten");
                return Ok(());
            }
            Some(Event::Done(b, r)) => {
                let pos = b.lead.last().unwrap().pos;
                println!(
                    "SurfLab {id} {token}: {:?} mode={:?} storage={:?} ticks={} stage={} gates={} stop={:?} steps={} rounds={} approaches={} resumed={} terminal={pos:?} wall_ms={}",
                    b.phase,
                    r.mode,
                    r.storage,
                    b.lead.len() - 1 - b.zero,
                    r.stage,
                    r.gates,
                    r.stop,
                    b.steps,
                    b.round,
                    r.approaches,
                    r.resumed,
                    start.elapsed().as_millis()
                );
                return Ok(());
            }
            _ => thread::sleep(Duration::from_millis(10)),
        }
    }
}

/// Set for a local worker that only looks for a path on a map which another
/// worker has to ride.
pub(super) const SCOUT: &str = "WOS_LAB_SCOUT";

fn scout(
    name: &str,
    route: &str,
    control: &Control,
    tx: &SyncSender<Message>,
) -> Result<(Batch, Archive)> {
    let (id, file) = crate::maps::find(name)?;
    let root = crate::paths::course_maps(&id.to_ascii_lowercase());
    let mut bsp = [0; 32];
    crate::maps::read_bsp(&id, &file, false, true, Some(&mut bsp))?;
    let (_, zone) = wosnext::course::Course::local_identified(&root, &id.to_ascii_lowercase())?;
    let token = LocalFiles::new(bsp, Some(zone)).token();
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.args(["--surf-local-worker", &id, route, &token])
        .env("WOS_LAB_DEEP", "1")
        .env(SCOUT, "1");
    let empty = Archive::default();
    let (frame, archive, ..) = converse(cmd, Some("find"), control, tx, |w| empty.send(w))?;
    check(!archive.lines.is_empty(), "No timed path.")?;
    Ok((frame, archive))
}

/// Run one worker to its end. Previews go to the game as they come.
fn converse(
    mut cmd: Command,
    request: Option<&str>,
    control: &Control,
    tx: &SyncSender<Message>,
    ask: impl FnOnce(ChildStdin) -> Result<()>,
) -> Result<(Batch, Archive, Stop, u32)> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x4000);
    } // BELOW_NORMAL_PRIORITY_CLASS
    if let Some(request) = request {
        cmd.env(PROTOCOL, request).stdin(Stdio::piped());
    } else {
        cmd.env_remove(PROTOCOL).stdin(Stdio::null());
    }
    let mut child = cmd.stdout(Stdio::piped()).spawn()?;
    let input = child.stdin.take();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    *control.child.lock().unwrap() = Some(child);
    let receive = || -> Result<_> {
        check(!control.cancelled.load(Ordering::Acquire), "Cancelled.")?;
        if let Some(w) = input {
            ask(w)?;
        }
        loop {
            let frame = Batch::read_from(&mut reader)?
                .ok_or("No line found. Check the map and zones or try a fresh search.")?;
            if frame.final_line() {
                let (archive, stop, resumed) = if request.is_none() {
                    check(
                        reader.read(&mut [0])? == 0,
                        "Unexpected data after final guide.",
                    )?;
                    (Archive::default(), Stop::Unknown, 0)
                } else {
                    Archive::receive(&mut reader, &frame)?
                };
                return Ok((frame, archive, stop, resumed));
            }
            // Only live previews may be dropped; the result is delivered once.
            let _ = tx.try_send(Ok(Event::Preview(frame)));
        }
    };
    let result = receive();
    let status = control.reap(result.is_err());
    let result = result?;
    status?;
    check(!control.cancelled.load(Ordering::Acquire), "Cancelled.")?;
    Ok(result)
}

fn run(
    name: &str,
    target: Target,
    local: Option<LocalFiles>,
    action: Action,
    control: &Control,
    tx: &SyncSender<Message>,
) -> Result<Event> {
    let mut cmd = Command::new(std::env::current_exe()?);
    let route = target.token();
    let slot = if let Some(files) = local {
        let token = files.token();
        cmd.args(["--surf-local-worker", name, &route, &token]);
        Slot::new(true, name, &token, &route)
    } else {
        let map = Map::named(name).ok_or("No search for this map.")?;
        let root = crate::paths::course_maps(map.name);
        let (_, playing) = crate::maps::find(map.name)?;
        let expected = root.join(format!("{}.bsp", map.name));
        check(
            expected.is_file() && playing.canonicalize()? == expected.canonicalize()?,
            "Use the original lowercase BSP beside the course zones for this guide.",
        )?;
        cmd.current_dir(&root)
            .args(["--surf-worker", map.name, &route]);
        let zone = wosnext::bounded(root.join(format!("zones/local/{}.json", map.name)), 16384)?;
        Slot::new(
            false,
            map.name,
            &format!("{}{}", map.hash, wosnext::hash(&zone)),
            &route,
        )
    };
    cmd.env_remove("WOS_LAB_DEEP").env_remove(SCOUT);
    let mode = match action {
        Action::Deep => {
            cmd.env("WOS_LAB_DEEP", "1");
            Mode::Fresh
        }
        Action::Search(mode) => mode,
        Action::Forget => {
            slot?.forget(&control.cancelled)?;
            return Ok(Event::Forgotten);
        }
    };
    let prior = match mode {
        Mode::Watch | Mode::Resume => slot.as_ref().map_err(|e| e.to_string())?.load()?,
        _ => Archive::default(),
    };
    // The native mover is exact but slow. Let the local one look for a way
    // first. Without one the native search starts from nothing, as it used to.
    let path = if action == Action::Deep && local.is_none() {
        let found = scout(name, &route, control, tx);
        check(!control.cancelled.load(Ordering::Acquire), "Cancelled.")?;
        found.ok()
    } else {
        None
    };
    let request = match mode {
        Mode::Off => None,
        Mode::Watch => Some("load"),
        Mode::Resume => Some("resume"),
        _ if path.is_some() => Some("follow"),
        _ => Some("find"),
    };
    let (frame, archive, stop, resumed) = converse(cmd, request, control, tx, |mut w| {
        if let Some((frame, archive)) = &path {
            frame.write_to(&mut w)?;
            return archive.send(w);
        }
        prior.send(w)
    })?;
    let storage = match mode {
        Mode::Off => Saved::Disabled,
        Mode::Watch => Saved::Loaded,
        _ => slot
            .and_then(|s| s.commit(&archive, mode == Mode::Resume, &control.cancelled))
            .unwrap_or_else(|e| {
                eprintln!("SurfLab save: {e}");
                Saved::Unavailable
            }),
    };
    let (stage, gates) = archive
        .lines
        .first()
        .or_else(|| prior.lines.first())
        .map_or((0, 0), |l| (l.stage, l.gates));
    let approaches = archive.lines.len().saturating_sub(1);
    Ok(Event::Done(
        frame,
        Report {
            mode,
            storage,
            stop,
            resumed,
            stage,
            gates,
            approaches,
        },
    ))
}

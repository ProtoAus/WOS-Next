// SPDX-License-Identifier: GPL-2.0-or-later
//! The input recorder. A run that nobody recorded can never be checked later
//! or watched, so each one keeps every mouse movement and bound key with its
//! time and device, next to what the movement got from them. Loading a save or
//! rewinding takes the recording back to that moment and goes on from there.
//! Files stay on this computer. Nothing typed into the console or a menu is
//! ever recorded. The run so far goes to the disk every few seconds, so that
//! hours of it survive a crash.
pub mod check;
mod data;
pub(super) mod export;
pub mod file;
pub(super) mod local;
pub mod snap;
#[cfg(test)]
pub(in crate::play) mod tests;
mod writer;

use super::{
    Cmd, Game, Player,
    history::Local,
    look_settings,
    saves::file::{Carried, Head},
    turn,
};
use crate::{
    console::Console,
    course::{Attempt, Kind},
    pack::*,
    telemetry::STEP,
    video::Event,
};
use check::Replay;
use file::{Item, Pace, Run, Split, Time, Trace, rules};
use snap::Snap;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
pub use writer::{Job, Said, ToSave, own};

unsafe extern "C" {
    fn motion_carried(out: *mut f32) -> i32;
    fn motion_start(p: *const Player, carried: *const f32) -> i32;
}

/// Input from before the clock starts: up to ten seconds in the start zone. A
/// rewind goes back no further either.
const LEAD: u32 = 667;
const MARK: u32 = 64;
/// A snapshot about once a minute. Each is half a kilobyte.
const SNAP: u32 = 4096;
/// Ticks from one try to the next for the snapshot a save takes with it: how
/// far a load has to fly after a new start of the game, about a millisecond.
const NEAR: u32 = 64;
/// Ticks between two writings of the run so far: five seconds.
const LIVE: u64 = 333;
/// Seconds on the clock. A shorter run is nothing to go back to after a crash.
const WORTH: f64 = 20.;
/// Its name in the folder of the runs. Only there after a crash.
pub const LIVE_FILE: &str = "live.run";

#[derive(Default)]
enum Checkpoint {
    #[default]
    Empty,
    Written(u64),
    // Still on disk for cleanup, but not a deadline on the new timeline.
    Replace,
}

impl Checkpoint {
    fn branch(&mut self) {
        if matches!(self, Self::Written(_)) {
            *self = Self::Replace;
        }
    }

    fn due(&self, tick: u64) -> bool {
        match *self {
            Self::Written(previous) => tick.saturating_sub(previous) >= LIVE,
            Self::Empty | Self::Replace => true,
        }
    }
}

fn recoverable(a: &Attempt) -> bool {
    a.running() && a.kinds()[0] != Kind::Practice && a.clock().is_some_and(|t| t >= WORTH)
}

#[derive(Default)]
pub struct Recorder {
    map: String,
    // Local times stay out of the native runs/<map>/*.run queue. Only the
    // separate, command-only recorder can make a local submission candidate.
    local: bool,
    evidence: Option<local::Session>,
    // Spawn can place the player before open_runs enables recording.
    local_start: Option<(u64, (usize, usize))>,
    pub map_bytes: u64,
    pub dir: Option<PathBuf>,
    /// The clock of the event or tick being handled, in SDL's nanoseconds.
    pub now: u64,
    tape: Option<Tape>,
    // Ended within the last ten seconds, and the tick of that: a rewind may
    // lead back into one of them.
    old: Vec<(u64, Tape)>,
    /// The try before this one, however long ago: to look back at after a fail.
    last: Option<Tape>,
    made: u64,
    player: String,
    before: Attempt,
    finished: bool,
    // The file can outlive the branch it was written from.
    live: Checkpoint,
    // System number and name, asked once per map: a name costs a call.
    known: Vec<(bool, u32, String)>,
    // All input since the last restart.
    since: export::Since,
    pub writer: writer::Writer,
    #[cfg(test)]
    pub last_kept: Option<Run>,
    /// Ticks from one snapshot to the next.
    #[cfg(test)]
    pub snap_every: Option<u32>,
}

/// As the reader will have it, so only surprises are written.
#[derive(Clone, Copy, Default)]
struct State {
    view: Player,
    look: Option<[f32; 3]>,
    moves: Option<([f32; 3], u8)>,
    rules: Option<[f32; 9]>,
    from: Option<u8>,
    trace: Trace,
    pace: Pace,
    /// Bytes up to the end of the last stage.
    split: usize,
    /// The timer when its clock last ran, and after how many ticks that was.
    timed: Option<(u32, Attempt)>,
    /// A finished run is in it. The next one gets its own.
    done: bool,
}

/// A recording under way. A save has one of these as well: all up to there.
#[derive(Clone)]
pub struct Tape {
    id: u64,
    pub run: Run,
    state: State,
    last: u64,
    /// The last moment that a snapshot holds whole. Only copies get it: a long
    /// recording has one a minute.
    near: Option<Arc<Snap>>,
    // Keeps count but no input: recording is off, or could not begin.
    mute: bool,
    // After noclip or setpos: only to go back in. Never a time, never a file
    // of its own.
    practice: bool,
    // Stage times that are in a file by now, or that another tape looks after.
    kept: usize,
}

/// Of a run that is worth no time.
fn practice(a: &Attempt) -> bool {
    a.kinds()[usize::from(a.handed_over())] == Kind::Practice
}

/// A try of the player's own, to go back in.
#[derive(Clone)]
pub struct Own {
    pub run: Arc<Run>,
    pub time: Time,
    /// Its clock began after this tick. In practice all of it is shown.
    pub from: u32,
    /// The one under way.
    pub now: bool,
}

/// A moment on a tape, for the rewind.
#[derive(Clone, Copy)]
pub struct Mark {
    id: u64,
    len: usize,
    ticks: u32,
    splits: usize,
    cuts: usize,
    clean: u32,
    state: State,
    gap: u64,
    since: Option<export::Mark>,
}

/// The map a recording was made on.
pub fn map(path: &Path) -> Result<String> {
    Ok(Run::head(path)?.0.map)
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}
/// What the mover keeps between ticks, and whether that is all there is to it.
pub fn carried() -> (Carried, bool) {
    let mut out = Carried::default();
    let whole = unsafe { motion_carried(out.as_mut_ptr()) } != 0;
    (out, whole)
}

/// Give the mover back what carried() read. False if it makes no sense.
pub fn start(p: &Player, carried: &Carried) -> bool {
    unsafe { motion_start(p, carried.as_ptr()) != 0 }
}

impl Tape {
    /// The recording beside a save, if it is the one that was made with it.
    pub fn read(path: &Path, wanted: (usize, u32)) -> Option<Self> {
        let run = Run::read(path).ok()?;
        ((run.data.len(), run.ticks) == wanted).then(|| Self::of(run))
    }
    pub fn of(run: Run) -> Self {
        Self {
            id: 0,
            state: State::default(),
            last: 0,
            near: None,
            mute: run.data.len() == 0,
            practice: run.start.attempt.is_some_and(|a| practice(&a)),
            kept: run.splits.len(),
            run,
        }
    }
    /// All of a recording up to the moment `r` has played it to, to go on from
    /// there. `clean`: the last tick on which the stage was. None: the course
    /// is over there, and nothing goes on.
    pub fn until(r: &Replay, g: &Game, clean: u32) -> Option<Self> {
        let a = g.course.as_ref()?.attempt();
        if a.over() {
            return None;
        }
        let mut run = Run::clone(&r.run);
        run.truncate(r.pos());
        run.ticks = r.ticks;
        run.splits.retain(|s| s.tick <= r.ticks);
        // One at this very tick comes after this moment.
        run.cuts.retain(|&c| c < r.ticks);
        run.clean = clean;
        (run.time, run.end) = (None, None);
        let mut out = Self::of(run);
        out.flown(r, g);
        out.practice = practice(&a);
        // As a save has it: where it is, for whoever checks the run.
        if !r.marked {
            out.mark(g.record.now, &g.player);
        }
        out.run.data.seal();
        Some(out)
    }
    /// `r` has played all of it: go on as if the recorder had been there.
    pub fn flown(&mut self, r: &Replay, g: &Game) {
        let (look, trace, pace) = r.knows();
        let a = g.course.as_ref().map(|c| c.attempt()).unwrap_or_default();
        self.state = State {
            view: g.player,
            look,
            trace,
            pace,
            split: self.run.data.len(),
            timed: a.clock().map(|_| (r.ticks, a)),
            done: a.handed_over(),
            ..State::default()
        };
        self.last = g.record.now;
    }
    /// A save made in practice goes on in practice, whatever its recording was.
    pub fn in_practice(mut self, a: Option<Attempt>) -> Self {
        self.practice |= a.is_some_and(|a| practice(&a));
        self
    }
    /// Something to go back in: half a second on the clock, or a second of
    /// practice.
    fn worth(&self) -> bool {
        let clock = |(_, a): (u32, Attempt)| a.clock().unwrap_or(0.) >= 0.5;
        !self.mute && (self.state.timed.is_some_and(clock) || self.practice && self.run.ticks > 66)
    }
    fn put(&mut self, item: Item) {
        if self.mute {
            return;
        }
        if let Some(us) = item.us() {
            self.state.pace.time(self.run.ticks, us);
        }
        item.put(self.run.data.tail());
    }
    /// Microseconds since the last stamp. A late event may go back a little.
    fn stamp(&mut self, at: u64) -> i64 {
        let us = (at / 1000) as i64 - (self.last / 1000) as i64;
        self.last = at;
        us
    }
    fn mark(&mut self, at: u64, p: &Player) {
        let us = self.stamp(at);
        self.put(Item::Mark(us, p.pos, Some(p.vel)));
    }
    fn silence(&mut self) {
        self.mute = true;
        self.run.truncate(0);
    }
    fn snap(&self, p: &Player, local: Local) -> Snap {
        let ticks = self.run.ticks;
        Snap {
            at: self.run.data.len(),
            ticks,
            player: *p,
            carried: carried().0,
            local: local.counted(ticks.into()),
            look: self.state.look.unwrap_or_default(),
            trace: self.state.trace,
            pace: self.state.pace.from(ticks),
        }
    }
    /// How many parts the run, or only its current stage, was flown in.
    fn parts(&self, kind: Kind, stage: bool) -> u32 {
        let r = &self.run;
        let from = if stage { r.clean } else { 0 };
        let cuts = r.cuts.iter().filter(|&&c| c >= from).count() as u32;
        let earlier = if from == 0 { r.earlier } else { 0 };
        match kind {
            Kind::Clean => 1,
            _ => 1 + (cuts + earlier).max(1),
        }
    }
    /// For a copy: with this one it is never far from a snapshot to its end.
    fn with_near(mut self) -> Self {
        let last = self.run.snaps.last().map_or(0, |s| s.at);
        self.run.snaps.extend(self.near.take_if(|s| s.at > last));
        self
    }
    /// Back at a save or an earlier moment.
    fn cut(&mut self, at: u64, item: Item) {
        self.run.cuts.push(self.run.ticks);
        self.last = at;
        self.put(item);
    }
}

impl Recorder {
    #[cfg(test)]
    pub fn open(&mut self, map: &str, disk: bool) {
        self.open_map(map, disk, false);
    }
    pub(super) fn open_map(&mut self, map: &str, disk: bool, local: bool) {
        self.stop(0);
        self.local = local;
        self.evidence = None;
        self.old.clear();
        self.last = None;
        self.known.clear();
        self.map = map.to_owned();
        self.map_bytes = crate::maps::find(map)
            .and_then(|(_, path)| Ok(std::fs::metadata(path)?.len()))
            .unwrap_or(0);
        let folder = if local { "runs/local" } else { "runs" };
        self.dir = disk.then(|| Path::new(folder).join(map));
        if let Some(dir) = &self.dir {
            self.writer.send(Job::Sweep(dir.clone()));
        }
    }

    fn new_tape(&mut self, start: Head, mute: bool) -> Tape {
        self.made += 1;
        Tape {
            id: self.made,
            run: Run {
                map: self.map.clone(),
                motion: if self.local {
                    "local-time"
                } else {
                    file::MOTION
                }
                .into(),
                start: Head {
                    created: now(),
                    map_bytes: self.map_bytes,
                    ..start
                },
                ..Run::default()
            },
            state: State {
                view: start.player,
                trace: Trace::at(start.player.pos),
                ..State::default()
            },
            last: self.now,
            near: None,
            mute,
            practice: start.attempt.is_some_and(|a| practice(&a)),
            kept: 0,
        }
    }

    pub fn keep(&mut self, run: Run) {
        #[cfg(test)]
        {
            self.last_kept = Some(run.clone());
        }
        self.writer.send(Job::Keep(run, self.dir.clone()));
    }

    /// Stages completed in a run that goes nowhere from here still count.
    pub fn leave(&mut self) {
        let Some(t) = &mut self.tape else { return };
        let Some(last) = t.run.splits.last().filter(|_| t.run.splits.len() > t.kept) else {
            return;
        };
        let ticks = last.tick;
        let mut run = t.run.clone();
        run.player.clone_from(&self.player);
        run.truncate(t.state.split.min(run.data.len()));
        run.ticks = ticks;
        run.cuts.retain(|&c| c <= ticks);
        t.kept = t.run.splits.len();
        self.keep(run);
    }

    /// The player was put somewhere else, or what follows has no time.
    pub fn stop(&mut self, tick: u64) {
        self.leave();
        self.settled();
        self.finished = false;
        self.shelve();
        if let Some(t) = self.tape.take() {
            self.old.push((tick, t));
        }
    }

    /// The try that ends here stays, to look back at.
    fn shelve(&mut self) {
        if let Some(t) = self.tape.as_ref().filter(|t| t.worth()) {
            self.last = Some(t.clone());
        }
    }

    /// The try under way up to here, or the one before it: which of the two the
    /// player means, or with `other` the other one.
    pub fn own(&self, p: &Player, other: bool) -> Option<Own> {
        // Just begun again, or waiting for a start: it is about the last try.
        const NEW: f64 = 5.;
        let going = self.tape.as_ref().filter(|t| !t.mute && t.run.ticks > 0);
        let new = going.filter(|t| t.worth()).is_none_or(|t| {
            let clock = t.state.timed.and_then(|(_, a)| a.clock());
            !t.practice && clock.unwrap_or(0.) < NEW
        });
        let last = (new && self.last.is_some()) != other;
        let tape = if last {
            self.last.clone()?
        } else {
            going?;
            self.copied(p)?
        };
        let (ran, a) = tape.state.timed.unwrap_or_default();
        let ticks = (a.clock().unwrap_or(0.) / STEP.as_secs_f64()).round() as u32;
        let from = ran.saturating_sub(ticks);
        let (kind, from, ticks) = match tape.practice {
            true => (Kind::Practice, 0, tape.run.ticks),
            // Its clock has not run yet.
            false if ticks == 0 => return None,
            false => (a.kinds()[0], from, ticks),
        };
        Some(Own {
            time: Time {
                leg: file::leg(&a),
                kind,
                segments: tape.parts(kind, false),
                seconds: f64::from(ticks) * STEP.as_secs_f64(),
                at: now(),
            },
            run: Arc::new(tape.run),
            from,
            now: !last,
        })
    }
    /// The name in the runs made now.
    pub fn player(&self) -> &str {
        &self.player
    }

    /// No crash can take anything from here on: the run is over or given up.
    fn settled(&mut self) {
        if let Some(dir) = &self.dir
            && !matches!(self.live, Checkpoint::Empty)
        {
            self.writer.send(Job::Live(None, dir.join(LIVE_FILE)));
        }
        self.live = Checkpoint::Empty;
    }

    pub fn mark(&self) -> Option<Mark> {
        let t = self.tape.as_ref()?;
        Some(Mark {
            id: t.id,
            len: t.run.data.len(),
            ticks: t.run.ticks,
            splits: t.run.splits.len(),
            cuts: t.run.cuts.len(),
            clean: t.run.clean,
            state: t.state,
            gap: self.now - t.last.min(self.now),
            since: self.since.mark(),
        })
    }

    /// Time went back to that moment. The part after it is gone.
    pub fn rewound(&mut self, mark: Option<Mark>) {
        self.live.branch();
        self.since.rewound(mark.and_then(|m| m.since));
        let here = |t: &Tape| mark.is_some_and(|m| m.id == t.id);
        let lost = |t: &Tape| !here(t) || mark.is_some_and(|m| m.splits < t.run.splits.len());
        if self.tape.as_ref().is_some_and(lost) {
            self.leave();
        }
        if !self.tape.as_ref().is_some_and(here) {
            let i = self.old.iter().position(|(_, t)| here(t));
            self.tape = i.map(|i| self.old.swap_remove(i).1);
        }
        let Some((t, m)) = self.tape.as_mut().zip(mark) else {
            return;
        };
        self.old.retain(|(_, t)| t.id < m.id);
        if !t.mute {
            t.run.truncate(m.len);
            t.near.take_if(|s| s.at > m.len);
        }
        t.run.ticks = m.ticks;
        t.run.splits.truncate(m.splits);
        t.run.cuts.truncate(m.cuts);
        t.run.clean = m.clean;
        t.kept = t.kept.min(m.splits);
        t.state = m.state;
        t.cut(self.now - m.gap.min(self.now), Item::Cut);
    }

    /// Everything up to here, for a save. Cheap: both share it.
    pub fn copy(&mut self, p: &Player) -> Option<Tape> {
        let at = self.now;
        let tape = self.tape.as_mut()?;
        if let Some(piece) = tape.run.data.seal() {
            self.writer.send(Job::Pack(piece));
        }
        let mut copy = tape.clone().with_near();
        copy.mark(at, p);
        copy.run.data.seal();
        copy.kept = copy.run.splits.len();
        Some(copy)
    }

    /// Go on from a save's copy. `place`: how to get there from its end.
    pub fn resume(&mut self, tape: Option<Tape>, place: Item, p: &Player) {
        self.live.branch();
        self.leave();
        self.shelve();
        self.old.clear();
        self.since.forget();
        self.made += 1;
        self.tape = tape.map(|t| Tape { id: self.made, ..t });
        if let Some(t) = &mut self.tape {
            if place != Item::Cut {
                // Nothing of the reader's state is known here: all anew.
                t.state = State {
                    view: *p,
                    trace: Trace::at(p.pos),
                    pace: Pace {
                        tick: t.run.ticks,
                        late: 0,
                    },
                    ..State::default()
                };
            }
            t.cut(self.now, place);
        }
    }

    /// How long ago the last input was, to go on from later.
    pub fn pause(&self) -> u64 {
        let last = self.tape.as_ref().map_or(self.now, |t| t.last);
        self.now.saturating_sub(last)
    }
    pub fn go_on(&mut self, since: u64) {
        self.since.back();
        if let Some(t) = &mut self.tape {
            t.cut(self.now.saturating_sub(since), Item::Cut);
        }
    }

    /// Time stands still while a save is held.
    pub fn hold(&mut self) {
        if let Some(t) = &mut self.tape {
            t.last = self.now;
        }
    }

    fn device(&mut self, keyboard: bool, id: u32) {
        let Some(tape) = self.tape.as_mut().filter(|t| !t.mute) else {
            return;
        };
        let name = match self.known.iter().find(|k| (k.0, k.1) == (keyboard, id)) {
            Some((.., name)) => name,
            None => {
                let kind = if keyboard { "keyboard" } else { "mouse" };
                let model = crate::video::device(keyboard, id);
                let name = format!("{kind} {id} {}", model.as_deref().unwrap_or("unknown"));
                self.known.push((keyboard, id, name));
                &self.known.last().unwrap().2
            }
        };
        let list = &mut tape.run.devices;
        let i = list.iter().position(|d| d == name).unwrap_or_else(|| {
            list.push(name.clone());
            list.len() - 1
        });
        let i = i.min(255) as u8;
        if tape.state.from != Some(i) {
            tape.state.from = Some(i);
            tape.put(Item::From(i));
        }
    }

    #[cfg(test)]
    pub fn kept_now(&self, p: &Player) -> Option<Run> {
        self.so_far(p)
    }
    /// A copy up to here. The recording itself goes on.
    fn so_far(&self, p: &Player) -> Option<Run> {
        Some(self.copied(p)?.run)
    }
    fn copied(&self, p: &Player) -> Option<Tape> {
        let mut tape = self.tape.clone()?.with_near();
        tape.mark(self.now, p);
        tape.run.player.clone_from(&self.player);
        Some(tape)
    }
}

impl Game {
    /// Before an input event acts. Never called while a menu has the keys.
    pub fn record_input(&mut self, e: &Event, c: &Console) {
        if self.watching() || self.record.tape.as_ref().is_none_or(|t| t.mute) {
            return;
        }
        if self.saves.held() {
            // The view does not turn either.
            self.record.hold();
            if e.kind == 5 {
                return;
            }
        }
        let at = if e.timestamp == 0 {
            self.record.now
        } else {
            e.timestamp
        };
        match e.kind {
            2 | 3 => {
                let r = &mut self.record;
                let used = |t: &Tape| t.run.keys.iter().any(|k| (k.0, k.1) == (0, e.key as u32));
                if e.kind == 2 && e.clicks != 0
                    || !(r.tape.as_ref().is_some_and(used) || c.bound(e).is_some())
                {
                    return;
                }
                r.device(true, e.device);
            }
            5..=8 => self.record.device(false, e.device),
            9 | 11..=13 => {}
            _ => return,
        }
        let Some(tape) = &mut self.record.tape else {
            return;
        };
        if e.kind == 5 {
            let look = look_settings(c);
            if tape.state.look != Some(look) {
                tape.state.look = Some(look);
                tape.put(Item::Look(look));
            }
            turn(&mut tape.state.view, [e.dx, e.dy], look);
        }
        let us = if self.saves.held() { 0 } else { tape.stamp(at) };
        let mut key = |kind: u8, down: bool| {
            let code = e.key as u32;
            if !tape.run.keys.iter().any(|k| (k.0, k.1) == (kind, code)) {
                let command = if kind == 2 {
                    "pad"
                } else {
                    c.bound(e).unwrap_or("none")
                };
                tape.run.keys.push((kind, code, command.into()));
            }
            tape.put(Item::Key(us, kind, code, down));
        };
        match e.kind {
            2 | 3 => key(0, e.kind == 2),
            6 | 7 => key(1, e.kind == 6),
            12 | 13 => key(2, e.kind == 12),
            5 => tape.put(Item::Mouse(us, [e.dx, e.dy])),
            8 => tape.put(Item::Wheel(us, e.dy)),
            9 => tape.put(Item::FocusLost(us)),
            _ => tape.put(Item::Axis(us, e.key as u8, e.dx)),
        }
    }

    /// The command and view this tick is about to use.
    pub(super) fn record_tick(&mut self, cmd: &Cmd, c: &Console) {
        let tick = self.ticks;
        let r = &mut self.record;
        r.old.retain(|(t, _)| tick < t + u64::from(LEAD));
        let Some(course) = self.course.as_ref().filter(|_| !self.noclip) else {
            r.stop(tick);
            r.since.forget();
            return;
        };
        if self.surf.is_some() {
            if let Some(session) = &mut r.evidence {
                session.tick(self.hud_revision, course, &self.player, cmd, c);
            }
        } else {
            let reset = self.course_reset == Some(self.hud_revision);
            r.since.tick((self.hud_revision, tick), reset, cmd, course);
        }
        let a = course.attempt();
        r.before = a;
        if r.player != c.player() {
            r.player = c.player().to_owned();
        }
        // Before each start: the state to begin from, anew after a failed try
        // and whenever the wait gets long. Later tries never pile up.
        let [kind, stage] = a.kinds();
        let next = a.handed_over();
        let kind = if next { stage } else { kind };
        let practice = kind == Kind::Practice;
        if r.tape.as_ref().is_some_and(|t| t.practice != practice) {
            r.stop(tick);
        }
        let wanted = self.surf.is_none() && c.on("run_record");
        let parts = r.tape.as_ref().map_or(1, |t| t.parts(kind, next));
        let stale = r.tape.as_ref().is_none_or(|t| {
            let again = t.run.ticks >= LEAD || t.state.done || t.mute && wanted;
            let clean = kind == Kind::Clean && !(t.run.cuts.is_empty() && t.run.earlier == 0);
            again || clean || self.warped && course.armed()
        });
        // Practice begins anywhere and goes on through everything.
        let begin = if practice {
            r.tape.as_ref().is_none_or(|t| t.mute && wanted)
        } else {
            (course.armed() || next) && stale
        };
        if begin {
            let (carried, whole) = if self.surf.is_some() {
                (Carried::default(), true)
            } else {
                carried()
            };
            let start = Head {
                player: self.player,
                attempt: Some(a),
                carried: Some(carried),
                ..Head::default()
            };
            // Not now: a door or a push of the map is still under way.
            let mute = !wanted || !whole;
            if !mute || r.tape.is_none() {
                r.stop(tick);
                let mut tape = r.new_tape(start, mute);
                tape.run.earlier = parts - 1;
                tape.run.lead = r.since.lead();
                r.tape = Some(tape);
            }
        }
        // The finish that led into this start box is kept already, whatever was
        // put away above. Else it would be kept again for every tick in here.
        r.finished |= next;
        r.since.push(&self.player, cmd);
        let Some(tape) = &mut r.tape else { return };
        if !wanted && !tape.mute {
            tape.silence();
        }
        if tape.run.data.len() > file::LONGEST - 1024 {
            r.leave();
            r.settled();
            r.tape.as_mut().unwrap().silence();
            return;
        }
        let p = &self.player;
        let bits = |p: &Player| [p.pitch.to_bits(), p.yaw.to_bits()];
        if bits(&tape.state.view) != bits(p) {
            tape.put(Item::View([p.pitch, p.yaw]));
        }
        let moves = file::held(cmd);
        if tape.state.moves != Some(moves) {
            tape.state.moves = Some(moves);
            tape.put(Item::Moves(moves.0, moves.1));
        }
        if tape.state.rules != Some(rules(cmd)) {
            tape.state.rules = Some(rules(cmd));
            tape.put(Item::Rules(rules(cmd)));
        }
        tape.put(Item::Tick);
    }

    /// After the tick: where it led, and whether that was a finish.
    pub(super) fn record_result(&mut self, c: &mut Console) {
        let p = self.player;
        let tick = self.ticks;
        let r = &mut self.record;
        r.since.after((self.hud_revision, tick));
        if let Some(t) = &mut r.tape {
            t.run.ticks += 1;
            t.state.view = p;
            let path = t.state.trace.write(p.pos);
            t.put(path);
            if t.run.ticks.is_multiple_of(MARK) {
                t.mark(r.now, &p);
            }
            if t.run.data.full()
                && let Some(piece) = t.run.data.seal()
            {
                r.writer.send(Job::Pack(piece));
            }
        }
        let Some(course) = self.course.as_ref().filter(|_| !self.noclip) else {
            return;
        };
        let a = course.attempt();
        // A warning on an earlier try is not confirmation for a new one.
        if !a.running() || !r.before.running() || a.leg() != r.before.leg() {
            self.asked = None;
        }
        let at = now();
        if let Some(t) = &mut r.tape {
            let [_, kind] = r.before.kinds();
            if a.running() || r.before.running() && a.clock().is_some() {
                t.state.timed = Some((t.run.ticks, a));
            }
            if let Some((stage, seconds)) = a.stage_done(&r.before)
                && kind != Kind::Practice
                && !t.practice
            {
                let time = Time {
                    leg: (0, stage),
                    kind,
                    segments: t.parts(kind, true),
                    seconds,
                    at,
                };
                let tick = t.run.ticks;
                t.run.splits.push(Split { time, tick });
                t.state.split = t.run.data.len();
                if let Some(session) = &r.evidence {
                    session.submit(time, &mut r.writer);
                }
            }
            if a.kinds()[1] == Kind::Clean {
                t.run.clean = t.run.ticks;
            }
        }
        let finished = course.finished();
        // The recoverable position must include the split earned on this tick.
        self.snapshot();
        let r = &mut self.record;
        if !finished || std::mem::replace(&mut r.finished, finished) {
            r.finished = finished;
            return;
        }
        if r.tape.is_none() {
            let start = Head {
                player: p,
                attempt: Some(a),
                carried: Some(Carried::default()),
                ..Head::default()
            };
            r.tape = Some(r.new_tape(start, true));
        }
        let mut run = r.so_far(&p).unwrap();
        let t = r.tape.as_mut().unwrap();
        let [kind, _] = a.kinds();
        run.end = Some(a);
        run.time = a.clock().map(|seconds| Time {
            leg: file::leg(&a),
            kind,
            segments: t.parts(kind, false),
            seconds,
            at,
        });
        t.kept = t.run.splits.len();
        t.state.done = true;
        if let (Some(session), Some(time)) = (&r.evidence, run.time) {
            session.submit(time, &mut r.writer);
        }
        // Publish the edge the timer actually recorded, before any disk or
        // network round trip. Playback and restoring a finished save skip it.
        if self.surf.is_none()
            && let Some(time) = run.time
            && let Some(browser) = c.browser.as_mut()
            && let Some(news) = browser.mission_finish(&run.map, time)
        {
            self.saves.news(&news, false);
            c.log(&news);
        }
        r.keep(run);
        r.settled();
        // A stage goes on into the next one. The course is over.
        if a.over() {
            r.stop(tick);
            r.finished = true;
        }
    }

    /// After a tick: what a viewer can begin with, and what a crash leaves.
    fn snapshot(&mut self) {
        let Some(a) = self.course.as_ref().map(|c| c.attempt()) else {
            return;
        };
        let p = self.player;
        let Some(t) = self.record.tape.as_ref().filter(|t| !t.mute) else {
            return;
        };
        let last = t.run.snaps.last().map_or(0, |s| s.ticks);
        let every = SNAP;
        #[cfg(test)]
        let every = self.record.snap_every.unwrap_or(every);
        // The mover alone knows that it is on a ramp, and the map's triggers
        // what they are waiting for. A moment without that is never far.
        let near = t.near.as_ref().map_or(0, |s| s.ticks).max(last);
        let [far, due] = [(last, every), (near, NEAR)].map(|(t0, n)| t.run.ticks - t0 >= n);
        if (far || due) && p.boarding == 0 && carried().1 {
            let snap = Arc::new(t.snap(&p, Local::from_game(self)));
            let t = self.record.tape.as_mut().unwrap();
            if far {
                t.run.snaps.push(snap);
                t.near = None;
            } else {
                t.near = Some(snap);
            }
        }
        let (tick, r) = (self.ticks, &self.record);
        if !r.live.due(tick) || !recoverable(&a) {
            return;
        }
        let Some(dir) = &r.dir else { return };
        let path = dir.join(LIVE_FILE);
        let local = Local::from_game(self);
        let Some(mut tape) = r.copied(&p) else { return };
        // The last one is where to go on.
        tape.run.snaps.push(Arc::new(tape.snap(&p, local)));
        let r = &mut self.record;
        r.writer.send(Job::Live(Some(tape.run), path));
        r.live = Checkpoint::Written(tick);
    }

    pub(super) fn record_keep(&mut self) -> Result<String> {
        let r = &mut self.record;
        check(r.dir.is_some(), "recordings are off in this session")?;
        let practice = r.tape.as_ref().is_some_and(|t| t.practice);
        let run = r.so_far(&self.player).filter(|_| !practice);
        let run = run.filter(|r| r.data.len() > 0);
        let run = run.ok_or("no recorded try yet")?;
        r.keep(run);
        Ok("Keeping the input of this try".into())
    }

    /// After a load or a rewind the clock may stand at a finish already seen.
    pub(super) fn record_resumed(&mut self) {
        let Some(course) = &self.course else { return };
        self.record.finished = course.finished();
        let a = course.attempt();
        let going = a.running() && a.kinds()[0] != Kind::Practice;
        // If no replacement can be written, don't resurrect the abandoned run.
        if matches!(self.record.live, Checkpoint::Replace)
            && (!recoverable(&a) || self.record.tape.as_ref().is_none_or(|t| t.mute))
        {
            self.record.settled();
        }
        if let Some(t) = &mut self.record.tape {
            t.state.timed = a.clock().map(|_| (t.run.ticks, a));
        }
        if going && self.record.tape.is_none() {
            // Nothing to watch later, but the time still counts.
            let start = Head {
                player: self.player,
                attempt: Some(a),
                carried: Some(Carried::default()),
                ..Head::default()
            };
            let mut tape = self.record.new_tape(start, true);
            tape.run.earlier = 1;
            self.record.tape = Some(tape);
        }
    }

    /// A stage of a full run again from its start: the clock runs on.
    pub(super) fn record_retry(&mut self) {
        let going = self.course.as_ref().is_some_and(|c| {
            let a = c.attempt();
            a.running() && a.kinds()[0] != Kind::Practice
        });
        let tick = self.ticks;
        let r = &mut self.record;
        if going && self.surf.is_none() {
            let place = Item::place(&self.player, carried().0, false);
            r.since.retry(self.hud_revision, place);
        }
        match &mut r.tape {
            Some(_) if going && self.surf.is_some() => {} // time only, no native motion state
            Some(t) if going => {
                t.state.view = self.player;
                t.state.trace = Trace::at(self.player.pos);
                t.put(Item::place(&self.player, carried().0, false));
            }
            _ => r.stop(tick),
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Practice saves: one list per map, kept on disk. The state of the moment
//! also stays in memory, so a load in the same session is exact to the tick;
//! later, or with another build, a save gives back its pose and speed.
pub mod file;
mod line;
#[cfg(test)]
mod tests;

use super::{
    Game, Player,
    history::{Local, Slot},
    record::{
        self, Job, Tape,
        file::{Item, Run},
    },
    surf,
};
use crate::{console::Console, course::Kind, pack::*, telemetry::STEP};
pub use line::{Line, POINTS, Track, joined};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

unsafe extern "C" {
    fn motion_pose(p: *const Player);
}

pub const LIMIT: usize = 200;
/// "Delete all" asks again; this long the answer counts.
const SURE: Duration = Duration::from_secs(3);
/// What a key did stays on screen this long.
const NOTE: Duration = Duration::from_secs(2);
/// Shorter tries are missed starts. They do not replace the last real one.
const TRY_TICKS: u32 = 17;

pub(super) enum Exact {
    Course(Slot),
    Free(Player, Box<surf::Moment>),
}

pub struct Save {
    id: u32,
    pub head: file::Head,
    exact: Option<(Exact, Local)>,
    // None: read it from its file when this save is loaded.
    tape: Option<Tape>,
    // None: read it from the file when it is wanted.
    line: Option<Line>,
    on_disk: bool,
    pub last_try: Line,
}

/// A moment of a recording as a save has it.
pub(super) struct Found {
    pub head: file::Head,
    pub exact: Option<(Exact, Local)>,
    pub tape: Option<Tape>,
    pub line: Line,
}

#[derive(Default)]
pub struct Saves {
    map: String,
    pub(super) map_bytes: u64,
    dir: Option<PathBuf>, // None: this session only
    pub list: Vec<Save>,
    pub cursor: usize,
    sure: Option<Instant>,
    note: Option<(Instant, String, bool)>,
    live: bool,
    /// Anything the window or the lines in the world show has changed.
    pub revision: u64,
    pub trail: Line,
    base: Option<Base>,
    // A failed try is over, but its line stays up until the next real start.
    failed: bool,
    parked: bool,
}

/// The save this flight began at, and where on the trail that was.
#[derive(Clone, Copy)]
struct Base {
    id: u32,
    first: usize,
    ticks: u32,
    // Taken before the start: standing there again is still the same try.
    at_start: bool,
}

impl Saves {
    fn path(dir: &Path, id: u32) -> PathBuf {
        dir.join(format!("{id:04}.save"))
    }
    fn tape_path(dir: &Path, id: u32) -> PathBuf {
        dir.join(format!("{id:04}.run"))
    }
    /// Held at a save.
    pub(super) fn held(&self) -> bool {
        self.parked
    }
    fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn current(&self) -> Option<&Save> {
        self.list.get(self.cursor)
    }
    pub fn sure(&self) -> bool {
        self.sure.is_some_and(|at| at.elapsed() < SURE)
    }
    /// The last answer and whether it was a refusal.
    pub fn note(&self) -> Option<(&str, bool)> {
        self.note
            .as_ref()
            .filter(|(at, ..)| at.elapsed() < NOTE)
            .map(|(_, text, bad)| (text.as_str(), *bad))
    }
    pub(super) fn say(&mut self, text: &str, bad: bool) {
        self.note = Some((Instant::now(), text.to_owned(), bad));
    }
    /// Flying on from a save, or just failed and about to try again.
    pub fn practising(&self) -> bool {
        self.base.is_some() || self.failed
    }

    fn open(&mut self, map: &str, root: Option<&Path>) -> Vec<String> {
        *self = Self {
            map: map.to_owned(),
            live: true,
            revision: self.revision.wrapping_add(1),
            ..Self::default()
        };
        let mut notes = vec![];
        if let Ok((_, path)) = crate::maps::find(map) {
            self.map_bytes = fs::metadata(path).map_or(0, |m| m.len());
        }
        let Some(root) = root else {
            return notes;
        };
        let dir = root.join(map);
        let mut ids = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .filter_map(|e| {
                let name = e.ok()?.file_name().into_string().ok()?;
                let id = name.strip_suffix(".save")?.parse().ok()?;
                // Only names this list would write itself.
                let ours = id < 1_000_000 && Self::path(&dir, id).file_name()? == name.as_str();
                ours.then_some(id)
            })
            .collect::<Vec<u32>>();
        ids.sort_unstable();
        if ids.len() > LIMIT {
            notes.push(format!(
                "{} saves for this map; only the first {LIMIT} are listed",
                ids.len()
            ));
            ids.truncate(LIMIT);
        }
        for id in ids {
            match file::head(&Self::path(&dir, id), map) {
                Ok(head) => self.list.push(Save {
                    id,
                    head,
                    exact: None,
                    tape: None,
                    line: None,
                    on_disk: true,
                    last_try: Line::default(),
                }),
                Err(e) => notes.push(format!("Save {id:04} skipped: {e}")),
            }
        }
        self.dir = Some(dir);
        self.cursor = self.list.len().saturating_sub(1);
        notes
    }

    /// The selected save's line. Only this one stays in memory.
    pub fn line(&mut self) -> &Line {
        static NONE: Line = Line {
            points: vec![],
            breaks: vec![],
            ticks: 0,
        };
        let cursor = self.cursor;
        for (i, s) in self.list.iter_mut().enumerate() {
            if i != cursor && s.on_disk {
                s.line = None;
            }
        }
        let Some(s) = self.list.get_mut(cursor) else {
            return &NONE;
        };
        if s.line.is_none()
            && let Some(dir) = &self.dir
        {
            s.line = Some(file::line(&Self::path(dir, s.id), &self.map).unwrap_or_default());
        }
        s.line.as_ref().unwrap_or(&NONE)
    }

    /// A placement, map restart or noclip: whatever comes next is a new line.
    pub(super) fn new_line(&mut self) {
        self.end_try();
        self.trail.clear();
        self.failed = false;
        self.parked = false;
        self.sure = None;
        self.touch();
    }

    fn end_try(&mut self) {
        let Some(b) = self.base.take() else {
            return;
        };
        self.touch();
        if self.trail.ticks.saturating_sub(b.ticks) >= TRY_TICKS
            && let Some(s) = self.list.iter_mut().find(|s| s.id == b.id)
        {
            s.last_try = self.trail.since(b.first, b.ticks);
        }
    }

    /// Flying on along this line, from the save it leads to.
    fn begin_at(&mut self, line: Line, base: Option<Base>, held: bool) {
        self.base = base;
        self.trail = line;
        self.parked = held;
        self.touch();
    }

    fn select(&mut self, i: usize) -> Result<()> {
        check(!self.list.is_empty(), "no saves on this map yet")?;
        check(
            i < self.list.len(),
            &format!("there are {} saves", self.list.len()),
        )?;
        self.cursor = i;
        self.touch();
        Ok(())
    }

    fn forget(&mut self, i: usize) -> Result<Option<PathBuf>> {
        let tape = self.dir.as_ref();
        let tape = tape.map(|dir| Self::tape_path(dir, self.list[i].id));
        if let Some(dir) = &self.dir {
            match fs::remove_file(Self::path(dir, self.list[i].id)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        let gone = self.list.remove(i);
        if self.base.is_some_and(|b| b.id == gone.id) {
            self.base = None;
        }
        self.cursor = self.cursor.min(self.list.len().saturating_sub(1));
        self.touch();
        Ok(tape)
    }
}

/// "0:52.110" or "1:02:52.110", the timer's own format.
pub fn clock(seconds: f64) -> String {
    let ms = (seconds * 1000.).round() as u64;
    let (m, s, ms) = (ms / 60_000, ms / 1000 % 60, ms % 1000);
    match m / 60 {
        0 => format!("{m}:{s:02}.{ms:03}"),
        h => format!("{h}:{:02}:{s:02}.{ms:03}", m % 60),
    }
}

impl Save {
    /// The run clock, or without a timer how long the line took.
    pub fn time(&self) -> f64 {
        self.head
            .attempt
            .and_then(|a| a.clock())
            .unwrap_or_else(|| f64::from(self.head.ticks) * crate::telemetry::STEP.as_secs_f64())
    }
}

impl Game {
    pub fn open_saves(&mut self, map: &str, disk: bool, c: &mut Console) {
        if map.is_empty() || self.camera.is_some() {
            return;
        }
        for note in self.saves.open(map, disk.then_some(Path::new("saves"))) {
            c.log(&note);
        }
        if let Some(dir) = &self.saves.dir {
            self.record.writer.send(Job::Sweep(dir.clone()));
        }
    }

    /// Held at a save: time stands still and so does the view.
    pub(super) fn parked(&mut self, c: &Console) -> bool {
        self.saves.parked &= c.down("+sl_hold");
        if self.saves.parked {
            self.record.hold();
        }
        self.saves.parked
    }

    // After each live tick. A run's line begins where its clock does.
    pub(super) fn trail(&mut self) {
        if !self.saves.live || self.noclip {
            return;
        }
        let (armed, waiting) = self
            .course
            .as_ref()
            .map_or((false, false), |c| (c.armed(), c.waiting()));
        let s = &mut self.saves;
        // Sent back to a start by the map: the try ended where it left off.
        let back = armed && self.warped;
        if back || waiting && !s.base.is_some_and(|b| b.at_start) {
            s.failed |= s.base.is_some();
            s.end_try();
            s.trail.clear();
        } else if !armed && s.base.is_none() {
            s.failed = false;
        }
        s.trail.fly(self.player.pos, self.warped && !back);
        s.trail.shorten();
    }

    pub(super) fn line_rewound(&mut self, ticks: u32) {
        let pos = self.player.pos;
        self.saves.trail.rewind(pos, ticks);
        let n = self.saves.trail.points.len();
        if let Some(b) = &mut self.saves.base {
            b.first = b.first.min(n);
        }
    }

    pub(super) fn capture(&self, local: Local) -> Result<Exact> {
        Ok(match &self.surf {
            Some(world) => Exact::Free(self.player, Box::new(world.moment()?)),
            None => {
                let mut slot = Slot::reserve(&self.player)?;
                if !slot.capture(&self.player, local) {
                    return Err("could not save this moment".into());
                }
                Exact::Course(slot)
            }
        })
    }

    fn save(&mut self, at: Option<usize>) -> Result<String> {
        let s = &self.saves;
        check(
            at.is_some() || s.list.len() < LIMIT,
            &format!("{LIMIT} saves is the limit; remove one first"),
        )?;
        let local = Local::from_game(self);
        // Without it a load still gives back the pose from the file.
        let exact = self.capture(local).ok().map(|state| (state, local));
        let tape = self.record.copy(&self.player);
        let s = &self.saves;
        let on_course = self.surf.is_none() && self.course.is_some();
        let head = file::Head {
            created: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |t| t.as_secs()),
            map_bytes: s.map_bytes,
            player: self.player,
            noclip: self.noclip,
            attempt: self.course.as_ref().map(|c| c.attempt()),
            ticks: s.trail.ticks,
            carried: on_course.then(|| record::carried().0),
            tape: tape.as_ref().map(|t| (t.run.data.len(), t.run.ticks)),
            ..Default::default()
        };
        let mut line = s.trail.clone();
        line.reach(head.player.pos);
        self.put_save(at, head, exact, tape, line)
    }

    /// A run that a crash ended: its stages count, and a save goes on from its
    /// last moment.
    pub(super) fn recover(&mut self) -> Result<Option<String>> {
        let Some(dir) = self.record.dir.clone() else {
            return Ok(None);
        };
        let path = dir.join(record::LIVE_FILE);
        if !path.is_file() {
            return Ok(None);
        }
        // Not from under a game that is still playing.
        let Ok(lock) = record::own(&dir) else {
            return Ok(None);
        };
        let read = Run::read(&path);
        drop(lock);
        let mut run = read.map_err(|e| format!("the run a crash ended: {e}"))?;
        let end = run.snaps.pop();
        let end = end.filter(|s| (s.at, s.ticks) == (run.data.len(), run.ticks));
        let room = self.saves.list.len() < LIMIT;
        let text = match end.filter(|_| room) {
            Some(s) => {
                let clock = s.local.attempt.and_then(|a| a.clock()).unwrap_or(0.);
                let ticks = (clock / STEP.as_secs_f64()).round() as u32;
                let line = run.line(run.ticks, ticks)?;
                let head = file::Head {
                    created: record::now(),
                    map_bytes: run.start.map_bytes,
                    player: s.player,
                    attempt: s.local.attempt,
                    ticks: line.ticks,
                    carried: Some(s.carried),
                    tape: Some((run.data.len(), run.ticks)),
                    ..Default::default()
                };
                if !run.splits.is_empty() {
                    self.record.keep(run.clone());
                }
                let said = self.put_save(None, head, None, Some(Tape::of(run)), line)?;
                let list = &self.saves.list;
                // The next start tries again.
                check(list.last().is_some_and(|s| s.on_disk), &said)?;
                let n = list.len();
                format!("The last run ended in a crash. Save #{n} goes on from there")
            }
            None => {
                self.record.keep(run);
                let why = if room {
                    ""
                } else {
                    ": the list of saves is full"
                };
                format!("The last run ended in a crash. Its recording is kept, but no save{why}")
            }
        };
        // After both are written.
        self.record.writer.send(Job::Live(None, path));
        Ok(Some(text))
    }

    /// A save of a moment of a recording, unless there is one: the player goes
    /// back to the same place again and again.
    pub(super) fn save_found(&mut self, f: &mut Found) -> Result<String> {
        let same = |s: &Save| {
            let place = |h: &file::Head| (h.player.pos, h.player.vel, h.ticks, h.tape);
            let view = |h: &file::Head| (h.player.pitch, h.player.yaw, h.map_bytes);
            let worth = |h: &file::Head| h.attempt.map(|a| a.kinds());
            place(&s.head) == place(&f.head)
                && view(&s.head) == view(&f.head)
                && worth(&s.head) == worth(&f.head)
        };
        if let Some(i) = self.saves.list.iter().position(same) {
            self.saves.select(i)?;
            return Ok(format!("Save #{}", i + 1));
        }
        check(
            self.saves.list.len() < LIMIT,
            &format!("{LIMIT} saves is the limit; remove one first"),
        )?;
        let exact = f.exact.take();
        self.put_save(None, f.head, exact, f.tape.clone(), f.line.clone())
    }

    /// Play on from a moment of a recording, and have a save of it.
    pub(super) fn go_on_from(&mut self, mut f: Found) -> Result<String> {
        if self.saves.list.len() >= LIMIT {
            // The one time without a save. Better than not to play on.
            self.saves.end_try();
            let Found {
                head,
                exact,
                tape,
                line,
            } = f;
            self.enter(&head, exact.as_ref(), tape);
            self.saves.begin_at(line, None, false);
            return Ok(format!("Going on, without a save: {LIMIT} is the limit"));
        }
        self.save_found(&mut f)?;
        let said = self.load(false)?;
        Ok(said.replacen("Loaded", "Going on from", 1))
    }

    fn put_save(
        &mut self,
        at: Option<usize>,
        head: file::Head,
        exact: Option<(Exact, Local)>,
        tape: Option<Tape>,
        line: Line,
    ) -> Result<String> {
        let s = &mut self.saves;
        let id = match at {
            Some(i) => s.list[i].id,
            None => s.list.iter().map(|s| s.id).max().unwrap_or(0) + 1,
        };
        let mut failed = None;
        if let Some(dir) = &s.dir {
            let path = Saves::path(dir, id);
            failed = fs::create_dir_all(dir)
                .map_err(Into::into)
                .and_then(|()| {
                    check(at.is_some() || !path.exists(), "file name is taken")?;
                    file::write(&path, &s.map, &head, &line)
                })
                .err();
            let path = Saves::tape_path(dir, id);
            self.record.writer.send(match &tape {
                Some(t) if failed.is_none() => Job::Save(t.run.clone(), path),
                _ => Job::Remove(path),
            });
        }
        let save = Save {
            id,
            head,
            exact,
            tape,
            line: Some(line),
            on_disk: s.dir.is_some() && failed.is_none(),
            last_try: Line::default(),
        };
        s.cursor = match at {
            Some(i) => {
                if s.base.is_some_and(|b| b.id == id) {
                    s.base = None;
                }
                s.list[i] = save;
                i
            }
            None => {
                s.list.push(save);
                s.list.len() - 1
            }
        };
        s.touch();
        let text = format!(
            "Saved #{}   {}   {:.0} u/s",
            s.cursor + 1,
            clock(s.list[s.cursor].time()),
            head.player.speed()
        );
        match failed {
            None => Ok(text),
            Some(e) => Ok(format!("{text}   (this session only: {e})")),
        }
    }

    fn load(&mut self, held: bool) -> Result<String> {
        let i = self.saves.cursor;
        self.saves.select(i)?;
        self.saves.end_try();
        let line = self.saves.line().clone();
        let mut tape = self.saves.list[i].tape.clone();
        if tape.is_none()
            && let Some(wanted) = self.saves.list[i].head.tape
            && let Some(dir) = &self.saves.dir
        {
            // It may still be on its way to the disk.
            tape = Tape::read(&Saves::tape_path(dir, self.saves.list[i].id), wanted);
            self.saves.list[i].tape.clone_from(&tape);
        }
        let head = self.saves.list[i].head;
        let exact = self.saves.list[i].exact.take();
        let note = self.enter(&head, exact.as_ref(), tape);
        let s = &mut self.saves;
        s.list[i].exact = exact;
        let base = Base {
            id: s.list[i].id,
            first: line.points.len(),
            ticks: line.ticks,
            at_start: head.attempt.is_some_and(|a| a.clock().is_none()),
        };
        s.begin_at(line, Some(base), held);
        Ok(format!(
            "Loaded #{}   {}   {:.0} u/s{note}",
            i + 1,
            clock(s.list[i].time()),
            head.player.speed()
        ))
    }

    /// Put the game into a saved moment. Returns what there is to say about it.
    fn enter(
        &mut self,
        head: &file::Head,
        exact: Option<&(Exact, Local)>,
        tape: Option<Tape>,
    ) -> &'static str {
        let mut note = "";
        let tape = tape.map(|t| t.in_practice(head.attempt));
        // A slot of an earlier map activation refuses; the pose still works.
        let exact = exact.and_then(|(state, local)| {
            match state {
                Exact::Course(slot) => {
                    slot.load(&mut self.player).ok()?;
                }
                Exact::Free(player, moment) => {
                    self.surf.as_mut()?.resume(moment);
                    self.player = *player;
                }
            }
            Some(*local)
        });
        if let Some(local) = exact {
            local.restore(self, Kind::Segmented);
            self.record.resume(tape, Item::Cut, &self.player);
        } else {
            let kept = self.pose(head, Kind::Segmented);
            // Without the mover's own values nobody could play this again.
            let tape = tape.filter(|_| kept);
            let place = Item::place(&self.player, head.carried.unwrap_or_default(), true);
            self.record.resume(tape, place, &self.player);
            if head.map_bytes != self.saves.map_bytes {
                note = "   (made on another version of this map)";
            }
        }
        self.record_resumed();
        self.clear_rewind();
        note
    }

    /// Position, speed, view, posture and clock. False: with a fresh mover, as
    /// the head has nothing better.
    pub(super) fn pose(&mut self, h: &file::Head, kind: Kind) -> bool {
        self.player = Player {
            teleports: self.player.teleports,
            ..h.player
        };
        match &mut self.surf {
            Some(world) => world.pose(&self.player),
            None => unsafe { motion_pose(&self.player) },
        }
        let kept = h.carried.filter(|_| self.surf.is_none());
        let kept = kept.is_some_and(|v| record::start(&self.player, &v));
        self.prev = self.player;
        self.noclip = h.noclip;
        self.free_jumped = true;
        self.ramp = [0.; 3];
        self.hud_revision = self.hud_revision.wrapping_add(1);
        if let Some(course) = &mut self.course {
            course.reset();
            if let Some(a) = h.attempt.filter(|a| course.fits(a)) {
                course.restore(a);
            }
            course.at_best(kind);
            course.write_label(&mut self.course_label);
        }
        self.reset_strafe();
        self.reset_readouts(None);
        kept
    }

    fn forget(&mut self, i: usize) -> Result<()> {
        // After any write of it that is still under way.
        if let Some(tape) = self.saves.forget(i)? {
            self.record.writer.send(Job::Remove(tape));
        }
        Ok(())
    }

    /// Every sl_ command, savepos and loadpos.
    pub(super) fn save_command(&mut self, cmd: &str, args: &str, held: bool) -> Result<String> {
        check(self.saves.live, "saves need live movement")?;
        let sure = self.saves.sure();
        self.saves.sure = None;
        let n = self.saves.list.len();
        let chosen = if args.is_empty() {
            None
        } else {
            let i = args.parse::<usize>().unwrap_or(0);
            // "savepos 1" on an empty list makes the first one.
            let new = usize::from(matches!(cmd, "sl_save" | "savepos"));
            check(
                (1..=n + new).contains(&i),
                &match n + new {
                    0 => "no saves on this map yet".into(),
                    1 => "expected save 1".into(),
                    most => format!("expected a save from 1 to {most}"),
                },
            )?;
            (i <= n).then(|| i - 1)
        };
        let i = self.saves.cursor;
        let step = match cmd {
            "sl_save" | "savepos" => return self.save(chosen),
            "sl_load" | "loadpos" | "sl_goto" => chosen.unwrap_or(i),
            "sl_next" => i + 1,
            "sl_prev" => i.wrapping_sub(1),
            "sl_first" => 0,
            "sl_last" => n.saturating_sub(1),
            "sl_del" => {
                let i = chosen.unwrap_or(i);
                self.saves.select(i)?;
                self.forget(i)?;
                return Ok(format!("Removed #{}", i + 1));
            }
            "sl_delall" => {
                check(n > 0, "no saves on this map yet")?;
                if !sure {
                    self.saves.sure = Some(Instant::now());
                    return Ok(format!(
                        "Again within 3 s to delete all {n} saves of this map"
                    ));
                }
                while !self.saves.list.is_empty() {
                    self.forget(self.saves.list.len() - 1)?;
                }
                return Ok(format!("Deleted {n} saves"));
            }
            _ => return Err("unknown save command".into()),
        };
        // Past either end: around to the other side.
        self.saves.select(match step {
            i if n > 0 && i == n => 0,
            usize::MAX => n.saturating_sub(1),
            i => i,
        })?;
        self.load(held)
    }
}

#[cfg(test)]
impl Saves {
    /// Usable without a map name or a folder.
    pub(crate) fn live(&mut self) {
        self.live = true;
    }
    pub(crate) fn open_in(&mut self, map: &str, root: &Path) {
        self.open(map, Some(root));
    }
    /// Only the files are left, as after a new start.
    pub(crate) fn forget_memory(&mut self) {
        for s in &mut self.list {
            (s.exact, s.tape) = (None, None);
        }
    }
    /// A list to look at, for tests of the window.
    pub(crate) fn sample(&mut self, n: usize, cursor: usize) {
        self.live = true;
        self.list = (0..n)
            .map(|i| Save {
                id: i as u32 + 1,
                head: file::Head {
                    player: Player {
                        vel: [1200. + i as f32 * 40., 0., 0.],
                        ..Player::default()
                    },
                    ticks: 400 + i as u32 * 60,
                    ..file::Head::default()
                },
                exact: None,
                tape: None,
                line: Some(Line::default()),
                on_disk: false,
                last_try: Line::default(),
            })
            .collect();
        self.cursor = cursor;
        self.touch();
    }
}

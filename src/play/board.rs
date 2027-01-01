// SPDX-License-Identifier: GPL-2.0-or-later
//! The times of this map on this computer: every recorded run, and each stage
//! of a run through the whole course.
use super::{
    Console, Game,
    demoline::Which,
    record::{
        Job, Said,
        file::{Run, Time},
    },
};
use crate::{course::Kind, pack::*};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, channel},
};

/// These always stay, for each stage and kind.
const BEST: usize = 10;
/// And so do the newest, whatever they are.
const NEWEST: usize = 100;

enum Source {
    Disk(PathBuf),
    /// Recordings are off: until the map is left.
    Memory(Box<Run>),
}
/// One recorded try, without its input.
pub struct File {
    pub head: Run,
    source: Source,
    /// There is input to play again, not only a time.
    pub playable: bool,
}

impl File {
    pub fn memory(run: Run) -> Self {
        let mut head = run.clone();
        head.data = Default::default();
        head.snaps = vec![];
        Self {
            head,
            playable: run.data.len() > 0,
            source: Source::Memory(Box::new(run)),
        }
    }
    pub fn written(path: PathBuf, mut run: Run) -> Self {
        let playable = run.data.len() > 0;
        run.data = Default::default();
        run.snaps = vec![];
        Self {
            head: run,
            playable,
            source: Source::Disk(path),
        }
    }
    pub fn read(path: PathBuf) -> Result<Self> {
        let (mut head, data) = Run::head(&path)?;
        head.snaps = vec![];
        Ok(Self {
            head,
            playable: data > 0,
            source: Source::Disk(path),
        })
    }
    pub fn run(&self) -> Result<Run> {
        match &self.source {
            Source::Disk(path) => Run::read(path),
            Source::Memory(run) => Ok((**run).clone()),
        }
    }
    /// To find a run of the list again.
    pub fn which(&self, time: &Time, tick: u32) -> Which {
        Which::Local {
            created: self.head.start.created,
            ticks: self.head.ticks,
            tick,
            leg: time.leg,
            at: time.at,
        }
    }
    fn times(&self) -> impl Iterator<Item = (Time, u32)> {
        let whole = self.head.time.map(|t| (t, self.head.ticks));
        let parts = self.head.splits.iter().map(|s| (s.time, s.tick));
        whole.into_iter().chain(parts)
    }
    pub fn find(&self, tick: u32, leg: (usize, usize)) -> Option<Time> {
        let mut times = self.times();
        times
            .find(|(t, end)| *end == tick && t.leg == leg)
            .map(|(t, _)| t)
    }
    fn at(&self) -> u64 {
        self.times()
            .map(|(t, _)| t.at)
            .fold(self.head.start.created, u64::max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub file: usize,
    pub time: Time,
    /// Recorded ticks up to its end.
    pub tick: u32,
    /// Behind the best of the list.
    pub behind: f64,
}

#[derive(Default)]
pub struct Times {
    pub(super) map: String,
    map_bytes: u64,
    loading: Option<Receiver<Vec<File>>>,
    pub files: Vec<File>,
    pub revision: u64,
}

/// Fastest first; of equal times the older one.
fn rows(files: &[File], leg: (usize, usize), kind: Kind) -> Vec<Row> {
    let mut out = files
        .iter()
        .enumerate()
        .flat_map(|(file, f)| f.times().map(move |(time, tick)| (file, time, tick)))
        .filter(|(_, t, _)| (t.leg, t.kind) == (leg, kind))
        .map(|(file, time, tick)| Row {
            file,
            time,
            tick,
            behind: 0.,
        })
        .collect::<Vec<_>>();
    out.sort_by(|a, b| {
        let key = |r: &Row| (r.time.at, r.file);
        let time = a.time.seconds.total_cmp(&b.time.seconds);
        time.then_with(|| key(a).cmp(&key(b)))
    });
    // A run that went on from a save has the stages before it as well.
    out.dedup_by_key(|r| (r.time.seconds.to_bits(), r.time.at));
    let best = out.first().map_or(0., |r| r.time.seconds);
    for r in &mut out {
        r.behind = r.time.seconds - best;
    }
    out
}

pub const WEEK: u64 = 7 * 86400;
/// Monday 00:00 UTC, using the same Unix seconds as Time::at.
pub fn week_start(at: u64) -> u64 {
    const MONDAY: u64 = 4 * 86400;
    at.saturating_sub(MONDAY) / WEEK * WEEK + MONDAY
}

/// The same half-open window governs live finishes, history and pruning.
/// At the Monday boundary a run belongs only to the new event.
pub fn in_window(at: u64, start: u64, end: u64) -> bool {
    start <= at && at < end
}

/// What may go: neither among the best of anything nor new.
fn surplus(files: &[File]) -> Vec<usize> {
    surplus_at(files, super::record::now())
}

fn surplus_at(files: &[File], now: u64) -> Vec<usize> {
    if files.len() <= NEWEST {
        return vec![];
    }
    let mut keep = vec![false; files.len()];
    let mut order = (0..files.len()).collect::<Vec<_>>();
    order.sort_by_key(|&i| std::cmp::Reverse((files[i].at(), i)));
    order.iter().take(NEWEST).for_each(|&i| keep[i] = true);
    let mut legs = files
        .iter()
        .flat_map(|f| f.times().map(|(t, _)| t.leg))
        .collect::<Vec<_>>();
    legs.sort_unstable();
    legs.dedup();
    let week = week_start(now);
    for leg in legs {
        for kind in [Kind::Clean, Kind::Segmented] {
            let ranked = rows(files, leg, kind);
            // The best of the current event may not be an all-time best.
            if kind == Kind::Clean
                && leg.1 == 0
                && let Some(r) = ranked
                    .iter()
                    .find(|r| in_window(r.time.at, week, week + WEEK))
            {
                keep[r.file] = true;
            }
            for r in ranked.iter().take(BEST) {
                keep[r.file] = true;
            }
        }
    }
    (0..files.len()).filter(|&i| !keep[i]).collect()
}

/// Only names the recorder gives. Anything else in the folder is not ours.
fn ours(name: &str) -> bool {
    let Some((at, rest)) = name.strip_suffix(".run").and_then(|n| n.split_once('-')) else {
        return false;
    };
    let kinds = ["main-", "stage", "bonus", "unfinished"];
    at.bytes().all(|b| b.is_ascii_digit()) && kinds.iter().any(|p| rest.starts_with(p))
}

/// A background, header-only index of complete course and bonus times. Like
/// the board itself this is local history, not verification or a submission.
pub(crate) fn course_times(map: &str, add: impl FnMut(Time)) {
    read_course_times(&Path::new("runs").join(map), map, add)
}

pub(super) fn read_course_times(dir: &Path, map: &str, mut add: impl FnMut(Time)) {
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return;
    }
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_name().to_str().is_some_and(ours)
            && entry.file_type().is_ok_and(|f| f.is_file())
            && let Ok((run, _)) = Run::head(&entry.path())
            && run.map == map
            && let Some(t) = run.time
            && run
                .end
                .is_some_and(|a| a.over() && super::record::file::leg(&a) == t.leg)
        {
            add(t);
        }
    }
}

fn read(dir: &Path) -> Vec<File> {
    let paths = fs::read_dir(dir).into_iter().flatten().flatten();
    paths
        .filter(|e| e.file_name().to_str().is_some_and(ours))
        .filter_map(|e| {
            let path = e.path();
            File::read(path.clone())
                .inspect_err(|e| eprintln!("{}: {e}", path.display()))
                .ok()
        })
        .collect()
}

impl Times {
    pub fn open(&mut self, map: &str, map_bytes: u64, dir: Option<PathBuf>) {
        *self = Self {
            map: map.to_owned(),
            map_bytes,
            revision: self.revision.wrapping_add(1),
            ..Self::default()
        };
        if let Some(dir) = dir {
            let (done, loading) = channel();
            std::thread::spawn(move || done.send(read(&dir)));
            self.loading = Some(loading);
        }
    }

    /// True once the folder has been read.
    pub fn ready(&self) -> bool {
        self.loading.is_none()
    }

    pub fn rows(&self, leg: (usize, usize), kind: Kind) -> Vec<Row> {
        rows(&self.files, leg, kind)
    }

    /// One local comparison for the public board; don't sort a whole replay list.
    pub fn clean_pb(&self, leg: (usize, usize)) -> Option<f64> {
        self.files
            .iter()
            .filter(|file| self.same_map(file))
            .flat_map(File::times)
            .filter(|(time, _)| time.leg == leg && time.kind == Kind::Clean)
            .map(|(time, _)| time.seconds)
            .min_by(f64::total_cmp)
    }

    /// A run made on another version of the map leads through other walls.
    pub fn same_map(&self, file: &File) -> bool {
        file.head.start.map_bytes == self.map_bytes
    }

    pub fn add(&mut self, file: File) {
        if file.head.map.eq_ignore_ascii_case(&self.map) {
            self.files.push(file);
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn drop_surplus(&mut self) -> Vec<PathBuf> {
        let mut gone = vec![];
        for i in surplus(&self.files).into_iter().rev() {
            if let Source::Disk(path) = self.files.remove(i).source {
                gone.push(path);
            }
        }
        gone
    }

    #[cfg(test)]
    pub fn sample(&mut self, map: &str, runs: Vec<Run>) {
        self.map = map.into();
        self.map_bytes = runs.first().map_or(0, |r| r.start.map_bytes);
        self.files = runs.into_iter().map(File::memory).collect();
        self.revision += 1;
    }
}

impl Game {
    /// After the saves of the map: a crash may have left one more.
    pub fn open_runs(&mut self, map: &str, disk: bool, c: &mut Console) {
        self.demolines = Default::default();
        self.tas.open(map);
        self.record.open_map(map, disk, self.surf.is_some());
        let r = &self.record;
        self.times.open(map, r.map_bytes, r.dir.clone());
        if self.surf.is_some() {
            return;
        }
        match self.recover() {
            Ok(None) => {}
            Ok(Some(text)) => {
                c.log(&text);
                self.saves.say(&text, false);
            }
            Err(e) => c.log(&format!("error: {e}")),
        }
    }

    /// Before the map goes: until all is written, and what became of it.
    pub fn last_times(&mut self, c: &mut Console) -> bool {
        self.record.writer.finish();
        self.new_times(c)
    }
    /// Once a frame: what the disk threads have finished. Wake the sender
    /// only after native runs or local command tapes reach disk.
    pub fn new_times(&mut self, c: &mut Console) -> bool {
        self.poll_tas(c);
        let mut kept = false;
        if let Some(loading) = &self.times.loading
            && let Ok(files) = loading.try_recv()
        {
            // A run may have ended while the folder was read.
            let known = |f: &File| {
                self.times
                    .files
                    .iter()
                    .any(|k| match (&k.source, &f.source) {
                        (Source::Disk(a), Source::Disk(b)) => a == b,
                        _ => false,
                    })
            };
            let files = files.into_iter().filter(|f| !known(f)).collect::<Vec<_>>();
            self.times.loading = None;
            files.into_iter().for_each(|f| self.times.add(f));
        }
        while let Some(said) = self.record.writer.done() {
            match said {
                Said::Failed(e) => c.log(&format!("error: {e}")),
                Said::Local => kept = true,
                Said::Saved(ticket, done) => {
                    if let Some(text) = self.saves.written(ticket, done) {
                        c.log(&text);
                    }
                }
                Said::Kept(file) => {
                    if let Source::Disk(path) = &file.source
                        && self.surf.is_none()
                    {
                        c.log(&format!("Input recorded: {}", path.display()));
                        kept |= file.times().next().is_some();
                    }
                    self.times.add(*file);
                    // Not before all are known: the best may be among the rest.
                    if self.times.ready() {
                        for path in self.times.drop_surplus() {
                            self.record.writer.send(Job::Remove(path));
                        }
                    }
                }
            }
        }
        kept
    }
}

#[cfg(test)]
pub(crate) mod tests;

// SPDX-License-Identifier: GPL-2.0-or-later
//! The local tool-assisted leaderboard. Only the live worker's checked final
//! line can be submitted. Saved visuals are never treated as human recordings,
//! commands, personal bests, mission progress or evidence for a remote server.
mod store;
#[cfg(test)]
mod tests;
use super::{
    Game,
    finder::{Finder, Target},
};
use crate::console::Console;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    thread,
};
use wosnext::{
    Result, check,
    commands::Map,
    labfeed::{Batch, Phase},
};

pub type Leg = (usize, usize);

#[derive(Clone)]
pub struct Entry {
    pub leg: Leg,
    pub at: u64,
    pub frame: Arc<Batch>,
}
impl Entry {
    pub fn ticks(&self) -> usize {
        self.frame.lead.len() - 1 - self.frame.zero
    }
    fn new(map: &Map, leg: Leg, at: u64, frame: Batch) -> Result<Self> {
        let (track, n) = leg;
        check(
            track == 0 && (n == 0 || (map.stages > 1 && n <= map.stages as usize)),
            "Not a supported TAS route.",
        )?;
        frame.validate()?;
        check(
            frame.phase == Phase::Verified
                && frame.zero + 1 < frame.lead.len()
                && frame.paths.is_empty()
                && frame.pruned.is_empty(),
            "Only complete verified lines can be submitted.",
        )?;
        Ok(Self {
            leg,
            at,
            frame: Arc::new(frame),
        })
    }
}

const LIMIT: usize = 10;
#[derive(Clone, Default)]
struct List(Vec<Entry>);
impl List {
    fn insert(&mut self, line: Entry) -> Result<usize> {
        let (leg, ticks) = (line.leg, line.ticks());
        let rows = self.0.iter().filter(|e| e.leg == leg);
        check(
            !rows.clone().any(|e| {
                e.ticks() == ticks
                    && e.frame.lead == line.frame.lead
                    && e.frame.zero == line.frame.zero
            }),
            "That TAS line is already on the board.",
        )?;
        let rank = rows.filter(|e| e.ticks() <= ticks).count() + 1;
        check(rank <= LIMIT, "This line didn't beat the top ten.")?;
        self.0.push(line);
        self.0.sort_by_key(|e| (e.leg, e.ticks()));
        if let Some((i, _)) = self
            .0
            .iter()
            .enumerate()
            .filter(|(_, e)| e.leg == leg)
            .nth(LIMIT)
        {
            self.0.remove(i);
        }
        Ok(rank)
    }
}

type Response = std::result::Result<(List, Option<(Leg, usize)>), String>;
#[derive(Default)]
pub struct Board {
    map: Option<&'static Map>,
    path: Option<PathBuf>,
    entries: List,
    worker: Option<Receiver<Response>>,
    pub revision: u64,
    pub problem: bool,
    writing: bool,
}

impl Board {
    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }
    // Compare samples once on a new finish or list, never on the UI hot path.
    pub(super) fn mark_saved(&self, finder: &mut Finder) {
        if let (Some(target), Some(batch)) = (finder.target, finder.frame.as_ref())
            && batch.phase == Phase::Verified
        {
            finder.saved = self
                .rows(target.leg())
                .any(|(_, entry)| entry.frame.zero == batch.zero && entry.frame.lead == batch.lead);
        }
    }
    pub fn rows(&self, leg: Leg) -> impl Iterator<Item = (usize, &Entry)> {
        self.entries
            .0
            .iter()
            .enumerate()
            .filter(move |(_, e)| e.leg == leg)
    }
    pub(super) fn open(&mut self, name: &str, disk: bool) {
        let Some(map) = Map::named(name) else {
            *self = Self::default();
            return;
        };
        let path = disk.then(|| PathBuf::from("tas").join(format!("{}.tas", map.name)));
        *self = Self {
            map: Some(map),
            path,
            ..Self::default()
        };
        if let Some(path) = self.path.clone() {
            self.problem = self
                .start(move || Ok((store::load(map, &path)?, None)))
                .is_err();
        }
    }
    fn start(
        &mut self,
        f: impl FnOnce() -> Result<(List, Option<(Leg, usize)>)> + Send + 'static,
    ) -> Result<()> {
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("tas-board".into())
            .spawn(move || {
                let _ = tx.send(f().map_err(|e| e.to_string()));
            })?;
        self.worker = Some(rx);
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }
    pub(super) fn finish(&mut self, c: &mut Console, finder: &mut Finder, wait: bool) {
        let Some(rx) = &self.worker else {
            return;
        };
        let answer = if wait {
            rx.recv().ok()
        } else {
            match rx.try_recv() {
                Ok(done) => Some(done),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => None,
            }
        };
        self.worker = None;
        self.revision = self.revision.wrapping_add(1);
        let writing = std::mem::take(&mut self.writing);
        let text = match answer.unwrap_or_else(|| Err("TAS board worker stopped.".into())) {
            Ok((entries, posted)) => {
                self.problem = false;
                self.entries = entries;
                self.mark_saved(finder);
                let Some((leg, rank)) = posted else {
                    return;
                };
                if c.board.open {
                    c.board.tas_result(leg, rank);
                }
                let where_to = if self.path.is_some() {
                    "Local TAS"
                } else {
                    "Session TAS"
                };
                format!(
                    "{where_to}  /  {}  /  ranked #{rank}",
                    crate::console::board::leg_name(leg)
                )
            }
            Err(e) => {
                self.problem |= !writing;
                format!("TAS: {e}")
            }
        };
        c.log(&text);
        c.board_note(&text);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Submission {
    #[default]
    Unavailable,
    Ready,
    Saving,
    Saved,
}

impl Game {
    pub fn submission(&self) -> Submission {
        if self.tas.writing {
            Submission::Saving
        } else if self.finder.saved {
            Submission::Saved
        } else if self.finder.can_submit() && self.tas.map.is_some() && !self.tas.busy() {
            Submission::Ready
        } else {
            Submission::Unavailable
        }
    }
    pub(super) fn submit_tas(&mut self, c: &mut Console) -> Result<()> {
        let board = &mut self.tas;
        let map = board.map.ok_or("Unsupported TAS map.")?;
        check(
            map.name.eq_ignore_ascii_case(&c.level) && !board.busy(),
            "Wait for the TAS board.",
        )?;
        check(
            self.finder.can_submit(),
            "Find a verified main or stage first.",
        )?;
        let leg = self.finder.target.ok_or("No route selected.")?.leg();
        let line = self.finder.frame.as_ref().ok_or("No line selected.")?;
        let line = Entry::new(map, leg, super::record::now(), line.clone())?;
        if let Some(path) = board.path.clone() {
            board.start(move || {
                let (list, rank) = store::publish(map, &path, line)?;
                Ok((list, Some((leg, rank))))
            })?;
        } else {
            let mut updated = board.entries.clone();
            board.start(move || {
                let rank = updated.insert(line)?;
                Ok((updated, Some((leg, rank))))
            })?;
        }
        self.tas.writing = true;
        c.board_note("Saving to the TAS leaderboard...");
        Ok(())
    }
    pub(super) fn watch_tas(&mut self, c: &mut Console, index: usize) {
        let Some(e) = self.tas.entries.0.get(index) else {
            return;
        };
        let target = if e.leg.1 == 0 {
            Target::Main
        } else {
            Target::Stage(e.leg.1)
        };
        self.finder.show_line(target, (*e.frame).clone());
        self.finder.saved = true;
        c.board_done();
    }
}

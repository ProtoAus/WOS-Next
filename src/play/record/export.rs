// SPDX-License-Identifier: GPL-2.0-or-later
//! One unbroken line of input out of a recording, for wos-check: from the last
//! restart to a finish, of the run or of a stage on its way, without what was
//! taken back. No position, save or time of the player's is in it. A load leaves
//! no trace: the line has to lead to the same finish in one go, or it is not
//! written.
use super::{
    check::{Replay, Seen},
    data::Piece,
    file::{self, Item, Run},
};
use crate::{
    course::Course,
    pack::*,
    play::{Cmd, Game, Player},
};
use std::{fs, io::Write, path::Path, sync::Arc};
use wosnext::commands::{Input, LONGEST_TICKS, Map, Route, Tape};

/// More of a wait than this, about ten minutes, is not kept.
const LONGEST: usize = 1 << 19;

/// From the last restart to where a recording begins: a recording drops a long
/// wait at the start, but its first moment comes out of that wait.
#[derive(Clone)]
pub struct Lead {
    /// Track and stage of the restart, and whether only that stage is timed.
    pub leg: (usize, usize),
    pub single: bool,
    pub ticks: u32,
    /// Items: every view and command in full, and the ticks.
    pub data: Arc<Piece>,
}
impl Lead {
    pub fn text(&self) -> Result<String> {
        let (track, stage) = self.leg;
        let (single, ticks) = (u8::from(self.single), self.ticks);
        let (len, packed) = (self.data.len, self.data.packed()?);
        Ok(format!("{track} {stage} {single} {ticks} {len} {packed}"))
    }
    /// And how long it is in the file.
    pub fn parse(s: &str) -> Option<(Self, usize, usize)> {
        let n = s.split(' ').map(|n| n.parse::<usize>().ok());
        let n = n.collect::<Option<Vec<_>>>()?;
        let [track, stage, single @ (0 | 1), ticks, len, packed] = n[..] else {
            return None;
        };
        let fits = len <= LONGEST + 64 && packed <= len && (packed == 0) == (len == 0);
        let lead = Self {
            leg: (track, stage),
            single: single == 1,
            ticks: ticks.try_into().ok()?,
            data: Arc::new(Piece::new(vec![])),
        };
        fits.then_some((lead, len, packed))
    }
    fn inputs(&self) -> Result<Vec<Input>> {
        let (mut view, mut cmd, mut out) = ([0.; 2], Cmd::default(), vec![]);
        let mut again = false;
        for item in file::items(&self.data.bytes()?) {
            match item? {
                Item::View(v) => view = v,
                Item::Moves(axes, bits) => file::moves(&mut cmd, axes, bits),
                Item::Tick => out.push(input(view, &cmd, &mut again)?),
                Item::Place { cut: false, .. } => again = true,
                _ => return Err("damaged start of the recording".into()),
            }
        }
        check(out.len() == self.ticks as usize, "ticks are missing")?;
        Ok(out)
    }
}

/// `again`: the restart key was pressed since the tick before.
fn input(view: [f32; 2], cmd: &Cmd, again: &mut bool) -> Result<Input> {
    let input = Input::capture(view, cmd)?;
    Ok(if std::mem::take(again) {
        input.after_restart()
    } else {
        input
    })
}

/// The same while it is being flown.
#[derive(Default)]
pub struct Since {
    now: Option<Now>,
    made: u64,
    /// The restart that only repeats a stage of a run that goes on.
    again: Option<u64>,
}
struct Now {
    id: u64,
    leg: (usize, usize),
    single: bool,
    ticks: u32,
    data: Vec<u8>,
    view: Option<[u32; 2]>,
    moves: Option<([f32; 3], u8)>,
    /// Where the game was after the last tick. Somebody put the player
    /// elsewhere if it is not there now. None: they told us.
    at: Option<(u64, u64)>,
}
/// A moment of it, for a rewind.
#[derive(Clone, Copy)]
pub struct Mark {
    id: u64,
    len: usize,
    ticks: u32,
}

/// What a tape says of the rules: nothing. So they have to be the usual ones.
fn usual(cmd: &Cmd, course: &Course) -> bool {
    let rules = Cmd {
        maxvelocity: course.max_velocity(),
        noclipspeed: cmd.noclipspeed,
        ..Cmd::native_defaults()
    };
    file::rules(cmd) == file::rules(&rules)
}

impl Since {
    /// Before a tick, with the command it is about to use.
    pub fn tick(&mut self, g: (u64, u64), reset: bool, cmd: &Cmd, course: &Course) {
        if reset && self.again != Some(g.0) {
            self.made += 1;
            let a = course.attempt();
            self.now = course.waiting().then(|| Now {
                id: self.made,
                leg: a.leg(),
                single: a.single(),
                ticks: 0,
                data: vec![],
                view: None,
                moves: None,
                at: None,
            });
        }
        let gone = |n: &Now| n.at.is_some_and(|at| at != g) || n.data.len() > LONGEST;
        if self.now.as_ref().is_some_and(gone) || !usual(cmd, course) {
            self.now = None;
        }
    }
    /// A stage of a full run again from its start. The clock runs on.
    pub fn retry(&mut self, revision: u64, place: Item) {
        self.again = Some(revision);
        if let Some(n) = &mut self.now {
            place.put(&mut n.data);
            n.at = None;
        }
    }
    /// And after everything that begins with it has begun.
    pub fn push(&mut self, p: &Player, cmd: &Cmd) {
        let Some(n) = &mut self.now else { return };
        let view = [p.pitch, p.yaw];
        if n.view.replace(view.map(f32::to_bits)) != Some(view.map(f32::to_bits)) {
            Item::View(view).put(&mut n.data);
        }
        let moves = file::held(cmd);
        if n.moves.replace(moves) != Some(moves) {
            Item::Moves(moves.0, moves.1).put(&mut n.data);
        }
        Item::Tick.put(&mut n.data);
        n.ticks += 1;
    }
    pub fn after(&mut self, g: (u64, u64)) {
        if let Some(n) = &mut self.now {
            n.at = Some(g);
        }
    }
    pub fn lead(&self) -> Option<Lead> {
        self.now.as_ref().map(|n| Lead {
            leg: n.leg,
            single: n.single,
            ticks: n.ticks,
            data: Arc::new(Piece::new(n.data.clone())),
        })
    }
    pub fn mark(&self) -> Option<Mark> {
        self.now.as_ref().map(|n| Mark {
            id: n.id,
            len: n.data.len(),
            ticks: n.ticks,
        })
    }
    /// Back at that moment.
    pub fn rewound(&mut self, mark: Option<Mark>) {
        self.now = self.now.take().and_then(|mut n| {
            let m = mark.filter(|m| m.id == n.id && m.len <= n.data.len())?;
            n.data.truncate(m.len);
            (n.ticks, n.view, n.moves, n.at) = (m.ticks, None, None, None);
            Some(n)
        });
    }
    /// The game was elsewhere and is back exactly where it was.
    pub fn back(&mut self) {
        if let Some(n) = &mut self.now {
            n.at = None;
        }
    }
    pub fn forget(&mut self) {
        self.now = None;
    }
}

/// All that a tick leaves behind and a picture shows.
fn state(p: &Player) -> [u32; 10] {
    let ([x, y, z], [u, v, w]) = (p.pos, p.vel);
    let flags = (p.grounded << 1 | p.ducked) as f32;
    [x, y, z, u, v, w, p.pitch, p.yaw, p.eye, flags].map(f32::to_bits)
}

/// The same between two ticks. Every tick brings its own view, and the mouse may
/// have moved since the one before, or since the restart.
fn between(p: &Player) -> [u32; 10] {
    state(&Player {
        pitch: 0.,
        yaw: 0.,
        ..*p
    })
}

pub struct Export {
    pub tape: Tape,
    /// Parts it was flown in, as the leaderboard counts them.
    pub segments: u32,
}

impl Game {
    /// Fly a run as it was recorded, and then its line of input alone from the
    /// restart. Every tick has to be the same one. `stage`: only up to where
    /// that stage was done, on the way through a longer run.
    pub(in crate::play) fn export(&mut self, run: Run, stage: Option<usize>) -> Result<Export> {
        let map = Map::named(&run.map).ok_or("runs on this map cannot be checked")?;
        let (time, lead) = (run.time.filter(|_| run.end.is_some()), run.lead.clone());
        let whole = time.filter(|t| stage.is_none_or(|n| t.leg == (0, n)));
        let split = run.splits.iter().rev();
        let split = split
            .map(|s| (s.time, s.tick))
            .find(|(t, _)| whole.is_none() && stage.is_some_and(|n| t.leg == (0, n)));
        let found = whole.map(|t| (t, run.ticks)).or(split);
        let (time, last) = found.ok_or(match stage {
            None => "this run has no finish",
            Some(_) => "this stage was not done in this run",
        })?;
        let lead = lead.ok_or(
            "this recording does not begin at a restart. Restart before a run that is to be checked",
        )?;
        let named = |(track, stage)| match (track, stage) {
            (0, 0) => Ok(Route::MAIN),
            (0, n) => Route::stage(n as u32),
            _ => Err("only main and stage runs can be checked".into()),
        };
        let route = named(time.leg)?;
        let from = match lead.leg {
            (0, 1) if !lead.single => Route::MAIN,
            leg if lead.single => named(leg)?,
            _ => return Err("only main and stage runs can be checked".into()),
        };
        let mut inputs = lead.inputs()?;
        let before = inputs.len();
        // Reject oversized lines before allocating the per-tick comparison.
        check(
            last as usize <= LONGEST_TICKS.saturating_sub(before),
            "the recording plus its run-up exceeds the four-hour export limit",
        )?;
        let run = Arc::new(run);
        let mut r = Replay::begin(run.clone(), None, self)?;
        let start = (between(&self.player), self.attempt_text());
        let mut seen = Vec::with_capacity(last as usize);
        let mut again = false;
        while r.ticks < last {
            let view = [self.player.pitch, self.player.yaw];
            match r.next(self)? {
                Seen::End => break,
                Seen::Tick => {
                    let course = self.course.as_ref().ok_or("no course")?;
                    check(usual(&r.cmd, course), "this run has other movement rules")?;
                    inputs.push(input(view, &r.cmd, &mut again)?);
                    seen.push(state(&self.player));
                }
                Seen::Path(pos) | Seen::Mark(pos, _) => check(
                    file::same(pos, self.player.pos),
                    &format!("not the same run at tick {}{}", r.ticks, r.other()),
                )?,
                Seen::Cut(true) => {}
                Seen::Cut(false) => {
                    return Err("a save in this run was loaded without its recording".into());
                }
                Seen::Retry => again = true,
                Seen::Input(_) | Seen::Set => {}
            }
        }
        let end = self.attempt_text();

        // One go, from the restart, without anything of the recording.
        self.course.as_mut().ok_or("no course")?.reset();
        self.place(0, from.start(), from != Route::MAIN)?;
        let mut cmd = Cmd::native_defaults();
        let course = self.course.as_ref().ok_or("no course")?;
        cmd.maxvelocity = course.max_velocity();
        check(from.at_start(course), "no such start")?;
        // Straight from the route's own start to its first finish, or not.
        let mut direct = from == route;
        let mut finished = false;
        let mut result = None;
        for (i, input) in inputs.iter().enumerate() {
            if i == before {
                let now = (between(&self.player), self.attempt_text());
                check(now == start, "the wait before this run leads elsewhere")?;
            }
            if input.restarts() {
                self.restart();
            }
            direct &= !finished && !input.restarts();
            input.apply(&mut self.player, &mut cmd);
            let was = self.course.as_ref().ok_or("no course")?.attempt();
            self.step(cmd);
            let course = self.course.as_ref().ok_or("no course")?;
            if direct {
                let now = route.finished(was.running(), course);
                direct = now.is_ok();
                finished = now.unwrap_or(false);
            }
            result = route.time(&was, course);
            if let Some(i) = i.checked_sub(before) {
                let same = seen[i] == state(&self.player);
                check(same, &format!("in one go, tick {} is another one", i + 1))?;
            }
        }
        let result = result.ok_or("in one go, this run has no finish")?;
        let elapsed_ticks = (result / f64::from(cmd.dt)).round() as u32;
        check(
            end == self.attempt_text()
                && time.seconds == result
                && time.seconds == f64::from(elapsed_ticks) * f64::from(cmd.dt),
            "in one go, the time is another one",
        )?;
        Ok(Export {
            tape: Tape {
                map,
                route,
                from: (!direct || !finished).then_some(from),
                inputs,
                elapsed_ticks,
            },
            segments: time.segments,
        })
    }
    fn attempt_text(&self) -> String {
        let a = self.course.as_ref().map(|c| c.attempt());
        a.map(|a| a.text()).unwrap_or_default()
    }

    pub fn export_run(&mut self, from: &Path, to: &Path, stage: Option<usize>) -> Result<String> {
        check(
            to.extension().is_some_and(|e| e == "wosc"),
            "the new file must end in .wosc",
        )?;
        check(!to.try_exists()?, "that file is there already")?;
        let Export { tape, segments } = self.export(Run::read(from)?, stage)?;
        let bytes = tape.encode_with_limit(LONGEST_TICKS)?;
        let mut file = fs::File::create_new(to)?;
        if let Err(e) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(to);
            return Err(e.into());
        }
        let route = match tape.route {
            Route::MAIN => "main".to_owned(),
            r => format!("stage{}", r.start()),
        };
        let ticks = tape.elapsed_ticks;
        Ok(format!(
            "exported route={route} ticks={ticks} segments={segments}"
        ))
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! The input recorder. A run that nobody recorded can never be checked later,
//! so each run that counts keeps every mouse movement and bound key with its
//! time and device, next to what the movement got from them. Files stay on
//! this computer. Nothing typed into the console or a menu is ever recorded.
mod check;
mod file;
#[cfg(test)]
mod tests;

use super::{Cmd, Game, Player, look_settings, saves::file::Head, turn};
use crate::{console::Console, pack::*, video::Event};
use file::{Carried, Item, Run, rules};
use std::{
    path::{Path, PathBuf},
    thread::JoinHandle,
    time::{SystemTime, UNIX_EPOCH},
};

unsafe extern "C" {
    fn motion_carried(out: *mut f32) -> i32;
    fn motion_start(p: *const Player, carried: *const f32) -> i32;
}

/// Input from before the clock starts: up to ten seconds in the start zone.
const LEAD: u32 = 667;
const MARK: u32 = 64;

#[derive(Default)]
pub struct Recorder {
    map: String,
    map_bytes: u64,
    dir: Option<PathBuf>,
    /// The clock of the event or tick being handled, in SDL's nanoseconds.
    pub now: u64,
    tape: Option<Tape>,
    finished: bool,
    // System number and name, asked once per map: a name costs a call.
    known: Vec<(bool, u32, String)>,
    writer: Writer,
}

struct Tape {
    run: Run,
    // As the reader will have them, so only surprises are written.
    view: Player,
    look: Option<[f32; 3]>,
    moves: Option<([f32; 3], u8)>,
    rules: Option<[f32; 9]>,
    from: Option<u8>,
    last: u64,
}

/// The map a recording was made on.
pub fn map(path: &Path) -> Result<String> {
    Ok(Run::read(path)?.map)
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}

impl Tape {
    fn put(&mut self, item: Item) {
        item.put(&mut self.run.data);
    }
    /// Microseconds since the last stamp. A late event may go back a little.
    fn stamp(&mut self, at: u64) -> i64 {
        let us = (at / 1000) as i64 - (self.last / 1000) as i64;
        self.last = at;
        us
    }
    fn mark(&mut self, at: u64, p: &Player) {
        let us = self.stamp(at);
        self.put(Item::Mark(us, p.pos));
    }
}

#[derive(Default)]
struct Writer(Option<JoinHandle<()>>);
impl Writer {
    fn wait(&mut self) {
        if let Some(w) = self.0.take() {
            let _ = w.join();
        }
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        // Quitting right after the finish must not lose the run.
        self.wait();
    }
}

impl Recorder {
    pub fn open(&mut self, map: &str, disk: bool) {
        *self = Self {
            map: map.to_owned(),
            map_bytes: crate::maps::find(map)
                .and_then(|(_, path)| Ok(std::fs::metadata(path)?.len()))
                .unwrap_or(0),
            dir: disk.then(|| Path::new("runs").join(map)),
            ..Self::default()
        };
    }

    /// The player was put somewhere, or came back from a save.
    pub fn stop(&mut self) {
        self.tape = None;
        self.finished = false;
    }

    fn device(&mut self, keyboard: bool, id: u32) {
        let Some(tape) = &mut self.tape else { return };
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
        if tape.from != Some(i) {
            tape.from = Some(i);
            tape.put(Item::From(i));
        }
    }

    /// A copy up to here. The recording itself goes on.
    fn cut(&self, end: Option<crate::course::Attempt>, p: &Player) -> Option<Run> {
        let tape = self.tape.as_ref()?;
        let mut run = tape.run.clone();
        let us = (self.now / 1000) as i64 - (tape.last / 1000) as i64;
        Item::Mark(us, p.pos).put(&mut run.data);
        run.end = end;
        Some(run)
    }

    fn write(&mut self, end: Option<crate::course::Attempt>, p: &Player) -> Result<String> {
        let dir = self
            .dir
            .clone()
            .ok_or("recordings are off in this session")?;
        let run = self.cut(end, p).ok_or("no recorded try yet")?;
        let name = file::name(&run, now());
        let text = format!("Input recorded: {}", dir.join(&name).display());
        self.writer.wait();
        self.writer.0 = Some(std::thread::spawn(move || {
            if let Err(e) = run.write(&dir, &name) {
                eprintln!("run recording {name}: {e}");
            }
        }));
        Ok(text)
    }
}

impl Game {
    /// Before an input event acts. Never called while a menu has the keys.
    pub fn record_input(&mut self, e: &Event, c: &Console) {
        if self.record.tape.is_none() {
            return;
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
            if tape.look != Some(look) {
                tape.look = Some(look);
                tape.put(Item::Look(look));
            }
            turn(&mut tape.view, [e.dx, e.dy], look);
        }
        let us = tape.stamp(at);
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
        if !c.on("run_record") || self.noclip {
            self.record.tape = None;
            return;
        }
        let waiting = self.course.as_ref().is_some_and(|c| c.waiting());
        let r = &mut self.record;
        // Before each start: the state to begin from, anew after a failed try
        // and whenever the wait gets long. Later tries never pile up.
        let stale = r
            .tape
            .as_ref()
            .is_none_or(|t| self.warped || t.run.ticks >= LEAD);
        if waiting && stale {
            let mut carried = Carried::default();
            if unsafe { motion_carried(carried.as_mut_ptr()) } != 0 {
                r.tape = Some(Tape {
                    run: Run {
                        map: r.map.clone(),
                        motion: file::MOTION.into(),
                        start: Head {
                            created: now(),
                            map_bytes: r.map_bytes,
                            player: self.player,
                            attempt: self.course.as_ref().map(|c| c.attempt()),
                            ..Head::default()
                        },
                        carried,
                        ..Run::default()
                    },
                    view: self.player,
                    look: None,
                    moves: None,
                    rules: None,
                    from: None,
                    last: r.now,
                });
            }
        }
        let Some(tape) = &mut r.tape else { return };
        if tape.run.data.len() > file::LONGEST - 1024 {
            r.tape = None;
            return;
        }
        let p = &self.player;
        let bits = |p: &Player| [p.pitch.to_bits(), p.yaw.to_bits()];
        if bits(&tape.view) != bits(p) {
            tape.put(Item::View([p.pitch, p.yaw]));
        }
        let moves = (
            [cmd.forward, cmd.side, cmd.up],
            [cmd.jump, cmd.duck, cmd.walk]
                .iter()
                .enumerate()
                .fold(0, |bits, (i, &on)| bits | u8::from(on != 0) << i),
        );
        if tape.moves != Some(moves) {
            tape.moves = Some(moves);
            tape.put(Item::Moves(moves.0, moves.1));
        }
        if tape.rules != Some(rules(cmd)) {
            tape.rules = Some(rules(cmd));
            tape.put(Item::Rules(rules(cmd)));
        }
        tape.put(Item::Tick);
    }

    /// After the tick: where it led, and whether that was the finish.
    pub(super) fn record_result(&mut self, c: &mut Console) {
        let p = self.player;
        let r = &mut self.record;
        if let Some(tape) = &mut r.tape {
            tape.run.ticks += 1;
            tape.view = p;
            if tape.run.ticks.is_multiple_of(MARK) {
                tape.mark(r.now, &p);
            }
        }
        let Some(course) = &self.course else { return };
        let finished = course.finished();
        if finished && !std::mem::replace(&mut r.finished, finished) && r.tape.is_some() {
            match r.write(Some(course.attempt()), &p) {
                Ok(text) => c.log(&text),
                Err(_) if r.dir.is_none() => {}
                Err(e) => c.log(&format!("error: {e}")),
            }
            // A stage goes on into the next one. The course is over.
            if course.attempt().over() {
                r.tape = None;
            }
        }
        r.finished = finished;
    }

    pub(super) fn record_keep(&mut self) -> Result<String> {
        let p = self.player;
        self.record.write(None, &p)
    }
}

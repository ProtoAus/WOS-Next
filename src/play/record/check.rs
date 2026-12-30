// SPDX-License-Identifier: GPL-2.0-or-later
//! Play a recorded run again, from its own start and input alone: to check it,
//! or to watch it.
use super::{
    carried,
    file::{self, Item, Run, Spot, Trace},
};
use crate::{
    course::Kind,
    pack::*,
    play::{Cmd, Game, Player, saves::file::Head, turn},
    scene::V,
};
use std::path::Path;

pub struct Replay {
    pub run: Run,
    pub cmd: Cmd,
    pub ticks: u32,
    /// Off once it has left the recorded path: only the recorded view and
    /// path are followed from there.
    pub exact: bool,
    pub jump_ref: bool,
    spot: Spot,
    look: [f32; 3],
    from: Option<u8>,
    trace: Trace,
}

/// What the next piece of a recording did.
pub enum Seen {
    Tick,
    /// Where that tick led when it was recorded.
    Path(V),
    Mark(i64, V, Option<V>),
    /// Mouse, keys and so on, microseconds after the last.
    Input(i64),
    /// View, settings or devices, without a time of their own.
    Set,
    /// Back at a save, exactly where it was. False: somewhere else.
    Cut(bool),
    Retry,
    End,
}

fn bits(p: &Player) -> [u32; 6] {
    let ([x, y, z], [u, v, w]) = (p.pos, p.vel);
    [x, y, z, u, v, w].map(f32::to_bits)
}

impl Replay {
    pub fn begin(run: Run, g: &mut Game) -> Result<Self> {
        check(
            g.camera.is_none() && g.surf.is_none(),
            "runs are recorded on course maps only",
        )?;
        check(run.data.len() > 0, "only the time of this run was kept")?;
        check(g.pose(&run.start, Kind::Clean), "bad start in recording")?;
        Ok(Self {
            cmd: Cmd {
                version: 24,
                ..Cmd::default()
            },
            ticks: 0,
            exact: true,
            jump_ref: false,
            spot: Spot::default(),
            look: [0.; 3],
            from: None,
            trace: Trace::at(run.start.player.pos),
            run,
        })
    }

    pub fn next(&mut self, g: &mut Game) -> Result<Seen> {
        let Some(item) = self.run.next(&mut self.spot)? else {
            check(self.ticks == self.run.ticks, "ticks are missing")?;
            check(
                self.from
                    .is_none_or(|i| usize::from(i) < self.run.devices.len()),
                "a device is missing",
            )?;
            return Ok(Seen::End);
        };
        let cmd = &mut self.cmd;
        Ok(match item {
            Item::Tick => {
                check(cmd.dt > 0. && cmd.dt <= 0.1, "bad tick in recording")?;
                self.ticks += 1;
                if self.exact {
                    g.step_observed(self.cmd, None, self.jump_ref);
                }
                Seen::Tick
            }
            Item::Moves([forward, side, up], bits) => {
                (cmd.forward, cmd.side, cmd.up) = (forward, side, up);
                [cmd.jump, cmd.duck, cmd.walk] = [0, 1, 2].map(|i| i32::from(bits >> i & 1));
                Seen::Set
            }
            Item::Rules(v) => {
                [
                    cmd.dt,
                    cmd.gravity,
                    cmd.airaccelerate,
                    cmd.accelerate,
                    cmd.friction,
                    cmd.stopspeed,
                    cmd.maxspeed,
                    cmd.maxvelocity,
                    cmd.noclipspeed,
                ] = v;
                Seen::Set
            }
            Item::View([pitch, yaw]) => {
                (g.player.pitch, g.player.yaw) = (pitch, yaw);
                Seen::Set
            }
            Item::Look(v) => {
                self.look = v;
                Seen::Set
            }
            Item::From(i) => {
                self.from = Some(i);
                Seen::Set
            }
            Item::Mouse(us, d) => {
                turn(&mut g.player, d, self.look);
                Seen::Input(us)
            }
            Item::Key(us, ..) | Item::Wheel(us, _) | Item::Axis(us, ..) | Item::FocusLost(us) => {
                Seen::Input(us)
            }
            Item::Mark(us, pos, vel) => Seen::Mark(us, pos, vel),
            Item::Path(off) => Seen::Path(self.trace.read(off)),
            Item::Cut => {
                if let Some(course) = &mut g.course {
                    course.at_best(Kind::Segmented);
                }
                Seen::Cut(true)
            }
            Item::Place {
                cut,
                grounded,
                ducked,
                pose,
                carried: values,
            } => {
                let p = file::placed(grounded, ducked, pose);
                let same = bits(&p) == bits(&g.player);
                self.trace = Trace::at(p.pos);
                let head = Head {
                    player: p,
                    attempt: g.course.as_ref().map(|c| c.attempt()),
                    carried: Some(if self.exact { values } else { carried().0 }),
                    ..Head::default()
                };
                let kind = if cut { Kind::Segmented } else { Kind::Clean };
                check(g.pose(&head, kind), "bad place in recording")?;
                if cut {
                    Seen::Cut(same)
                } else {
                    if let Some(course) = &mut g.course {
                        course.restart();
                    }
                    Seen::Retry
                }
            }
        })
    }

    /// Words for a run that does not fly as it did when it was recorded.
    pub fn other(&self) -> &'static str {
        if self.run.motion == file::MOTION {
            ""
        } else {
            " (recorded with another version of the movement)"
        }
    }
}

impl Game {
    pub fn check_run(&mut self, path: &Path) -> Result<String> {
        self.replay_run(Run::read(path)?)
    }

    pub(in crate::play) fn replay_run(&mut self, run: Run) -> Result<String> {
        let mut r = Replay::begin(run, self)?;
        let (mut places, mut input, mut segments, mut splits) = (0, 0, 1, 0);
        let off = |r: &Replay, g: &Game, want: V| {
            format!(
                "not the same run at tick {}{}: {:?}, recorded {want:?}",
                r.ticks,
                r.other(),
                g.player.pos
            )
        };
        loop {
            let before = self.course.as_ref().map(|c| c.attempt());
            match r.next(self)? {
                Seen::End => break,
                Seen::Tick => {
                    let now = self.course.as_ref().map(|c| c.attempt());
                    let done = now.zip(before).and_then(|(now, old)| now.stage_done(&old));
                    let written = r.run.splits.get(splits).filter(|s| s.tick == r.ticks);
                    if let Some(s) = written {
                        let same = done == Some((s.time.leg.1, s.time.seconds));
                        check(same, &format!("not the same stage time: {done:?}, {s:?}"))?;
                        splits += 1;
                    }
                }
                Seen::Path(pos) => {
                    check(file::same(pos, self.player.pos), &off(&r, self, pos))?;
                    places += 1;
                }
                Seen::Mark(_, pos, vel) => {
                    let p = Player {
                        pos,
                        vel: vel.unwrap_or(self.player.vel),
                        ..Player::default()
                    };
                    check(bits(&p) == bits(&self.player), &off(&r, self, pos))?;
                    places += 1;
                }
                Seen::Cut(same) => {
                    check(same, "not the same moment as the save it goes on from")?;
                    segments += 1;
                }
                Seen::Input(_) => input += 1,
                Seen::Set | Seen::Retry => {}
            }
        }
        let run = &r.run;
        check(splits == run.splits.len(), "a stage time is not in the run")?;
        let now = self.course.as_ref().map(|c| c.attempt());
        let mut time = "unfinished".to_owned();
        if let Some(end) = run.end {
            check(
                now.is_some_and(|a| a.text() == end.text()),
                &format!("not the same finish{}: {}", r.other(), self.course_label),
            )?;
            time = end.clock().map_or(time, crate::play::saves::clock);
        }
        if let Some(t) = run.time {
            let same = now.is_some_and(|a| {
                (a.clock(), a.kinds()[0], file::leg(&a)) == (Some(t.seconds), t.kind, t.leg)
            });
            check(same, &format!("not the time it says: {t:?}"))?;
        }
        if segments > 1 {
            time.push_str(&format!(" in {segments} segments"));
        }
        Ok(format!(
            "Same run: {time}, {} ticks, {places} positions equal, {input} inputs, {} devices",
            r.ticks,
            run.devices.len()
        ))
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Play a recorded run again, from its own start and input alone.
use super::{
    file::{self, Item, Run},
    motion_start,
};
use crate::{
    pack::*,
    play::{Cmd, Game, turn},
};
use std::path::Path;

impl Game {
    pub fn check_run(&mut self, path: &Path) -> Result<String> {
        self.replay_run(&Run::read(path)?)
    }

    pub(super) fn replay_run(&mut self, run: &Run) -> Result<String> {
        check(
            self.camera.is_none() && self.surf.is_none(),
            "runs are recorded on course maps only",
        )?;
        let old = if run.motion == file::MOTION {
            ""
        } else {
            " (recorded with another version of the movement)"
        };
        self.pose(&run.start);
        check(
            unsafe { motion_start(&self.player, run.carried.as_ptr()) } != 0,
            "bad start in recording",
        )?;
        let mut cmd = Cmd {
            version: 24,
            ..Cmd::default()
        };
        let mut look = [0.; 3];
        let mut from = None;
        let (mut ticks, mut marks, mut input) = (0, 0, 0);
        for item in run.items()? {
            match item {
                Item::Tick => {
                    check(cmd.dt > 0. && cmd.dt <= 0.1, "bad tick in recording")?;
                    self.step_observed(cmd, None, false);
                    ticks += 1;
                }
                Item::Moves([forward, side, up], bits) => {
                    (cmd.forward, cmd.side, cmd.up) = (forward, side, up);
                    [cmd.jump, cmd.duck, cmd.walk] = [0, 1, 2].map(|i| i32::from(bits >> i & 1));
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
                }
                Item::View([pitch, yaw]) => (self.player.pitch, self.player.yaw) = (pitch, yaw),
                Item::Look(v) => look = v,
                Item::Mouse(_, d) => {
                    turn(&mut self.player, d, look);
                    input += 1;
                }
                Item::Mark(_, pos) => {
                    check(
                        pos.map(f32::to_bits) == self.player.pos.map(f32::to_bits),
                        &format!(
                            "not the same run at tick {ticks}{old}: {:?}, recorded {pos:?}",
                            self.player.pos
                        ),
                    )?;
                    marks += 1;
                }
                Item::From(i) => from = Some(i),
                Item::Key(..) | Item::Wheel(..) | Item::Axis(..) | Item::FocusLost(_) => input += 1,
            }
        }
        check(ticks == run.ticks, "ticks are missing")?;
        check(
            from.is_none_or(|i| usize::from(i) < run.devices.len()),
            "a device is missing",
        )?;
        let now = self.course.as_ref().map(|c| c.attempt());
        let mut time = "unfinished".to_owned();
        if let Some(end) = run.end {
            check(
                now.is_some_and(|a| a.text() == end.text()),
                &format!("not the same finish{old}: {}", self.course_label),
            )?;
            time = end.clock().map_or(time, crate::play::saves::clock);
        }
        Ok(format!(
            "Same run: {time}, {ticks} ticks, {marks} positions equal, {input} inputs, {} devices",
            run.devices.len()
        ))
    }
}

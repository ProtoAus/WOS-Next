// SPDX-License-Identifier: GPL-2.0-or-later
//! Ephemeral coaching. This lives on the map's Game, outside saves, records,
//! history and the live timer. Finding a line never moves the player.
mod job;
use super::Game;
use crate::console::Console;
use wosnext::{
    Result, check,
    commands::Map,
    labfeed::{Batch, Phase},
};

#[derive(Default)]
pub struct Finder {
    job: Option<job::Job>,
    pub stage: usize,
    pub frame: Option<Batch>,
    pub cursor: f32,
    pub paused: bool,
    pub slow: bool,
    last: Option<f32>,
}

impl Finder {
    pub fn active(&self) -> bool {
        self.stage != 0
    }
    pub fn searching(&self) -> bool {
        self.job.is_some()
    }
    fn control(&mut self, arg: &str) -> Result<()> {
        check(
            self.frame.as_ref().is_some_and(Batch::final_line),
            "Wait for a line first.",
        )?;
        match arg {
            "pause" => self.paused = !self.paused,
            "slow" => self.slow = !self.slow,
            "replay" => {
                self.paused = false;
                self.cursor = 0.;
            }
            _ => unreachable!(),
        }
        Ok(())
    }
    fn update(&mut self, t: f32) -> Result<Option<String>> {
        if let Some(job) = &mut self.job
            && let Some(frame) = job.poll()?
        {
            self.cursor = (frame.lead.len() - 1) as f32;
            let mut message = None;
            if frame.final_line() {
                self.job = None;
                self.cursor = 0.;
                let stage = self.stage;
                let ticks = frame.lead.len() - frame.zero - 1;
                message = Some(if frame.phase == Phase::Verified {
                    format!(
                        "Stage {stage}: verified guide, {:.3} s. Tab > Practise to ride it.",
                        ticks as f64 * 0.015
                    )
                } else {
                    format!("Stage {stage}: partial guide only. No finish found.")
                });
            }
            self.frame = Some(frame);
            self.last = Some(t);
            return Ok(message);
        }
        let dt = (t - self.last.replace(t).unwrap_or(t)).clamp(0., 0.1);
        if let Some(b) = &self.frame
            && b.final_line()
            && !self.paused
        {
            self.cursor =
                (self.cursor + dt / 0.015 * if self.slow { 0.5 } else { 1. }) % b.lead.len() as f32;
        }
        Ok(None)
    }
}

impl Game {
    fn line_command(&mut self, c: &Console, arg: &str) -> Result<()> {
        if arg == "off" {
            self.finder = Finder::default();
            return Ok(());
        }
        if matches!(arg, "pause" | "slow" | "replay") {
            return self.finder.control(arg);
        }
        let map = Map::named(&c.level).ok_or("Surf Finder needs a supported practice map.")?;
        let course = self
            .course
            .as_ref()
            .ok_or("Surf Finder needs a timed course.")?;
        let (track, now) = course.attempt().leg();
        let stage = if arg.is_empty() {
            check(track == 0, "Select a main stage, not a bonus.")?;
            now
        } else {
            arg.parse::<usize>()
                .map_err(|_| "Use surfline [stage | off | pause | slow | replay]")?
        };
        check(
            (1..=map.stages as usize).contains(&stage),
            "No such stage on this map.",
        )?;
        if self.finder.stage == stage && self.finder.searching() {
            return Ok(());
        }
        self.finder = Finder::default();
        self.finder = Finder {
            stage,
            job: Some(job::Job::start(map, stage)?),
            ..Finder::default()
        };
        Ok(())
    }
    pub(super) fn find_line(&mut self, c: &mut Console, arg: &str) {
        match self.line_command(c, arg) {
            Err(e) => {
                let text = format!("Surf Finder: {e}");
                c.log(&text);
                c.board_note(&text);
                self.saves.news(&text, true);
            }
            Ok(()) => {
                let text = if !self.finder.active() {
                    "Guide hidden.".into()
                } else if self.finder.searching() {
                    format!(
                        "Searching stage {} from rest. You can keep surfing.",
                        self.finder.stage
                    )
                } else {
                    "Guide playback updated.".into()
                };
                c.log(&format!("Surf Finder: {text}"));
                c.board_note(&text);
            }
        }
    }
    pub fn finder_frame(&mut self, c: &mut Console, t: f32) {
        if !self.finder.active() {
            return;
        }
        let (text, error) = match self.finder.update(t) {
            Ok(None) => return,
            Ok(Some(text)) => (text, false),
            Err(e) => {
                self.finder = Finder::default();
                (e.to_string(), true)
            }
        };
        c.log(&format!("Surf Finder: {text}"));
        c.board_note(&text);
        if error {
            self.saves.news(&text, true);
        }
    }
}

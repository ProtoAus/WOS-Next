// SPDX-License-Identifier: GPL-2.0-or-later
//! Practice guides. Nothing here injects a command into the player's run.
mod camera;
mod job;
mod local;
mod memory;
pub(crate) use job::headless;
use job::{Action, Event};
pub(crate) use local::study::run as study;
#[cfg(test)]
pub(super) use local::test_line;
pub(crate) use local::{LocalFiles, local_worker};
pub(crate) use memory::worker;
use wosnext::labmemory::Mode as SearchMode;
#[cfg(test)]
mod tests;
mod transport;
use super::{Game, watch::Camera};
use crate::console::Console;
pub use camera::Mode;
use wosnext::{
    Result, check,
    commands::Map,
    labfeed::{Batch, Phase},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Main,
    Stage(usize),
    Bonus(usize),
}
impl Target {
    pub fn leg(self) -> (usize, usize) {
        match self {
            Self::Main => (0, 0),
            Self::Stage(n) => (0, n),
            Self::Bonus(n) => (n, 0),
        }
    }
    pub fn token(self) -> String {
        match self {
            Self::Main => "main".into(),
            Self::Stage(n) => n.to_string(),
            Self::Bonus(n) => format!("b{n}"),
        }
    }
    pub fn label(self) -> String {
        match self {
            Self::Main => "Main".into(),
            Self::Stage(n) => format!("Stage {n}"),
            Self::Bonus(n) => format!("Bonus {n}"),
        }
    }
    fn parse(arg: &str, staged: bool, (track, now): (usize, usize)) -> Result<Self> {
        let index = |s: &str| {
            s.parse::<usize>()
                .ok()
                .filter(|&i| i > 0)
                .ok_or("Expected a positive route number.")
        };
        Ok(match arg {
            "main" => Self::Main,
            "" if track != 0 => Self::Bonus(track),
            "" if staged => Self::Stage(now),
            "" => Self::Main,
            _ if arg.starts_with('b') => {
                Self::Bonus(index(arg.strip_prefix("bonus ").unwrap_or(&arg[1..]))?)
            }
            _ => match index(arg.strip_prefix("stage ").unwrap_or(arg))? {
                1 if !staged => Self::Main,
                n => Self::Stage(n),
            },
        })
    }
}

#[derive(Default)]
pub struct Finder {
    // Never post saved runs, continuations or downloads as live finishes.
    pub(crate) memory_note: &'static str,
    fresh_finish: bool,
    pub(crate) local_guide: bool,
    pub public_replay: bool,
    pub(super) receipt: Option<super::tas::Submission>,
    job: Option<job::Job>,
    pub target: Option<Target>,
    pub frame: Option<Batch>,
    pub camera: Mode,
    free: Option<Camera>,
    spectator: Option<Camera>,
    pub(crate) avatar: crate::rider::Guide,
    pub cursor: f32,
    pub paused: bool,
    speed_index: Option<usize>,
    last: Option<f32>,
}
impl Finder {
    pub fn active(&self) -> bool {
        self.target.is_some()
    }
    pub fn searching(&self) -> bool {
        self.job.is_some()
    }
    pub fn can_submit(&self) -> bool {
        self.fresh_finish
            && !self.local_guide
            && !self.public_replay
            && self
                .frame
                .as_ref()
                .is_some_and(|b| b.phase == Phase::Verified)
            && self.target.is_some()
    }
    pub fn show_line(&mut self, target: Target, batch: Batch) {
        *self = Self {
            target: Some(target),
            camera: Mode::Chase,
            frame: Some(batch),
            ..Self::default()
        };
    }
    fn control(&mut self, arg: &str) -> Result<()> {
        if let Some(name) = arg.strip_prefix("camera ") {
            let camera = if name == "next" {
                self.camera.next()
            } else {
                Mode::ALL
                    .into_iter()
                    .find(|m| m.id() == name)
                    .ok_or("Use surfline camera player|first|chase|start|free|next")?
            };
            self.set_camera(camera);
            return Ok(());
        }
        check(
            self.frame.as_ref().is_some_and(Batch::final_line),
            "Wait for a line first.",
        )?;
        match arg {
            "pause" => self.paused = !self.paused,
            "slow" => self.set_speed(if self.speed() == 0.5 { 1. } else { 0.5 }),
            "replay" => {
                self.paused = false;
                self.cursor = 0.;
            }
            "back" | "step" => {
                self.paused = true;
                self.cursor = (self.cursor.floor() + if arg == "step" { 1. } else { -1. })
                    .clamp(0., (self.frame.as_ref().unwrap().lead.len() - 1) as f32);
            }
            _ => return Err("Unknown playback control.".into()),
        }
        Ok(())
    }
    fn update(&mut self, t: f32) -> Result<Option<String>> {
        if let Some(job) = &mut self.job
            && let Some(event) = job.poll()?
        {
            self.last = Some(t);
            return self.event(event, t);
        }
        let dt = (t - self.last.replace(t).unwrap_or(t)).clamp(0., 0.1);
        if let Some(b) = &self.frame
            && b.final_line()
            && !self.paused
        {
            self.cursor = (self.cursor + dt / 0.015 * self.speed()) % b.lead.len() as f32;
        }
        Ok(None)
    }
    fn event(&mut self, event: Event, t: f32) -> Result<Option<String>> {
        match event {
            Event::Forgotten => {
                *self = Self::default();
                Ok(Some(
                    "Forgot this route's saved line and approaches.".into(),
                ))
            }
            Event::Preview(frame) => {
                self.cursor = (frame.lead.len() - 1) as f32;
                self.frame = Some(frame);
                Ok(None)
            }
            Event::Done(frame, report) => {
                let target = self.target.ok_or("missing route")?;
                let ticks = frame.lead.len() - frame.zero - 1;
                let mut message = if frame.phase == Phase::Verified {
                    let kind = if self.local_guide {
                        "local replay finish"
                    } else if matches!(target, Target::Bonus(_)) {
                        "replayed bonus finish"
                    } else {
                        "verified finish"
                    };
                    format!(
                        "{}: {kind}, {:.3} s. Open SurfLab to practise.",
                        target.label(),
                        ticks as f64 * 0.015
                    )
                } else {
                    format!("{}: partial guide only. No finish found.", target.label())
                };
                let (mode, free, local) = (self.camera, self.free, self.local_guide);
                self.show_line(target, frame);
                self.local_guide = local;
                self.fresh_finish = report.fresh();
                self.memory_note = report.storage.label();
                if !self.memory_note.is_empty() {
                    message.push_str(&format!(
                        " {}  Stage {}, CP {}, {} resumed. Stop: {:?}.",
                        self.memory_note, report.stage, report.gates, report.resumed, report.stop
                    ));
                }
                self.camera = mode;
                self.free = free;
                self.last = Some(t);
                Ok(Some(message))
            }
        }
    }
}
impl Game {
    fn line_command(&mut self, c: &mut Console, arg: &str) -> Result<()> {
        if arg == "off" {
            self.finder = Finder::default();
            c.release();
            return Ok(());
        }
        check(
            self.surf.is_none() || self.guide_files.is_some(),
            "Reload the map before searching.",
        )?;
        if arg == "menu" {
            check(
                self.guide_files.is_some()
                    || (Map::named(&c.level).is_some() && self.course.is_some()),
                "Surf Finder needs a playable map.",
            )?;
            c.finder_menu(self);
            return Ok(());
        }
        if arg.starts_with("camera ")
            || matches!(arg, "pause" | "slow" | "replay" | "back" | "step")
        {
            check(self.finder.active(), "Find a line first (surfline menu).")?;
            self.finder.control(arg)?;
            c.release();
            return Ok(());
        }
        let (first, rest) = arg.split_once(' ').unwrap_or((arg, ""));
        let (action, arg) = Action::parse(first)
            .map_or((Action::Search(SearchMode::Fresh), arg), |a| {
                (a, rest.trim())
            });
        check(
            action != Action::Forget || !arg.is_empty(),
            "Specify a route: surfline forget main | N | bN",
        )?;
        let target = if let Some(course) = &self.course {
            let target = Target::parse(arg, course.staged(), course.attempt().leg())?;
            check(
                course.legs().contains(&target.leg()),
                "No such route on this map.",
            )?;
            target
        } else {
            check(
                self.guide_files.is_some()
                    && matches!(arg, "" | "main")
                    && matches!(action, Action::Search(SearchMode::Off | SearchMode::Fresh)),
                "No timed route on this map.",
            )?;
            Target::Main
        };
        check(
            !wosnext::SURF_TRIAL,
            "Route search uses standard physics. Restart with ./wosnext --standard --practice.",
        )?;
        if self.finder.target == Some(target)
            && self.finder.job.as_ref().is_some_and(|j| j.action == action)
        {
            return Ok(());
        }
        let camera = if self.finder.active() {
            self.finder.camera
        } else {
            Mode::Chase
        };
        self.finder = Finder::default();
        self.finder = Finder {
            target: Some(target),
            camera,
            local_guide: self.guide_files.is_some(),
            job: Some(job::Job::start(&c.level, target, self.guide_files, action)?),
            ..Finder::default()
        };
        c.release();
        Ok(())
    }
    pub(super) fn find_line(&mut self, c: &mut Console, arg: &str) {
        match self.line_command(c, arg.trim()) {
            Err(e) => {
                let text = format!("Surf Finder: {e}");
                c.log(&text);
                c.lab.message(&text);
                self.saves.news(&text, true);
            }
            Ok(()) => {
                if arg == "menu" {
                    return;
                }
                let text = match self.finder.target {
                    None => "Guide hidden.".into(),
                    Some(target) if self.finder.searching() => {
                        format!(
                            "{} {}. Open SurfLab for cameras.",
                            self.finder.job.as_ref().unwrap().action.label(),
                            target.label()
                        )
                    }
                    _ => "Guide playback updated.".into(),
                };
                c.log(&format!("Surf Finder: {text}"));
            }
        }
    }
    pub fn finder_frame(&mut self, c: &mut Console, t: f32) {
        self.update_finder(c, t);
        if !self.watching() {
            self.finder.sync_transport(c);
            c.watch.can_submit = self.submission() == super::tas::Submission::Ready;
        }
    }
    fn update_finder(&mut self, c: &mut Console, t: f32) {
        if !self.finder.active() {
            return;
        }
        if !self.watching() {
            let dt = (t - self.finder.last.unwrap_or(t)).clamp(0., 0.1);
            self.finder.fly(c, dt);
        }
        let result = self.finder.update(t);
        if !self.watching() {
            self.finder.spectator = self.finder.camera_at(self.scenery());
            if self.finder.camera == Mode::Free {
                self.finder.free = self.finder.spectator;
            }
        }
        let (text, error) = match result {
            Ok(None) => return,
            Ok(Some(text)) => (text, false),
            Err(e) => {
                self.finder = Finder::default();
                (e.to_string(), true)
            }
        };
        c.log(&format!("Surf Finder: {text}"));
        if error {
            c.lab.message(&text);
            self.saves.news(&text, true);
        } else if self.finder.can_submit() {
            self.offer_tas(c);
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Timer progress inside a practice save: one text line, checked on the way in.
use super::{Attempt, Course, Phase, StageClock};
use std::fmt::Write;

// Longer than any session, short enough to keep millisecond steps exact.
const LONGEST: f64 = 1e7;

impl Attempt {
    pub(crate) fn text(&self) -> String {
        let phase = match self.phase {
            Phase::Idle => "idle",
            Phase::Armed => "armed",
            Phase::Running => "running",
            Phase::Handover => "handover",
            Phase::Finished => "finished",
        };
        let (clock, at) = match self.stage_clock {
            StageClock::Held => ("held", 0.),
            StageClock::Crossing(at) => ("crossing", at),
            StageClock::Timing(at) => ("timing", at),
        };
        let mut out = format!(
            "{phase} {} {} {} {} {} {} {clock} {at}",
            self.track,
            self.segment,
            u8::from(self.stage_only),
            u8::from(self.jumped),
            self.elapsed,
            self.gates,
        );
        for t in [self.split, self.previous] {
            match t {
                Some(t) => write!(out, " {t}").unwrap(),
                None => out.push_str(" -"),
            }
        }
        out
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        let f = text.split(' ').collect::<Vec<_>>();
        let [
            phase,
            track,
            segment,
            stage_only,
            jumped,
            elapsed,
            gates,
            clock,
            at,
            split,
            previous,
        ] = f[..]
        else {
            return None;
        };
        let time = |s: &str| s.parse().ok().filter(|t| (0. ..LONGEST).contains(t));
        let maybe = |s: &str| {
            if s == "-" {
                Some(None)
            } else {
                time(s).map(Some)
            }
        };
        let flag = |s: &str| match s {
            "0" => Some(false),
            "1" => Some(true),
            _ => None,
        };
        let at = time(at)?;
        Some(Self {
            phase: match phase {
                "idle" => Phase::Idle,
                "armed" => Phase::Armed,
                "running" => Phase::Running,
                "handover" => Phase::Handover,
                "finished" => Phase::Finished,
                _ => return None,
            },
            track: track.parse().ok()?,
            segment: segment.parse().ok()?,
            stage_only: flag(stage_only)?,
            jumped: flag(jumped)?,
            elapsed: time(elapsed)?,
            gates: gates.parse().ok()?,
            split: maybe(split)?,
            previous: maybe(previous)?,
            stage_clock: match clock {
                "held" => StageClock::Held,
                "crossing" => StageClock::Crossing(at),
                "timing" => StageClock::Timing(at),
                _ => return None,
            },
            practice: true,
        })
    }

    #[cfg(test)]
    pub(crate) fn practice(&self) -> bool {
        self.practice
    }

    /// The run clock, once a run has started.
    pub(crate) fn clock(&self) -> Option<f64> {
        (!matches!(self.phase, Phase::Idle | Phase::Armed)).then_some(self.elapsed)
    }

    pub(crate) fn over(&self) -> bool {
        self.phase == Phase::Finished
    }

    /// One stage or bonus on its own, not the whole course.
    pub(crate) fn single(&self) -> bool {
        self.stage_only
    }

    /// Bonus number (0 = main) and stage, both as players count them.
    pub(crate) fn leg(&self) -> (usize, usize) {
        (self.track, self.segment + 1)
    }
}

impl Course {
    /// Indices from a file must name parts of this course.
    pub(crate) fn fits(&self, a: &Attempt) -> bool {
        self.tracks.get(a.track).is_some_and(|t| {
            let next = a.segment + usize::from(a.phase == Phase::Handover);
            next < t.starts.len() && a.gates <= t.checkpoints.len()
        })
    }

    pub(crate) fn staged(&self) -> bool {
        self.tracks[0].starts.len() > 1
    }

    /// Any load, or a rewind: this run's time no longer counts.
    pub(crate) fn practice(&mut self) {
        self.run.practice = true;
    }

    /// Over the line of a stage, a bonus or the course, and it counts.
    pub(crate) fn finished(&self) -> bool {
        matches!(self.run.phase, Phase::Handover | Phase::Finished) && !self.run.practice
    }

    /// In a start zone, before its clock runs.
    pub(crate) fn armed(&self) -> bool {
        self.run.phase == Phase::Armed
    }

    /// Waiting for a start that would count: nothing of a run has happened yet.
    pub(crate) fn waiting(&self) -> bool {
        self.armed() && !self.run.practice
    }
}

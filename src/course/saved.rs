// SPDX-License-Identifier: GPL-2.0-or-later
//! Timer progress inside a practice save: one text line, checked on the way in.
use super::{Attempt, Course, Kind, Phase, StageClock};
use std::fmt::Write;

// Longer than any session, short enough to keep millisecond steps exact.
const LONGEST: f64 = 1e7;

impl Kind {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "0" => Some(Self::Clean),
            "1" => Some(Self::Segmented),
            "2" => Some(Self::Practice),
            _ => None,
        }
    }
}

impl Attempt {
    pub fn text(&self) -> String {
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

    pub fn parse(text: &str) -> Option<Self> {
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
            // The public leg number and a handover both add one.
            segment: segment.parse().ok().filter(|&s| s < usize::MAX)?,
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
            kind: Kind::Practice,
            stage_kind: Kind::Practice,
        })
    }

    /// Of the run, and of the stage it is on.
    pub fn kinds(&self) -> [Kind; 2] {
        [self.kind, self.stage_kind]
    }

    pub fn of(mut self, kinds: [Kind; 2]) -> Self {
        [self.kind, self.stage_kind] = kinds;
        self
    }

    /// The stage of a full run that this tick completed: its number and time.
    pub fn stage_done(&self, before: &Self) -> Option<(usize, f64)> {
        let full = !self.stage_only && self.track == 0 && before.phase == Phase::Running;
        let on = full && !before.stage_only && self.segment == before.segment + 1;
        let end = full && self.over() && self.segment > 0;
        if on && self.phase == Phase::Running {
            Some((self.segment, self.previous?))
        } else if end {
            let time = self.stage_clock.elapsed(self.elapsed);
            (time > 0.).then_some((self.segment + 1, time))
        } else {
            None
        }
    }

    /// In a stage's start, before its own clock runs.
    pub fn stage_waits(&self) -> bool {
        self.segment > 0
            && !self.stage_only
            && self.phase == Phase::Running
            && !matches!(self.stage_clock, StageClock::Timing(_))
    }

    /// A stage flown on its own is done, the next one waits.
    pub fn handed_over(&self) -> bool {
        self.phase == Phase::Handover
    }

    pub fn running(&self) -> bool {
        self.phase == Phase::Running
    }

    /// The run clock, once a run has started.
    pub fn clock(&self) -> Option<f64> {
        (!matches!(self.phase, Phase::Idle | Phase::Armed)).then_some(self.elapsed)
    }

    pub fn over(&self) -> bool {
        self.phase == Phase::Finished
    }

    /// One stage or bonus on its own, not the whole course.
    pub fn single(&self) -> bool {
        self.stage_only
    }

    /// Number of ordered checkpoints credited by the timer in this attempt.
    pub fn checkpoints(&self) -> usize {
        self.gates
    }

    /// Bonus number (0 = main) and stage, both as players count them.
    pub fn leg(&self) -> (usize, usize) {
        (self.track, self.segment + 1)
    }
}

impl Course {
    /// Indices from a file must name parts of this course.
    pub fn fits(&self, a: &Attempt) -> bool {
        self.tracks.get(a.track).is_some_and(|t| {
            let next = a.segment + usize::from(a.phase == Phase::Handover);
            next < t.starts.len() && a.gates <= t.checkpoints.len()
        })
    }

    pub fn staged(&self) -> bool {
        self.tracks[0].starts.len() > 1
    }

    /// From here on this run is worth no more than that.
    pub fn at_best(&mut self, kind: Kind) {
        let r = &mut self.run;
        r.kind = r.kind.max(kind);
        r.stage_kind = r.stage_kind.max(kind);
    }

    /// Over the line of a stage, a bonus or the course, and it has a time.
    pub fn finished(&self) -> bool {
        matches!(self.run.phase, Phase::Handover | Phase::Finished)
            && self.run.kind != Kind::Practice
    }

    /// In a start zone, before its clock runs.
    pub fn armed(&self) -> bool {
        self.run.phase == Phase::Armed
    }

    /// Waiting for a start that would count: nothing of a run has happened yet.
    pub fn waiting(&self) -> bool {
        self.armed() && self.run.kind == Kind::Clean
    }

    /// Main, stages and bonuses as (track, stage), stage 0 for a whole track.
    pub fn legs(&self) -> Vec<(usize, usize)> {
        let stages = self.tracks[0].starts.len();
        let stages = if stages > 1 { stages } else { 0 };
        [(0, 0)]
            .into_iter()
            .chain((1..=stages).map(|s| (0, s)))
            .chain(
                (1..self.tracks.len())
                    .filter_map(|t| (!self.tracks[t].starts.is_empty()).then_some((t, 0))),
            )
            .collect()
    }
}

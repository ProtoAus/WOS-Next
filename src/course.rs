// SPDX-License-Identifier: GPL-2.0-or-later
//! Offline practice subset of WOS 67031a31 sv_timer.qc. One sample per local
//! movement step, not a server clock, ranked run, evidence or PB submission.
mod display;
// The desktop's tests also build synthetic courses from these fixtures.
#[cfg(any(test, feature = "desktop"))]
#[doc(hidden)]
pub mod display_tests;
#[cfg(any(feature = "desktop", feature = "local-checker"))]
mod local;
mod region;
mod saved;
mod zones;
pub use display::{Display, Zone};

use crate::{Result, V, simulation::Player};
use std::fmt::Write;
use zones::Track;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Phase {
    #[default]
    Idle,
    Armed,
    Running,
    // A stage-only finish holds its result until the next start is clear.
    Handover,
    Finished,
}

// SV_TimerFrame step 3b: the separate stage clock in a full run. A fly-through
// keeps time from the swept hit; a sampled visit waits for the feet to leave.
#[derive(Default, Clone, Copy)]
enum StageClock {
    Crossing(f64),
    #[default]
    Held,
    Timing(f64),
}

impl StageClock {
    fn update(&mut self, now: f64, inside: bool, touched: bool) {
        match *self {
            Self::Crossing(_) if inside => *self = Self::Held,
            Self::Crossing(at) if !touched => *self = Self::Timing(at),
            Self::Held if !inside => *self = Self::Timing(now),
            Self::Timing(_) if inside => *self = Self::Crossing(now), // stage fail
            _ => {}
        }
    }

    fn elapsed(&self, now: f64) -> f64 {
        match *self {
            Self::Crossing(at) | Self::Timing(at) => now - at,
            Self::Held => 0.,
        }
    }
}

/// What a time is worth. Worse kinds come later.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    #[default]
    Clean,
    /// Flown on from a save or a rewind: a time of its own kind.
    Segmented,
    /// After noclip, setpos or changed rules: no time at all.
    Practice,
}

#[derive(Default, Clone, Copy)]
pub struct Attempt {
    phase: Phase,
    track: usize,
    segment: usize,
    stage_only: bool,
    jumped: bool,
    elapsed: f64,
    gates: usize,
    split: Option<f64>,
    previous: Option<f64>,
    stage_clock: StageClock,
    // Both end at the next real start, see tick(). A stage of a full run is
    // clean again once its own start was left from a stand.
    kind: Kind,
    stage_kind: Kind,
}

// SV_TimerFast and SV_TimerNotFast allow one unit above the default surf
// walk / jump speeds (cfg/default.cfg).
const WALK: f32 = 261.;

pub struct Course {
    tracks: Vec<Track>,
    cap: f32,
    run: Attempt,
}

impl Course {
    /// Resolve only reviewed local files, relative to the maps directory.
    pub fn load(maps: &std::path::Path, name: &str) -> Result<Self> {
        let (cap, tracks) = zones::load(maps, name)?;
        Ok(Self {
            tracks,
            cap,
            run: Attempt::default(),
        })
    }

    /// Discard all progress. Feed the next actual movement step, never a sweep
    /// across an explicit placement, save load or spectator camera transition.
    pub fn reset(&mut self) {
        self.run = Attempt::default();
    }

    pub fn validate_targets(&self, points: &[(String, V, V)]) -> Result<()> {
        for start in self.tracks.iter().flat_map(|t| &t.starts) {
            if start.target.is_empty() && start.position.is_some() {
                continue;
            }
            let mut matches = points
                .iter()
                .filter(|(n, ..)| n.eq_ignore_ascii_case(&start.target));
            if matches.next().is_none() || matches.next().is_some() {
                return Err("practice destination missing or ambiguous".into());
            }
        }
        Ok(())
    }

    // Only per-run progress is mutable. Geometry and track indices stay with
    // this loaded course; practice snapshots cannot outlive their game.
    pub fn progress(&self) -> (usize, bool) {
        (
            self.run.segment,
            matches!(self.run.phase, Phase::Handover | Phase::Finished),
        )
    }

    pub fn attempt(&self) -> Attempt {
        self.run
    }

    /// Reject a snapshot from a different layout before any indexing.
    pub fn restore(&mut self, attempt: Attempt) -> bool {
        if !self.fits(&attempt) {
            return false;
        }
        self.run = attempt;
        true
    }

    /// Use in the mover command, not as a second post-move velocity clamp.
    pub fn max_velocity(&self) -> f32 {
        self.cap
    }

    fn start(&self, track: usize, stage: usize) -> Option<&zones::Start> {
        self.tracks.get(track)?.starts.get(stage.checked_sub(1)?)
    }

    /// Track 0 is main; bonuses and stages are numbered from 1. An empty
    /// name denotes a position-only local start, not a missing stage.
    pub fn restart_target(&self, track: usize, stage: usize) -> Option<&str> {
        Some(&self.start(track, stage)?.target)
    }

    /// Explicit position and yaw, if authored. The host still resolves BSP
    /// targets and floor snaps; a polygon centre is not a spawn pose.
    pub fn restart_position(&self, track: usize, stage: usize) -> Option<(V, f32)> {
        self.start(track, stage)?.position
    }

    /// The primary restart region's ring and vertical bounds.
    pub fn start_outline(&self, track: usize, stage: usize) -> Option<(&[[f32; 2]], [f32; 2])> {
        Some(self.start(track, stage)?.regions.first()?.outline())
    }

    pub fn start_contains(&self, track: usize, stage: usize, pos: V) -> bool {
        self.start(track, stage).is_some_and(|s| s.contains(pos))
    }

    /// Track and number of the start that a restart leads to now.
    pub fn restart_leg(&self) -> (usize, usize) {
        let (track, segment) = self.due();
        (track, segment + 1)
    }

    fn due(&self) -> (usize, usize) {
        let r = &self.run;
        match r.phase {
            Phase::Finished => (0, 0), // SV_TimerResetWord: !r after END means !m.
            Phase::Handover => (r.track, r.segment + 1),
            _ => (r.track, r.segment),
        }
    }

    /// Target name for !r. Call restart only if the placement succeeds.
    pub fn current_target(&self) -> &str {
        let (track, segment) = self.due();
        &self.tracks[track].starts[segment].target
    }

    /// Notify a successful !r placement. For !m call reset, then restart.
    pub fn restart(&mut self) {
        let (track, segment) = self.due();
        let stage_only = self.run.stage_only && self.run.phase != Phase::Finished;
        self.place(track, segment, stage_only);
    }

    /// Notify an explicit !s N (0, N) or !b N (N, 1) placement. !s 1 on a
    /// staged map times stage one only. Invalid requests leave the clock alone.
    pub fn arm(&mut self, track: usize, stage: usize) -> bool {
        if self.restart_target(track, stage).is_none() {
            return false;
        }
        self.place(track, stage - 1, self.tracks[track].starts.len() > 1);
        true
    }

    fn place(&mut self, track: usize, segment: usize, stage_only: bool) {
        let r = &mut self.run;
        // SV_TimerWouldRestartSeg: a retry of the current later stage in a
        // full run costs time, rather than silently converting to a stage run.
        if r.phase == Phase::Running
            && !r.stage_only
            && segment > 0
            && r.track == track
            && r.segment == segment
        {
            r.stage_clock = StageClock::Crossing(r.elapsed);
            r.jumped = false;
        } else {
            *r = Attempt::armed(track, segment, stage_only);
        }
    }

    pub fn energy_floor(&self, track: usize, segment: usize) -> Option<f32> {
        Some(self.start_outline(track, segment.checked_add(1)?)?.1[0])
    }

    // HUD_UpdateAnchor samples the feet, not a swept timer contact. Only
    // an idle START (not a STAGE) also rebases the grounded jump reference.
    pub fn energy_zone(&self, feet: V) -> Option<(f32, bool)> {
        let (track, segment) = self.occupied(feet)?;
        Some((
            self.energy_floor(track, segment)?,
            segment == 0 && self.run.phase != Phase::Running,
        ))
    }

    fn occupied(&self, p: V) -> Option<(usize, usize)> {
        self.tracks
            .iter()
            .position(|t| t.starts.first().is_some_and(|s| s.contains(p)))
            .map(|track| (track, 0))
            .or_else(|| {
                self.tracks[0]
                    .starts
                    .iter()
                    .enumerate()
                    .skip(1)
                    .find(|(_, s)| s.contains(p))
                    .map(|(i, _)| (0, i))
            })
    }

    fn arm_if_idle(&mut self, pos: V) {
        if self.run.phase == Phase::Idle
            && let Some((track, segment)) = self.occupied(pos)
        {
            let kind = self.run.kind;
            self.run = Attempt::armed(track, segment, segment > 0);
            (self.run.kind, self.run.stage_kind) = (kind, kind);
        }
    }

    /// Attribute an accepted takeoff to the box it left, not a new stage
    /// reached by a sweep or teleport during the same command.
    pub fn first_jump(&mut self, from: V) -> bool {
        self.arm_if_idle(from);
        !matches!(self.run.phase, Phase::Idle | Phase::Finished)
            && !std::mem::replace(&mut self.run.jumped, true)
    }

    /// Call once per completed local simulation tick (dt in seconds). A map
    /// teleport samples the landing, never the space between the two rooms.
    pub fn tick(&mut self, before: &Player, after: &Player, dt: f32) {
        let old = self.run;
        self.advance(before, after, dt);
        let r = &mut self.run;
        // Off to the next stage on its own: only that stage's start matters.
        let next = old.phase == Phase::Handover && r.phase != Phase::Handover;
        r.kind = if next { old.stage_kind } else { old.kind };
        r.stage_kind = old.stage_kind;
        // A saved speed must not be carried into a clean run. Standing in a
        // start zone at walking speed is as good as a restart.
        let [vx, vy, _] = after.vel;
        if after.grounded == 0 || vx * vx + vy * vy > WALK * WALK {
            return;
        }
        match r.phase {
            Phase::Armed => (r.kind, r.stage_kind) = (Kind::Clean, Kind::Clean),
            Phase::Handover => r.stage_kind = Kind::Clean,
            Phase::Running if r.stage_waits() => r.stage_kind = Kind::Clean,
            _ => {}
        }
    }

    fn advance(&mut self, before: &Player, after: &Player, dt: f32) {
        if !dt.is_finite()
            || dt <= 0.
            || !before.pos.iter().chain(&after.pos).all(|x| x.is_finite())
        {
            self.reset();
            return;
        }
        let warp = before.teleports != after.teleports;
        let b = after.pos;
        let a = if warp { b } else { before.pos };
        self.arm_if_idle(before.pos);
        let occupied = self.occupied(b);
        let r = &mut self.run;
        let route = &self.tracks[r.track];
        if r.phase == Phase::Running {
            r.elapsed += f64::from(dt);
        } else if matches!(r.phase, Phase::Armed | Phase::Handover) {
            let next = r.segment + usize::from(r.phase == Phase::Handover);
            if !route.starts[next].touches(b, b) {
                if r.phase == Phase::Handover {
                    // The next takeoff may be inside the box, before departure.
                    let jumped = r.jumped;
                    *r = Attempt::armed(r.track, next, true);
                    r.jumped = jumped;
                }
                // SV_TimerStart stamps this sample: the departure tick reads 0.
                r.phase = Phase::Running;
            }
        }
        if r.phase != Phase::Running {
            if let Some((track, segment)) = occupied {
                let same_arm = r.phase == Phase::Armed && (r.track, r.segment) == (track, segment);
                let handover =
                    r.phase == Phase::Handover && (r.track, r.segment + 1) == (track, segment);
                if !same_arm && !handover {
                    *r = Attempt::armed(track, segment, segment > 0);
                }
            }
            return;
        }

        r.collect(route, a, b);
        let end = route.ends.iter().any(|z| z.touches(a, b));
        let stage = route
            .starts
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, z)| z.touches(a, b))
            .map(|(i, _)| i);
        if let Some((track, segment)) = occupied {
            let [vx, vy, vz] = after.vel;
            let walk = vx * vx + vy * vy <= WALK * WALK;
            if track != r.track {
                // SV_TimerCourseStart: flying through another start is not a
                // switch. Player exposes velocity, not the server's carrier.
                if segment == 0
                    && !end
                    && stage.is_none()
                    && (warp || (after.grounded != 0 && vz <= 0. && walk))
                {
                    *r = Attempt::armed(track, 0, false);
                    return;
                }
            } else if segment == 0 && !(end && r.can_finish(route)) {
                let keep_stage_one = warp && r.stage_only && r.segment == 0;
                *r = Attempt::armed(track, 0, keep_stage_one);
                return;
            } else if segment > 0
                && r.stage_only
                && segment == r.segment
                && !end
                && (warp
                    || (!route.starts[segment].contains(a) && walk && vz.abs() <= 301.99338 + 1.))
            {
                // SV_TimerBackInBox, with default surf walk / jump speeds.
                *r = Attempt::armed(track, segment, true);
                return;
            }
        }
        // SV_ZoneScanF: an end outranks a stage. Only the next stage can
        // advance a split; out-of-order boundaries do not change progress.
        if end {
            if r.can_finish(route) {
                r.phase = Phase::Finished;
            }
        } else if stage == Some(r.segment + 1) {
            r.jumped = false;
            if r.stage_only {
                r.phase = Phase::Handover;
                return;
            }
            // Capture the completed stage before starting the next one.
            // A later stage may have been held at its start or retried: the
            // difference of cumulative run splits is not its duration.
            r.previous = Some(if r.segment == 0 {
                r.elapsed
            } else {
                r.stage_clock.elapsed(r.elapsed)
            });
            r.segment += 1;
            r.split = Some(r.elapsed);
            r.stage_clock = StageClock::Crossing(r.elapsed);
        }
        if !r.stage_only && r.segment > 0 && r.phase == Phase::Running {
            let inside = occupied == Some((r.track, r.segment));
            if inside && matches!(r.stage_clock, StageClock::Timing(_)) {
                r.jumped = false; // retry within a full run
            }
            r.stage_clock
                .update(r.elapsed, inside, stage == Some(r.segment));
        }
    }

    pub fn write_label(&self, text: &mut String) {
        let r = &self.run;
        let route = &self.tracks[r.track];
        text.clear();
        text.push_str("Practice ");
        if r.track > 0 {
            write!(text, "Bonus {}", r.track).unwrap();
        } else if r.stage_only {
            write!(text, "Stage {}", r.segment + 1).unwrap();
        } else {
            text.push_str("Main");
            if route.starts.len() > 1 {
                write!(text, " S{}/{}", r.segment + 1, route.starts.len()).unwrap();
            }
        }
        match r.phase {
            Phase::Idle => text.push_str(" idle"),
            Phase::Armed => text.push_str(" armed"),
            Phase::Running => text.push_str(" running"),
            Phase::Handover | Phase::Finished => text.push_str(" finished"),
        }
        text.push_str(match r.kind {
            Kind::Clean => "",
            Kind::Segmented => " segmented",
            Kind::Practice => " without a time",
        });
        clock(text, r.elapsed);
        if !route.checkpoints.is_empty() {
            write!(text, " CP {}/{}", r.gates, route.checkpoints.len()).unwrap();
        }
        if let Some(split) = r.split {
            text.push_str(" split");
            clock(text, split);
        }
        if !r.stage_only && r.segment > 0 {
            text.push_str(" stage");
            clock(text, r.stage_clock.elapsed(r.elapsed));
        }
    }
}

impl Attempt {
    fn armed(track: usize, segment: usize, stage_only: bool) -> Self {
        Self {
            phase: Phase::Armed,
            track,
            segment,
            stage_only,
            ..Self::default()
        }
    }

    fn can_finish(&self, route: &Track) -> bool {
        // SV_TimerBoundaryAllowed (P2482) deliberately does not require every
        // stage split. A staged full run must at least have reached stage two.
        self.gates == route.checkpoints.len()
            && (route.starts.len() == 1 || self.stage_only || self.segment > 0)
    }

    fn collect(&mut self, route: &Track, a: V, b: V) {
        let mut prev = 0.;
        for gate in &route.checkpoints[self.gates..] {
            if !gate.touches(a, b) {
                break;
            }
            let contact = gate.contact(a, b);
            if contact < prev {
                break;
            }
            prev = contact;
            self.gates += 1;
            self.previous = None;
            self.split = Some(self.elapsed);
        }
    }
}

fn clock(text: &mut String, seconds: f64) {
    let ms = (seconds * 1000.).round() as u64;
    if ms >= 3_600_000 {
        write!(text, " {}:{:02}", ms / 3_600_000, ms / 60_000 % 60).unwrap();
    } else {
        write!(text, " {}", ms / 60_000).unwrap();
    }
    write!(text, ":{:02}.{:03}", ms / 1000 % 60, ms % 1000).unwrap();
}

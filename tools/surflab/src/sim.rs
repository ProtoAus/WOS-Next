// SPDX-License-Identifier: GPL-2.0-or-later
//! One headless World guard, one simulation thread. Never write inputs or correct position.
use crate::{
    adviser::{self, Ride, SPAN},
    contact,
    cutoff::viable,
};
use std::{collections::BTreeMap, ffi::c_void, path::Path, ptr::NonNull};
use wosnext::{
    Result,
    checker::Checker,
    commands::{Input, Route, Tape},
    course::{Attempt, Course},
    simulation::{self, Cmd, Player},
};
unsafe extern "C" {
    fn motion_save(p: *const Player) -> *mut c_void;
    fn motion_load(p: *mut Player, s: *const c_void) -> i32;
    fn motion_forget(s: *mut c_void);
    fn motion_ramp_normal(n: *mut f32);
}

// Only constructed while Engine owns the native world; no borrowed map pointers
// enter Rust. Loading checks the current native map generation as well.
struct Movement(NonNull<c_void>);
impl Movement {
    fn save(p: &Player) -> Result<Self> {
        Ok(Self(
            NonNull::new(unsafe { motion_save(p) }).ok_or("movement snapshot unavailable")?,
        ))
    }
    fn load(&self) -> Result<Player> {
        let mut p = Player::default();
        if unsafe { motion_load(&mut p, self.0.as_ptr()) } != 1 {
            return Err("native restore failed".into());
        }
        Ok(p)
    }
}
impl Drop for Movement {
    fn drop(&mut self) {
        unsafe { motion_forget(self.0.as_ptr()) }
    }
}

pub struct Snapshot {
    native: Movement,
    pub(crate) attempt: Attempt,
    pub p: Player,
}
impl Snapshot {
    // Only called immediately on the current state in an observer or after a fork step.
    pub(crate) fn capture(p: Player, c: &Course) -> Result<Self> {
        let native = Movement::save(&p)?;
        Ok(Self {
            native,
            p,
            attempt: c.attempt(),
        })
    }
    pub(crate) fn restore(&self, c: &mut Course) -> Result<Player> {
        let p = self.native.load()?;
        if !c.restore(self.attempt) || p != self.p || !self.attempt.running() {
            return Err("snapshot or course restore failed".into());
        }
        Ok(p)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub p: Player,
    pub normal: [f32; 3],
}
impl Sample {
    pub(crate) fn read(p: Player) -> Self {
        let mut normal = [0.; 3];
        unsafe { motion_ramp_normal(normal.as_mut_ptr()) };
        Self { p, normal }
    }
}
pub const MAX_WINDOWS: usize = 48;
pub struct Guide {
    pub frames: Vec<Player>,
    pub normals: Vec<[f32; 3]>,
    pub rides: Vec<Ride>,
    pub zero: usize,
    pub starts: BTreeMap<usize, Snapshot>, // indexed by exclusive end of steering window
}
pub struct Engine {
    checker: Checker,
    course: Course,
    cmd: Cmd,
    route: Route,
    pub steps: u64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edit {
    pub stop: usize,
    pub first: [f32; 2],
    pub repair: [f32; 2],
    pub shift: isize,
    pub later: Option<(usize, [f32; 2])>,
}
impl Edit {
    pub fn at(stop: usize) -> Self {
        Self {
            stop,
            first: [0.; 2],
            repair: [0.; 2],
            shift: 0,
            later: None,
        }
    }
    pub fn input(self, inputs: &[Input], k: usize) -> Result<Input> {
        // Shift only the control stream, and only AFTER the entire observation interval.
        let source = if k >= self.stop + 5 {
            k.checked_add_signed(-self.shift)
                .ok_or("invalid contact shift")?
        } else {
            k
        };
        let original = inputs[source.min(inputs.len() - 1)];
        let start = self.stop - SPAN;
        if let Some((decision, turn)) = self.later
            && (decision..decision + SPAN).contains(&k)
        {
            return steer(original, turn[(k - decision) / (SPAN / 2)]);
        }
        if !(start..self.stop + SPAN).contains(&k) {
            return Ok(original);
        }
        let turn = if k < self.stop {
            self.first
        } else {
            self.repair
        };
        steer(original, turn[((k - start) % SPAN) / (SPAN / 2)])
    }
    pub fn apply(self, base: &Tape, ticks: u32, zero: usize) -> Result<Tape> {
        let end = zero + ticks as usize + 1;
        if end > base.inputs.len() {
            return Err("only complete non-slower trials can become guides".into());
        }
        let mut inputs = base.inputs[..end].to_vec();
        for (i, v) in inputs.iter_mut().enumerate().skip(self.stop - SPAN) {
            *v = self.input(&base.inputs, i)?;
        }
        Ok(Tape {
            map: base.map,
            route: base.route,
            from: None,
            inputs,
            elapsed_ticks: ticks,
        })
    }
}
fn steer(original: Input, by: f32) -> Result<Input> {
    if by == 0. {
        return Ok(original);
    }
    let (mut p, mut c) = (Player::default(), Cmd::default());
    original.apply(&mut p, &mut c);
    let mut yaw = p.yaw + by;
    if yaw > 360. {
        yaw -= 360.
    } else if yaw < -360. {
        yaw += 360.
    }
    Input::capture([p.pitch, yaw], &c)
}
pub enum End {
    Invalid,
    Finish(u32),
    Live(Snapshot),
}
enum Step {
    Running,
    Invalid,
    Finish(u32),
}
impl Engine {
    pub fn open(maps: &Path, base: &Tape) -> Result<Self> {
        if base.route == Route::MAIN
            || base.from.is_some()
            || base.inputs.iter().any(|i| i.restarts())
        {
            return Err(
                "requires a clean, single-stage tape from rest, no retries or main runs".into(),
            );
        }
        let checker = Checker::open(maps, base.map)?;
        let mut course = Course::load(maps, base.map.name)?;
        course.reset();
        if !course.arm(0, base.route.start()) {
            return Err("cannot arm stage".into());
        }
        let mut cmd = Cmd::native_defaults();
        cmd.maxvelocity = course.max_velocity();
        Ok(Self {
            checker,
            course,
            cmd,
            route: base.route,
            steps: 0,
        })
    }
    // Only the supplied departure state and proposed commands are available here.
    // Use the real timed route observer to stop invalid branches immediately.
    pub fn launch(
        &mut self,
        at: &Snapshot,
        departure: usize,
        zero: usize,
        steps: usize,
        control: impl Fn(Player, usize) -> Result<Input>,
    ) -> Result<Vec<Sample>> {
        let mut p = at.restore(&mut self.course)?;
        let mut samples = Vec::new();
        for i in 0..steps {
            let input = control(p, i)?;
            if !matches!(
                self.step(&mut p, input, departure + i + 1, zero)?,
                Step::Running
            ) {
                break;
            }
            if p.teleports != at.p.teleports || p.grounded != 0 {
                break;
            }
            samples.push(Sample::read(p));
        }
        Ok(samples)
    }
    pub fn launches(&mut self, base: &Tape) -> Result<Guide> {
        self.guide_with(base, MAX_WINDOWS, |rides, zero, end| {
            rides
                .iter()
                .map(|r| r.off + SPAN + 1)
                .filter(|&i| i > zero + SPAN && i + SPAN < end)
                .collect()
        })
    }
    pub fn gravity(&self) -> f32 {
        self.cmd.gravity
    }
    pub fn guide(&mut self, base: &Tape, limit: usize) -> Result<Guide> {
        self.guide_with(base, limit, adviser::windows)
    }
    pub fn approaches(&mut self, base: &Tape) -> Result<Guide> {
        self.guide_with(base, MAX_WINDOWS, contact::approaches)
    }
    fn guide_with(
        &mut self,
        base: &Tape,
        limit: usize,
        select: fn(&[Ride], usize, usize) -> Vec<usize>,
    ) -> Result<Guide> {
        let mut frames = Vec::with_capacity(base.inputs.len());
        let mut normals = Vec::with_capacity(base.inputs.len());
        let mut zero = None;
        self.checker.verify_observed(base, |i, _, p, c| {
            if c.attempt().running() && zero.is_none() {
                zero = Some(i);
            }
            frames.push(*p);
            let mut n = [0.; 3];
            unsafe { motion_ramp_normal(n.as_mut_ptr()) };
            normals.push(n);
            Ok(())
        })?;
        let zero = zero.ok_or("no timed departure")?;
        if zero + base.elapsed_ticks as usize + 1 != frames.len() {
            return Err("timer did not advance uninterrupted".into());
        }
        let rides = adviser::rides(&frames, zero, self.cmd.gravity);
        let mut starts = BTreeMap::new();
        if limit > 0 {
            let mut windows = select(&rides, zero, frames.len());
            windows.sort_unstable();
            windows.dedup();
            if windows
                .iter()
                .any(|&k| k <= zero + SPAN || k + SPAN >= frames.len())
            {
                return Err("unsafe steering window".into());
            }
            if windows.len() > limit {
                windows = (0..limit)
                    .map(|i| windows[(2 * i + 1) * windows.len() / (2 * limit)])
                    .collect();
            }
            self.checker.verify_observed(base, |i, _, p, c| {
                if frames[i] != *p || Sample::read(*p).normal != normals[i] {
                    return Err("guide replay diverged".into());
                }
                let stop = i + 1 + SPAN;
                if windows.binary_search(&stop).is_ok() {
                    starts.insert(stop, Snapshot::capture(*p, c)?);
                }
                Ok(())
            })?;
            if starts.len() != windows.len() {
                return Err("missing approach checkpoint".into());
            }
        }
        Ok(Guide {
            frames,
            normals,
            rides,
            zero,
            starts,
        })
    }
    fn step(&mut self, p: &mut Player, input: Input, k: usize, zero: usize) -> Result<Step> {
        let mut cmd = self.cmd;
        input.apply(p, &mut cmd);
        let was = self.course.attempt();
        if !was.running() || k <= zero {
            return Err("fork outside continuous running clock".into());
        }
        // Checker owns the map and all commands passed through Input::capture or validated decoding.
        unsafe { simulation::step(p, &cmd, Some(&mut self.course), None) };
        self.steps += 1;
        if !p.pos.iter().chain(&p.vel).all(|x| x.is_finite()) {
            return Err("non-finite movement".into());
        }
        let Ok(done) = self.route.finished(true, &self.course) else {
            return Ok(Step::Invalid);
        };
        let elapsed = (k - zero) as u32;
        if self.course.attempt().clock() != Some(f64::from(elapsed) * f64::from(cmd.dt)) {
            return Err("clock drift in suffix".into());
        }
        if done {
            Ok(Step::Finish(elapsed))
        } else {
            Ok(Step::Running)
        }
    }
    pub fn prefix(&mut self, base: &Tape, g: &Guide, e: Edit) -> Result<End> {
        let mut p = g.starts[&e.stop].restore(&mut self.course)?;
        for k in e.stop - SPAN..e.stop {
            match self.step(&mut p, e.input(&base.inputs, k)?, k, g.zero)? {
                Step::Running => {}
                Step::Invalid => return Ok(End::Invalid),
                Step::Finish(t) => return Ok(End::Finish(t)),
            }
        }
        Ok(End::Live(Snapshot::capture(p, &self.course)?))
    }
    // Distinguish an early/late board from an unrelated nearby surface. Ambiguity means abstain.
    pub fn offset(&mut self, base: &Tape, g: &Guide, e: Edit) -> Result<Option<isize>> {
        let target = g.frames[e.stop];
        let mut p = g.starts[&e.stop].restore(&mut self.course)?;
        let mut found = None;
        for k in e.stop - SPAN..=e.stop + 4 {
            let before = p.boarding;
            if !matches!(
                self.step(&mut p, e.input(&base.inputs, k)?, k, g.zero)?,
                Step::Running
            ) {
                return Ok(None);
            }
            if k + 4 < e.stop || before != 0 || p.boarding == 0 || p.teleports != target.teleports {
                continue;
            }
            let mut n = [0.; 3];
            unsafe { motion_ramp_normal(n.as_mut_ptr()) };
            let dot: f32 = (0..3).map(|j| n[j] * g.normals[e.stop][j]).sum();
            let distance_sq: f32 = (0..3).map(|j| (p.pos[j] - target.pos[j]).powi(2)).sum();
            if dot >= 0.98 && distance_sq <= 192. * 192. {
                if found.is_some() {
                    return Ok(None);
                }
                found = Some(k as isize - e.stop as isize);
            }
        }
        Ok(found)
    }
    pub fn suffix(
        &mut self,
        base: &Tape,
        g: &Guide,
        e: Edit,
        at: &Snapshot,
        strict: bool,
    ) -> Result<Option<u32>> {
        let mut p = at.restore(&mut self.course)?;
        for k in e.stop..base.inputs.len() + 30 {
            if strict && !viable(g.zero as u32, k as u32, base.elapsed_ticks) {
                break;
            }
            match self.step(&mut p, e.input(&base.inputs, k)?, k, g.zero)? {
                Step::Running => {}
                Step::Invalid => break,
                Step::Finish(t) => return Ok(Some(t)),
            }
        }
        Ok(None)
    }
    // No outcome or later frame reaches the ranker. Always restore before a probe.
    pub fn probe(
        &mut self,
        base: &Tape,
        e: Edit,
        at: &Snapshot,
        span: usize,
    ) -> Result<Vec<Sample>> {
        if !(SPAN..=204).contains(&span) || e.stop + span > base.inputs.len() {
            return Err("unsafe preview horizon".into());
        }
        let p = at.restore(&mut self.course)?;
        self.preview(base, e, p, e.stop, span)
    }
    fn preview(
        &mut self,
        base: &Tape,
        e: Edit,
        mut p: Player,
        start: usize,
        span: usize,
    ) -> Result<Vec<Sample>> {
        let mut samples = Vec::with_capacity(span);
        for k in start..start + span {
            // The timer is an observer. Do not let even its terminal signals reach the ranker.
            let mut cmd = self.cmd;
            e.input(&base.inputs, k)?.apply(&mut p, &mut cmd);
            unsafe { simulation::step(&mut p, &cmd, None, None) };
            self.steps += 1;
            if !p.pos.iter().chain(&p.vel).all(|x| x.is_finite()) {
                return Err("non-finite preview".into());
            }
            samples.push(Sample::read(p));
        }
        Ok(samples)
    }
    // Recreate the predicted approach once. This is a movement-only checkpoint:
    // it has no timer state and is never used for scoring a finish.
    pub fn second_previews(
        &mut self,
        base: &Tape,
        at: &Snapshot,
        edit: Edit,
        forecast: &[Sample],
        turns: &[[f32; 2]],
    ) -> Result<Vec<Vec<Sample>>> {
        let prefix = forecast.len().checked_sub(SPAN).ok_or("short forecast")?;
        let start = edit.stop + prefix;
        if prefix < SPAN || start + SPAN > base.inputs.len() {
            return Err("invalid second approach".into());
        }
        let p = at.restore(&mut self.course)?;
        let observed = self.preview(base, edit, p, edit.stop, prefix)?;
        if observed != forecast[..prefix] {
            return Err("approach changed during replanning".into());
        }
        let p = observed[prefix - 1].p;
        let branch = Movement::save(&p)?;
        let mut predictions = Vec::with_capacity(turns.len());
        for &turn in turns {
            let trial = Edit {
                later: Some((start, turn)),
                ..edit
            };
            let window = self.preview(base, trial, branch.load()?, start, SPAN)?;
            if turn == [0.; 2] && window != forecast[prefix..] {
                return Err("second approach restore diverged".into());
            }
            predictions.push(window);
        }
        Ok(predictions)
    }
    // Repeat the preview from the same checkpoint. This time continue the full suffix,
    // measuring a second landmark independently of whether a branch reaches the finish.
    pub fn evaluate(
        &mut self,
        base: &Tape,
        g: &Guide,
        e: Edit,
        at: &Snapshot,
        preview: &[Sample],
        later: Option<usize>,
    ) -> Result<(Option<u32>, Vec<Sample>)> {
        let mut p = at.restore(&mut self.course)?;
        let mut samples = vec![];
        for k in e.stop..base.inputs.len() + 30 {
            let outcome = self.step(&mut p, e.input(&base.inputs, k)?, k, g.zero)?;
            if k < e.stop + preview.len() {
                let expected = preview.get(k - e.stop);
                let actual = Sample::read(p);
                if expected != Some(&actual) {
                    return Err("contact preview diverged from resumed trial".into());
                }
            }
            match outcome {
                Step::Running => {}
                Step::Invalid => break,
                Step::Finish(t) => return Ok((Some(t), samples)),
            }
            if later.is_some_and(|a| (a - SPAN / 2..a + SPAN / 2).contains(&k)) {
                samples.push(Sample::read(p));
            }
        }
        Ok((None, samples))
    }
    // Re-decode a new checksum and verify from the actual start, never from a saved player.
    pub fn verify(&mut self, tape: &Tape) -> Result<()> {
        let stream = Tape::decode(&tape.encode()?)?;
        if self.checker.verify(&stream)?.elapsed_ticks != tape.elapsed_ticks {
            return Err("unverified time".into());
        }
        Ok(())
    }
    pub fn control(&mut self, base: &Tape, g: &Guide, stop: usize) -> Result<()> {
        let e = Edit::at(stop);
        let End::Live(snap) = self.prefix(base, g, e)? else {
            return Err("invalid unmodified prefix".into());
        };
        if snap.p != g.frames[stop - 1]
            || self.suffix(base, g, e, &snap, false)? != Some(base.elapsed_ticks)
        {
            return Err("unmodified continuation diverged".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phase_delay_never_changes_its_triggering_contact() {
        let v: Vec<_> = (0..100)
            .map(|i| Input::capture([0., i as f32], &Cmd::default()).unwrap())
            .collect();
        for shift in [-4, -1, 1, 4] {
            let e = Edit {
                stop: 44,
                first: [0.; 2],
                repair: [0.; 2],
                shift,
                later: None,
            };
            assert_eq!(e.input(&v, 48).unwrap(), v[48]);
            assert_eq!(e.input(&v, 49).unwrap(), v[(49 - shift) as usize]);
            assert_eq!(e.input(&v, 90).unwrap(), v[(90 - shift) as usize]);
        }
    }
    #[test]
    fn later_steering_is_local_and_reencoded() {
        let inputs = vec![Input::capture([0., 0.], &Cmd::default()).unwrap(); 160];
        let base = Tape {
            map: &wosnext::commands::MAPS[0],
            route: Route::stage(1).unwrap(),
            from: None,
            inputs,
            elapsed_ticks: 159,
        };
        let e = Edit {
            first: [1., -1.],
            repair: [3., 1.],
            later: Some((100, [-2., 2.])),
            ..Edit::at(60)
        };
        let tape = e.apply(&base, 150, 0).unwrap();
        for (i, y) in [
            (35, 0.),
            (36, 1.),
            (59, -1.),
            (60, 3.),
            (83, 1.),
            (84, 0.),
            (99, 0.),
            (100, -2.),
            (111, -2.),
            (112, 2.),
            (123, 2.),
            (124, 0.),
        ] {
            assert_eq!(
                tape.inputs[i],
                Input::capture([0., y], &Cmd::default()).unwrap()
            );
        }
    }
    #[test]
    fn edits_preserve_non_yaw_input() {
        let c = Cmd {
            side: 200.,
            jump: 1,
            duck: 1,
            ..Cmd::default()
        };
        let input = Input::capture([-20., 359.], &c).unwrap();
        let e = Edit {
            stop: 44,
            first: [1., 2.],
            repair: [-1., -2.],
            shift: 0,
            later: None,
        };
        for (k, y) in [
            (19, 359.),
            (20, 360.),
            (31, 360.),
            (32, 1.),
            (43, 1.),
            (44, 358.),
            (56, 357.),
            (68, 359.),
        ] {
            assert_eq!(
                e.input(&[input; 80], k).unwrap(),
                Input::capture([-20., y], &c).unwrap()
            );
        }
    }
}

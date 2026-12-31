// SPDX-License-Identifier: GPL-2.0-or-later
//! One warm native map per process. A replay always starts from a fresh route,
//! not from the previous player, a client-supplied snapshot or a camera path.
use crate::{
    Result, bounded, check,
    commands::{Header, Input, MAX_TICKS, Map, Recording, Route, Tape},
    course::Course,
    simulation::{self, Cmd, Player},
};
use std::{
    ffi::{CString, c_char, c_void},
    path::Path,
    sync::{Mutex, MutexGuard},
};

unsafe extern "C" {
    fn motion_prepare_pinned(bytes: *mut u8, size: usize, pin: *const c_char) -> *mut c_void;
    fn motion_activate(candidate: *mut c_void);
    fn motion_restart(player: *mut Player);
    fn motion_destination(name: *const c_char, pos: *mut f32, angles: *mut f32) -> i32;
    fn motion_shutdown();
}

static WORLD: Mutex<()> = Mutex::new(());

// A guard for the entire lifetime of the world, including preparation and
// shutdown. The guard is !Send: map operations stay on the owning thread.
struct World {
    _guard: MutexGuard<'static, ()>,
}
impl Drop for World {
    fn drop(&mut self) {
        unsafe { motion_shutdown() };
    }
}

#[derive(Clone, Copy, Default)]
struct Start {
    origin: [f32; 3],
    angles: [f32; 2],
}

pub struct Checker {
    _world: World,
    map: &'static Map,
    course: Course,
    // Of the main route's stages. The course says which one is due.
    starts: Vec<Start>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Finish {
    pub route: Route,
    pub elapsed_ticks: u32,
    pub teleports: i32,
}

impl Checker {
    /// `maps` is an operator-selected directory, never a path from the tape.
    pub fn open(maps: &Path, map: &'static Map) -> Result<Self> {
        let guard = WORLD.try_lock().map_err(|_| "native world is in use")?;
        let course = Course::load(maps, map.name)?;
        let mut bsp = bounded(maps.join(format!("{}.bsp", map.name)), 128 << 20)?;
        // Select exactly one existing pin and hash the map once, inside
        // native preparation, before any of its bytes reach the loader.
        let pin = CString::new(map.hash)?;
        let candidate = unsafe { motion_prepare_pinned(bsp.as_mut_ptr(), bsp.len(), pin.as_ptr()) };
        check(
            !candidate.is_null(),
            "wrong map or cannot prepare collision",
        )?;
        unsafe { motion_activate(candidate) };
        let world = World { _guard: guard };
        let mut starts = vec![Start::default(); map.stages as usize];
        for (i, start) in starts.iter_mut().enumerate() {
            let name = course.restart_target(0, i + 1).ok_or("missing stage")?;
            let name = CString::new(name)?;
            let found = unsafe {
                motion_destination(
                    name.as_ptr(),
                    start.origin.as_mut_ptr(),
                    start.angles.as_mut_ptr(),
                )
            };
            check(found == 1, "missing or ambiguous course start")?;
            // Identical to maps::viewpoints on the desktop.
            start.angles[0] = (start.angles[0] + 180.).rem_euclid(360.) - 180.;
        }
        Ok(Self {
            _world: world,
            map,
            course,
            starts,
        })
    }

    fn reset(&mut self, route: Route) -> Result<(Player, Cmd)> {
        let mut cmd = Cmd::native_defaults();
        cmd.maxvelocity = self.course.max_velocity();
        // A manual retry can preserve a later segment's main clock. A new
        // submission must never inherit that clock, even after observer error.
        self.course.reset();
        if route != Route::MAIN {
            check(self.course.arm(0, route.start()), "missing stage")?;
        }
        let player = self.restart()?;
        check(route.at_start(&self.course), "invalid course reset")?;
        Ok((player, cmd))
    }

    /// The restart key: to the start of the leg the course is on.
    fn restart(&mut self) -> Result<Player> {
        let (track, stage) = self.course.restart_leg();
        check(track == 0, "restart in a bonus")?;
        let start = self.starts.get(stage - 1).ok_or("missing stage")?;
        let mut player = Player::default();
        unsafe { motion_restart(&mut player) };
        player.at_destination(start.origin, start.angles[0], start.angles[1]);
        self.course.restart();
        Ok(player)
    }

    /// Returns the trusted initial pose for local differential tests.
    pub fn start_pose(&mut self, route: Route) -> Result<Player> {
        Ok(self.reset(route)?.0)
    }

    pub fn verify(&mut self, tape: &Tape) -> Result<Finish> {
        self.verify_with_limit(tape, MAX_TICKS)
    }

    pub fn verify_with_limit(&mut self, tape: &Tape, max_ticks: usize) -> Result<Finish> {
        tape.header().validate(max_ticks)?;
        self.play(
            tape.header(),
            tape.inputs.iter().copied().map(Ok),
            |_, _, _, _| Ok(()),
        )
    }

    pub fn verify_recording<R: std::io::Read + std::io::Seek>(
        &mut self,
        mut recording: Recording<R>,
    ) -> Result<Finish> {
        self.play(recording.header, recording.commands(), |_, _, _, _| Ok(()))
    }

    /// Diagnostic output is optional. With the no-op observer the loop has no
    /// per-tick allocation, disk access, or history retained beyond the tape.
    pub fn verify_observed(
        &mut self,
        tape: &Tape,
        observe: impl FnMut(usize, &Player, &Player, &Course) -> Result<()>,
    ) -> Result<Finish> {
        tape.header().validate(MAX_TICKS)?;
        self.play(tape.header(), tape.inputs.iter().copied().map(Ok), observe)
    }

    fn play(
        &mut self,
        tape: Header,
        inputs: impl Iterator<Item = Result<Input>>,
        mut observe: impl FnMut(usize, &Player, &Player, &Course) -> Result<()>,
    ) -> Result<Finish> {
        check(tape.map == self.map, "recording of another map")?;
        let n = tape.count;
        let (mut player, mut cmd) = self.reset(tape.from.unwrap_or(tape.route))?;
        let mut elapsed = 0;
        let mut before = Player::default();
        for (index, input) in inputs.enumerate() {
            let input = input?;
            if input.restarts() {
                let teleports = player.teleports;
                player = self.restart()?;
                player.teleports = teleports;
            }
            input.apply(&mut player, &mut cmd);
            let was = self.course.attempt();
            let running = was.running();
            // The World guard is held, rules are native and Input is bounded.
            unsafe {
                simulation::step(&mut player, &cmd, Some(&mut self.course), Some(&mut before))
            };
            let now = self.course.attempt();
            check(
                player.pos.iter().chain(&player.vel).all(|v| v.is_finite()),
                "invalid simulation state",
            )?;
            if tape.from.is_some() {
                observe(index, &before, &player, &self.course)?;
                if index + 1 < n {
                    continue;
                }
                let time = tape.route.time(&was, &self.course);
                let time = time.ok_or("unfinished route")?;
                check(
                    time == f64::from(tape.elapsed_ticks) * f64::from(cmd.dt),
                    "claimed time differs from simulation",
                )?;
                return Ok(Finish {
                    route: tape.route,
                    elapsed_ticks: tape.elapsed_ticks,
                    teleports: player.teleports,
                });
            }
            let finished = tape.route.finished(running, &self.course)?;
            // Departure is zero. Count the finish tick, not pre-strafe.
            elapsed += u32::from(running);
            observe(index, &before, &player, &self.course)?;
            if finished {
                check(index + 1 == n, "commands after first finish")?;
                check(
                    elapsed > 0 && now.clock() == Some(f64::from(elapsed) * f64::from(cmd.dt)),
                    "invalid finish clock",
                )?;
                check(
                    tape.elapsed_ticks == elapsed,
                    "claimed time differs from simulation",
                )?;
                return Ok(Finish {
                    route: tape.route,
                    elapsed_ticks: elapsed,
                    teleports: player.teleports,
                });
            }
        }
        Err("unfinished route".into())
    }

    /// An independent workload for systems without a completed main fixture.
    /// This neither reads a claimed result nor produces a verdict.
    pub fn probe(&mut self, inputs: &[Input]) -> Result<Player> {
        self.probe_observed(inputs, |_, _, _, _| Ok(()))
    }

    /// Like probe, but expose both sides of map events for cross-build QA.
    pub fn probe_observed(
        &mut self,
        inputs: &[Input],
        mut observe: impl FnMut(usize, &Player, &Player, &Course) -> Result<()>,
    ) -> Result<Player> {
        let (mut player, mut cmd) = self.reset(Route::MAIN)?;
        let mut before = Player::default();
        for (i, &input) in inputs.iter().enumerate() {
            input.apply(&mut player, &mut cmd);
            unsafe {
                simulation::step(&mut player, &cmd, Some(&mut self.course), Some(&mut before))
            };
            observe(i, &before, &player, &self.course)?;
        }
        Ok(player)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::MAPS;
    use crate::course::display_tests::walk;

    #[test]
    #[ignore = "requires local pinned Anubis BSP and zones"]
    fn native_reset_and_synthetic_finish() -> Result<()> {
        let maps = Path::new("../WOS-Client/ftesurf/maps");
        let mut checker = Checker::open(maps, &MAPS[0])?;
        assert!(Checker::open(maps, &MAPS[0]).is_err());
        let mut cmd = Cmd::native_defaults();
        cmd.forward = 450.;
        let input = Input::capture([0.; 2], &cmd)?;
        let mut tape = Tape {
            map: &MAPS[0],
            route: Route::MAIN,
            from: None,
            inputs: vec![input; 200],
            elapsed_ticks: 1,
        };
        let start = checker.probe(&[])?;
        let first = checker.probe(&tape.inputs)?;
        assert_ne!(first.pos, start.pos);
        assert!(checker.verify(&tape).is_err());
        assert_eq!(checker.probe(&[])?, start);
        assert_eq!(checker.probe(&tape.inputs)?, first);

        // Exercise the real movement engine on the long hallway floor with a
        // deliberately short synthetic two-stage course. Not a real main PB.
        let mut spawn = Player::default();
        unsafe { motion_restart(&mut spawn) };
        let idle = Cmd::native_defaults();
        for _ in 0..200 {
            unsafe { simulation::step(&mut spawn, &idle, None, None) };
        }
        assert_eq!(spawn.grounded, 1);
        checker.starts[0] = Start {
            origin: spawn.pos,
            angles: [0.; 2],
        };
        checker.starts[1] = checker.starts[0];
        checker.starts[1].origin[0] += 210.;
        checker.course = walk(spawn.pos, spawn.pos[0] + 420., "hall");
        let mut finished_at = None;
        let mut departed_at = None;
        let result = checker.verify_observed(&tape, |i, _, _, course| {
            if course.attempt().running() {
                departed_at.get_or_insert(i);
            }
            if course.finished() {
                finished_at = Some(i);
            }
            Ok(())
        });
        assert_eq!(
            result.unwrap_err().to_string(),
            "commands after first finish"
        );
        let end = finished_at.unwrap();
        tape.inputs.truncate(end + 1);
        tape.elapsed_ticks = (end - departed_at.unwrap()) as u32;
        let bytes = tape.encode()?;
        let finish = checker.verify(&Tape::decode(&bytes)?)?;
        assert_eq!(finish.elapsed_ticks, tape.elapsed_ticks);
        tape.elapsed_ticks -= 1;
        assert_eq!(
            checker.verify(&tape).unwrap_err().to_string(),
            "claimed time differs from simulation"
        );
        tape.inputs.pop();
        assert_eq!(
            checker.verify(&tape).unwrap_err().to_string(),
            "unfinished route"
        );
        assert_eq!(checker.verify(&Tape::decode(&bytes)?)?, finish);
        // Both forms of stage finish: Handover and final END. Abort the
        // callback mid-attempt and ensure the next warm job still starts fresh.
        for n in [2, 1, 2] {
            let route = Route::stage(n)?;
            let mut stage = Tape {
                map: &MAPS[0],
                route,
                from: None,
                inputs: vec![input; 200],
                elapsed_ticks: 1,
            };
            let mut end = None;
            let mut elapsed = 0;
            let error = checker
                .verify_observed(&stage, |i, _, _, c| {
                    if c.finished() {
                        assert_eq!(c.attempt().handed_over(), n == 1);
                        end = Some(i);
                        elapsed = (c.attempt().clock().unwrap() / f64::from(cmd.dt)) as u32;
                    }
                    Ok(())
                })
                .unwrap_err();
            assert_eq!(error.to_string(), "commands after first finish");
            stage.inputs.truncate(end.unwrap() + 1);
            stage.elapsed_ticks = elapsed;
            let stage = Tape::decode(&stage.encode()?)?;
            assert_eq!(
                checker
                    .verify_observed(&stage, |_, _, _, _| Err("abort".into()))
                    .unwrap_err()
                    .to_string(),
                "abort"
            );
            let result = checker.verify(&stage)?;
            assert_eq!((result.route, result.elapsed_ticks), (route, elapsed));
            let mut relabelled = stage;
            relabelled.route = Route::MAIN;
            assert!(checker.verify(&relabelled).is_err());
        }
        assert_eq!(checker.verify(&Tape::decode(&bytes)?)?, finish);
        drop(checker);
        assert_eq!(Checker::open(maps, &MAPS[0])?.probe(&[])?, start);
        Ok(())
    }
}

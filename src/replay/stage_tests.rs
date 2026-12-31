// SPDX-License-Identifier: GPL-2.0-or-later
//! Drive desktop recording from rest. Only controls are reused, never a
//! replay seed, a snapshot, a position or a correction during the flight.
use super::{Move, Replay};
use crate::{
    capture::{Recorder, Request},
    console::Console,
    course::Course,
    maps, paths,
    play::{Game, MOVER},
};
use std::{
    fs,
    path::{Path, PathBuf},
};
use wosnext::{
    Result,
    checker::Checker,
    commands::{MAP, Route, Tape},
};

const IDLE: Move = Move {
    moves: [0.; 3],
    buttons: 0,
    p: 0.,
    y: 0.,
};

// The private pack starts in flight. Supply the missing run-up using
// forward, side, yaw and jump, *not* the initial condition of that flight.
fn approach() -> Result<Vec<Move>> {
    fs::read_to_string(".local/qa/anubis-approach.txt")?
        .lines()
        .map(|line| {
            let mut fields = line.split_whitespace();
            let mut next = || fields.next().ok_or("incomplete approach");
            let mut m = IDLE;
            m.moves[0] = next()?.parse()?;
            m.moves[1] = next()?.parse()?;
            m.y = next()?.parse()?;
            m.buttons = next()?.parse()?;
            assert!(fields.next().is_none());
            Ok(m)
        })
        .collect()
}

// Reproduce fractional key presses with the desktop's adjustable axis speeds.
fn controls(c: &mut Console, m: Move) {
    let [forward, side, up] = m.moves;
    assert!(forward >= 0. && up == 0. && m.buttons & !(2 | 8) == 0);
    for (key, down) in [
        ("forward", forward != 0.),
        ("moveleft", side < 0.),
        ("moveright", side > 0.),
        ("jump", m.buttons & 2 != 0),
        ("duck", m.buttons & 8 != 0),
    ] {
        if c.down(&format!("+{key}")) != down {
            let action = if down { '+' } else { '-' };
            c.run(&format!("{action}{key}"));
        }
    }
    for (key, value) in [("cl_forwardspeed", forward), ("cl_sidespeed", side.abs())] {
        if value != 0. && c.num(key) != value {
            c.run(&format!("{key} {value}"));
        }
    }
}

fn check_flight(
    path: &Path,
    route: Route,
    frames: &[Move],
    elapsed: u32,
    teleports: i32,
) -> Result<()> {
    let mut g = Game::new(crate::pack::MAP, None)?;
    g.points = maps::viewpoints(&maps::open(MAP)?)?;
    g.course = Some(Course::load(&paths::maps(), MAP)?);
    let mut c = Console::new(MAP, true);
    let mut recorder = Recorder::start(
        Request {
            route,
            path: path.to_owned(),
        },
        &mut g,
        &mut c,
    )?;
    let initial = g.player;
    assert_eq!(initial.vel, [0.; 3]);
    let mut states = Vec::with_capacity(frames.len());
    for &m in frames {
        controls(&mut c, m);
        g.player.pitch = m.p;
        g.player.yaw = m.y;
        recorder.tick(&mut g, &mut c);
        assert_eq!([g.cmd.forward, g.cmd.side, g.cmd.up], m.moves);
        states.push((g.player, g.course.as_ref().unwrap().attempt().text()));
    }
    recorder.finish(&mut c);
    assert!(g.course.as_ref().unwrap().finished());
    drop(g);

    let mut tape = Tape::decode(&fs::read(path)?)?;
    assert_eq!((tape.route, tape.elapsed_ticks), (route, elapsed));
    assert_eq!(tape.inputs.len(), states.len());
    let mut checker = Checker::open(&paths::maps())?;
    assert_eq!(checker.start_pose(route)?, initial);
    let result = checker.verify_observed(&tape, |tick, _, player, course| {
        assert_eq!(player, &states[tick].0, "{route} tick {tick}");
        assert_eq!(
            course.attempt().text(),
            states[tick].1,
            "{route} timer {tick}"
        );
        Ok(())
    })?;
    assert_eq!(
        (result.elapsed_ticks, result.teleports),
        (elapsed, teleports)
    );

    // Re-encode so these fail in simulation, not at the file checksum.
    let mut reject = |bad: &Tape, reason: &str| -> Result<()> {
        let decoded = Tape::decode(&bad.encode()?)?;
        assert_eq!(checker.verify(&decoded).unwrap_err().to_string(), reason);
        Ok(())
    };
    tape.elapsed_ticks -= 1;
    reject(&tape, "claimed time differs from simulation")?;
    tape.elapsed_ticks += 1;
    let last = tape.inputs.pop().unwrap();
    reject(&tape, "unfinished route")?;
    tape.inputs.extend([last, last]);
    reject(&tape, "commands after first finish")?;
    tape.inputs.pop();
    assert_eq!(checker.verify(&tape)?, result);
    Ok(())
}

#[test]
#[ignore = "requires local Anubis fixtures, zones, approach and private movement QA pack"]
fn desktop_route_captures_finish_from_rest() -> Result<()> {
    let _guard = MOVER.lock().unwrap();
    let inputs = Replay::read(".local/qa/pack-0.2.22/r10.rec", MAP)?.inputs;
    let mut main = approach()?;
    assert_eq!((main.len(), inputs.len()), (125, 2967));
    main.extend_from_slice(&inputs);
    // Boundaries are *after* the corresponding teleport. Standing at stage 3
    // needs one idle tick. Never import the previous stage's crouch state.
    let mut third = vec![IDLE];
    third.extend_from_slice(&inputs[1946..]);
    let export = std::env::var_os("WOS_STAGE_FIXTURES").map(PathBuf::from);
    let dir = export
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join(format!("wos-routes-{}", std::process::id())));
    fs::create_dir(&dir)?;
    for (name, route, frames, elapsed, teleports) in [
        ("main", Route::MAIN, main.as_slice(), 2967, 2),
        ("stage1", Route::stage(1)?, &main[..125 + 854], 854, 1),
        ("stage2", Route::stage(2)?, &inputs[854..1946], 1006, 1),
        ("stage3", Route::stage(3)?, &third, 900, 0),
    ] {
        let path = dir.join(format!("{name}.wosc"));
        check_flight(&path, route, frames, elapsed, teleports)?;
        if export.is_none() {
            fs::remove_file(path)?;
        }
    }
    if export.is_none() {
        fs::remove_dir(dir)?;
    }
    Ok(())
}

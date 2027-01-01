// SPDX-License-Identifier: GPL-2.0-or-later
//! Drive desktop recording from rest. Only controls are reused, never a
//! replay seed, a snapshot, a position or a correction during the flight.
use super::{
    Move, Replay,
    flight::{IDLE, approach, controls},
};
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
    commands::{MAP, MAPS, Route, Tape},
};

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
    #[cfg(feature = "rooms")]
    let mut social = if route == Route::MAIN {
        std::env::var("SURF_ROOM_FLIGHT")
            .ok()
            .map(|dir| crate::social::Room::open(&dir, surf_rooms::Scope::Local, false))
    } else {
        None
    };
    let mut states = Vec::with_capacity(frames.len());
    for &m in frames {
        controls(&mut c, m);
        g.player.pitch = m.p;
        g.player.yaw = m.y;
        recorder.tick(&mut g, &mut c);
        #[cfg(feature = "rooms")]
        if let Some(room) = social.as_mut() {
            room_trial(room, &g, &mut c, states.len());
        }
        assert_eq!([g.cmd.forward, g.cmd.side, g.cmd.up], m.moves);
        states.push((g.player, g.course.as_ref().unwrap().attempt().text()));
    }
    #[cfg(feature = "rooms")]
    if let Some(worker) = social.and_then(crate::social::Room::disconnect) {
        worker.join().unwrap();
    }
    recorder.finish(&mut c);
    assert!(g.course.as_ref().unwrap().finished());
    drop(g);

    let mut tape = Tape::decode(&fs::read(path)?)?;
    assert_eq!((tape.route, tape.elapsed_ticks), (route, elapsed));
    assert_eq!(tape.inputs.len(), states.len());
    let mut checker = Checker::open(&paths::maps(), &MAPS[0])?;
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

// Real relay with seven or 31 peers. Synchronization belongs only to this test,
// never to Game::tick. A room loss must not alter the pending capture.
#[cfg(feature = "rooms")]
fn room_trial(room: &mut crate::social::Room, g: &Game, c: &mut Console, tick: usize) {
    use crate::social::Action;
    use std::time::{Duration, Instant};
    use surf_rooms::Status;
    if tick == 1000 {
        c.room_actions
            .push_back(Action::Say("hello from flight".into()));
    }
    if tick == 1400 {
        c.room_actions.push_back(Action::Leave);
    }
    if tick == 1401 {
        c.room_actions.push_back(Action::Join);
    }
    let expected = std::env::var("ROOM_SIZE").map_or(8, |s| s.parse::<usize>().unwrap()) - 1;
    let start = Instant::now();
    loop {
        room.frame(g, c, Instant::now());
        let ok = match tick {
            1 | 1401 => room.client().is_some_and(|p| {
                p.status() == Status::Online
                    && p.members().len() == expected
                    && p.members()
                        .iter()
                        .all(|m| m.ghost(Instant::now()).is_some())
            }),
            1000 => room
                .client()
                .is_some_and(|p| p.lines().any(|s| s.ends_with(": hello from flight"))),
            1400 => room.client().is_none(),
            2300 => room
                .client()
                .is_some_and(|p| p.status() == Status::Offline && p.members().is_empty()),
            _ => true,
        };
        if ok {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(12),
            "room not ready at tick {tick}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    if tick == 1800 {
        let ready = std::env::var("SURF_ROOM_DROP").unwrap();
        std::fs::write(ready, b"drop").unwrap();
    }
    if tick % 8 == 0 {
        std::thread::sleep(Duration::from_millis(8));
    }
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
    let flights = [
        ("main", Route::MAIN, main.as_slice(), 2967, 2),
        ("stage1", Route::stage(1)?, &main[..125 + 854], 854, 1),
        ("stage2", Route::stage(2)?, &inputs[854..1946], 1006, 1),
        ("stage3", Route::stage(3)?, &third, 900, 0),
    ];
    for (name, route, frames, elapsed, teleports) in flights {
        let path = dir.join(format!("{name}.wosc"));
        check_flight(&path, route, frames, elapsed, teleports)?;
    }
    #[cfg(feature = "shadow")]
    if let Some(server) = std::env::var_os("WOS_SESSION_FIXTURE") {
        session_flights(Path::new(&server), &dir, &flights, export.is_some())?;
    }
    if export.is_none() {
        for (name, ..) in flights {
            fs::remove_file(dir.join(format!("{name}.wosc")))?;
        }
        fs::remove_dir(dir)?;
    }
    Ok(())
}

// Real local helper, four serial attempts in one game. Pacing belongs to the
// fixture only; the normal recorder selects each route and streams every tick.
#[cfg(feature = "shadow")]
fn session_flights(
    server: &Path,
    dir: &Path,
    flights: &[(&str, Route, &[Move], u32, i32)],
    keep: bool,
) -> Result<()> {
    use crate::shadow::{Invitation, SEALED};
    use std::time::{Duration, Instant};

    let mut g = Game::new(crate::pack::MAP, None)?;
    g.points = maps::viewpoints(&maps::open(MAP)?)?;
    g.course = Some(Course::load(&paths::maps(), MAP)?);
    let mut c = Console::new(MAP, true);
    let mut recorder = Recorder::start(
        Request {
            route: Route::MAIN,
            path: dir.join("live.wosc"),
        },
        &mut g,
        &mut c,
    )?;
    recorder.invite(Invitation::Session(server), &mut c);
    for &(name, route, frames, ..) in flights {
        if route != Route::MAIN {
            g.place(0, route.start(), true)?;
        }
        assert_eq!(g.player.vel, [0.; 3]);
        let mut next = Instant::now();
        for &m in frames {
            next += Duration::from_millis(15);
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            controls(&mut c, m);
            g.player.pitch = m.p;
            g.player.yaw = m.y;
            recorder.tick(&mut g, &mut c);
            recorder.poll(&mut c);
        }
        assert!(g.course.as_ref().unwrap().finished());
        let wait = Instant::now();
        while recorder.shadow.label != Some(SEALED) && wait.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(2));
            recorder.poll(&mut c);
        }
        assert_eq!(recorder.shadow.label, Some(SEALED), "{name}");
        eprintln!("{name}: {SEALED}");
    }
    recorder.finish(&mut c);
    for (i, (name, ..)) in flights.iter().enumerate() {
        let live = if i == 0 {
            dir.join("live.wosc")
        } else {
            dir.join(format!("live-{}.wosc", i + 1))
        };
        assert!(
            fs::read(&live)? == fs::read(dir.join(format!("{name}.wosc")))?,
            "{name} live and offline captures differ"
        );
        if !keep {
            fs::remove_file(live)?;
        }
        eprintln!("{name}: identical live and offline captures");
    }
    Ok(())
}

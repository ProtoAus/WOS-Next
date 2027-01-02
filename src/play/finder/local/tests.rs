// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use wosnext::labfeed::Phase;

#[test]
fn guide_bound_to_level_and_routes() {
    let key = |bsp, zone| {
        LocalFiles {
            bsp: [bsp; 32],
            zone,
        }
        .token()
    };
    assert_ne!(key(42, None), key(42, Some([0; 32])));
    assert_ne!(key(42, None), key(40, None));
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    assert_eq!(select(&g, "main").unwrap(), Target::Main);
    for bad in ["", "0", "1", "b1", "b+1", "stage 2"] {
        assert!(select(&g, bad).is_err());
    }
    g.course = Some(crate::course::display_tests::fixture());
    assert_eq!(select(&g, "1").unwrap(), Target::Stage(1));
    assert!(select(&g, "01").is_err());
    assert!(select(&g, "b1000").is_err());
}

#[test]
#[ignore = "requires a disposable maps/ tree with local Sandtrap2 and zones"]
fn sandtrap_transfers() -> Result<()> {
    use wosnext::labfeed::{BOARD, PREVIEW_PATHS};
    for token in ["main", "b4"] {
        let mut game = open("surf_sandtrap2")?;
        let target = select(&game, token)?;
        let mut final_line = None;
        search::solve(&mut game, target, &mut Session::default(), None, |batch| {
            batch.validate()?;
            assert!(batch.paths.len() <= PREVIEW_PATHS && batch.pruned.len() <= PREVIEW_PATHS);
            assert!(final_line.is_none());
            if batch.final_line() {
                final_line = Some(batch);
            }
            Ok(())
        })?;
        let line = final_line.expect("single exact replay");
        let timed = &line.lead[line.zero..];
        let boarded = |axis: usize, low: f32, high: f32| {
            timed
                .iter()
                .any(|d| d.flags & BOARD != 0 && (low..high).contains(&d.pos[axis]))
        };
        if line.phase == Phase::Partial {
            // A partial must at least leave the starting room on the right
            // side and transfer to a later ramp, not just roam on the pad.
            if token == "main" {
                assert!(boarded(1, -13280., -9600.) && boarded(1, -6600., -2800.));
            } else {
                assert!(boarded(0, -13700., -13200.) && boarded(0, -10000., -9500.));
            }
        }
    }
    Ok(())
}

/// Report each installed local level independently. Include every route in
/// launch-only mode; leave full solve and exact preview replay for named trials.
#[test]
#[ignore = "private local maps; run under the game lock from a disposable checkout"]
fn installed() -> Result<()> {
    use std::io::Write;
    let mut maps = maps::catalog()?
        .into_iter()
        .map(|(name, _)| name)
        .collect::<Vec<_>>();
    if let Ok(cases) = std::env::var("WOS_GUIDE_CASES") {
        maps.retain(|id| cases.split(',').any(|case| case == id));
    }
    let audit = std::env::var_os("WOS_GUIDE_AUDIT").is_some();
    let mut errors = 0;
    let mut launched = 0;
    for name in maps {
        let key = name.to_ascii_lowercase();
        if maps::compat::course(&key)
            && !maps::compat::local_revision(&paths::course_maps(&key), &key)
        {
            println!("NATIVE {name}");
            continue;
        }
        let mut game = match open(&name) {
            Ok(game) => game,
            Err(e) => {
                println!("LOAD {name} {e}");
                errors += 1;
                continue;
            }
        };
        let legs = game.course.as_ref().map_or(vec![(0, 0)], Course::legs);
        let kind = if game.course.is_some() {
            "timed"
        } else {
            "free"
        };
        for (track, stage) in legs {
            let target = match (track, stage) {
                (0, 0) => Target::Main,
                (0, n) => Target::Stage(n),
                (n, _) => Target::Bonus(n),
            };
            let token = target.token();
            if !audit && token != std::env::var("WOS_GUIDE_ROUTE").unwrap_or_else(|_| "main".into())
            {
                continue;
            }
            launched += 1;
            let mut last = None;
            assert_eq!(select(&game, &token)?, target);
            let result = search::solve(&mut game, target, &mut Session::default(), None, |b| {
                b.validate()?;
                last = Some((b.phase, b.lead.len(), b.steps));
                if audit {
                    return Err("audit: launch ok".into());
                }
                Ok(())
            });
            if audit && last.is_some() {
                println!("START {kind} {name} {token}");
            } else if let Err(e) = result {
                println!("ERROR {kind} {name} {token} {e}");
                errors += 1;
            } else {
                let (phase, len, steps) = last.unwrap();
                assert!(matches!(phase, Phase::Verified | Phase::Partial));
                println!("{phase:?} {kind} {name} {token} {len} {steps}");
            }
            std::io::stdout().flush()?;
        }
    }
    assert!(launched > 0, "no matching local routes");
    assert_eq!(errors, 0);
    Ok(())
}

// An infinite flat floor in the two local legacy collision hulls. No map
// file, active native world or rendering setup is needed to run the mover.
pub(super) fn timed_floor() -> Result<Game> {
    let mut planes = Vec::new();
    let mut nodes = Vec::new();
    for (i, z) in [36f32, 18.].into_iter().enumerate() {
        planes.extend([0., 0., 1., z, 0.].into_iter().flat_map(f32::to_le_bytes));
        nodes.extend((i as u32).to_le_bytes());
        nodes.extend((-1i16).to_le_bytes());
        nodes.extend((-2i16).to_le_bytes());
    }
    let files = crate::pack::Files::from([
        ("@version".into(), vec![30]),
        (
            "0".into(),
            b"{\n\"classname\" \"info_player_start\"\n\"origin\" \"0 0 37\"\n}\n".to_vec(),
        ),
        ("1".into(), planes),
        ("@clipnodes".into(), nodes),
        (
            "@cliproots".into(),
            [0i32, 1].into_iter().flat_map(i32::to_le_bytes).collect(),
        ),
    ]);
    let map = Surf::read(&files)?;
    let mut game = Game::spawn(Spawn::local(map.spawn));
    game.begin_surf(Box::new(map));
    game.course = Some(crate::course::display_tests::fixture());
    for x in [0, 200, 400, 1000] {
        game.points
            .push((format!("p{x}"), [x as f32, 0., 1.], [0.; 3]));
    }
    Ok(game)
}

fn guide(game: &mut Game, target: Target, session: &mut Session) -> Result<Batch> {
    let mut result = None;
    let watch = session.mode == wosnext::labmemory::Mode::Watch;
    search::solve(game, target, session, None, |batch| {
        batch.validate()?;
        assert!(result.is_none());
        if watch {
            assert!(batch.final_line() && batch.round == 0);
        }
        if batch.final_line() {
            result = Some(batch);
        }
        Ok(())
    })?;
    result.ok_or_else(|| "missing guide result".into())
}

#[test]
fn saved_local_guides_match_display_and_reject_stale_commands() -> Result<()> {
    use wosnext::labmemory::{MAX_LINES, Mode, Stop};
    let mut game = timed_floor()?;
    for (target, stage, gates) in [
        (Target::Main, 3, 0),
        (Target::Stage(1), 1, 0),
        (Target::Bonus(1), 1, 2),
    ] {
        let mut session = Session::default();
        let cold = guide(&mut game, target, &mut session)?;
        assert!(session.output.is_empty());
        session.mode = Mode::Fresh;
        let found = guide(&mut game, target, &mut session)?;
        assert_eq!(found.lead, cold.lead);
        assert_eq!(found.phase, Phase::Verified);
        assert_eq!(session.stop, Stop::Finish);
        assert!((3..=MAX_LINES).contains(&session.output.len()));
        let best = &session.output[0];
        assert!(best.matches(found.zero, true, stage, gates, game.player));
        assert_eq!(best.inputs.len(), found.lead.len());
        assert!(
            session
                .output
                .iter()
                .skip(1)
                .all(|p| !p.finished && p.inputs.len() > p.zero)
        );
        session.mode = Mode::Watch;
        for line in std::mem::take(&mut session.output) {
            session.saved = vec![line];
            let watched = guide(&mut game, target, &mut session)?;
            assert_eq!(session.stop, Stop::Replay);
            assert_eq!(session.saved, session.output);
            if watched.phase == Phase::Verified {
                assert_eq!(watched.lead, found.lead);
                let line = &mut session.saved[0];
                line.inputs.push(*line.inputs.last().unwrap());
                assert!(guide(&mut game, target, &mut session).is_err());
            }
        }
        let saved = session.saved[0].clone();
        for mode in [Mode::Watch, Mode::Resume] {
            session.mode = mode;
            for field in 0..6 {
                let mut bad = saved.clone();
                match field {
                    0 => bad.stage += 1,
                    1 => bad.gates += 1,
                    2 => bad.zero += 1,
                    3 => bad.vel[0] += 1.,
                    4 => bad.finished = true,
                    _ => bad.inputs[0] = bad.inputs[0].after_restart(),
                }
                session.saved = vec![bad];
                assert!(guide(&mut game, target, &mut session).is_err());
                assert!(session.output.is_empty());
            }
        }
    }
    game.points[3].1 = game.points[0].1;
    let mut practice = Session {
        mode: Mode::Fresh,
        ..Default::default()
    };
    assert_eq!(
        guide(&mut game, Target::Bonus(1), &mut practice)?.phase,
        Phase::Partial
    );
    assert_eq!(practice.stop, Stop::Practice);
    assert!(practice.output.is_empty());
    Ok(())
}

#[test]
#[ignore = "requires local Colin BSP, zones, WOS_LAB_DEEP=1 and an optimized build"]
fn colin_main_watches_one_continuous_travel_facing_line() -> Result<()> {
    use wosnext::{
        labfeed::{BOARD, CUT},
        labmemory::Mode,
        simulation::{Cmd, Player},
    };
    assert_eq!(std::env::var("WOS_LAB_DEEP").as_deref(), Ok("1"));
    let start = || open("surf_colin_blaster_69000");
    let mut session = Session {
        mode: Mode::Fresh,
        ..Default::default()
    };
    let b = guide(&mut start()?, Target::Main, &mut session)?;
    assert_eq!(b.phase, Phase::Verified);
    let saved = &session.output[0];
    assert_eq!(saved.stage, 9);
    assert_eq!(saved.inputs.len(), b.lead.len());
    let mut strafes = 0;
    // Compare the actual command to travel BEFORE that tick. The display's
    // smoothed yaw is deliberately not part of this assertion.
    for (before, input) in b.lead.iter().zip(saved.inputs.iter().skip(1)) {
        let [x, y, _] = before.vel;
        if before.flags & (BOARD | CUT) != BOARD || x.hypot(y) < 100. {
            continue;
        }
        let mut p = Player::default();
        let mut cmd = Cmd::default();
        input.apply(&mut p, &mut cmd);
        let delta = (p.yaw - y.atan2(x).to_degrees() + 180.).rem_euclid(360.) - 180.;
        assert!(delta.abs() < 15., "looking across the ramp: {delta}");
        strafes += usize::from(cmd.side != 0. && cmd.forward == 0.);
    }
    assert!(strafes > 1000);
    session.mode = Mode::Watch;
    session.saved = std::mem::take(&mut session.output);
    let replay = guide(&mut start()?, Target::Main, &mut session)?;
    assert_eq!(replay.phase, Phase::Verified);
    assert_eq!(replay.lead, b.lead);
    assert_eq!(replay.zero, b.zero);
    Ok(())
}

#[test]
fn resume_expands_multiple_real_prefixes_past_one_window() -> Result<()> {
    use wosnext::{
        commands::Input,
        labfeed::ROUNDS,
        labmemory::{Line, Mode, Stop},
        simulation::Cmd,
    };
    let mut game = timed_floor()?;
    game.place(0, 1, false)?;
    let run = Input::capture(
        [0., 0.],
        &Cmd {
            forward: 450.,
            ..Default::default()
        },
    )?;
    let coast = Input::capture([0., 0.], &Cmd::default())?;
    let mut inputs = vec![run; 32];
    inputs.resize(ROUNDS * 16, coast);
    let mut zero = None;
    for (i, &input) in inputs.iter().enumerate() {
        let mut cmd = game.cmd;
        input.apply(&mut game.player, &mut cmd);
        game.step_observed(cmd, None, false);
        if game.course.as_ref().unwrap().attempt().running() {
            zero.get_or_insert(i);
        }
    }
    let prefix = Line::new(inputs, zero.unwrap(), false, 1, 0, game.player);
    let mut bad = prefix.clone();
    bad.inputs.pop();
    bad.pos[1] += 5.;
    let mut session = Session {
        mode: Mode::Resume,
        saved: vec![prefix, bad],
        generation: 2,
        ..Default::default()
    };
    let mut longest = 0;
    let mut result = None;
    search::solve(&mut game, Target::Main, &mut session, None, |batch| {
        batch.validate()?;
        longest = longest.max(batch.lead.len());
        if batch.final_line() {
            result = Some(batch);
        }
        Ok(())
    })?;
    assert!(longest > ROUNDS * 16);
    assert!(session.resumed >= 3);
    assert_eq!(session.stop, Stop::Finish);
    let result = result.unwrap();
    assert_eq!(result.phase, Phase::Verified);
    let best = session.output[0].clone();
    assert!(best.matches(result.zero, true, 3, 0, game.player));
    assert_eq!(best.inputs.len(), result.lead.len());
    session.saved = std::mem::take(&mut session.output);
    session.generation += 1;
    let next = guide(&mut game, Target::Main, &mut session)?;
    assert!(session.resumed >= 2);
    assert_eq!(next.phase, Phase::Verified);
    assert!(next.lead.len() - next.zero <= result.lead.len() - result.zero);
    Ok(())
}

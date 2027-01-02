// SPDX-License-Identifier: GPL-2.0-or-later
//! Exercise the real player step with synthetic geometry and no native map.
use super::{BoxSpec, Tri, world};
use crate::play::{
    Cmd, Player,
    surf::{Body, Event, Surf, ZERO},
};

fn command() -> Cmd {
    Cmd::native_defaults()
}

fn course(tris: &[Tri], extra: &[BoxSpec]) -> Surf {
    let mut boxes = vec![([-500., -500., -16.], [500., 500., 0.], None)];
    boxes.extend_from_slice(extra);
    Surf {
        spawn: Player {
            pos: [0., 0., 1.],
            eye: 64.,
            ..Default::default()
        },
        contacts: vec![],
        ramp_normal: ZERO,
        body: Body::new().unwrap(),
        carry: ZERO,
        hulls: world(tris, &boxes),
        events: vec![],
        touched: vec![],
        left: vec![],
        progress: None,
        landed: false,
        names: Default::default(),
        logic: Default::default(),
        doors: vec![],
    }
}

#[cfg(feature = "rooms")]
#[test]
fn a_match_answer_does_not_move_the_picture() {
    use crate::play::{Game, Spawn};
    let map = course(&[], &[]);
    let mut g = Game::spawn(Spawn::local(map.spawn));
    g.begin_surf(Box::new(map));
    crate::combat::answers_do_not_move_the_picture(&mut g);
}

#[test]
fn local_guides_replay_main_stage_bonus_and_free_play() {
    use crate::{
        console::Console,
        course::display_tests::fixture,
        play::{
            Game, Spawn,
            finder::{Target, test_line},
        },
    };
    use wosnext::labfeed::Phase;
    let map = course(&[], &[([500., -500., -16.], [2000., 500., 0.], None)]);
    let mut g = Game::spawn(Spawn::local(map.spawn));
    g.begin_surf(Box::new(map));
    g.mount_guide([1; 32], None);
    let mut console = Console::new("practice_only", false);
    console.run("surflab");
    g.actions(&mut console);
    assert!(console.lab.open && console.lab.untimed && console.lab.tas_leg().is_none());
    let free = test_line(&mut g, Target::Main).unwrap();
    assert_eq!(free.phase, Phase::Partial);
    assert!(free.lead.len() > 32);
    g.course = Some(fixture());
    for x in [0, 200, 400, 1000] {
        g.points.push((format!("p{x}"), [x as f32, 0., 1.], ZERO));
    }
    for target in [
        Target::Main,
        Target::Stage(1),
        Target::Stage(2),
        Target::Stage(3),
        Target::Bonus(1),
    ] {
        let line = test_line(&mut g, target).unwrap();
        assert_eq!(line.phase, Phase::Verified, "{target:?}");
        assert!(line.zero + 1 < line.lead.len());
        let timer = g.course.as_ref().unwrap();
        assert!(timer.finished());
        if matches!(target, Target::Bonus(_)) {
            assert_eq!(timer.display(0.).gates, 2);
        }
    }
    // Above-pad drop: a transient clock before landing must not be
    // spliced into the real stage time after the pad arms again.
    g.points[1].1[2] = 111.;
    let drop = test_line(&mut g, Target::Stage(2)).unwrap();
    assert_eq!(drop.phase, Phase::Verified);
    assert!(drop.zero > 0);
    // Dropping into Stage 1 arms Main instead. The launch still produces a
    // practice guide, but may not pass itself off as a timed Stage 1 finish.
    g.points[0].1[2] = 111.;
    let first = test_line(&mut g, Target::Stage(1)).unwrap();
    assert_eq!(first.phase, Phase::Partial);
    g.points[0].1[2] = 1.;
    // A misplaced bonus spawn on Main is not a bonus finish.
    g.points[3].1 = g.points[0].1;
    let overlap = test_line(&mut g, Target::Bonus(1)).unwrap();
    assert_eq!(overlap.phase, Phase::Partial);
}

#[test]
fn local_start_and_save_keep_times_but_never_produce_uploads() {
    use crate::{
        console::Console,
        course::{Kind, display_tests::fixture},
        play::{Game, Spawn},
    };
    let map = course(&[], &[]);
    let mut g = Game::spawn(Spawn::local(map.spawn));
    g.begin_surf(Box::new(map));
    g.course = Some(fixture());
    g.points = vec![("P0".into(), [0., 0., 0.], ZERO)];
    let mut c = Console::new("synthetic", false);
    g.open_saves("synthetic", false, &mut c);
    g.open_runs("synthetic", false, &mut c);
    for segmented in [false, true] {
        g.place(0, 1, true).unwrap();
        assert!(g.course.as_ref().unwrap().armed());
        c.run("+forward");
        for _ in 0..24 {
            g.tick(&mut c)
        }
        assert!(g.course.as_ref().unwrap().attempt().running());
        if segmented {
            g.save_command("savepos", "", false).unwrap();
            g.tick(&mut c);
            g.save_command("loadpos", "", false).unwrap();
        }
        for _ in 0..56 {
            g.tick(&mut c);
            if g.course.as_ref().unwrap().finished() {
                break;
            }
        }
        c.run("-forward");
        assert!(g.course.as_ref().unwrap().finished(), "{}", g.course_label);
    }
    assert!(!g.last_times(&mut c));
    for kind in [Kind::Clean, Kind::Segmented] {
        let rows = g.times.rows((0, 1), kind);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].time.seconds > 0.);
        let f = &g.times.files[rows[0].file];
        assert!(!f.playable);
        assert_eq!(f.head.motion, "local-time");
    }
}

#[test]
fn exact_reach_floor_counts_for_takeoff_and_step_down() {
    let mut map = course(&[], &[]);
    let mut p = map.restart();
    p.pos[2] = 2.;
    assert!(map.step(
        &mut p,
        Cmd {
            jump: 1,
            ..command()
        },
        None
    ));
    assert!(p.vel[2] > 280.);
    let mut map = course(&[], &[([-200., -64., 0.], [0., 64., 18.], None)]);
    let mut p = Player {
        pos: [15., 0., 18.],
        vel: [240., 0., 0.],
        grounded: 1,
        ..map.restart()
    };
    map.step(&mut p, command(), None);
    assert!(p.pos[0] > 16.);
    assert_eq!(p.pos[2], 0.);
    assert_ne!(p.grounded, 0);
}

#[test]
fn selecting_a_spot_drops_crouch_and_pending_push() {
    use crate::{
        console::Console,
        play::{Game, Spawn},
    };
    let mut map = course(&[], &[([-128., -128., 0.], [128., 128., 80.], Some(0))]);
    map.events.push((9, Event::Push([100., 0., 0.])).into());
    let mut g = Game::spawn(Spawn::local(map.spawn));
    g.begin_surf(Box::new(map));
    let mut console = Console::new("synthetic", false);
    g.points = vec![("test".into(), [200., 0., 180.], ZERO)];
    for _ in 0..36 {
        g.step(Cmd {
            duck: 1,
            ..command()
        });
    }
    assert_eq!(g.player.ducked, 1);
    console.run("spot 0");
    g.actions(&mut console);
    g.step(command());
    assert_eq!(g.player.pos[0], 200.);
    assert!((g.player.pos[2] - 179.91).abs() < 0.001);
    assert_eq!((g.player.ducked, g.player.eye), (0, 64.));
}

#[test]
fn free_play_uses_surf_jump_and_independent_crouch_state() {
    let mut a = course(&[], &[]);
    let mut b = course(&[], &[]);
    let (mut p, mut q) = (a.restart(), b.restart());
    let c = command();
    let duck = Cmd { duck: 1, ..c };
    for _ in 0..3 {
        a.step(&mut p, c, None);
        b.step(&mut q, c, None);
    }
    assert_eq!((p.grounded, q.grounded), (1, 1));
    a.step(&mut p, duck, None);
    assert_eq!(p.ducked, 0, "crouching on the floor takes time");
    for _ in 0..32 {
        a.step(&mut p, duck, None);
        b.step(&mut q, c, None);
    }
    assert_eq!((p.ducked, p.eye, q.ducked, q.eye), (1, 47., 0, 64.));
    p = a.restart();
    a.step(&mut p, c, None);
    assert_eq!((p.ducked, p.eye), (0, 64.));
    for (map, player) in [(&mut a, &mut p), (&mut b, &mut q)] {
        assert!(map.step(player, Cmd { jump: 1, ..c }, None));
        assert_eq!(player.grounded, 0);
        assert!((player.vel[2] - 289.99338).abs() < 0.0001);
        assert!(!map.step(player, Cmd { jump: 1, ..c }, None));
    }
}

#[test]
fn free_play_flight_integrates_speed_and_respects_teleport_suppression() {
    let volume = ([-50., -50., 0.], [50., 50., 100.], Some(0));
    let mut map = course(&[], &[volume]);
    let mut p = map.restart();
    let dest = Player {
        pos: [160., 0., 10.],
        ..p
    };
    map.events.push(
        (
            17,
            Event::Teleport {
                dest,
                landmark: None,
                mode: 1,
                speed: 0.,
                snap: false,
                turn: false,
            },
        )
            .into(),
    );
    let mut c = Cmd {
        forward: 450.,
        jump: 1,
        noclip: 1,
        ..command()
    };
    for _ in 0..6 {
        map.step(&mut p, c, None);
        assert!(map.contacts.is_empty());
    }
    assert!((p.pos[0] - 29.973).abs() < 0.002 && p.pos[2] == 1.);
    c.jump = 0;
    let mut before = Player::default();
    map.step(&mut p, c, Some(&mut before));
    assert_eq!((before.teleports, p.teleports), (0, 1));
    assert_eq!(map.contacts, [17]);
    assert_eq!(p.pos, [160., 0., 11.]);
    assert_eq!(p.vel, ZERO);
}

#[test]
fn carrier_is_not_permanent_velocity_and_restart_clears_it() {
    let mut map = course(&[], &[([-40., -40., 0.], [40., 40., 32.], Some(0))]);
    map.events.push((11, Event::Push([100., 0., 0.])).into());
    let mut p = map.restart();
    let c = command();
    map.step(&mut p, c, None);
    assert_eq!(p.pos[0], 0.);
    map.step(&mut p, Cmd { dt: 0., ..c }, None);
    map.step(&mut p, c, None);
    assert!((p.pos[0] - 1.5).abs() < 0.0001);
    assert_eq!(p.vel[0], 0.);
    p = map.restart();
    map.step(&mut p, c, None);
    assert_eq!(p.pos[0], 0.);
}

#[cfg(feature = "rooms")]
#[test]
fn contacts_from_real_sweeps_emit_only_for_visible_sliding_riders() {
    use crate::scene::{Frustum, Scene};
    let camera = |x| {
        Frustum::new(
            [x, 0., 252.],
            [1., 0., 0.],
            [0., -1., 0.],
            [0., 0., 1.],
            1.,
            1.6,
            1280.,
        )
    };
    let mut scene = Scene::menu();
    for side in [-1., 1.] {
        let top = 192. * side;
        let map = course(
            &[[
                [-96., -96., 200. - top],
                [96., -96., 200. + top],
                [0., 96., 200.],
            ]],
            &[],
        );
        let mut ghost = surf_rooms::Ghost {
            id: 1,
            gear: 0,
            pose: surf_rooms::Pose {
                yaw: 90.,
                feet: [0., 0., 232.],
                ..Default::default()
            },
            segment: 1,
            alpha: 1.,
            paint: [0; 2],
            velocity: [0., 560., 0.],
            phase: 0.,
        };
        let mut t = 1.;
        let mut draw = |mut g: surf_rooms::Ghost, eye, count| {
            scene.effects.clear();
            let ghosts = scene.room_ghosts(false, 0, 0.);
            for i in 0..count {
                g.id = i + 1;
                g.segment = (t * 100.) as u64;
                ghosts.push((ZERO, g));
            }
            scene.draw_trails(camera(eye), t, Some(&map.hulls));
            t += 0.1;
            assert!(
                scene
                    .effects
                    .iter()
                    .all(|v| v.pos.into_iter().all(f32::is_finite))
            );
            // Count the bright cores, not the variable number of streaks
            // sharing the same render budget in a two- or three-point skid.
            if count == 1 && !scene.effects.is_empty() {
                let cores = scene
                    .effects
                    .chunks_exact(6)
                    .filter(|quad| quad[0].colour == [1., 1., 0.84])
                    .count();
                let boots = if g.pose.ducked { 2 } else { 1 };
                assert_eq!(cores, boots + usize::from(g.gear & 1 == 0));
            }
            scene.effects.len() / 6
        };
        let sparks = draw(ghost, -240., 1);
        assert!(
            (13..=16).contains(&sparks),
            "standing heel and hand: {sparks} quads on side {side}"
        );
        ghost.pose.ducked = true;
        assert!(
            (13..=16).contains(&draw(ghost, -240., 1)),
            "ducked heels and hand: {side}"
        );
        assert!(draw(ghost, -240., 31) <= 8 * 16);
        assert_eq!(draw(ghost, 200., 1), 0);
        assert_eq!(draw(ghost, -1500., 1), 0);
        ghost.gear = 1;
        assert!((13..=16).contains(&draw(ghost, -240., 1)));
        ghost.pose.ducked = false;
        assert!((6..=9).contains(&draw(ghost, -240., 1)));
        ghost.velocity = ZERO;
        assert_eq!(draw(ghost, -240., 1), 0);
        ghost.velocity = [0., 600., 0.];
        ghost.pose.feet[2] += 40.;
        assert_eq!(draw(ghost, -240., 1), 0);
    }
}

#[test]
fn steep_surface_reports_entry_velocity_and_continuous_ramp() {
    // z = 2*x + 200. Drop onto the raised corner of the full box.
    let mut map = course(
        &[[[-96., -96., 8.], [96., -96., 392.], [0., 96., 200.]]],
        &[],
    );
    map.hulls
        .platforms
        .as_mut()
        .unwrap()
        .sounds
        .fill(crate::material::Footing::Metal);
    let above = |p: Player| Player {
        pos: [0., 0., 233.],
        vel: [0., 0., -200.],
        ..p
    };
    // As in the released game, a ramp is a new board only after 80 ms without one.
    let mut p = above(map.restart());
    map.step(&mut p, command(), None);
    assert_eq!((p.boarding, p.normal), (1, ZERO));
    p.pos[2] = 2000.;
    for _ in 0..6 {
        map.step(&mut p, command(), None);
        assert_eq!(p.boarding, 0);
    }
    p = above(p);
    map.step(&mut p, command(), None);
    assert_eq!((p.boarding, p.grounded), (1, 0));
    assert!(p.incoming[2] < -199. && p.normal[0] < -0.8);
    assert_eq!(map.ramp_normal, p.normal);
    assert_eq!(
        map.hulls.ramp_sound(&p, p.normal),
        Some(crate::material::Footing::Metal)
    );
    assert!(p.vel[0] < 0. && p.vel[2] > -200.);
    map.step(&mut p, command(), None);
    assert_eq!(p.normal, ZERO);
    assert_eq!(p.boarding, 1);
    assert!(map.ramp_normal[2] > 0.4);
}

mod local_evidence {
    use super::{ZERO, course};
    use crate::{
        console::Console,
        course::display_tests::fixture,
        play::{
            Game, Spawn,
            local_tape::{self, Build, Tape},
            record::tests::Folder,
        },
    };
    use std::fs;
    use wosnext::commands::LONGEST_TICKS;

    fn game() -> Game {
        let map = course(&[], &[([500., -500., -16.], [1800., 500., 0.], None)]);
        let mut g = Game::spawn(Spawn::local(map.spawn));
        g.begin_surf(Box::new(map));
        g.course = Some(fixture());
        g.points = [0., 200., 400., 1000.]
            .map(|x| (format!("p{x}"), [x, 0., 0.], ZERO))
            .into();
        g.restart();
        g
    }

    fn session(dir: &Folder) -> (Game, Console) {
        let mut g = game();
        let mut c = Console::new("synthetic", false);
        g.open_saves("synthetic", false, &mut c);
        g.open_runs("synthetic", false, &mut c);
        g.record.dir = Some(dir.0.join("synthetic"));
        g.record.enable_local(Build {
            map: "synthetic".into(),
            bsp: [1; 32],
            zone: [2; 32],
            level: 0,
        });
        c.run("+forward");
        (g, c)
    }

    fn finish(g: &mut Game, c: &mut Console) {
        for _ in 0..220 {
            g.tick(c);
            if g.course.as_ref().unwrap().finished() {
                return;
            }
        }
        panic!("{} at {:?}", g.course_label, g.player.pos);
    }

    fn tapes(dir: &Folder) -> Vec<Tape> {
        fs::read_dir(dir.0.join("synthetic"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "wosl"))
            .map(|p| local_tape::decode(&fs::read(p).unwrap(), LONGEST_TICKS).unwrap())
            .collect()
    }

    // No native world, save state or device events: play just the serialized commands.
    fn replay(t: &Tape) {
        crate::play::local_job::replay(&mut game(), t).unwrap();
        let mut g = game();
        let (track, stage) = t.origin;
        g.place(track, stage.max(1), t.origin != (0, 0)).unwrap();
        for (i, input) in t.inputs.iter().enumerate() {
            if input.restarts() {
                g.restart();
            }
            let before = g.course.as_ref().unwrap().attempt();
            let mut cmd = g.cmd;
            input.apply(&mut g.player, &mut cmd);
            assert_eq!((cmd.forward, cmd.jump), (450., 0));
            g.step(cmd);
            if i + 1 == t.inputs.len() {
                let c = g.course.as_ref().unwrap();
                let a = c.attempt();
                let seconds = if t.route.1 > 0 && !a.single() {
                    let (n, seconds) = a.stage_done(&before).unwrap();
                    assert_eq!(t.route, (0, n));
                    seconds
                } else {
                    assert!(c.finished() && before.running());
                    assert_eq!(t.route, crate::play::record::file::leg(&a));
                    a.clock().unwrap()
                };
                assert_eq!(seconds, f64::from(t.elapsed) * f64::from(cmd.dt));
            }
        }
    }

    #[test]
    fn main_split_immediately_then_retry_and_exit_on_last_tick() {
        let dir = Folder::new("local-split");
        let (mut g, mut c) = session(&dir);
        for _ in 0..100 {
            g.tick(&mut c);
            if g.course.as_ref().unwrap().attempt().leg() == (0, 2) {
                break;
            }
        }
        assert!(g.last_times(&mut c));
        assert!(!g.new_times(&mut c));
        let first = tapes(&dir);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].route, (0, 1));
        g.restart();
        finish(&mut g, &mut c);
        g.leave_map();
        assert!(g.last_times(&mut c));
        let mut all = tapes(&dir);
        all.sort_by_key(|t| t.route);
        assert_eq!(all.len(), 4);
        for (i, t) in all.iter().enumerate() {
            assert_eq!((t.origin, t.route, t.parts), ((0, 0), (0, i), 1));
            assert_eq!(
                t.inputs.iter().filter(|x| x.restarts()).count(),
                usize::from(i != 1)
            );
            replay(t);
        }
    }

    #[test]
    fn segmented_main_bonus_and_standalone_stage_use_only_the_saved_prefix() {
        let dir = Folder::new("local-branch");
        let (mut g, mut c) = session(&dir);
        for origin in [(0, 0), (1, 0), (0, 2)] {
            for parts in [1, 3] {
                g.place(origin.0, origin.1.max(1), origin != (0, 0))
                    .unwrap();
                for _ in 0..24 {
                    g.tick(&mut c);
                }
                for _ in 1..parts {
                    g.save_command("savepos", "", false).unwrap();
                    c.run("+jump");
                    for _ in 0..5 {
                        g.tick(&mut c);
                    }
                    c.run("-jump; +forward");
                    g.save_command("loadpos", "", false).unwrap();
                    g.tick(&mut c);
                }
                finish(&mut g, &mut c);
                let _ = g.last_times(&mut c);
                let all = tapes(&dir);
                let tape = all
                    .iter()
                    .find(|t| t.route == origin && t.parts == parts)
                    .unwrap();
                replay(tape);
                if origin == (0, 0) {
                    let split = all
                        .iter()
                        .find(|t| t.route == (0, 1) && t.parts == parts)
                        .unwrap();
                    replay(split);
                }
            }
        }
    }

    #[test]
    fn opt_out_revokes_live_and_saved_inputs_until_restart() {
        let dir = Folder::new("local-consent");
        let (mut g, mut c) = session(&dir);
        for switch in ["run_record", "run_send"] {
            g.place(0, 1, true).unwrap();
            c.run(&format!("{switch} 0"));
            g.tick(&mut c);
            c.run(&format!("{switch} 1"));
            finish(&mut g, &mut c);
            assert!(!g.last_times(&mut c));

            g.place(0, 1, true).unwrap();
            for _ in 0..24 {
                g.tick(&mut c);
            }
            g.save_command("savepos", "", false).unwrap();
            c.run(&format!("{switch} 0"));
            g.actions(&mut c);
            c.run(&format!("{switch} 1"));
            g.tick(&mut c);
            g.save_command("loadpos", "", false).unwrap();
            finish(&mut g, &mut c);
            assert!(!g.last_times(&mut c));
        }
        g.place(0, 1, true).unwrap();
        for _ in 0..24 {
            g.tick(&mut c);
        }
        g.save_command("savepos", "", false).unwrap();
        g.saves.forget_memory();
        g.save_command("loadpos", "", false).unwrap();
        finish(&mut g, &mut c);
        assert!(!g.last_times(&mut c));
        assert!(tapes(&dir).is_empty());
        g.place(0, 1, true).unwrap();
        finish(&mut g, &mut c);
        assert!(g.last_times(&mut c));
        assert_eq!(tapes(&dir).len(), 1);
        for entry in fs::read_dir(dir.0.join("synthetic")).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "run") {
                let text = fs::read_to_string(path).unwrap();
                for key in ["connected ", "device ", "key "] {
                    assert!(!text.lines().any(|line| line.starts_with(key)));
                }
            }
        }
    }
}

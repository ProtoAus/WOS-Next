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
        logic: Default::default(),
        doors: vec![],
    }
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
            scene.effects.len() / 6
        };
        let sparks = draw(ghost, -240., 1);
        assert!(
            (6..=9).contains(&sparks),
            "standing heel: {sparks} quads on side {side}"
        );
        ghost.pose.ducked = true;
        assert!(
            (13..=16).contains(&draw(ghost, -240., 1)),
            "ducked heel and hand: {side}"
        );
        assert!(draw(ghost, -240., 31) <= 8 * 16);
        assert_eq!(draw(ghost, 200., 1), 0);
        assert_eq!(draw(ghost, -1500., 1), 0);
        ghost.gear = 1;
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

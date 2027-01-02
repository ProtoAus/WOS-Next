// SPDX-License-Identifier: GPL-2.0-or-later
//! Exercise the complete presentation path with a synthetic collision tree,
//! including an extra side wall that the old infinite two-plane rig never saw.
use super::*;
use crate::{
    console::Console,
    play::{Game, Player, Spawn},
    rider::{Crashes, SOLVER_TEST},
    scene::{Frustum, Scene},
};

#[test]
fn finite_ramp_and_trigger_do_not_grow_walls() {
    let ramp = [[8192., 0., 128.], [8192., 40., 128.], [8232., 0., 168.]];
    let h = world(
        &[ramp],
        &[
            ([8180., -20., 100.], [8300., 20., 300.], Some(1)),
            ([2000., -20., 100.], [2010., 20., 300.], None),
        ],
    );
    let tris = h.wreck_mesh([8192., 0., 128.]);
    assert_eq!(tris.len(), 1, "{tris:?}");
    let [a, b, c] = tris[0];
    for [x, y, z] in [a, b, c] {
        assert!(x >= -0.01 && y >= -0.01 && x + y <= 40.01 && (z - x).abs() < 0.01);
    }
    assert!((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 1599.);
}

fn setup(side: bool, floor: bool) -> (Game, Console) {
    let mut solids = vec![([17., -160., -140.], [29., 160., 220.], None)];
    if side {
        solids.push(([-180., 24., -140.], [27., 40., 220.], None));
    }
    if floor {
        solids.push(([-200., -200., -20.], [200., 200., 0.], None));
    }
    let p = Player {
        pos: [0., 0., 1.],
        eye: 64.,
        ..Default::default()
    };
    let mut g = Game::spawn(Spawn::local(p));
    g.player = p;
    g.prev = Player {
        vel: [1850., 10., 0.],
        ..p
    };
    g.ticks = 1;
    g.noclip = false;
    g.crash_map = Some(Box::new(world(&[], &solids)));
    let c = Console::new("synthetic", false);
    (g, c)
}

#[test]
fn broken_arm_meets_side_wall_and_open_air_stays_open() {
    let _lock = SOLVER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    for (side, floor) in [(true, true), (false, true), (false, false)] {
        let (g, c) = setup(side, floor);
        let mut crash = Crashes::default();
        assert_eq!(crash.observe(&g, &c, 0.), Some(true));
        assert_eq!(crash.observe(&g, &c, 0.), None);
        let mut scene = Scene::menu();
        let eye = [-140., 0., 54.];
        let camera = Frustum::new(
            eye,
            [1., 0., 0.],
            [0., -1., 0.],
            [0., 0., 1.],
            1.,
            1.6,
            1280.,
        );
        let mut far = 0f32;
        let mut flash = false;
        for i in 0..115 {
            let t = i as f32 / 60.;
            let d = crash.frame(t, &g, &c, eye).unwrap();
            assert_eq!(d.spill.is_some(), floor);
            far = far.max(d.pose[11].p[1]);
            assert!(d.pose[0].p[0] < 17.);
            if i == 114 {
                assert_eq!(d.pose[0].p[2] > -2., floor, "pelvis {:?}", d.pose[0].pos());
                assert!((d.pose[9].p[1] - d.pose[7].p[1]).abs() > 10.);
            }
            if let Some(f) = d.flash {
                f.emit(|_| flash = true);
            }
            scene.effects.clear();
            scene.debris(Some(d));
            scene.draw_trails(camera, t, None);
            // 45 arc, 12 spark, 12 droplet and 10 bead quads + 60 film triangles.
            assert!(scene.effects.len() <= (45 + 12 + 12 + 10) * 6 + 60 * 3);
            assert!(
                scene
                    .effects
                    .iter()
                    .all(|v| v.pos.into_iter().all(f32::is_finite))
            );
            if i == 60 {
                if floor {
                    assert!((180..=240).contains(&scene.effects.len()));
                    assert!(scene.effects.iter().all(|v| (0. ..0.4).contains(&v.pos[2])));
                } else {
                    assert!(scene.effects.is_empty());
                }
            }
        }
        assert!(flash);
        assert!(
            if side { far < 25. } else { far > 25. },
            "arm travel {far}, side={side}"
        );
        assert!(crash.frame(2., &g, &c, eye).is_none());
        assert_eq!(g.player.pos, [0., 0., 1.]);
        assert_eq!(g.ticks, 1);
    }
}

#[test]
fn fractional_steps_interpolate_the_pelvis_and_detached_parts() {
    let _lock = SOLVER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let (g, c) = setup(false, false);
    let mut crash = Crashes::default();
    assert_eq!(crash.observe(&g, &c, 0.), Some(true));
    let mut pose = |tick: f32| crash.frame(tick / 60., &g, &c, [0.; 3]).unwrap().pose;
    for i in 1..30 {
        pose(i as f32);
    }
    let start = pose(30.);
    let samples = [0.25, 0.5, 0.75].map(|f| pose(30. + f));
    let end = pose(31.);
    for j in [0, 11] {
        assert!((start[j].p[2] - end[j].p[2]).abs() > 1.);
        for (i, sample) in samples.iter().enumerate() {
            let f = (i + 1) as f32 / 4.;
            for k in 0..3 {
                let expected = start[j].p[k] * (1. - f) + end[j].p[k] * f;
                assert!((sample[j].p[k] - expected).abs() < 0.0001);
            }
            let norm = sample[j].q.iter().map(|x| x * x).sum::<f32>();
            assert!((norm - 1.).abs() < 0.0001);
        }
    }
}

#[test]
fn wreck_follow_is_smooth_across_uneven_frames_and_live_warps() {
    let _lock = SOLVER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let render = |warp: bool, steps: &[usize]| {
        let (mut g, mut c) = setup(false, false);
        let mut crash = Crashes::default();
        let mut scene = Scene::menu();
        assert_eq!(crash.observe(&g, &c, 0.), Some(true));
        crash.impact_camera(&mut c);
        // A later tick of the same input batch may warp before first present.
        if warp {
            g.player.pos = [8100., 3000., 120.];
            g.player.yaw = -165.;
            g.player.pitch = -60.;
            g.player.teleports += 1;
            g.prev = g.player;
            g.strafe_epoch += 1;
        }
        let mut eyes = vec![];
        let mut i = 0;
        loop {
            if warp && (i == 16 || i == 76) {
                g.strafe_epoch += 1;
            }
            let mut view = g.view(&c, 1., i as f32 / 240.);
            crash.present(&g, &mut c, &mut view, &mut scene, true);
            assert!(c.chase.crashed());
            eyes.push(view.eye);
            if i == 120 {
                break;
            }
            i = (i + steps[(eyes.len() - 1) % steps.len()]).min(120);
        }
        if warp {
            c.chase.dismiss();
            let mut view = g.view(&c, 1., 0.51);
            let live = view.eye;
            crash.present(&g, &mut c, &mut view, &mut scene, true);
            assert_eq!(view.eye, live, "must not fly across the map on release");
        }
        eyes
    };
    let fast = render(false, &[1]);
    assert_eq!(fast, render(true, &[1]));
    for frame in fast[72..].windows(3) {
        let dz = frame[0][2] - frame[1][2];
        let next = frame[1][2] - frame[2][2];
        assert!(dz > 0. && (next - dz).abs() < 0.05, "{frame:?}");
    }
    let uneven = render(true, &[1, 4, 2, 12, 3, 1]);
    for k in 0..3 {
        assert!((fast[120][k] - uneven.last().unwrap()[k]).abs() < 0.4);
    }
}

#[test]
fn crash_camera_holds_after_settling_and_a_fresh_press_gets_through() {
    use crate::{input::Input, video::Event};
    let _lock = SOLVER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let (mut g, mut c) = setup(false, true);
    c.run("bind w +forward");
    let mut crash = Crashes::default();
    assert_eq!(crash.observe(&g, &c, 0.), Some(true));
    crash.impact_camera(&mut c);
    let mut scene = Scene::menu();
    let mut render = |crash: &mut Crashes, g: &Game, c: &mut Console, t: f32| {
        let mut view = g.view(c, 1., t);
        crash.present(g, c, &mut view, &mut scene, true);
        scene.draw_trails(
            Frustum::new(
                view.eye,
                [1., 0., 0.],
                [0., -1., 0.],
                [0., 0., 1.],
                1.,
                1.6,
                1280.,
            ),
            t,
            None,
        );
        (view.eye, scene.riders().instances.len())
    };
    let first = g.view(&c, 1., 0.).eye;
    assert_eq!(render(&mut crash, &g, &mut c, 0.), (first, 0));
    let mut mid = 0.;
    for i in 1..=180 {
        let (eye, count) = render(&mut crash, &g, &mut c, i as f32 / 60.);
        if i == 5 {
            mid = eye[0];
        }
        if i == 12 {
            assert!(eye[0] < mid && mid < first[0]);
        }
        if i > 60 {
            assert_eq!(count, 1);
        }
    }
    // A second wall stop in the live simulation must not move the focus.
    g.ticks += 1;
    assert_eq!(crash.observe(&g, &c, 3.), None);
    let mut q = Input::new(0);
    let mut repeated = Event::sample(2, 2, "W");
    repeated.clicks = 1;
    let mut motion = Event::sample(3, 5, "");
    motion.dx = 100.;
    let mut events = [Event::sample(1, 3, "W"), repeated, motion].into_iter();
    q.poll(|| events.next());
    q.frame(4, &mut c, &mut g, false, |_, _| true);
    assert!(c.chase.crashed() && !c.down("+forward"));
    assert_eq!(g.player.yaw, 0.);
    assert_eq!(render(&mut crash, &g, &mut c, 30.).1, 1);
    let mut press = Some(Event::sample(5, 2, "W"));
    q.poll(|| press.take());
    q.frame(6, &mut c, &mut g, false, |_, _| true);
    assert!(!c.chase.crashed() && c.down("+forward"));
    for i in 1..20 {
        render(&mut crash, &g, &mut c, 30. + i as f32 / 60.);
    }
    assert_eq!(render(&mut crash, &g, &mut c, 31.), (first, 0));
}

#[test]
fn only_a_fresh_focused_press_after_the_impact_tick_dismisses() {
    use crate::{input::Input, video::Event};
    let _lock = SOLVER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    const MS: u64 = 1_000_000;
    for (kind, key, name) in [(2, 26, "W"), (6, 1, ""), (12, 0, "")] {
        let button = |ms, down| {
            let mut e = Event::sample(ms * MS, if down { kind } else { kind + 1 }, name);
            e.key = key;
            e
        };
        let (mut g, mut c) = setup(false, true);
        c.run("bind w +forward; bind mouse1 +forward");
        let mut crash = Crashes::default();
        let mut q = Input::new(0);
        // The second down arrives exactly at the end of the impact tick.
        let mut events = [button(1, true), button(15, true)].into_iter();
        q.poll(|| events.next());
        q.frame(15 * MS, &mut c, &mut g, false, |g, c| {
            assert_eq!(crash.observe(g, c, 0.), Some(true));
            crash.impact_camera(c);
            true
        });
        assert!(c.chase.crashed());
        let mut axis = Event::sample(17 * MS, 11, "");
        axis.dx = 24000.;
        let mut events = [axis, Event::sample(18 * MS, 8, "")].into_iter();
        q.poll(|| events.next());
        let tick = |g: &mut Game, c: &mut Console| {
            g.tick(c);
            true
        };
        q.frame(30 * MS, &mut c, &mut g, false, tick);
        assert!(c.chase.crashed() && g.cmd.side > 0. && g.ticks == 2);
        let mut events = [
            Event::sample(31 * MS, 9, ""),
            Event::sample(32 * MS, 2, "U"),
            Event::sample(33 * MS, 12, ""),
            Event::sample(34 * MS, 10, ""),
            button(35, true),
            button(36, false),
        ]
        .into_iter();
        q.poll(|| events.next());
        q.frame(45 * MS, &mut c, &mut g, false, tick);
        assert!(c.chase.crashed());
        let mut event = Some(button(46, true));
        q.poll(|| event.take());
        q.frame(60 * MS, &mut c, &mut g, false, tick);
        assert!(!c.chase.crashed());
        if kind == 12 {
            assert_eq!(g.cmd.jump, 1);
        } else {
            assert_eq!(g.cmd.forward, 450.);
        }
    }
}

#[test]
fn a_new_press_later_in_the_impact_frame_still_steers_the_next_tick() {
    use crate::{input::Input, video::Event};
    let (mut g, mut c) = setup(false, true);
    c.run("rider_crash 1; bind w +forward");
    let mut q = Input::new(0);
    let mut event = Some(Event::sample(16_000_000, 2, "W"));
    q.poll(|| event.take());
    let mut crash = Crashes::default();
    let mut impact = false;
    q.frame(30_000_000, &mut c, &mut g, false, |g, c| {
        if !impact {
            assert_eq!(crash.observe(g, c, 0.), Some(false));
            crash.impact_camera(c);
            assert!(c.chase.crashed());
            impact = true;
        } else {
            assert!(!c.chase.crashed());
            g.tick(c);
        }
        true
    });
    assert_eq!(g.cmd.forward, 450.);
}

#[test]
fn controller_press_blocked_during_loading_does_not_release_the_wreck() {
    use crate::{input::Input, video::Event};
    let (mut g, mut c) = setup(false, true);
    c.run("rider_crash 1");
    g.gamepad.loading_event(&Event::sample(0, 9, ""));
    let mut q = Input::new(0);
    let mut crash = Crashes::default();
    assert_eq!(crash.observe(&g, &c, 0.), Some(false));
    crash.impact_camera(&mut c);
    let mut event = Some(Event::sample(1, 12, ""));
    q.poll(|| event.take());
    q.frame(1, &mut c, &mut g, false, |_, _| true);
    assert!(c.chase.crashed());
    assert_eq!(g.gamepad.buttons(), [false; 2]);
    c.enter_level("another", false);
    assert!(!c.chase.crashed());
}

#[test]
fn chase_camera_retracts_before_the_wall_and_never_changes_player_angles() {
    let (g, mut c) = setup(false, true);
    let mut crash = Crashes::default();
    let mut scene = Scene::menu();
    let mut render = |c: &mut Console, t: f32| {
        let mut view = g.view(c, 1., t);
        crash.present(&g, c, &mut view, &mut scene, true);
        view.eye
    };
    c.run("thirdperson;cam_idealdist 160");
    assert!(render(&mut c, 0.)[0] < -150.);
    c.run("freecam front");
    let eye = render(&mut c, 0.05);
    assert!((12. ..13.01).contains(&eye[0]), "{eye:?}");
    c.run("freecam");
    assert!(render(&mut c, 0.06)[0] > -80.);
    for i in 1..20 {
        render(&mut c, 0.06 + i as f32 / 60.);
    }
    assert!(render(&mut c, 1.)[0] < -150.);
    assert_eq!((g.player.pitch, g.player.yaw), (0., 0.));
}

#[test]
fn opt_out_and_teleports_suppress_breakup() {
    let _lock = SOLVER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let (mut g, mut c) = setup(false, true);
    c.run("rider_breakage 0");
    let mut crash = Crashes::default();
    assert_eq!(crash.observe(&g, &c, 0.), Some(false));
    let d = crash.frame(0.07, &g, &c, [0.; 3]).unwrap();
    assert!(d.flash.is_none() && d.spill.is_none());
    g.player.teleports += 1;
    assert!(crash.frame(0.08, &g, &c, [0.; 3]).is_none());
    assert_eq!(Crashes::default().observe(&g, &c, 0.), None);
}

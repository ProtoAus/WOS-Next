// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

const MS: u64 = 1_000_000;

fn sample(ms: u64, kind: i32, key: &str, dx: f32, dy: f32) -> Event {
    let mut event = Event::sample(ms * MS, kind, key);
    event.dx = dx;
    event.dy = dy;
    event
}

fn preview() -> (Console, Game) {
    let mut c = Console::new("test", false);
    c.run("bind w +forward;bind d +moveright;bind mwheelup +jump");
    let g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    (c, g)
}

#[derive(Debug, PartialEq)]
struct Tick {
    forward: f32,
    side: f32,
    jump: i32,
    duck: i32,
    walk: i32,
    pos: [f32; 3],
    yaw: f32,
    pitch: f32,
}

fn run(fps: u64, hitch: bool) -> Vec<Tick> {
    let events = [
        sample(5, 2, "W", 0., 0.),
        sample(15, 5, "", 26., -1.), // exactly on a boundary
        sample(23, 2, "D", 0., 0.),
        sample(29, 5, "", 7., 40.),
        sample(34, 3, "W", 0., 0.),
        sample(40, 8, "", 0., 1.),
        sample(48, 5, "", -61., -9.),
        sample(57, 9, "", 0., 0.), // focus lost before key-up
        sample(64, 2, "W", 0., 0.),
        sample(64, 3, "W", 0., 0.),
        sample(175, 2, "W", 0., 0.),
        sample(198, 3, "W", 0., 0.),
    ];
    timeline(fps, hitch, events)
}

fn timeline(fps: u64, hitch: bool, events: impl IntoIterator<Item = Event>) -> Vec<Tick> {
    let mut q = Input::new(0);
    let (mut c, mut g) = preview();
    let mut events = events.into_iter().peekable();
    let mut ticks = Vec::new();
    for i in 1..=fps {
        let now = i * 1_000_000_000 / fps;
        if hitch && now < 205 * MS {
            continue;
        }
        q.poll(|| events.next_if(|e| e.timestamp <= now));
        let f = q.frame(now, &mut c, &mut g, false, |g, c| {
            g.tick(c);
            ticks.push(Tick {
                forward: g.cmd.forward,
                side: g.cmd.side,
                jump: g.cmd.jump,
                duck: g.cmd.duck,
                walk: g.cmd.walk,
                pos: g.player.pos,
                yaw: g.player.yaw,
                pitch: g.player.pitch,
            });
            true
        });
        assert_eq!(f.ticks, f.states);
        assert!(f.left < telemetry::STEP);
    }
    ticks
}

#[test]
fn mouse_orbit_sees_the_front_without_steering_or_eating_movement() {
    use crate::{rider::Crashes, scene::Scene};
    let (mut c, mut g) = preview();
    let mut scene = Scene::menu();
    let mut camera = Crashes::default();
    c.run("thirdperson; freecam; sensitivity 1; m_yaw 1; m_pitch 1");
    let mut q = Input::new(0);
    let mut events = [sample(1, 5, "", 180., 0.), sample(2, 2, "W", 0., 0.)].into_iter();
    q.poll(|| events.next());
    let frame = q.frame(15 * MS, &mut c, &mut g, false, |g, c| {
        g.tick(c);
        true
    });
    assert_eq!(frame.mouse, [0., 0.]);
    assert_eq!(g.cmd.forward, 450.);
    assert_eq!(g.player.yaw, 0.);
    let mut view = g.view(&c, 1., 0.);
    camera.present(&g, &mut c, &mut view, &mut scene, true);
    assert!(view.eye[0] > 100. && view.yaw.abs() == 180.);
    c.run("freecam 0");
    assert!(!c.chase.orbiting());
    let mut e = Some(sample(16, 5, "", 5., 2.));
    q.poll(|| e.take());
    q.frame(16 * MS, &mut c, &mut g, false, |_, _| true);
    assert_eq!((g.player.yaw, g.player.pitch), (-5., 2.));
    let mut view = g.view(&c, 1., 1.);
    camera.present(&g, &mut c, &mut view, &mut scene, true);
    assert!(view.eye[0] < -90.);
    c.run("firstperson");
    for i in 1..20 {
        view = g.view(&c, 1., 1. + i as f32 / 60.);
        camera.present(&g, &mut c, &mut view, &mut scene, true);
    }
    assert_eq!(view.eye, g.view(&c, 1., 1.).eye);
}

#[test]
fn commands_and_motion_dont_depend_on_render_rate() {
    let reference = run(1000, false);
    assert_eq!(reference.len(), 66);
    assert_eq!(reference[0].forward, 450.);
    assert_eq!(reference[0].yaw, 0.);
    assert_ne!(reference[1].yaw, 0.);
    assert_eq!(reference[1].side, 450.);
    assert_eq!(reference[2].forward, 0.);
    assert_eq!(reference[2].jump, 1);
    assert_eq!(reference[3].jump, 0);
    assert_eq!(reference[3].side, 0.);
    assert_eq!(reference[4].forward, 0.);
    for fps in [30, 60, 144, 240, 500, 1000, 2000] {
        for hitch in [false, true] {
            assert_eq!(run(fps, hitch), reference, "fps={fps}, hitch={hitch}");
        }
    }
}

#[test]
fn last_press_controls_each_axis_at_tick_time_not_poll_time() {
    let events = || {
        [
            sample(1, 2, "E", 0., 0.),
            sample(1, 2, "D", 0., 0.),
            sample(1, 2, "S", 0., 0.),
            sample(15, 2, "Q", 0., 0.), // belongs to the next tick
            sample(16, 2, "A", 0., 0.),
            sample(16, 2, "W", 0., 0.),
            sample(31, 3, "Q", 0., 0.),
            sample(31, 3, "A", 0., 0.),
            sample(31, 3, "W", 0., 0.),
            sample(46, 9, "", 0., 0.),
        ]
    };
    let ticks = timeline(1000, false, events());
    for (t, dir) in ticks.iter().zip([1., -1., 1., 0.]) {
        assert_eq!((t.side, t.forward), (450. * dir, -450. * dir));
    }
    assert!(ticks[0].yaw < 0.);
    assert_eq!(ticks[1].yaw, 0.);
    assert_eq!(ticks[2].yaw, ticks[0].yaw);
    assert_eq!(ticks[3].yaw, ticks[2].yaw);
    assert_eq!(timeline(30, true, events()), ticks);
}

#[test]
fn alternate_turn_owners_survive_remap_in_physical_order() {
    let (mut c, mut g) = preview();
    c.run("cl_idrive 1;cl_yawspeed 200;bind x +left");
    // Deliberately identical timestamps. SDL scancodes, not sorted key names.
    for (kind, scan, name, expected) in [
        (2, 20, "Q", 3.),
        (2, 8, "E", 0.),
        (2, 27, "X", 3.),
        (3, 27, "X", 0.),
        (3, 8, "E", 3.),
        (3, 20, "Q", 3.),
    ] {
        let mut e = Event::sample(1, kind, name);
        e.key = scan;
        c.event(&e);
        if kind == 2 && scan == 27 {
            c.run("bind x +back");
        }
        g.tick(&mut c);
        assert!((g.player.yaw - expected).abs() < 0.0001, "{kind}:{name}");
        assert_eq!(g.cmd.forward, 0.);
    }
    assert!(!c.down("+left") && !c.down("+right"));
}

#[test]
fn nulls_keep_physical_alternates_and_do_not_revive_released_keys() {
    let (mut c, mut g) = preview();
    c.run("bind x +moveleft");
    for (kind, key, expected) in [
        (2, "A", -450.),
        (2, "D", 450.),
        (2, "A", 450.), // duplicate down
        (2, "X", -450.),
        (3, "X", 450.),
        (3, "A", 450.),
        (3, "D", 0.),
    ] {
        c.event(&sample(0, kind, key, 0., 0.));
        g.tick(&mut c);
        assert_eq!(g.cmd.side, expected);
    }
    c.event(&sample(0, 2, "Q", 0., 0.));
    c.event(&pad(0, 6, 3, 0)); // Mouse2: same action as E
    assert!(c.down("+right") && !c.down("+left"));
    c.run("cl_idrive 0");
    g.tick(&mut c);
    assert_eq!(g.player.yaw, 0.);
    c.run("cl_idrive 1;cl_idrive 0.5;run_prestrafe 2");
    assert!(c.down("+right") && !c.down("+left") && c.on("run_prestrafe"));
    c.event(&pad(0, 7, 3, 0));
    assert!(c.down("+left") && !c.down("+right"));
    c.run("toggleconsole;toggleconsole");
    assert!(!c.down("+left") && !c.down("+right"));
}

fn turn_frame(q: &mut Input, c: &mut Console, g: &mut Game, ns: u64, yaw: f32, shown: f32) {
    let f = q.frame(ns, c, g, false, |g, c| {
        g.tick(c);
        true
    });
    // Expected angles below are independent of the implementation's alpha.
    let frac = f.left.as_secs_f32() / telemetry::STEP.as_secs_f32();
    let view = g.view(c, frac, 0.);
    let meter = g.render_yaw(c, g.render_alpha);
    for (part, actual, expected) in [
        ("simulation", g.player.yaw, yaw),
        ("camera", view.yaw, shown),
        ("meter", meter, shown),
    ] {
        let error = (actual - expected + 180.).rem_euclid(360.) - 180.;
        assert!(
            error.abs() < 0.0001,
            "{part} at {ns} ns: {actual} vs {expected}"
        );
    }
}

#[test]
fn held_turn_interpolates_committed_yaw_but_not_mouse_or_repressed_keys() {
    for (key, sign) in [("Q", 1.), ("E", -1.)] {
        let (mut c, mut g) = preview();
        c.run("bind q +left;bind e +right;cl_yawspeed 200;sensitivity 2;m_yaw 0.25");
        let mut q = Input::new(0);
        // One nanosecond before the boundary counts for the closing tick.
        q.pending.push(Event::sample(15 * MS - 1, 2, key));
        let step = sign * 3.;
        let mut at =
            |q: &mut Input, ms, raw, view| turn_frame(q, &mut c, &mut g, ms * MS, raw, view);
        at(&mut q, 15, step, 0.);
        at(&mut q, 20, step, sign);
        q.pending.push(sample(21, 5, "", 8., 0.)); // -4 degrees, immediately
        at(&mut q, 25, step - 4., 2. * sign - 4.);
        at(&mut q, 30, 2. * step - 4., step - 4.);
        let held = 2. * step - 4.;
        // Letting go, or going on after that, does not cut a step short.
        q.pending.push(sample(31, 3, key, 0., 0.));
        q.pending.push(sample(32, 2, key, 0., 0.));
        at(&mut q, 33, held, held - 0.8 * step);
        at(&mut q, 45, held + step, held);
        at(&mut q, 50, held + step, held + sign);
        q.pending.push(sample(51, 3, key, 0., 0.));
        at(&mut q, 51, held + step, held + 0.4 * step);
        at(&mut q, 57, held + step, held + 0.8 * step);
        at(&mut q, 60, held + step, held + step);
        at(&mut q, 70, held + step, held + step);
    }
}

#[test]
fn turn_timestamp_boundary_and_opposition_keep_partial_angles() {
    // The console stops the view at once, losing the focus does not.
    for (loss, shown) in [(pad(53, 2, 53, 0), -1.), (sample(53, 9, "", 0., 0.), 0.2)] {
        let (mut c, mut g) = preview();
        c.run("bind q +left;bind e +right;cl_yawspeed 200;setang 0 359");
        g.actions(&mut c);
        let mut q = Input::new(0);
        // Exact timestamp: this press must not affect the first tick.
        q.pending.push(sample(15, 2, "Q", 0., 0.));
        turn_frame(&mut q, &mut c, &mut g, 29 * MS, 359., 359.);
        turn_frame(&mut q, &mut c, &mut g, 35 * MS, 2., 0.);
        q.pending.push(sample(36, 2, "E", 0., 0.));
        turn_frame(&mut q, &mut c, &mut g, 37 * MS, 2., 0.4);
        q.pending.push(sample(38, 3, "Q", 0., 0.));
        turn_frame(&mut q, &mut c, &mut g, 50 * MS, -1., 1.);
        q.pending.push(loss);
        turn_frame(&mut q, &mut c, &mut g, 54 * MS, -1., shown);
        turn_frame(&mut q, &mut c, &mut g, 75 * MS, -1., -1.);
    }
}

#[test]
fn turn_reversal_in_one_poll_finishes_the_old_step() {
    let (mut c, mut g) = preview();
    c.run("cl_yawspeed 200");
    let mut q = Input::new(0);
    let key = |ms, kind, k| sample(ms, kind, k, 0., 0.);
    q.pending.push(key(1, 2, "Q"));
    turn_frame(&mut q, &mut c, &mut g, 15 * MS, 3., 0.);
    q.pending.extend([key(16, 2, "E"), key(17, 3, "E")]);
    turn_frame(&mut q, &mut c, &mut g, 20 * MS, 3., 1.);
    turn_frame(&mut q, &mut c, &mut g, 35 * MS, 6., 4.);
    q.pending
        .extend([key(36, 2, "E"), key(37, 3, "Q"), key(38, 2, "Q")]);
    turn_frame(&mut q, &mut c, &mut g, 50 * MS, 9., 7.);
    q.pending.push(key(51, 3, "Q"));
    turn_frame(&mut q, &mut c, &mut g, 65 * MS, 6., 8.);
    q.pending.push(key(66, 3, "E"));
    turn_frame(&mut q, &mut c, &mut g, 67 * MS, 6., 7.6);
}

#[test]
fn turn_press_at_render_deadline_never_predicts_a_future_tick() {
    for split in [false, true] {
        let (mut c, mut g) = preview();
        c.run("bind q +left;cl_yawspeed 200");
        let mut q = Input::new(0);
        if split {
            turn_frame(&mut q, &mut c, &mut g, 15 * MS, 0., 0.);
        }
        q.pending.push(Event::sample(20 * MS - 1, 2, "Q"));
        turn_frame(&mut q, &mut c, &mut g, 20 * MS, 0., 0.);
        turn_frame(&mut q, &mut c, &mut g, 35 * MS, 3., 1.);
    }
}

#[test]
fn long_stall_keeps_recent_input_and_caps_catch_up() {
    let (mut c, mut g) = preview();
    let mut q = Input::new(1);
    q.pending.push(sample(15, 2, "W", 0., 0.));
    q.pending.push(sample(990, 3, "W", 0., 0.));
    let f = q.frame(1000 * MS, &mut c, &mut g, true, |g, c| {
        g.tick(c);
        assert_eq!(g.cmd.forward, 450.);
        true
    });
    assert_eq!(f.ticks, 16);
    assert_eq!(f.left, Duration::from_millis(10));
    assert!(!c.down("+forward"));
    // Clock regressions and stale releases may not create or discard time.
    q.pending.push(sample(500, 3, "W", 0., 0.));
    let f = q.frame(1, &mut c, &mut g, false, |_, _| panic!());
    assert_eq!(f.left, Duration::from_millis(10));
}

#[test]
fn clipped_hitch_can_owe_84_ticks_before_the_release_at_its_deadline() {
    let (mut c, mut g) = preview();
    let mut q = Input::new(0);
    // 10 ms carried in + 250 ms at 5x = 84 ticks, not 83.
    q.frame(10 * MS, &mut c, &mut g, false, |_, _| panic!());
    c.run("host_timescale 5");
    q.pending.push(sample(15, 2, "W", 0., 0.));
    q.pending.push(sample(1000, 3, "W", 0., 0.));
    let f = q.frame(1000 * MS, &mut c, &mut g, false, |_, c| {
        assert!(c.down("+forward"));
        true
    });
    assert_eq!(f.cut, Duration::from_millis(740));
    assert_eq!(f.ticks, 84);
    assert!(f.left.is_zero());
    assert!(!c.down("+forward"));
}

#[test]
fn time_scale_changes_only_future_ticks_and_quit_stops_commands() {
    let (mut c, mut g) = preview();
    c.run("bind w host_timescale 2");
    let mut q = Input::new(0);
    q.pending.push(sample(30, 2, "W", 0., 0.));
    q.pending.push(sample(60, 1, "", 0., 0.));
    let f = q.frame(120 * MS, &mut c, &mut g, false, |g, c| {
        g.tick(c);
        true
    });
    assert!(g.quit);
    assert_eq!(f.ticks, 6);
}

fn pad(ms: u64, kind: i32, key: i32, raw: i16) -> Event {
    let mut e = sample(ms, kind, "", raw as f32, 0.);
    e.key = key;
    e
}

#[test]
fn trial_short_taps_are_sampled_once_per_interval() {
    let events = || {
        [
            sample(1, 2, "Space", 0., 0.),
            sample(6, 3, "Space", 0., 0.),
            sample(9, 2, "Ctrl", 0., 0.),
            sample(10, 3, "Ctrl", 0., 0.),
            sample(15, 2, "Shift", 0., 0.),
            sample(29, 3, "Shift", 0., 0.),
            pad(30, 12, 0, 0), // exactly at the deadline: belongs to tick 3
            pad(31, 13, 0, 0),
            sample(61, 2, "Space", 0., 0.),
            sample(70, 3, "Space", 0., 0.),
            pad(71, 9, 0, 0), // cancel before sampling
            pad(76, 10, 0, 0),
        ]
    };
    for fps in [30, 60, 144, 240] {
        for hitch in [true, false] {
            let ticks = timeline(fps, hitch, events());
            let tap = i32::from(wosnext::SURF_TRIAL);
            assert_eq!((ticks[0].jump, ticks[0].duck), (tap, tap));
            assert_eq!((ticks[1].jump, ticks[1].duck), (0, 0));
            assert_eq!((ticks[0].walk, ticks[1].walk, ticks[2].walk), (0, tap, 0));
            // A controller sends over the air: even the shortest press counts.
            assert_eq!(ticks[2].jump, 1);
            assert!(ticks[3..].iter().all(|t| t.jump == 0 && t.duck == 0));
        }
    }
}

#[cfg(surf_trial)]
#[test]
fn trial_taps_survive_remapping_but_not_capture_or_restart() {
    let (mut c, mut g) = preview();
    c.run("bind z +speed;bind x +jump");
    c.event(&sample(1, 2, "Z", 0., 0.));
    c.run("bind z +duck");
    c.event(&sample(2, 3, "Z", 0., 0.));
    assert!(!c.down("+speed"));
    g.tick(&mut c);
    assert_eq!((g.cmd.walk, g.cmd.duck), (1, 0));
    g.tick(&mut c);
    assert_eq!(g.cmd.walk, 0);
    for interrupted in [false, true] {
        c.event(&sample(32, 2, "X", 0., 0.));
        c.event(&sample(33, 3, "X", 0., 0.));
        for _ in 0..3 {
            assert!(!c.down("+jump")); // HUD reads should not consume the tap
        }
        if interrupted {
            c.release();
        }
        g.tick(&mut c);
        assert_eq!(g.cmd.jump, i32::from(!interrupted));
    }
    c.event(&sample(45, 2, "X", 0., 0.));
    c.event(&sample(59, 3, "X", 0., 0.));
    c.run("restart");
    g.actions(&mut c);
    g.tick(&mut c);
    assert_eq!(g.cmd.jump, 0);
}

#[cfg(surf_trial)]
#[test]
fn trial_key_up_while_unfocused_allows_a_fresh_press() {
    let (mut c, mut g) = preview();
    let mut q = Input::new(0);
    q.pending.extend([
        sample(1, 2, "W", 0., 0.),
        pad(2, 9, 0, 0),
        sample(3, 3, "W", 0., 0.),
        pad(4, 10, 0, 0),
    ]);
    q.frame(5 * MS, &mut c, &mut g, false, |_, _| unreachable!());
    assert!(q.presses.fresh(&sample(6, 2, "W", 0., 0.)));
}

#[cfg(surf_trial)]
#[test]
fn trial_focus_loss_blocks_new_presses_and_mouse_look_until_regain() {
    let ticks = timeline(
        30,
        true,
        [
            pad(1, 9, 0, 0),
            sample(2, 2, "W", 0., 0.),
            sample(3, 2, "Space", 0., 0.),
            sample(4, 5, "", 32., 12.),
            sample(6, 8, "", 0., 1.),
            pad(16, 10, 0, 0),
            sample(31, 3, "W", 0., 0.),
            sample(32, 2, "W", 0., 0.),
        ],
    );
    for t in &ticks[..2] {
        assert_eq!((t.forward, t.jump, t.yaw, t.pitch), (0., 0, 0., 0.));
    }
    assert_eq!(ticks[2].forward, 450.);
}

#[test]
fn gamepad_radial_movement_and_buttons_mix_with_keyboard() {
    let ticks = timeline(
        60,
        true,
        [
            pad(1, 11, 0, 3000),
            pad(1, 11, 1, -3000),
            pad(15, 11, 1, -4200), // both axes inside 15%, but radius outside
            pad(15, 12, 0, 0),
            pad(30, 11, 0, i16::MAX),
            pad(30, 11, 1, i16::MIN),
            pad(30, 12, 1, 0),
            pad(45, 13, 0, 0),
            sample(45, 2, "W", 0., 0.),
            sample(45, 2, "D", 0., 0.),
            sample(60, 2, "Space", 0., 0.),
            pad(60, 14, 0, 0),
            sample(75, 3, "W", 0., 0.),
            sample(75, 3, "D", 0., 0.),
            sample(75, 3, "Space", 0., 0.),
        ],
    );
    assert_eq!((ticks[0].forward, ticks[0].side), (0., 0.));
    assert!(ticks[1].forward > ticks[1].side && ticks[1].side > 0. && ticks[1].forward < 10.);
    assert_eq!((ticks[1].jump, ticks[1].duck), (1, 0));
    assert!((ticks[2].forward.hypot(ticks[2].side) - 450.).abs() < 0.001);
    assert_eq!((ticks[2].jump, ticks[2].duck), (1, 1));
    assert_eq!((ticks[3].jump, ticks[3].duck), (0, 1));
    for t in &ticks[3..=4] {
        assert_eq!((t.forward, t.side), (450., 450.));
    }
    assert_eq!((ticks[4].jump, ticks[4].duck), (1, 0));
    assert_eq!(
        (ticks[5].forward, ticks[5].side, ticks[5].jump),
        (0., 0., 0)
    );
}

#[test]
fn gamepad_look_is_tick_rate_not_render_rate() {
    let events = || {
        [
            pad(15, 11, 2, i16::MAX),
            sample(31, 5, "", 100., 0.),
            pad(60, 11, 2, 0),
            pad(60, 11, 3, i16::MAX),
            pad(90, 14, 0, 0),
        ]
    };
    let ticks = timeline(1000, false, events());
    assert_eq!(ticks[0].yaw, 0.);
    assert!((ticks[1].yaw + 3.).abs() < 0.001);
    assert!((ticks[3].yaw + 10.1).abs() < 0.001);
    assert!((ticks[5].pitch - 3.6).abs() < 0.001);
    assert_eq!(ticks[6].pitch, ticks[5].pitch);
    for fps in [30, 60, 144, 240] {
        assert_eq!(timeline(fps, false, events()), ticks);
        assert_eq!(timeline(fps, true, events()), ticks);
    }
}

#[test]
fn gamepad_capture_and_focus_loss_require_fresh_input() {
    for (loss, regain) in [(9, 10), (2, 2)] {
        let ticks = timeline(
            30,
            true,
            [
                pad(1, 11, 0, i16::MAX),
                pad(1, 11, 2, i16::MIN),
                pad(1, 12, 0, 0),
                pad(16, loss, 53, 0), // scancode 53 toggles the console
                pad(20, 12, 7, 0),
                pad(25, 11, 0, 29000),
                pad(35, regain, 53, 0),
                pad(40, 11, 0, 30000), // held stick jitters after regain
                pad(50, 11, 0, 0),
                pad(51, 11, 0, i16::MIN),
                pad(51, 13, 0, 0),
                pad(52, 12, 0, 0),
            ],
        );
        assert_eq!((ticks[0].side, ticks[0].jump), (450., 1));
        for t in &ticks[1..=2] {
            assert_eq!((t.side, t.jump, t.walk), (0., 0, 0));
            assert_eq!(t.yaw, ticks[0].yaw);
        }
        assert_eq!((ticks[3].side, ticks[3].jump, ticks[3].duck), (-450., 1, 0));
    }
}

#[test]
fn gamepad_loading_captures_sticks_until_neutral() {
    let mut p = Gamepad::default();
    p.event(&pad(1, 11, 0, i16::MAX), false);
    p.release();
    p.loading_event(&pad(2, 11, 0, 30000));
    p.loading_event(&pad(3, 11, 2, 30000)); // first deflected during loading
    for axis in [0, 2] {
        p.event(&pad(5, 11, axis, 29999), false);
    }
    let s = Settings::read(&Console::new("", false));
    let walk = |p: &mut Gamepad| {
        let still = crate::play::Player {
            grounded: 1,
            ..Default::default()
        };
        p.movement(&s, &still, &still, 12., false)
    };
    assert_eq!(walk(&mut p), [0.; 2]);
    assert_eq!(p.look(&s, 1.), [0.; 2]);
    p.event(&pad(6, 11, 0, 0), false);
    p.event(&pad(7, 11, 0, i16::MIN), false);
    assert_eq!(walk(&mut p), [-1., 0.]);
}

#[test]
fn gamepad_loading_tracks_focus_loss_and_regain() {
    for regain_during_load in [false, true] {
        let mut p = Gamepad::default();
        p.release();
        p.loading_event(&pad(1, 9, 0, 0));
        if regain_during_load {
            p.loading_event(&pad(2, 10, 0, 0));
        }
        assert_eq!(p.unfocused, !regain_during_load);
    }
}

#[test]
fn the_picture_turns_evenly_between_the_ticks_of_the_stick() {
    for fps in [60, 144, 240] {
        let (mut c, mut g) = preview();
        let mut q = Input::new(0);
        let mut events = vec![pad(0, 11, 2, i16::MAX), pad(0, 11, 3, 16000)].into_iter();
        let mut last: Option<[f32; 2]> = None;
        for i in 1..=fps {
            q.poll(|| events.next());
            q.frame(i * 1_000_000_000 / fps, &mut c, &mut g, false, |g, c| {
                g.tick(c);
                true
            });
            let v = g.view(&c, g.render_alpha, 0.);
            let now = [v.yaw, v.pitch];
            // The first two ticks are the start of the movement.
            if let Some(last) = last.replace(now).filter(|_| i * 1000 / fps > 40)
                && now[1] < 88.
            {
                // A diagonal push shares its speed between the two.
                let [yaw, pitch] = g.gamepad.look(&Settings::read(&c), 1.);
                let turned = (last[0] - now[0]).rem_euclid(360.) * fps as f32;
                let tilted = (now[1] - last[1]) * fps as f32;
                assert!((turned + yaw).abs() < 0.5, "{fps} fps: {turned} deg/s");
                assert!((tilted - pitch).abs() < 0.5, "{fps} fps: {tilted} deg/s");
            }
        }
    }
}

#[test]
fn a_stick_held_when_the_tick_is_held_back_does_not_shake_the_view() {
    let (mut c, mut g) = preview();
    let mut q = Input::new(0);
    let mut events = vec![pad(0, 11, 2, i16::MAX)].into_iter();
    q.poll(|| events.next());
    q.frame(40 * MS, &mut c, &mut g, false, |g, c| {
        g.tick(c);
        true
    });
    q.frame(46 * MS, &mut c, &mut g, false, |_, _| true);
    let yaw = g.render_yaw(&c, 0.);
    assert_eq!(yaw, g.render_yaw(&c, 1.));
}

#[test]
fn controller_buttons_reach_their_binds_and_triggers_are_buttons() {
    let ticks = timeline(
        60,
        true,
        [
            pad(1, 12, 0, 0),
            pad(16, 13, 0, 0),
            pad(16, 11, 5, 20000),
            pad(31, 11, 5, 19000),
            pad(46, 11, 5, 0),
            pad(46, 12, 1, 0),
            pad(61, 13, 1, 0),
            pad(61, 12, 9, 0), // turn left
            pad(76, 13, 9, 0),
        ],
    );
    let jumps: Vec<_> = ticks.iter().take(5).map(|t| t.jump).collect();
    assert_eq!(jumps, [1, 1, 1, 0, 0]);
    assert_eq!((ticks[2].duck, ticks[3].duck, ticks[4].duck), (0, 1, 0));
    assert!((ticks[4].yaw - 120. * 0.015).abs() < 0.001);
    assert_eq!(ticks[5].yaw, ticks[4].yaw);
}

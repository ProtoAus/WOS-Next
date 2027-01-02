// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

const FALL: f32 = 12.; // 800 units/s² in one tick

fn settings() -> Settings {
    Settings::read(&Console::new("", false))
}
/// A push of this length, so many degrees to the right of straight back.
fn push(far: f32, degrees: f32) -> [f32; 2] {
    let (s, c) = degrees.to_radians().sin_cos();
    [far * s, far * c]
}
fn axis(key: i32, value: f32) -> Event {
    let mut e = Event::sample(0, 11, "");
    e.key = key;
    e.dx = (value * 32767.).round();
    e
}
fn flying() -> (Player, Player) {
    let before = Player {
        vel: [800., 0., -200.],
        ..Default::default()
    };
    let mut now = before;
    now.vel[2] -= FALL;
    (now, before)
}
fn stick(p: &mut Gamepad, [x, y]: [f32; 2]) {
    p.event(&axis(0, x), false);
    p.event(&axis(1, y), false);
}

#[test]
fn a_crooked_push_in_the_air_is_a_whole_strafe_without_forward() {
    let s = settings();
    let (now, before) = flying();
    let mut p = Gamepad::default();
    for _ in 0..8 {
        p.movement(&s, &now, &before, FALL, false);
    }
    // From nearly straight up to far below the middle of the side.
    for degrees in (25..=160).step_by(5) {
        for side in [1., -1.] {
            stick(&mut p, push(1., degrees as f32 * side));
            for _ in 0..3 {
                let got = p.movement(&s, &now, &before, FALL, false);
                assert_eq!(got, [side, 0.], "{degrees} degrees");
            }
        }
    }
    stick(&mut p, [0., -1.]);
    assert_eq!(p.movement(&s, &now, &before, FALL, false), [0.; 2]);
}

#[test]
fn only_the_bottom_middle_brakes_and_rolling_through_it_does_not() {
    let s = settings();
    let mut air = Air::default();
    assert_eq!(air.tick(push(1., 8.), &s), [0., 1.]);
    assert_eq!(air.tick(push(1., 24.), &s), [0., 1.], "edge flickers");
    assert_eq!(air.tick(push(1., 40.), &s), [1., 0.]);
    // Too soft to be meant.
    let mut air = Air::default();
    assert_eq!(air.tick(push(0.3, 0.), &s), [0.; 2]);
    // One side to the other along the bottom, as fast as thumbs do it.
    let mut air = Air::default();
    for degrees in [60., 30., 10., -10., -30., -60.] {
        assert_eq!(air.tick(push(1., degrees), &s)[1], 0., "{degrees}");
    }
    // Staying there is meant.
    let mut air = Air::default();
    air.tick(push(1., 60.), &s);
    let braked = (0..10).position(|_| air.tick(push(1., 5.), &s) == [0., 1.]);
    assert_eq!(braked, Some(Air::ROLL as usize));
    // And nobody has to have a brake.
    let never = Settings { brake: 0., ..s };
    assert_eq!(Air::default().tick(push(1., 0.), &never), [0.; 2]);
}

#[test]
fn a_strafe_lets_go_late_and_changes_sides_at_once() {
    let s = settings();
    let mut air = Air::default();
    assert_eq!(air.tick([0.28, 0.], &s)[0], 0.);
    assert_eq!(air.tick([0.32, 0.], &s)[0], 1.);
    assert_eq!(air.tick([0.2, 0.], &s)[0], 1.);
    assert_eq!(air.tick([-0.32, 0.], &s)[0], -1.);
    assert_eq!(air.tick([0.2, 0.], &s)[0], 0.);
}

#[test]
fn the_ground_is_analog_and_a_bhop_never_touches_it() {
    let ground = Player {
        grounded: 1,
        vel: [250., 0., 0.],
        ..Default::default()
    };
    let mut f = Flight::default();
    for _ in 0..20 {
        assert!(!f.tick(&ground, &ground, FALL));
    }
    let up = Player {
        grounded: 0,
        vel: [250., 0., 290.],
        ..ground
    };
    assert!(f.tick(&up, &ground, FALL), "a jump counts at once");
    for _ in 0..Flight::LANDED - 1 {
        assert!(f.tick(&ground, &up, FALL), "landing of a bhop");
    }
    assert!(!f.tick(&ground, &ground, FALL));
    // A step down is over before it counts.
    let mut drop = Player {
        vel: [250., 0., -12.],
        grounded: 0,
        ..ground
    };
    let mut before = ground;
    for _ in 0..Flight::LEFT - 1 {
        assert!(!f.tick(&drop, &before, FALL));
        before = drop;
        drop.vel[2] -= FALL;
    }
    assert!(f.tick(&drop, &before, FALL));
}

#[test]
fn ladders_and_water_keep_the_whole_stick_and_ramps_never_do() {
    let hanging = Player {
        vel: [0., 0., 150.],
        ..Default::default()
    };
    let mut f = Flight {
        flying: true,
        ..Default::default()
    };
    let got: Vec<_> = (0..6).map(|_| f.tick(&hanging, &hanging, FALL)).collect();
    assert_eq!(got.iter().filter(|&&on| on).count(), 2);
    assert!(!got[5]);
    // Jumping off it is flying again.
    let mut now = hanging;
    let mut ticks = 0;
    loop {
        let before = now;
        now.vel[2] -= FALL;
        ticks += 1;
        if f.tick(&now, &before, FALL) {
            break;
        }
        assert!(ticks < 6);
    }
    // A slow ramp holds a surfer against gravity just like a ladder.
    let ramp = Player {
        vel: [200., 0., -50.],
        boarding: 1,
        ..Default::default()
    };
    for _ in 0..20 {
        assert!(f.tick(&ramp, &ramp, FALL));
    }
}

#[test]
fn forward_still_climbs_an_edge_from_a_standstill() {
    let s = settings();
    let mut p = Gamepad::default();
    p.flight.flying = true;
    stick(&mut p, [0.1, -1.]);
    let (mut now, mut before) = flying();
    for q in [&mut now, &mut before] {
        q.vel[0] = 20.;
    }
    assert_eq!(p.movement(&s, &now, &before, FALL, false), [0., -1.]);
}

#[test]
fn looking_is_fine_near_the_middle_and_whole_at_the_edge() {
    let s = settings();
    let mut p = Gamepad::default();
    let mut at = |x: f32, y: f32| {
        p.event(&axis(2, x), false);
        p.event(&axis(3, y), false);
        p.look(&s, 1.)
    };
    assert_eq!(at(0.1, 0.), [0.; 2]);
    assert_eq!(at(1., 0.), [-200., 0.]);
    assert_eq!(at(0., 1.), [0., 120.]);
    let half = -at(0.54, 0.)[0];
    assert!((50. ..80.).contains(&half), "{half}");
    // A worn stick that stops at 97% still turns at full speed.
    assert_eq!(at(0.97, 0.), [-200., 0.]);
}

#[test]
fn a_trigger_is_one_press_however_it_trembles() {
    let mut p = Gamepad::default();
    let mut out = vec![];
    for v in [0.1, 0.34, 0.36, 0.34, 0.3, 0.36, 0.9, 0.3, 0.2, 0.3, 0.4] {
        out.extend(p.trigger(&axis(5, v), 0.35));
    }
    assert_eq!(out, [(12, 33), (13, 33), (12, 33)]);
    assert_eq!(p.trigger(&axis(3, 1.), 0.35), None);
}

#[test]
fn a_camera_listens_to_a_stick_that_the_game_ignores() {
    let s = settings();
    let mut p = Gamepad::default();
    p.event(&axis(2, 1.), true);
    assert_eq!(p.look(&s, 1.), [0.; 2]);
    assert_eq!(p.camera(&s, 1.), [-200., 0.]);
}

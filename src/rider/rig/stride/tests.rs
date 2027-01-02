// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn step(state: &mut Stride, t: f32, feet: V, yaw: f32) -> Pose {
    let mut p = animate([0.; 3], t, 0., 0., false);
    state.step(&mut p, feet, yaw, true, t, false);
    let world = Joint::new(turn(Z, yaw.to_radians()), feet);
    p.map(|j| world.concat(j))
}

fn angle(j: Joint) -> f32 {
    let [x, y, _] = j.rotate(X);
    y.atan2(x).to_degrees()
}

#[test]
fn glance_twists_above_the_belt_then_pivots_one_boot_at_a_time() {
    for side in [-1., 1.] {
        let mut state = Stride::default();
        let mut tick = |t, yaw| step(&mut state, t, [0.; 3], yaw * side);
        let start = tick(0., 359.);
        let glance = tick(0.1, 50.);
        for i in [3, 6] {
            let d = sub(glance[i].pos(), start[i].pos());
            assert!(dot(d, d) < 0.0001);
        }
        assert!((angle(glance[0]) + side).abs() < 0.01);
        assert!((17.0..25.).contains(&(angle(glance[7]) * side)));
        assert!((angle(glance[10]) - side * 50.).abs() < 2.);
        let (lead, follow) = if side > 0. { (3, 6) } else { (6, 3) };
        let a = tick(0.19, 61.);
        assert!(a[lead].p[2] > 7. && (a[follow].p[2] - 4.).abs() < 0.001);
        assert!((angle(a[follow]) + side).abs() < 0.01);
        tick(0.28, 65.);
        let b = tick(0.37, 72.);
        assert!(b[follow].p[2] > 7. && (b[lead].p[2] - 4.).abs() < 0.001);
        let done = tick(0.47, 72.);
        assert!((angle(done[lead]) - angle(b[lead])).abs() < 0.01);
        assert!((angle(done[lead]) - angle(done[follow])).abs() < 0.01);
    }
}

#[test]
fn diagonal_travel_opens_the_belt_and_anchors_a_supporting_sole() {
    for (dir, heading) in [
        ([1., 1., 0.], 35.),
        ([-1., 1., 0.], -35.),
        ([0., -1., 0.], -17.),
        ([-1., 0., 0.], 0.),
    ] {
        let mut stride = Stride::default();
        let mut prev = step(&mut stride, 0., [0.; 3], 0.);
        let mut planted = [0; 2];
        for i in 1..=240 {
            let t = i as f32 / 120.;
            let p = step(&mut stride, t, scale(dir, 92. * t), 0.);
            if i > 120 {
                assert!((angle(p[0]) - heading).abs() < 0.2);
                assert!(angle(p[10]).abs() < 2.);
                for (j, boot) in [3, 6].into_iter().enumerate() {
                    if p[boot].p[2] < 4.001 && prev[boot].p[2] < 4.001 {
                        let d = sub(p[boot].pos(), prev[boot].pos());
                        assert!(dot(d, d) < 0.0005, "{dir:?} {i} slid {d:?}");
                        planted[j] += 1;
                    }
                }
            }
            prev = p;
        }
        assert!(planted.into_iter().all(|n| n > 10));
    }
}

#[test]
fn distance_clock_at_multiple_refresh_rates_and_cuts() {
    for fps in [30, 60, 144, 240] {
        let mut stride = Stride::default();
        for i in 0..=fps {
            let t = i as f32 / fps as f32;
            step(&mut stride, t, [260. * t, 0., 0.], 0.);
        }
        let at = stride.phase;
        for i in 1..=fps {
            let t = 1. + i as f32 / fps as f32;
            step(&mut stride, t, [260. * t, 0., 0.], 0.);
        }
        assert!(((stride.phase - at).rem_euclid(1.) - 0.5).abs() < 0.001);
        let at = stride.phase;
        step(&mut stride, 2.1, [520., 0., 0.], 0.);
        assert_eq!(stride.phase, at);
        let cut = step(&mut stride, 2.2, [0.; 3], -91.);
        assert_eq!(stride.phase, 0.);
        assert!((angle(cut[3]) + 91.).abs() < 0.01);
    }
}

/// Steps through `speeds` (units a second, each for a moment) with a look
/// that turns `spin` degrees a second and a way of going `way` off it.
fn ride(
    fps: f32,
    speeds: &[(f32, f32)],
    way: f32,
    spin: f32,
    low: bool,
    mut see: impl FnMut(f32, f32, &Stride, &Pose, f32),
) {
    let mut state = Stride::default();
    let (mut t, mut feet) = (0., [0.; 3]);
    let (s, c) = way.to_radians().sin_cos();
    for &(speed, seconds) in speeds {
        for _ in 0..(seconds * fps) as usize {
            let stance = if low { 9. } else { 0. };
            let mut p = animate([stance, stance, 0.], t, 0., 0., false);
            let yaw = spin * t;
            state.step(&mut p, feet, yaw, true, t, false);
            see(t, speed, &state, &p, yaw);
            t += 1. / fps;
            feet = add(feet, scale([c, s, 0.], speed / fps));
        }
    }
}

#[test]
fn a_booster_makes_them_slide_side_on_and_they_run_again_after_it() {
    for fps in [30., 60., 144., 240.] {
        for way in [0., 40., 90., 150., 180., -40., -90., -150.] {
            for low in [false, true] {
                let walk = if low { 90. } else { 250. };
                let speeds = [(walk, 0.6), (2000., 0.8), (350., 0.3), (walk, 0.8)];
                let mut last: Option<Pose> = None;
                let mut down = false;
                ride(fps, &speeds, way, 0., low, |t, _, state, p, _| {
                    let slide = state.slide();
                    assert!(slide == 0. || t > 0.55, "no slide at a run");
                    down |= slide == 1.;
                    if slide == 1. {
                        // One boot ahead of the other, along the way they go.
                        let (s, c) = way.to_radians().sin_cos();
                        let [front, back] = [[3, 6], [6, 3]][state.front()].map(|i: usize| {
                            let [x, y, z] = p[i].pos();
                            assert!((3.9..8.).contains(&z), "on the floor: {z}");
                            x * c + y * s
                        });
                        assert!(front > back + 9. && front > 9., "{way}: {front} {back}");
                        assert!(p[0].p[2] < if low { 14. } else { 25. });
                        assert!(angle(p[10]).abs() < 2., "eyes where they look");
                    }
                    for leg in [1, 4] {
                        for i in [leg, leg + 1] {
                            let d = sub(p[i + 1].pos(), p[i].pos());
                            assert!((dot(d, d).sqrt() - 13.5).abs() < 0.02, "{way} {t} {d:?}");
                        }
                    }
                    for (i, j) in p.iter().enumerate() {
                        // A wrist has a glove of 5 units below it.
                        let least = match i {
                            13 | 16 => 4.5,
                            _ if slide > 0. => 2.5,
                            _ => 1.5,
                        };
                        assert!(j.p[2] > least, "{way} {low} {t}: {i} under the floor {j:?}");
                    }
                    // No joint jumps. Running boots are quick by themselves.
                    if let Some(old) = last
                        && fps >= 144.
                        && slide > 0.05
                    {
                        for i in 0..17 {
                            let d = sub(p[i].pos(), old[i].pos());
                            let most = if i < 7 { 640. } else { 480. } / fps;
                            assert!(dot(d, d).sqrt() < most, "{way} {low} {t} joint {i} {d:?}");
                        }
                    }
                    last = Some(*p);
                });
                assert!(down);
            }
        }
    }
}

#[test]
fn a_slider_may_look_all_the_way_round() {
    for spin in [-270., 270.] {
        for low in [false, true] {
            let mut last: Option<Pose> = None;
            ride(
                144.,
                &[(1500., 2.8)],
                0.,
                spin,
                low,
                |t, _, state, p, yaw| {
                    let world = Joint::new(turn(Z, yaw.to_radians()), [0.; 3]);
                    let p = p.map(|j| world.concat(j));
                    if t > 0.3 {
                        assert_eq!(state.slide(), 1.);
                        let hips = (angle(p[0]) - yaw + 180.).rem_euclid(360.) - 180.;
                        assert!(hips.abs() < 92., "{t} {hips}");
                        for i in 0..7 {
                            let d = sub(p[i].pos(), last.unwrap()[i].pos());
                            assert!(dot(d, d).sqrt() < 3.4, "{spin} {low} {t} joint {i} {d:?}");
                        }
                        // Never with crossed legs, whatever they do.
                        let side = dot(sub(p[1].pos(), p[4].pos()), sub(p[3].pos(), p[6].pos()));
                        assert!(side > -40., "{spin} {low} {t} {side}");
                    }
                    last = Some(p);
                },
            );
        }
    }
}

#[test]
fn a_moment_on_the_floor_between_two_jumps_is_no_slide() {
    let mut state = Stride::default();
    for i in 0..240 {
        let t = i as f32 / 120.;
        let mut p = animate([0.; 3], t, 0., 0., false);
        // Down for 15 ms of every 700.
        state.step(&mut p, [900. * t, 0., 0.], 0., i % 84 < 2, t, false);
        assert!(state.slide() < 0.03, "{i} {}", state.slide());
    }
}

#[test]
fn fast_legs_step_on_instead_of_trailing_behind() {
    // Just under a slide: longer and quicker steps, and no boot is dragged.
    ride(144., &[(400., 2.)], 0., 0., false, |t, _, state, p, _| {
        assert_eq!(state.slide(), 0.);
        if t > 0.8 {
            let [a, b] = [3, 6].map(|i| p[i].p[0]);
            assert!(a.max(b) > -6., "{t}: both boots behind, {a} {b}");
        }
    });
}

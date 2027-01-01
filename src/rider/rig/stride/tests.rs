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

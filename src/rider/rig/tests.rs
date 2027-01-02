// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn close(a: V, b: V) {
    let d = sub(a, b);
    assert!(dot(d, d) < 1e-7, "{a:?} != {b:?}");
}

#[test]
fn sample_uses_absolute_shader_palette_and_short_arc() {
    let rest = sample([0., 7., 0.]);
    close(rest[10].pos(), [0., 0., 62.]);
    close(rest[3].pos(), [0., 5., 4.]);
    let squat = sample([9., 9., 0.]);
    let half = sample([0., 9., 0.5]);
    close(half[0].pos(), [-2.5, 0., 24.2]);
    close(
        half[7].rotate(Z),
        [11f32.to_radians().sin(), 0., 11f32.to_radians().cos()],
    );
    let antipodes = squat.map(|j| Joint::new(j.q.map(|x| -x), j.pos()));
    let v = [3., -7., 8.];
    for (j, s) in mix(&squat, &antipodes, 0.5).iter().zip(squat) {
        close(j.transform(v), s.transform(v));
        close(j.inverse().transform(j.transform(v)), v);
        close(
            j.concat(j.inverse()).transform(v),
            Joint::default().transform(v),
        );
    }
}

fn connected(p: &Pose, carry: bool) {
    for j in p {
        assert!(j.p.iter().all(|v| v.is_finite()) && j.p[3] == 0.);
        assert!((j.q.iter().map(|x| x * x).sum::<f32>() - 1.).abs() < 1e-5);
    }
    for (a, b, z) in [(0, 7, 4.), (7, 8, 10.), (8, 9, 9.), (9, 10, 7.)] {
        close(p[a].transform([0., 0., z]), p[b].pos());
    }
    for (leg, arm, side) in [(1, 11, 1.), (4, 14, -1.)] {
        close(p[leg].pos(), p[0].transform([0., 5. * side, -1.]));
        close(p[arm].pos(), p[7].transform([0., 11.4 * side, 13.]));
        for (root, length) in [(leg, 13.5), (arm, 11.)] {
            for i in root..root + 2 {
                close(p[i].transform([0., 0., -length]), p[i + 1].pos());
            }
        }
    }
    if carry {
        let g = grip(p);
        close(g.pos(), p[16].transform(PALM));
        close(g.transform([12., 0., 0.]), p[13].transform(PALM));
        assert!(g.rotate(X)[0] > 0.85);
        assert!(p[12].p[1] > p[15].p[1]);
    }
}

#[test]
fn walk_reversals_and_crouch_keep_links_and_grip() {
    for carry in [false, true] {
        let mut motion = stride::Stride::default();
        let mut feet = [0.; 3];
        let mut prev = None::<Pose>;
        for i in 0..480 {
            let t = i as f32 / 120.;
            let low = ((t - 1.) * 3.).clamp(0., 1.);
            let mut pose = animate([0., 9., low], t, 15., 0., carry);
            feet[0] += if i % 120 < 60 { 1.2 } else { -1.2 };
            feet[1] -= 0.9;
            motion.step(&mut pose, feet, 12. * t, true, t, carry);
            connected(&pose, carry);
            if let Some(a) = prev {
                for bone in [3, 6, 10, 13, 16] {
                    let d = sub(pose[bone].pos(), a[bone].pos());
                    assert!(dot(d, d) < 25., "{i}: bone {bone} popped {d:?}");
                }
            }
            prev = Some(pose);
        }
    }
}

#[test]
fn blend_keeps_links_and_two_handed_grip_across_stances() {
    for carry in [false, true] {
        for k in 0..35 {
            let a = animate([k as f32, k as f32, 0.], 0.7, 89., 1., carry);
            connected(&a, carry);
            for l in [0., 2., 7., 9., 18., 23., 34.] {
                let b = animate([l, l, 0.], 2.9, -89., -1., carry);
                for f in [0.1, 0.5, 0.9] {
                    connected(&blend(&a, &b, f), carry);
                }
            }
        }
    }
}

#[test]
fn gait_wraps_and_plants_the_baked_soles() {
    // Independent of the contact approximation: check the actual near mesh.
    let mut sole = Vec::new();
    for v in ASSET[16..16 + 2480 * 12].as_chunks::<12>().0 {
        if v[6] == 3 {
            let point = from_fn(|i| i16::from_le_bytes([v[2 * i], v[2 * i + 1]]) as f32 / 512.);
            if !sole.contains(&point) {
                sole.push(point);
            }
        }
    }
    for base in [1, 10, 16, 22, 28] {
        for i in 0..6 {
            let a = (base + i) as f32;
            let b = (base + (i + 1) % 6) as f32;
            let end = animate([a, b, 1.], 1., 0., 0., false);
            let start = animate([b, b, 0.], 1., 0., 0., false);
            for (j, k) in end.iter().zip(start) {
                close(j.pos(), k.pos());
            }
            for tick in 0..20 {
                let f = tick as f32 / 20.;
                let p = animate([a, b, f], 2. + f, 45., -0.6, true);
                connected(&p, true);
                let z = sole
                    .iter()
                    .flat_map(|&v| [p[3].transform(v)[2], p[6].transform(v)[2]])
                    .fold(f32::INFINITY, f32::min);
                assert!(z >= -0.001 && (base == 1 || z < 0.001), "{a}:{f} z={z}");
            }
        }
    }
}

#[test]
fn elbows_stay_on_their_bend_plane_through_pitch_sweeps() {
    for key in [0., 2., 7., 9., 23.] {
        for bank in [-1., 1.] {
            let pose = |pitch| animate([key, key, 0.], 1., pitch, bank, true);
            let mut last = pose(-89.);
            for pitch in -88..=89 {
                let p = pose(pitch as f32);
                for i in [12, 15] {
                    let step = sub(p[i].pos(), last[i].pos());
                    assert!(dot(step, step) < 0.01, "{key} {bank} {pitch} arm {i}");
                }
                last = p;
            }
        }
    }
}

#[test]
fn look_and_bank_follow_model_axes_without_moving_planted_feet() {
    let a = animate([0.; 3], 0., -89., -1., true);
    let b = animate([0.; 3], 0., 89., 1., true);
    assert!(a[10].rotate(X)[2] > 0.5 && b[10].rotate(X)[2] < -0.5);
    assert!(grip(&a).rotate(X)[2] > 0.4 && grip(&b).rotate(X)[2] < -0.4);
    assert!(a[10].p[1] < 0. && b[10].p[1] > 0.);
    for i in [3, 6] {
        close(a[i].pos(), b[i].pos());
    }
}

/// Dizzy: down on the floor and up again, legs whole and nothing under it.
#[test]
#[cfg(feature = "rooms")]
fn sitting_down_keeps_the_legs_whole_and_over_the_floor() {
    let long = |a: V, b: V| dot(sub(a, b), sub(a, b)).sqrt();
    for start in [[0., 7., 0.], [9., 9., 0.]] {
        let mut last: Option<Pose> = None;
        for i in 0..=60 {
            let mut p = sample(start);
            sit(&mut p, i as f32 / 60., 2.3 + i as f32 * 0.008);
            for leg in [1, 4] {
                let [hip, knee, foot] = [0, 1, 2].map(|j| p[leg + j].pos());
                assert!((long(hip, knee) - 13.5).abs() < 0.05, "{i} {leg}");
                assert!((long(knee, foot) - 13.5).abs() < 0.05, "{i} {leg}");
                assert!(knee[2] > 1.5 && foot[2] > 1.5, "{i}: {knee:?} {foot:?}");
            }
            if let Some(last) = last {
                // A quarter of a second all the way: no joint may leap.
                for j in 0..17 {
                    assert!(long(last[j].pos(), p[j].pos()) < 3., "{i} joint {j}");
                }
            }
            last = Some(p);
        }
        let p = last.unwrap();
        close(p[0].pos(), [-2., 0., 6.]);
        // Cross-legged: each foot in front of the other leg's hip.
        assert!(p[3].pos()[1] < 0. && p[6].pos()[1] > 0. && p[10].pos()[2] < 44.);
    }
}

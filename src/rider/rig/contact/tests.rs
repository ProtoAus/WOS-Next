// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn close(a: V, b: V) {
    let d = sub(a, b);
    assert!(dot(d, d) < 1e-7, "{a:?} != {b:?}");
}

fn check(p: &Pose, carry: bool) {
    for j in p {
        assert!(j.p.iter().all(|x| x.is_finite()) && j.p[3] == 0.);
        assert!((j.q.iter().map(|x| x * x).sum::<f32>() - 1.).abs() < 1e-5);
    }
    for (a, b, z) in [(0, 7, 4.), (7, 8, 10.), (8, 9, 9.), (9, 10, 7.)] {
        close(p[a].transform(scale(Z, z)), p[b].pos());
    }
    for (leg, arm, side) in [(1, 11, 1.), (4, 14, -1.)] {
        close(p[leg].pos(), p[0].transform([0., 5. * side, -1.]));
        close(p[arm].pos(), p[7].transform([0., 11.4 * side, 13.]));
        for (root, length) in [(leg, 13.5), (arm, 11.)] {
            for i in root..root + 2 {
                close(p[i].transform(scale(Z, -length)), p[i + 1].pos());
            }
        }
    }
    if carry {
        close(grip(p).transform(SUPPORT), p[13].transform(PALM));
    }
}

// Independent signed distance from the actual near boot, not a proxy box.
fn clearance(boot: Joint, plane: Plane) -> f32 {
    ASSET[16..16 + 2480 * 12]
        .as_chunks::<12>()
        .0
        .iter()
        .filter(|v| v[6] == 3)
        .map(|v| {
            let point = from_fn(|i| i16::from_le_bytes([v[2 * i], v[2 * i + 1]]) as f32 / 512.);
            dot(sub(boot.transform(point), plane.point), plane.normal)
        })
        .fold(f32::INFINITY, f32::min)
}

const FLAT: Plane = Plane {
    point: [0.; 3],
    normal: Z,
};

#[test]
fn flat_is_exact_and_walk_keeps_its_stride_and_clearance_on_steps() {
    let steps = [
        Plane {
            point: [0., 5., 3.],
            normal: [0.28, 0., 0.96],
        },
        Plane {
            point: [0., -5., -2.],
            normal: [0., -0.6, 0.8],
        },
    ];
    for k in [0., 1., 2., 3., 7., 9., 28., 29., 30., 31.] {
        let a = animate([k, k, 0.], 0.4, -20., 0.5, true);
        let mut p = a;
        let mut c = Contact {
            feet: [Some(FLAT); 2],
            ground: 1.,
            carry: true,
            ..Contact::default()
        };
        apply(&mut p, &c);
        for (j, orig) in p.into_iter().zip(a) {
            assert_eq!((j.q, j.p), (orig.q, orig.p));
        }
        c.feet = steps.map(Some);
        apply(&mut p, &c);
        check(&p, true);
        for (i, plane) in [3, 6].into_iter().zip(steps) {
            close([p[i].p[0], p[i].p[1], 0.], [a[i].p[0], a[i].p[1], 0.]);
            let error = clearance(p[i], plane) - clearance(a[i], FLAT);
            assert!(error.abs() < 0.001, "{k} boot {i}: {error}");
        }
    }
}

#[test]
fn mirrored_ramps_bank_compress_and_set_both_soles_on_the_face() {
    for normal in [
        [0., 0.8, 0.6],
        [0., -0.8, 0.6],
        [0.96, 0., 0.28],
        [-0.48, 0.64, 0.6],
    ] {
        let plane = Plane {
            point: scale(normal, -12.),
            normal,
        };
        for carry in [false, true] {
            let mut p = animate([7., 34., 0.15], 0.2, 25., 0., carry);
            let before = p;
            apply(
                &mut p,
                &Contact {
                    feet: [Some(plane); 2],
                    ramp: 1.,
                    carry,
                    ..Contact::default()
                },
            );
            check(&p, carry);
            assert!(p[0].p[2] < before[0].p[2] - 2.);
            assert!(dot(sub(p[0].rotate(Z), Z), normal) > 0.15);
            for i in [3, 6] {
                close(p[i].rotate(Z), normal);
                let gap = clearance(p[i], plane);
                assert!(gap.abs() < 0.001, "{normal:?} boot {i}: {gap}");
            }
        }
    }
}

#[test]
fn launch_tuck_reach_and_landing_are_distinct_and_repeatable() {
    let rest = animate([0.; 3], 0., 0., 0., false);
    let flight = |vertical| {
        let mut p = rest;
        apply(
            &mut p,
            &Contact {
                air: 1.,
                vertical,
                side: 0.6,
                ..Contact::default()
            },
        );
        check(&p, false);
        p
    };
    let [launch, apex, descent] = [400., 0., -400.].map(flight);
    assert!(launch[6].p[0] < descent[6].p[0] - 6.);
    assert!(apex[6].p[2] > launch[6].p[2] + 3. && apex[3].p[2] > descent[3].p[2] + 6.);
    assert!(apex[13].p[1] - apex[16].p[1] > 50.);
    assert!(launch[7].rotate(Z)[0] > descent[7].rotate(Z)[0] + 0.3);
    let mut land = rest;
    apply(
        &mut land,
        &Contact {
            feet: [Some(FLAT); 2],
            ground: 1.,
            landing: 1.,
            ..Contact::default()
        },
    );
    check(&land, false);
    assert!(land[0].p[2] < rest[0].p[2] - 4.);
    close(land[3].pos(), rest[3].pos());
    for (j, k) in flight(0.).into_iter().zip(apex) {
        assert_eq!((j.q, j.p), (k.q, k.p));
    }
}

#[test]
fn blended_reach_is_finite_on_missing_invalid_and_unreachable_samples() {
    for k in 0..35 {
        let a = animate([k as f32, k as f32, 0.], 0.7, 89., 1., true);
        let b = animate([7., 34., 0.4], 1.1, -89., -1., true);
        for f in [0., 0.25, 0.5, 0.75, 1.] {
            let left = Some(Plane {
                point: [0., 0., -90.],
                normal: [1., 0., 0.15],
            });
            for right in [
                None,
                Some(Plane {
                    point: [0., 0., 80.],
                    normal: Z,
                }),
                Some(Plane {
                    normal: [f32::NAN; 3],
                    ..FLAT
                }),
            ] {
                let mut p = blend(&a, &b, f);
                apply(
                    &mut p,
                    &Contact {
                        feet: [left, right],
                        ramp: 1. - f,
                        air: f,
                        vertical: -500.,
                        side: -1.,
                        landing: 1. - f,
                        carry: true,
                        ..Contact::default()
                    },
                );
                check(&p, true);
            }
        }
    }
}

#[test]
fn rolling_toes_clear_the_plane_through_the_carve_crossfade() {
    let plane = Plane {
        normal: [0., 0.8, 0.6],
        ..FLAT
    };
    let a = animate([7., 34., 0.2], 0., 0., 0., false);
    let mut prev = a;
    for tick in 0..=100 {
        let ramp = tick as f32 / 100.;
        let mut p = a;
        apply(
            &mut p,
            &Contact {
                feet: [Some(plane); 2],
                ground: 1. - ramp,
                ramp,
                ..Contact::default()
            },
        );
        check(&p, false);
        for i in [3, 6] {
            let gap = clearance(p[i], plane);
            assert!(gap >= -0.001, "{ramp}: boot {i} clipped by {}", -gap);
        }
        if tick > 0 {
            for (j, k) in p.iter().zip(prev) {
                let step = sub(j.pos(), k.pos());
                assert!(dot(step, step) < 1., "{ramp}: {step:?}");
            }
        }
        prev = p;
    }
}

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

// Independent measurements on the actual near shells, not proxy boxes.
fn shell(bone: usize, joint: Joint) -> impl Iterator<Item = V> {
    ASSET[16..16 + 2480 * 12]
        .as_chunks::<12>()
        .0
        .iter()
        .filter(move |v| v[6] as usize == bone)
        .map(move |v| {
            let point = from_fn(|i| i16::from_le_bytes([v[2 * i], v[2 * i + 1]]) as f32 / 512.);
            joint.transform(point)
        })
}

fn clearance(boot: Joint, plane: Plane) -> f32 {
    shell(3, boot)
        .map(|v| dot(sub(v, plane.point), plane.normal))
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
fn ducked_carves_bank_compress_and_plant_both_soles() {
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

fn ramp(normal: V) -> Contact {
    let plane = Plane {
        normal,
        point: scale(normal, -12.),
    };
    Contact {
        feet: [Some(plane); 2],
        ramp: 1.,
        ..Default::default()
    }
}

#[test]
fn carve_locks_the_stride_and_mirrors_the_trailing_hand_and_heel() {
    let [left, right] = [1., -1.].map(|side| {
        let c = ramp([0., -0.8 * side, 0.6]);
        let mut rest = animate([0.; 3], 0., 0., 0., false);
        let scrape = apply(&mut rest, &c).unwrap();
        assert!(rest[7].rotate(Z)[1] * side > 0.35);
        assert!(scrape.boot[0] < -13. && scrape.hand.unwrap()[0] < -10.);
        for key in [1., 3., 6., 7., 8., 9., 18., 30., 34.] {
            let mut pose = animate([key, key, 0.], 1., 80., 1., false);
            apply(&mut pose, &c);
            check(&pose, false);
            for i in [0, 1, 2, 3, 4, 5, 6, 7, 11, 12, 13, 14, 15, 16] {
                close(pose[i].pos(), rest[i].pos());
            }
        }
        rest
    });
    for (i, j) in [0, 4, 5, 6, 1, 2, 3, 7, 8, 9, 10, 14, 15, 16, 11, 12, 13]
        .into_iter()
        .enumerate()
    {
        let [x, y, z] = left[i].pos();
        close([x, -y, z], right[j].pos());
    }
}

#[test]
fn standing_carve_extends_the_loaded_leg_and_keeps_the_hand_down() {
    let normal = |v: V| scale(v, 1. / dot(v, v).sqrt());
    for n in [
        [0., 0.8, 0.6],
        [0., -0.8, 0.6],
        normal([0.28, -0.94, 0.3]),
        normal([-0.18, 0.96, 0.25]),
    ] {
        let c = ramp(n);
        let plane = c.feet[0].unwrap();
        let mut low = animate([7., 34., 0.], 0., 0., 0., false);
        apply(&mut low, &c).unwrap();
        for carry in [false, true] {
            let mut tall = animate([7., 34., 0.], 0., 0., 0., carry);
            let marks = apply(
                &mut tall,
                &Contact {
                    upright: 1.,
                    carry,
                    ..c
                },
            )
            .unwrap();
            check(&tall, carry);
            assert_eq!(marks.hand.is_some(), !carry);
            // Not a crouch: the back is straight and the knee only soft.
            assert!(tall[7].rotate(Z)[2] > 0.85, "{n:?}");
            assert!(tall[10].p[2] > 50. && tall[0].p[2] > low[0].p[2] + 5.);
            assert!(
                tall[10].p[2] > low[10].p[2] + 3.,
                "head {n:?} high {:?} low {:?}",
                tall[10].pos(),
                low[10].pos()
            );
            let (loaded, free) = if n[1] < 0. { (3, 6) } else { (6, 3) };
            assert!(clearance(tall[loaded], plane).abs() < 0.001);
            let (hip, sole) = (tall[loaded - 2].pos(), tall[loaded].pos());
            let leg = dot(sub(hip, sole), sub(hip, sole)).sqrt();
            assert!(leg > 20., "{n:?} {leg}");
            // Two contacts, not three: the other boot hangs free.
            let gap = clearance(tall[free], plane);
            assert!(gap > 7., "{n:?} {gap}");
            assert!(clearance(low[free], plane).abs() < 1.);
        }
    }
}

#[test]
fn scrape_uses_rendered_vertices_and_releases_the_hand_for_carry() {
    for z in [0.69f32, 0.6, 0.35, 0.12] {
        for y in [
            -0.34,
            0.34,
            -0.55,
            0.55,
            (1. - z * z).sqrt(),
            -(1. - z * z).sqrt(),
        ] {
            for direction in [-1., 1.] {
                let normal = [direction * (1. - z * z - y * y).max(0.).sqrt(), y, z];
                let (boot, hand) = if y < 0. { (3, 13) } else { (6, 16) };
                for (carry, upright) in [
                    (false, 0.),
                    (false, 0.5),
                    (false, 1.),
                    (true, 0.),
                    (true, 1.),
                ] {
                    let mut p = animate([7., 34., 0.1], 1., direction * 89., direction, carry);
                    let c = Contact {
                        carry,
                        upright,
                        side: direction,
                        vertical: direction * 500.,
                        ..ramp(normal)
                    };
                    let scrape = apply(&mut p, &c).unwrap();
                    check(&p, carry);
                    close(scrape.normal, normal);
                    // Nobody who stands bends down to a face in front of them.
                    if upright == 0. || y.abs() > 0.5 {
                        assert_eq!(scrape.hand.is_some(), !carry, "{normal:?} {upright}");
                    }
                    let other = if boot == 3 { 6 } else { 3 };
                    assert_eq!(scrape.second_boot.is_some(), upright == 0.);
                    for (bone, point) in [
                        (boot, Some(scrape.boot)),
                        (hand, scrape.hand),
                        (other, scrape.second_boot),
                    ] {
                        if let Some(point) = point {
                            assert!(shell(bone, p[bone]).any(|v| v == point));
                            assert!((dot(point, normal) + 12.).abs() < 0.001);
                        }
                    }
                    for (i, joint) in p.iter().enumerate() {
                        // Two hands held out to a wall dead ahead: whatever
                        // is in them is in the wall already.
                        let arm = matches!(i, 12 | 13 | 15 | 16);
                        if carry && upright > 0. && y.abs() < 0.6 && arm {
                            continue;
                        }
                        let gap = shell(i, *joint)
                            .map(|v| dot(v, normal) + 12.)
                            .fold(f32::INFINITY, f32::min);
                        assert!(gap >= -0.001, "{normal:?} bone {i} clipped: {gap}");
                        if i == boot
                            || (i == hand && scrape.hand.is_some())
                            || (i == other && upright == 0.)
                        {
                            assert!(gap < 0.001);
                        } else {
                            assert!(gap > 0.5, "{normal:?} bone {i} extra contact: {gap}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn cuts_cross_a_continuous_neutral_stance_and_scrapes_require_a_plant() {
    let input = animate([7., 34., 0.1], 0., 0., 0., false);
    let mut last = input;
    for tick in -150..=150 {
        let y = tick as f32 / 250.;
        let mut p = input;
        let scrape = apply(&mut p, &ramp([(0.84 - y * y).sqrt(), y, 0.4]));
        check(&p, false);
        if tick > -150 {
            for (a, b) in p.iter().zip(last) {
                let step = sub(a.pos(), b.pos());
                assert!(dot(step, step) < 1., "{y}: {step:?}");
            }
        }
        if y.abs() < BRACE_SIDE {
            assert!(scrape.and_then(|s| s.hand).is_none());
        }
        last = p;
    }
    let c = ramp([0., 0.8, 0.6]);
    let far = Plane {
        point: [0., -90., 0.],
        normal: [0., 0.8, 0.6],
    };
    for c in [
        Contact {
            ramp: 0.98,
            ground: 0.02,
            ..c
        },
        Contact {
            ramp: 0.999,
            air: 0.001,
            ..c
        },
        Contact { landing: 0.1, ..c },
        Contact {
            feet: [c.feet[0], None],
            ..c
        },
        Contact {
            feet: [Some(far); 2],
            ..c
        },
        ramp([0., 0.6, 0.8]),
        ramp([0.8, 0., 0.6]),
    ] {
        let mut p = input;
        assert!(apply(&mut p, &c).is_none());
        check(&p, false);
    }
}

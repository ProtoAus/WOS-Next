// SPDX-License-Identifier: GPL-2.0-or-later
use super::{super::HANDS, *};

fn camera() -> View {
    View {
        eye: [0., 0., 62.],
        fov: 90.,
        particles: true,
        ..Default::default()
    }
}
fn rider(id: u32) -> Rider {
    Rider {
        id,
        alive: true,
        team: if id == 1 { 1 } else { 2 },
        pos: [150. * (id - 1) as f32, 0., 0.],
        ground: true,
        ..Default::default()
    }
}
fn shot(riders: Vec<Rider>) -> Snapshot {
    Snapshot {
        now_ms: 1000,
        riders,
        ..Default::default()
    }
}
fn own(fade: f32) -> Own {
    Own {
        id: 1,
        fade,
        footing: None,
    }
}
fn stage(s: &Snapshot, me: u32) -> Stage {
    Stage {
        snapshot: s.clone(),
        time: s.now_ms as f32 * 0.001,
        me,
        ..Default::default()
    }
}
fn paint(stage: &Stage, view: &View) -> Batch {
    let mut b = Batch::default();
    draw(&mut b, stage, &mut Crew::default(), view, None);
    b
}
fn render(s: &Snapshot, me: u32) -> Batch {
    paint(&stage(s, me), &camera())
}
/// The shaft as drawn: the middle of its taped handle and its direction.
fn handle(b: &Batch, finish: f32) -> (V, V) {
    let v = b.instances.iter().find(|v| v.paint[2] == finish).unwrap();
    let axis: V = v.motion[..3].try_into().unwrap();
    let from: V = v.origin[..3].try_into().unwrap();
    let axis = scale(axis, dot(axis, axis).sqrt().recip());
    (along(from, axis, 8.), axis)
}
fn off(p: V, (from, axis): (V, V)) -> f32 {
    let d = sub(p, from);
    let d = along(d, axis, -dot(d, axis));
    dot(d, d).sqrt()
}
fn check_batch(b: &Batch) {
    assert!(b.instances.len() <= 2048);
    assert!(b.palettes.len() <= 12);
    let mut last = 0.;
    for (i, v) in b.instances.iter().enumerate() {
        assert!(
            v.origin
                .into_iter()
                .chain(v.motion)
                .chain(v.paint)
                .all(f32::is_finite)
        );
        assert!(v.paint[3] <= last);
        last = v.paint[3];
        if i < b.palettes.len() {
            assert!(v.motion[0] < 0. && v.motion[1] < b.palettes.len() as f32);
            let size = if v.motion[2] as u8 & HANDS != 0 {
                v.origin[3]
            } else {
                1.
            };
            let pose = &b.palettes[v.motion[1] as usize].body;
            for joint in [11, 12, 14, 15] {
                let end = pose[joint].rotate([0., 0., -11. * size]);
                let d = sub(add(pose[joint].pos(), end), pose[joint + 1].pos());
                assert!(dot(d, d) < 0.001, "link {joint}: {d:?}");
            }
        } else if last == 0. {
            assert!((0.0..35.).contains(&v.motion[0]));
        } else {
            assert!(matches!(last, -1. | -2. | -3.));
            // Only light is added to the picture, and all light is.
            assert_eq!(last == -3., v.paint[2].abs() >= Finish::Halo as u8 as f32);
        }
    }
    for palette in &b.palettes {
        let pose = &palette.body;
        for j in pose {
            assert!(j.p.into_iter().all(f32::is_finite));
            assert!((j.q.into_iter().map(|x| x * x).sum::<f32>() - 1.).abs() < 1e-4);
        }
    }
}
#[test]
fn gear_stream_ranges_and_winding_match_the_pipeline() {
    let vertices = super::super::gear::vertices();
    let start = super::super::gear::equipment_triangles() * 3;
    assert!(vertices[..start].iter().all(|v| v.point[3] >= 17));
    let mut previous = 0;
    for tri in vertices[start..].as_chunks::<3>().0 {
        let tag = tri[0].point[3];
        assert!(tag <= previous && tri.iter().all(|v| v.point[3] == tag));
        previous = tag;
        if tag == -3 {
            continue;
        }
        let [a, b, c] = tri.map(|v| {
            v.point[..3]
                .try_into()
                .map(|p: [i16; 3]| p.map(|x| x as f32 / 512.))
                .unwrap()
        });
        let ([x, y, z], [i, j, k]) = (sub(b, a), sub(c, a));
        let n = [y * k - z * j, z * i - x * k, x * j - y * i];
        let out = if tag == -2 {
            a
        } else if tri[0].surface[2] != 0 {
            scale(Z, tri[0].surface[2] as f32)
        } else {
            [a[0], a[1], 0.]
        };
        assert!(dot(n, out) < 0., "{tag} {a:?} {b:?} {c:?}");
    }
    assert_eq!(previous, -3);
}
#[test]
fn first_person_and_spectator_exclude_only_the_live_camera_body() {
    let mut s = shot(vec![rider(1), rider(2), rider(3)]);
    s.riders[0].balls = 4;
    s.riders[0].fires = 1;
    s.riders[2].alive = false;
    let local = render(&s, 1);
    check_batch(&local);
    // Your own arms and the other one's body.
    assert_eq!(local.palettes.len(), 2);
    assert!(local.instances[0].motion[2] as u8 & HANDS != 0);
    assert_eq!(local.instances[1].origin[..3], s.riders[1].pos);
    assert!(local.instances.iter().any(|v| v.paint[2] == -20.));
    let outside = render(&s, 0);
    check_batch(&outside);
    assert_eq!(outside.palettes.len(), 2);
    assert_ne!(outside.instances[0].paint[0], outside.instances[1].paint[0]);
    assert!(outside.instances.iter().all(|v| v.paint[2] >= 0.));
    s.riders[0].weapon = Weapon::Lance;
    assert!(!render(&s, 1).instances.iter().any(|v| v.paint[2] == -20.));
    s.riders[0].alive = false;
    assert!(render(&s, 1).instances.iter().all(|v| v.paint[2] >= 0.));
}
#[test]
fn both_hands_stay_on_the_bat_and_it_crosses_the_aim_at_180_ms() {
    let mut s = shot(vec![rider(1)]);
    s.riders[0].swing_ms = 1000;
    for weapon in [Weapon::Bat, Weapon::Stick, Weapon::Lance] {
        s.riders[0].weapon = weapon;
        for side in [1, 2] {
            s.riders[0].swing_side = side;
            for pitch in [-89., -30., 0., 30., 89.] {
                s.riders[0].pitch = pitch;
                for elapsed in (0..=650).step_by(5) {
                    s.now_ms = 1000 + elapsed;
                    let what = format!("{weapon:?} {side} {pitch} {elapsed}");
                    let b = render(&s, 0);
                    check_batch(&b);
                    let shaft = handle(&b, 21.);
                    let palms = [0, 1].map(|i| rig::Glove::of(&b.palettes[0].body, i));
                    for (i, g) in palms.iter().enumerate() {
                        let slip = off(g.palm, shaft);
                        assert!(slip < 1.2, "{what}: hand {i} is {slip} off");
                        assert!(dot(g.along, shaft.1) > 0.98, "{what}: hand {i} turned");
                    }
                    let apart = dot(sub(palms[1].palm, palms[0].palm), shaft.1).abs();
                    assert!((4.5..9.).contains(&apart), "{what}: {apart} apart");

                    let local = render(&s, 1);
                    check_batch(&local);
                    let view = handle(&local, -21.);
                    for i in 0..2 {
                        let g = rig::Glove::of(&local.palettes[0].body, i);
                        // The mesh's own palm, at the size it is drawn.
                        let wrist = local.palettes[0].body[13 + 3 * i];
                        let palm = add(wrist.pos(), scale(sub(g.palm, wrist.pos()), 0.72));
                        assert!(off(palm, view) < 0.05, "{what}: own hand {i}");
                    }
                    if weapon != Weapon::Lance && pitch == 0. {
                        let y = shaft.1[1] * if side == 1 { 1. } else { -1. };
                        match elapsed {
                            110 => assert!(y < -0.7, "{what} {y}"),
                            180 => assert!(y.abs() < 0.02, "{what} {y}"),
                            250 => assert!(y > 0.7, "{what} {y}"),
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}
/// The camera pulled back: the one you see is you, with the bat, mid-swing.
#[test]
fn third_person_shows_your_own_swing() {
    let mut s = shot(vec![rider(1), rider(2)]);
    s.riders[0].swing_ms = 820;
    let mut stage = stage(&s, 1);
    let view = View {
        eye: [-120., 0., 80.],
        ..camera()
    };
    stage.own = Some(own(1.));
    let b = paint(&stage, &view);
    check_batch(&b);
    assert_eq!(b.palettes.len(), 2);
    assert!(
        b.instances
            .iter()
            .all(|v| v.paint[2] >= 0. && (v.motion[2] as u8) < HANDS)
    );
    let bats = |b: &Batch| {
        b.instances
            .iter()
            .filter(|v| v.paint[2].floor() == 21.)
            .count()
    };
    assert_eq!(bats(&b), 2);
    // Too close to the eye: the bat lets you see past it like the body does.
    stage.own = Some(own(0.5));
    let b = paint(&stage, &view);
    assert_eq!(bats(&b), 2);
    assert!(
        b.instances
            .iter()
            .any(|v| (v.paint[2].fract() - 0.2495).abs() < 1e-3)
    );
    // A swing leaves a ribbon behind the barrel.
    let mut crew = Crew::default();
    draw(&mut Batch::default(), &stage, &mut crew, &view, None);
    assert_eq!(crew.ribbons.len(), 8);
}
/// It lies on the palm with the fingers up round it, in front of the hand and
/// not behind it, from your own eyes and from outside.
#[test]
fn the_ball_lies_in_the_hand_that_holds_it() {
    let mut s = shot(vec![rider(1)]);
    s.riders[0].balls = 4;
    let outside = View {
        eye: [120., 0., 70.],
        yaw: 180.,
        ..camera()
    };
    let drawn = |v: &Instance| (v.paint[2].abs().floor(), v.paint[3]);
    let at = |v: &Instance| -> V { v.origin[..3].try_into().unwrap() };
    for (b, eye) in [
        (paint(&stage(&s, 1), &camera()), [0.; 3]),
        (paint(&stage(&s, 0), &outside), outside.eye),
    ] {
        let ball = b.instances.iter().find(|v| drawn(v) == (19., -2.)).unwrap();
        let (middle, r) = (at(ball), ball.origin[3]);
        let joints: Vec<V> = b
            .instances
            .iter()
            .filter(|v| drawn(v) == (17., -2.))
            .map(|v| sub(at(v), middle))
            .filter(|d| dot(*d, *d).sqrt() < 1.5 * r)
            .collect();
        // Three joints of each finger and the thumb touch it, none is in it.
        let touching = joints
            .iter()
            .filter(|d| (1.05..1.4).contains(&(dot(**d, **d).sqrt() / r)));
        assert!(touching.count() >= 15, "{joints:?}");
        assert!(joints.iter().all(|d| dot(*d, *d).sqrt() > 1.05 * r));
        // Nothing of the hand is between your eye and the ball.
        if eye == [0.; 3] {
            let to_eye = unit_of(scale(middle, -1.));
            assert!(joints.iter().all(|d| dot(unit_of(*d), to_eye) < 0.72));
        }
    }
    // The thumb is where that hand has it, whichever way the palm is turned.
    for side in [1., -1.] {
        for up in [[0., 0., 1.], [0., 0.6, 0.8], [-0.8, 0., 0.6]] {
            let g = props::open([1., 2., 3.], [0., -0.8, 0.6], up, side);
            let d = sub(props::seat(&g, side, 1., 3.78), g.palm);
            let fingers = [0., -0.8, 0.6];
            let face = along(up, fingers, -dot(up, fingers));
            assert!(dot(unit_of(d), unit_of(face)) > 0.999);
        }
    }
}
fn unit_of(v: V) -> V {
    scale(v, dot(v, v).sqrt().recip())
}
#[test]
fn what_hunts_you_wears_your_colour_and_blinks_on_the_beep() {
    let mut s = shot(vec![rider(1), rider(2)]);
    s.mode = Mode::Bomb;
    s.objects.push(Object {
        kind: Kind::Bomb,
        pos: [200., 0., 60.],
        vel: [-900., 0., 0.],
        state: Flight::Flying,
        since_ms: 500,
        ..Default::default()
    });
    let rim = |s: &Snapshot, flash| {
        let b = paint(
            &Stage {
                flash,
                ..stage(s, 0)
            },
            &camera(),
        );
        check_batch(&b);
        let v = b.instances.iter().find(|v| v.paint[2] == 25.).unwrap();
        let [r, g, b, _] = (v.paint[0] as u32).to_le_bytes();
        [r, g, b].map(f32::from)
    };
    s.objects[0].target = 1;
    let red = rim(&s, 0.);
    assert!(red[0] > 1.5 * red[1] && red[0] > 1.5 * red[2], "{red:?}");
    assert!(rim(&s, 1.)[0] > 1.8 * red[0]);
    s.objects[0].target = 2;
    let blue = rim(&s, 0.);
    assert!(blue[2] > 1.4 * blue[1] && blue[1] > blue[0], "{blue:?}");
    // For themselves: as many colours as riders.
    s.ffa = true;
    s.riders = (1..=12).map(rider).collect();
    let mut seen: Vec<_> = (1..=12)
        .map(|id| {
            s.objects[0].target = id;
            rim(&s, 1.).map(|v| v as u8)
        })
        .collect();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 12);
}
#[test]
fn a_fire_ball_burns_wherever_it_is() {
    let flames = |s: &Snapshot, me, finish: f32| {
        let b = render(s, me);
        check_batch(&b);
        b.instances.iter().filter(|v| v.paint[2] == finish).count()
    };
    let mut s = shot(vec![rider(1)]);
    for (kind, burning) in [(Kind::Ball, false), (Kind::Fire, true)] {
        for state in [Flight::Rest, Flight::Flying] {
            s.objects = vec![Object {
                kind,
                state,
                hot: true,
                pos: [90., 0., 50.],
                vel: [800., 0., 0.],
                ..Default::default()
            }];
            assert_eq!(flames(&s, 1, 26.) > 0, burning, "{kind:?} {state:?}");
        }
    }
    s.objects.clear();
    s.riders[0].balls = 1;
    assert_eq!(flames(&s, 1, -26.), 0);
    s.riders[0].fires = 1;
    assert_eq!(flames(&s, 1, -26.), 3);
}

#[test]
fn toss_is_in_view_at_extreme_pitch_and_a_return_keeps_its_cover() {
    let mut s = shot(vec![rider(1)]);
    s.riders[0].toss_ms = 1000;
    s.objects.push(Object {
        owner: 1,
        since_ms: 1000,
        state: Flight::Toss,
        pos: [-1000.; 3],
        ..Default::default()
    });
    for pitch in [-89., 89.] {
        for elapsed in (0..=640).step_by(10) {
            s.now_ms = 1000 + elapsed;
            let b = paint(&stage(&s, 1), &View { pitch, ..camera() });
            let ball = b.instances.iter().find(|v| v.paint[2] == -19.).unwrap();
            let [x, y, z, r] = ball.origin;
            assert!((z.abs() + r) * 1.36 < x - r && (y.abs() + r) * 1.36 * 0.82 < x - r);
        }
    }
    s.objects[0] = Object {
        state: Flight::Flying,
        pos: [150., 0., 50.],
        vel: [-2050., 0., 0.],
        hits: 2,
        hot: true,
        ..Default::default()
    };
    let b = render(&s, 1);
    assert!(b.instances.iter().any(|v| v.paint[2] == 19.));
    // Hit twice: it burns, but under its own stitched cover.
    assert!(b.instances.iter().any(|v| v.paint[2] == 26.));
    assert!(!b.instances.iter().any(|v| v.paint[2] == 20.));
}
#[test]
fn bomb_tucks_on_latch_and_flies_even_with_particles_off() {
    let mut s = shot(vec![rider(1), rider(2)]);
    s.mode = Mode::Bomb;
    s.objects.push(Object {
        kind: Kind::Bomb,
        target: 1,
        owner: 2,
        hot: true,
        pos: [100., 0., 48.],
        vel: [-2100., 0., 0.],
        since_ms: 860,
        ..Default::default()
    });
    for state in [Flight::Held, Flight::Flying, Flight::Latched] {
        s.objects[0].state = state;
        let quiet = View {
            particles: false,
            ..camera()
        };
        let b = paint(&stage(&s, 1), &quiet);
        check_batch(&b);
        let bomb = b
            .instances
            .iter()
            .find(|v| v.paint[2].abs() == 22.)
            .unwrap();
        assert_eq!(bomb.paint[2] < 0., state != Flight::Flying);
        assert_eq!(bomb.paint[1], (team(1)[0].swap_bytes() >> 8) as f32);
        assert!(
            b.instances
                .iter()
                .filter(|v| v.paint[2].abs() == 23.)
                .count()
                >= 6
        );
    }
}
#[test]
fn full_pool_is_bounded_and_culled_props_cannot_be_probed() {
    let mut s = shot((1..=12).map(rider).collect());
    s.objects = (0..192)
        .map(|id| Object {
            id,
            kind: if id % 2 == 0 { Kind::Fire } else { Kind::Ball },
            pos: [90., 0., 62.],
            ..Default::default()
        })
        .collect();
    let b = render(&s, 1);
    check_batch(&b);
    assert!(b.palettes.len() < 11);
    assert_eq!(
        b.instances
            .iter()
            .filter(|v| matches!(v.paint[2], 19. | 20.))
            .count(),
        192
    );
    s.riders.clear();
    let b = render(&s, 0);
    assert!(b.probe(camera().eye, [1., 0., 0.], 200., true).is_none());
    for o in &mut s.objects {
        o.pos[0] = -200.;
    }
    assert!(render(&s, 0).instances.is_empty());
}
#[test]
fn a_knocked_out_rider_falls_in_one_piece_and_fades() {
    let mut s = shot(vec![rider(2)]);
    s.riders[0].alive = false;
    s.riders[0].ko_ms = 1000;
    let body = |landed: f32, fade| Body {
        id: 2,
        hips: [150., 10., 40.],
        rest: [150., 10., 8.],
        yaw: 130.,
        axis: [0., 1., 0.],
        angle: 7.9,
        ground: [0., 0.6, 0.8],
        landed,
        age: 1.1,
        struck: 1.1,
        feet: [100., 10., 0.],
        shape: None,
        fade,
        bat: Some(([160., 0., 20.], [1., 0., 0.])),
    };
    let draw = |s: &Snapshot, b: &[Body]| {
        let out = paint(
            &Stage {
                bodies: b.to_vec(),
                ..stage(s, 0)
            },
            &camera(),
        );
        check_batch(&out);
        out
    };
    assert_eq!(draw(&s, &[]).palettes.len(), 0);
    for landed in [0., 0.4, 1.] {
        let b = draw(&s, &[body(landed, 1.)]);
        assert_eq!(b.palettes.len(), 1);
        assert_eq!(b.instances[0].origin[..3], [150., 10., 40.]);
        // The hips stay where the path put them; the rest is around them.
        for j in b.palettes[0].body {
            let p = j.pos();
            assert!(dot(p, p).sqrt() < 52., "{p:?}");
        }
        let hips = b.palettes[0].body[0].pos();
        assert!(dot(hips, hips).sqrt() < 8., "{hips:?}");
    }
    assert!(draw(&s, &[body(1., 0.)]).palettes.is_empty());
    s.riders[0].alive = true;
    assert_eq!(draw(&s, &[body(1., 1.)]).palettes.len(), 1);
}
#[test]
fn scoop_reaches_the_floor_then_settles_exactly() {
    let mut s = shot(vec![rider(1)]);
    s.riders[0].balls = 3;
    let ball = |s: &Snapshot| {
        let b = render(s, 1);
        check_batch(&b);
        b.instances
            .iter()
            .find(|v| v.paint[2] == -19.)
            .unwrap()
            .origin
    };
    // Only the slow bob moves the hand otherwise.
    let rest = ball(&s)[2];
    s.riders[0].pickup_ms = 1000;
    s.now_ms = 1200;
    assert!(ball(&s)[2] < rest - 8.);
    s.now_ms = 1700;
    assert!((ball(&s)[2] - rest).abs() < 0.7);
}

#[test]
fn hitboxes_are_drawn_only_when_asked_for_and_fit_the_budget() {
    let mut s = shot((1..=12).map(rider).collect());
    s.now_ms = 5000;
    s.mode = Mode::Bomb;
    for (i, r) in s.riders.iter_mut().enumerate() {
        r.pos = [90. + 40. * i as f32, 30. * (i % 5) as f32 - 60., 0.];
        r.swing_ms = 4820;
        r.swing_side = 1 + (i % 2) as u8;
    }
    s.objects = (0..60)
        .map(|id| Object {
            id,
            pos: [120. + 8. * id as f32, 0., 4.],
            ..Default::default()
        })
        .collect();
    let mut stage = stage(&s, 1);
    let plain = paint(&stage, &camera());
    stage.boxes = 15;
    let boxed = paint(&stage, &camera());
    check_batch(&boxed);
    let lines = |b: &Batch, color: u32| {
        let edge = |v: &&Instance| v.paint[2] == Finish::Light as u8 as f32;
        let white = Instance::new([0.; 3], (0., 0.), Z, [color; 2], 1.).paint[0];
        b.instances
            .iter()
            .filter(edge)
            .filter(|v| v.paint[0] == white)
            .count()
    };
    assert_eq!(lines(&plain, 0xdfe6f5), 0);
    // Eleven others, twelve edges each; never the one you look out of.
    assert!(lines(&boxed, 0x46f07c) > 11 * 12);
    let loose = std::mem::take(&mut stage.snapshot.objects);
    assert_eq!(lines(&paint(&stage, &camera()), 0x46f07c), 11 * 12);
    stage.snapshot.objects = loose;
    // Nor the ball you throw up: in the match it starts in your chest.
    let mut tossed = stage.snapshot.clone();
    tossed.objects = vec![Object {
        owner: 1,
        state: Flight::Toss,
        pos: [0., 0., 40.],
        ..Default::default()
    }];
    std::mem::swap(&mut stage.snapshot, &mut tossed);
    assert_eq!(lines(&paint(&stage, &camera()), 0xdfe6f5), 11 * 12);
    stage.snapshot.objects[0].owner = 2;
    assert_eq!(lines(&paint(&stage, &camera()), 0xdfe6f5), 12 * 12);
    std::mem::swap(&mut stage.snapshot, &mut tossed);
    // One kind at a time.
    for (bit, color) in [(1, 0xff3b2e), (2, 0x46f07c), (4, 0xdfe6f5), (8, 0xffc83a)] {
        stage.boxes = bit;
        let one = paint(&stage, &camera());
        for (other, c) in [(1, 0xff3b2e), (2, 0x46f07c), (4, 0xdfe6f5), (8, 0xffc83a)] {
            assert_eq!(lines(&one, c) > 0, other == bit, "{bit} {color:x} {c:x}");
        }
    }
}
#[test]
fn a_toss_moves_hand_and_ball_without_a_jump() {
    use super::view::toss_position;
    let mut last = toss_position(0);
    for ms in 1..=700 {
        let next = toss_position(ms);
        let d = sub(next, last);
        // 900 units a second at most, on a ball an arm away.
        assert!(dot(d, d).sqrt() < 0.9, "{ms}: {d:?}");
        last = next;
    }
}

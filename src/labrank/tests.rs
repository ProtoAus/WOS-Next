// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn rotate([x, y, z]: V) -> V {
    [-y, x, z]
}

fn assert_close(a: Features, b: Features) {
    for (i, (x, y)) in a.into_iter().zip(b).enumerate() {
        assert!((x - y).abs() < 1e-5, "feature {i}: {x} vs {y}");
    }
}

#[test]
fn relative_frame_ignores_world_pose_and_history() {
    let mut p = Player {
        pos: [40., -250., 60.],
        vel: [480., 640., -110.],
        boarding: 1,
        normal: [0., 0.8, 0.6],
        incoming: [490., 400., -730.],
        ..Default::default()
    };
    let goal = [920., 50., -180.];
    let extract = |p, goal, yaw| features(p, goal, yaw, 450., false, 760.);
    let a = extract(p, goal, 124.);
    let place = |v| {
        let [x, y, z] = rotate(v);
        [x + 8000., y - 2000., z + 4000.]
    };
    p.pos = place(p.pos);
    p.vel = rotate(p.vel);
    p.incoming = rotate(p.incoming);
    p.normal = rotate(p.normal);
    p.yaw = 8.;
    p.pitch = -70.;
    p.teleports = 34;
    assert_close(a, extract(p, place(goal), -146.));
    let mirror = |[x, y, z]: V| [x, -y, z];
    p.pos = mirror(p.pos);
    p.vel = mirror(p.vel);
    p.incoming = mirror(p.incoming);
    p.normal = mirror(p.normal);
    assert_close(a, extract(p, mirror(place(goal)), 146.));
    assert_ne!(a, extract(p, mirror(place(goal)), -34.));
}

#[test]
fn coasting_is_neutral_and_stationary_start_has_no_world_axis() {
    let p = Player::default();
    let goal = [20., 60., 80.];
    let f = |goal, yaw, power, jump| features(p, goal, yaw, power, jump, 800.);
    assert_eq!(f(goal, 73., 0., false), [0.; DIM]);
    assert_ne!(f(goal, 73., 0., true), [0.; DIM]);
    assert_close(
        f(goal, 34., 450., false),
        f(rotate(goal), 124., 450., false),
    );
    assert_close(f(goal, 34., 450., false), f(goal, -146., -450., false));
    assert!(f(p.pos, 0., 450., true).iter().all(|x| x.abs() <= 1.));
}

#[test]
fn only_an_observed_face_breaks_a_centered_left_right_tie() {
    let mut p = Player {
        vel: [800., 0., 0.],
        boarding: 1,
        normal: [0., 0.8, 0.6],
        incoming: [800., 0., -400.],
        ..Default::default()
    };
    let command = |p, yaw| features(p, [600., 0., 80.], yaw, 450., false, 800.);
    let (into, away) = (command(p, -90.), command(p, 90.));
    let model = Model::fit(&[(into, away), (into, away), (away, into)]).unwrap();
    assert!(model.score(&into) > model.score(&away));
    p.normal[1] *= -1.;
    assert!(model.score(&command(p, -90.)) < model.score(&command(p, 90.)));
    p.normal = [0.; 3]; // Riding on, but no new contact observation.
    assert_close(command(p, -90.), command(p, 90.));
}

// Synthetic geometry only, not a second implementation of the mover. At a
// launch lip the two candidates impart opposite lateral kicks, or jump vs
// drop. Label using downward crossings of a finite tilted landing strip, not
// a heading heuristic or a model feature. Both candidates see the same goal.
fn transfers(gap: f32, slope: f32, gravity: f32, low: f32, high: f32) -> Vec<(Features, Features)> {
    let mut pairs = vec![];
    let speed = 800.;
    let time = gap / speed;
    for side in [-1., 1.] {
        for vertical in [false, true] {
            let p = Player {
                vel: [speed, 0., 0.],
                grounded: i32::from(vertical),
                boarding: i32::from(!vertical),
                ..Default::default()
            };
            let goal = [
                gap,
                if vertical { 0. } else { side * (gap / 5. + 8.) },
                if vertical && side > 0. { high } else { low },
            ];
            let trial = |sign: f32| {
                let vy = if vertical { 0. } else { sign * 160. };
                let jump = vertical && sign > 0.;
                let vz = if jump { 300. } else { 0. };
                let clearance = |t: f32| {
                    let face = goal[2] + slope * side * (vy * t - goal[1]);
                    (vz - gravity * t * 0.5) * t - face
                };
                let hit = (vy * time - goal[1]).abs() < 32.
                    && clearance(time - 0.05) > 0.
                    && clearance(time + 0.05) < 0.;
                let forward = if vertical { 0. } else { 450. };
                (hit, features(p, goal, sign * 90., forward, jump, gravity))
            };
            let (left, a) = trial(1.);
            let (right, b) = trial(-1.);
            assert_ne!(left, right, "fixture must contain exactly one landing");
            pairs.push(if left { (a, b) } else { (b, a) });
        }
    }
    pairs
}

#[test]
fn held_out_ramp_transfers_depend_on_the_labels() {
    let mut train = transfers(560., 1.2, 640., -160., 54.);
    train.extend(transfers(800., 1.6, 800., -390., -105.));
    train.extend(transfers(1040., 2., 880., -752., -352.));
    let model = Model::fit(&train).unwrap();
    assert_eq!(model.encode(), Model::fit(&train).unwrap().encode());
    let reversed: Vec<_> = train.iter().map(|&(a, b)| (b, a)).collect();
    let wrong = Model::fit(&reversed).unwrap();
    train.extend(reversed);
    let balanced = Model::fit(&train).unwrap();
    // Unseen gap, face gradient and gravity. No training pair from these strips.
    for (a, b) in transfers(1280., 2.4, 960., -1216., -750.)
        .into_iter()
        .chain(transfers(720., 1.4, 720., -300., -20.))
    {
        assert!(model.score(&a) > model.score(&b));
        assert!(wrong.score(&a) < wrong.score(&b));
        assert!((balanced.score(&a) - balanced.score(&b)).abs() < 1e-5);
    }
    // Same lip, same landing, same actions. Only gravity changes. In the
    // lighter setting jumping overshoots; in the heavier one a drop falls short.
    let p = Player {
        vel: [800., 0., 0.],
        grounded: 1,
        ..Default::default()
    };
    let jump_score = |gravity| model.score(&features(p, [880., 0., -440.], 0., 0., true, gravity));
    assert!(jump_score(728.) < 0.);
    assert!(jump_score(1272.) > 0.);
}

#[test]
fn no_information_and_malformed_inputs() {
    let (a, b) = transfers(800., 1.6, 800., -390., -105.)[0];
    assert!(Model::fit(&[]).is_err());
    assert!(Model::fit(&[(a, a)]).is_err());
    let model = Model::fit(&[(a, b)]).unwrap();
    assert_eq!(
        Model::fit(&[(a, a), (a, b)]).unwrap().encode(),
        model.encode()
    );
    for x in [f32::NAN, f32::INFINITY, -1.01] {
        let mut invalid = a;
        invalid[0] = x;
        assert!(Model::fit(&[(b, invalid)]).is_err());
        assert_eq!(model.score(&invalid), 0.);
    }
}

#[test]
fn exact_round_trip_and_reject_corruption_or_stale_compatibility() {
    let pairs = transfers(800., 1.6, 800., -390., -105.);
    let model = Model::fit(&pairs).unwrap();
    let bytes = model.encode();
    let copy = Model::decode(&bytes).unwrap();
    assert_eq!(model.score(&pairs[0].0), copy.score(&pairs[0].0));
    assert_eq!(bytes, copy.encode());
    for len in 0..bytes.len() {
        assert!(Model::decode(&bytes[..len]).is_err());
    }
    let mut extra = bytes.clone();
    extra.push(0);
    assert!(Model::decode(&extra).is_err());
    let mut corrupt = bytes.clone();
    corrupt[BODY - 4] ^= 1;
    assert!(Model::decode(&corrupt).is_err());
    // Fresh checksums ensure the semantic guards, not just integrity, fire.
    let reject = |mut changed: Vec<u8>| {
        let checksum = digest(&changed[..BODY]);
        changed[BODY..].copy_from_slice(&checksum);
        assert!(Model::decode(&changed).is_err());
    };
    for offset in [7, 9, 15, PREFIX.len() - 1, PREFIX.len()] {
        let mut stale = bytes.clone();
        stale[offset] ^= 1;
        reject(stale);
    }
    for x in [f32::NAN, f32::NEG_INFINITY, 100.] {
        let mut bad = bytes.clone();
        bad[BODY - 4..BODY].copy_from_slice(&x.to_le_bytes());
        reject(bad);
    }
}

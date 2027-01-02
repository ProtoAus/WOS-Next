// SPDX-License-Identifier: GPL-2.0-or-later
//! The stance is designed in the face's tangent frame: X down the run,
//! signed Y across the bank and Z clear of the surface.
use super::*;

// One baked vertex on each contact patch: rear sole bevel and knuckle cap.
const HEEL: V = [-2458. / 512., 1288. / 512., -4.];
const KNUCKLE: V = [330. / 512., 801. / 512., -5.];

/// How far a shoulder may be from the face with the glove still on it, and
/// how close it may get.
const REACH: f32 = 24.3;
const ROOM: f32 = 9.5;

/// `frame` is how the body stands, `face` the way the surface `(n, d)` faces.
pub(super) fn upper(
    p: &mut Pose,
    [frame, face]: [Q; 2],
    (n, d): (V, f32),
    side: f32,
    weight: f32,
    c: &Contact,
) {
    // Low: fold across the bank and twist the uphill shoulder back. Upright:
    // lean to it with the near shoulder, more the more it is to one side.
    // Keep the two-handed grip and its elbow planes together as a rigid group.
    let rise = (c.vertical / 300.).clamp(-1., 1.);
    let [x, _, z] = Joint::new(face, [0.; 3]).rotate(Z);
    let low = [
        1.48 + 0.65 * (0.6 - z) + 0.06 * side * c.side,
        (0.54 - x * (1.1 - 0.73 * side.abs()) - 0.08 * rise).min(1.05),
        if c.carry { -0.52 } else { side * 0.38 },
    ];
    let at = p[7].pos();
    let gap = |v: V| dot(v, n) - d;
    let turned = |[bank, pitch, twist]: V| {
        product(
            turn(X, -side * bank),
            product(turn(Y, pitch), turn(Z, twist)),
        )
    };
    let tall = |bank| {
        let twist = if c.carry { -0.3 } else { 0. };
        // Back a little where the face rises ahead.
        let pitch = 0.1 + 0.25 * x.min(0.);
        [bank, pitch - 0.08 * rise, twist]
    };
    let roll = 0.49 * n[1].abs();
    let lean = if c.upright > 0. && side != 0. {
        let shoulder = [0., side.signum() * 11.4, 13.];
        let room = |bank| {
            let q = turned(tall(bank));
            gap(add(at, Joint::new(q, [0.; 3]).rotate(shoulder)))
        };
        let (mut lo, mut hi) = (-0.2, 0.62);
        let want = room(roll).clamp(ROOM, REACH);
        for _ in 0..12 {
            let mid = 0.5 * (lo + hi);
            if room(mid) > want {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        hi
    } else {
        roll
    };
    let high = tall(lean);
    let torso = Joint::new(
        turned(from_fn(|i| low[i] + (high[i] - low[i]) * c.upright)),
        [0.; 3],
    );
    let chest = towards(p[7].q, product(frame, torso.q), weight);
    let delta = product(chest, p[7].inverse().q);
    let end = if c.carry { p.len() } else { 9 };
    pivot(&mut p[7..end], delta, at);
    if c.carry {
        return;
    }
    // Keep the gaze down the run rather than rolling with the shoulders.
    let neck = p[7].transform([0., 0., 19.]);
    let level = -0.18 + 0.1 * c.upright;
    pivot(&mut p[9..11], turn(X, level * side * weight), neck);
    let face = Joint::new(face, [0.; 3]);
    for (root, sign) in [(11, 1.), (14, -1.)] {
        let socket = [0., sign * 11.4, 13.];
        let brace = (sign * side).max(0.);
        let balance = (-sign * side).max(0.);
        // From the shoulder to the wrist, in the axes of the face: straight
        // down to it, and the rest of the arm trailing behind, or upright
        // towards a place beside the hip.
        let shoulder = p[7].transform(socket);
        let drop = gap(shoulder) + KNUCKLE[2];
        let lower = (drop - 3. * (1. - brace)).min(13. + 9. * c.upright);
        let low = [
            5. - 20.5 * brace + 8. * balance,
            sign * (14. - 7. * brace + balance),
            -lower + 15. * balance,
        ];
        let [u, v, _] = face.inverse().rotate(sub([1., sign * 20., 30.], shoulder));
        let high = add(scale([u, v, -lower], brace), scale(low, 1. - brace));
        let mut reach = add(low, scale(sub(high, low), c.upright));
        let radius = (21.8f32.powi(2) - reach[2].powi(2)).max(0.).sqrt();
        let fit = radius / reach[0].hypot(reach[1]).max(radius);
        reach[0] *= fit;
        reach[1] *= fit;
        // Solve in the axes of the face, then blend rotations and reconnect
        // along each link. Neither hand teleports when the loaded side swaps.
        let animated = [p[root].q, p[root + 1].q, p[root + 2].q];
        p[root] = Joint::default();
        p[root + 2] = Joint::new(Joint::default().q, reach);
        // Down and behind, but never through the face.
        let mut elbow = face.inverse().rotate([-0.8, sign * 0.25, -1.]);
        elbow[2] = elbow[2].max(0.7);
        let pole = [-0.7, sign, 0.7 * brace - 0.45];
        let pole = add(pole, scale(sub(elbow, pole), c.upright * brace));
        bend(p, root, 11., pole);
        p[root + 2].q = towards(p[root + 1].q, Joint::default().q, brace);
        for (i, q) in (root..root + 3).zip(animated) {
            // Blend through arms-down (+W) even when a raised arm would
            // take the shorter arc over the head partway through a cut.
            let from = (1. - weight) * q[3].signum();
            let local = unit(from_fn(|k| from * q[k] + weight * p[i].q[k]));
            p[i].q = product(face.q, local);
        }
        super::balance(p, root, sign, c, rise, balance * c.upright * weight);
        attach(p, root, 7, socket);
        attach(p, root + 1, root, [0., 0., -11.]);
        attach(p, root + 2, root + 1, [0., 0., -11.]);
    }
}

pub(super) fn scrape(
    p: &Pose,
    c: &Contact,
    feet: [Option<(V, f32)>; 2],
    side: f32,
) -> Option<Scrape> {
    let [Some((n, d)), Some((other, h))] = feet else {
        return None;
    };
    if c.ramp < 0.999
        || c.ground > 0.001
        || c.air > 0.
        || c.landing > 0.
        || n[2] >= 0.7
        || side.abs() < 0.1
        || dot(n, other) < 0.9999
        || (d - h).abs() > 0.1
    {
        return None;
    }
    let (ankle, other, wrist) = if side > 0. { (3, 6, 13) } else { (6, 3, 16) };
    let planted = |v| (dot(v, n) - d).abs() < 0.1;
    // Out-of-range probes were clamped for posing, not for contact effects.
    if c.feet.iter().flatten().any(|plane| !planted(plane.point)) {
        return None;
    }
    let mirror = |[x, y, z]: V| [x, side.signum() * y, z];
    let boot = p[ankle].transform(mirror(HEEL));
    let knuckle = p[wrist].transform(mirror(KNUCKLE));
    let second = p[other].transform([HEEL[0], -side.signum() * HEEL[1], HEEL[2]]);
    planted(boot).then_some(Scrape {
        slide: false,
        second_boot: (c.upright == 0. && planted(second)).then_some(second),
        hand: (!c.carry && side.abs() == 1. && planted(knuckle)).then_some(knuckle),
        boot,
        normal: n,
    })
}

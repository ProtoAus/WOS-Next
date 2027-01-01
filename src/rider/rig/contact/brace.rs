// SPDX-License-Identifier: GPL-2.0-or-later
//! The stance is designed in the face's tangent frame: X down the run,
//! signed Y across the bank and Z clear of the surface.
use super::*;

// One baked vertex on each contact patch: rear sole bevel and knuckle cap.
const HEEL: V = [-2458. / 512., 1288. / 512., -4.];
const KNUCKLE: V = [330. / 512., 801. / 512., -5.];

pub(super) fn upper(p: &mut Pose, frame: Joint, side: f32, weight: f32, c: &Contact) {
    // Fold across the bank and twist the uphill shoulder back. Keep the
    // two-handed grip and its elbow planes together as a rigid group.
    let [x, _, z] = frame.rotate(Z);
    let bank = 1.48 + 0.65 * (0.6 - z) + 0.06 * side * c.side - 0.10 * c.upright;
    let pitch = (0.54 - x * (1.1 - 0.73 * side.abs()) - 0.08 * (c.vertical / 300.).clamp(-1., 1.))
        .min(1.05);
    let twist = if c.carry { -0.52 } else { side * 0.38 };
    let torso = Joint::new(
        product(
            turn(X, -side * bank),
            product(turn(Y, pitch), turn(Z, twist)),
        ),
        [0.; 3],
    );
    let chest = towards(p[7].q, product(frame.q, torso.q), weight);
    let delta = product(chest, p[7].inverse().q);
    let at = p[7].pos();
    let end = if c.carry { p.len() } else { 9 };
    pivot(&mut p[7..end], delta, at);
    if c.carry {
        return;
    }
    // Keep the gaze down the run rather than rolling with the shoulders.
    let neck = p[7].transform([0., 0., 19.]);
    pivot(&mut p[9..11], turn(X, -0.18 * side * weight), neck);
    for (root, sign) in [(11, 1.), (14, -1.)] {
        let socket = [0., sign * 11.4, 13.];
        let brace = (sign * side).max(0.);
        let balance = (-sign * side).max(0.);
        // Standing changes the shoulder height, not the knuckle's gap to
        // the face. Spend the remaining reach trailing the glove behind.
        let drop = seat_height(c.upright) + 4. + torso.rotate(socket)[2] + KNUCKLE[2];
        let lower = (drop - 3. * (1. - brace)).min(13. + 6. * c.upright);
        let mut reach = [
            5. - (20.5 - 5. * c.upright) * brace + 8. * balance,
            sign * (14. - 7. * brace + balance),
            -lower + 15. * balance,
        ];
        let radius = (21.8f32.powi(2) - reach[2].powi(2)).max(0.).sqrt();
        let scale = radius / reach[0].hypot(reach[1]).max(radius);
        reach[0] *= scale;
        reach[1] *= scale;
        // Solve in the support frame, then blend rotations and reconnect
        // along each link. Neither hand teleports when the loaded side swaps.
        let animated = [p[root].q, p[root + 1].q, p[root + 2].q];
        p[root] = Joint::default();
        p[root + 2] = Joint::new(Joint::default().q, reach);
        bend(p, root, 11., [-0.7, sign, 0.7 * brace - 0.45]);
        p[root + 2].q = towards(p[root + 1].q, Joint::default().q, brace);
        for (i, q) in (root..root + 3).zip(animated) {
            // Blend through arms-down (+W) even when a raised arm would
            // take the shorter arc over the head partway through a cut.
            let from = (1. - weight) * q[3].signum();
            let local = unit(from_fn(|k| from * q[k] + weight * p[i].q[k]));
            p[i].q = product(frame.q, local);
        }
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
        second_boot: (c.upright == 0. && planted(second)).then_some(second),
        hand: (!c.carry && side.abs() == 1. && planted(knuckle)).then_some(knuckle),
        boot,
        normal: n,
    })
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Final, stateless correction of an animated pose. All inputs are model space.
use super::*;

mod brace;

const SEAT_HEIGHT: f32 = 20.;
// Original RM_Ramp: reach full brace at |normal.left| * 3 >= 1.
const BRACE_SIDE: f32 = 1. / 3.;
fn seat_height(upright: f32) -> f32 {
    SEAT_HEIGHT + 5.5 * upright
}

/// Model-space contacts on the posed shells, not projected IK targets.
#[derive(Clone, Copy, Debug)]
pub struct Scrape {
    pub hand: Option<V>,
    pub boot: V,
    pub second_boot: Option<V>,
    pub normal: V,
}

#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub point: V,
    pub normal: V,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Contact {
    /// Left then right, under joints 3 and 6.
    pub feet: [Option<Plane>; 2],
    pub ground: f32,
    pub ramp: f32,
    /// Retain the leading side across a straight-on run. Static samples
    /// (no history) can derive a symmetric transition from the plane.
    pub brace: Option<f32>,
    /// 0: low carve, 1: extended carve. Both brace against the bank.
    pub upright: f32,
    pub air: f32,
    pub vertical: f32,
    pub side: f32,
    /// Smoothed rightward strafe and continuous shoulder phase in radians.
    pub strafe: f32,
    pub orbit: f32,
    pub landing: f32,
    pub carry: bool,
}

fn surface(plane: Plane) -> Option<(V, f32)> {
    let length = dot(plane.normal, plane.normal).sqrt();
    if !length.is_finite() || length < 0.001 {
        return None;
    }
    let n = scale(plane.normal, length.recip());
    let d = dot(n, plane.point);
    (n[2] > 0.05 && d.is_finite()).then_some((n, d.clamp(-24., 16.)))
}

// Bevelled sole support, as in connect(). A pitched toe sweeps an arc,
// not a chord, as the rolling gait settles into a flat carve.
pub(super) fn sole(boot: Joint) -> f32 {
    let [x, y, z] = boot.inverse().rotate(Z);
    let ends = (4.801 * x).max(-8. * x) + 2.516 * y.abs();
    let edges = (2.24 * x).max(-5.44 * x) + 3.7 * y.abs();
    4. * z + ends.max(edges)
}

pub(super) fn towards(a: Q, b: Q, t: f32) -> Q {
    let sign = if (0..4).map(|i| a[i] * b[i]).sum::<f32>() < 0. {
        -1.
    } else {
        1.
    };
    unit(from_fn(|i| (1. - t) * a[i] + t * sign * b[i]))
}

// Rotate a whole subchain in place, including its sockets and bend planes.
pub(super) fn pivot(chain: &mut [Joint], q: Q, at: V) {
    let origin = Joint::new(q, [0.; 3]).rotate(chain[0].pos());
    let delta = Joint::new(q, sub(at, origin));
    for j in chain {
        *j = delta.concat(*j);
    }
}

pub fn apply(p: &mut Pose, c: &Contact) -> Option<Scrape> {
    if ![
        c.ground, c.ramp, c.upright, c.air, c.vertical, c.side, c.strafe, c.orbit, c.landing,
    ]
    .into_iter()
    .all(f32::is_finite)
    {
        return None;
    }
    let feet = c.feet.map(|f| f.and_then(surface));
    let support = c.ground + c.ramp;
    if c.air == 0.
        && c.landing == 0.
        && (support == 0. || feet.iter().flatten().all(|&(n, d)| n == Z && d == 0.))
    {
        return None;
    }
    // Rising: drive one knee and trail the other toe. Float in a tuck at
    // the apex, then reach with both heels and open the chest for landing.
    let rise = (c.vertical / 300.).clamp(-1., 1.);
    let tuck = 1. - rise * rise;
    let mut shift = [0.; 3];
    let mut bank = [0.; 3];
    let mut up = Z;
    let mut weight = 0.;
    // Cross through a square stance on a head-on cut, not a left/right switch.
    let lateral = -0.5 * feet.iter().flatten().map(|(n, _)| n[1]).sum::<f32>();
    let side = (lateral / BRACE_SIDE).clamp(-1., 1.);
    let mut free_leg = [0.; 2];
    let uphill_side = c
        .brace
        .unwrap_or(side * side.abs() * (3. - 2. * side.abs()));
    for ((i, side), plane) in [(3, 1.), (6, -1.)].into_iter().zip(feet) {
        let flat = p[i];
        let boot = &mut p[i];
        let [x, y, z] = flat.pos();
        if let Some((n, d)) = plane {
            let tilt = unit([-n[1], n[0], 0., 1. + n[2]]);
            let edge = c.ramp * (4. * (1. - n[2])).min(1.);
            let walk = support - edge;
            // Walking keeps the animated XY. With the boot tilted by the
            // shortest arc Z -> n, its original height is exactly the normal
            // distance needed to retain heel/toe roll AND swing clearance.
            let dz = ((d - n[0] * x - n[1] * y + z) / n[2] - z).clamp(-24., 24.);
            // On a steep carve, rotate the stance onto the face instead of
            // dividing the full stride by a near-horizontal normal's Z.
            // Bias the stance a little uphill as the face approaches vertical.
            let uphill = sub(Z, scale(n, n[2]));
            let ramp = Joint::new(tilt, add(scale(n, d), scale(uphill, 8. + 8. * c.upright)));
            let mut pos = add(flat.pos(), scale(Z, walk * dz));
            if edge > 0. {
                // Ducked, both boots and the glove are on the face. Standing,
                // the other leg is off it, and by so much that nobody takes
                // it for a third foot down. On side swaps the glove releases
                // before transfer.
                let free = (-side * uphill_side).max(0.);
                let off = c.upright * free;
                let stance = [
                    -(11. - 4. * c.upright) * side * uphill_side,
                    side * (8. - c.upright + 2. * free),
                    4.,
                ];
                let kick = [-8., 19. * side, 27.];
                let stance = add(stance, scale(sub(kick, stance), off));
                let slide = sub(ramp.transform(stance), flat.pos());
                pos = add(pos, scale(slide, edge));
                let yaw = turn(Z, 0.24 * side + 0.3 * uphill_side);
                let toe = product(turn(X, 0.5 * side * off), turn(Y, 0.5 * off));
                boot.q = towards(flat.q, product(toe, yaw), edge);
                free_leg[usize::from(side < 0.)] = off * edge;
                let lift = sole(*boot) - ((1. - edge) * sole(flat) + 4. * edge);
                pos = add(pos, scale(n, lift));
            }
            let q = product(towards(Joint::default().q, tilt, support), boot.q);
            *boot = Joint::new(q, pos);
            shift = add(
                shift,
                scale(add(scale(Z, walk * dz), scale(ramp.pos(), edge)), 0.5),
            );
            bank = add(bank, scale(n, 0.1 * walk));
            up = add(up, scale(sub(n, Z), 0.5 * edge));
            weight += 0.5 * edge;
        }
        if c.air > 0. {
            let target = [
                side * (5. + 3. * tuck) - 4. * rise,
                side * (7. + 2. * tuck) - 3. * c.side,
                8.5 + 6. * tuck + 2. * rise + side * (1. + rise),
            ];
            let toe = turn(Y, 0.23 + 0.4 * rise - 0.15 * side);
            *boot = Joint::new(
                towards(boot.q, toe, c.air),
                add(boot.pos(), scale(sub(target, flat.pos()), c.air)),
            );
        }
    }

    let roll = -bank[1] + c.air * (0.14 * c.strafe - 0.06 * c.side);
    let pitch = bank[0] + 0.2 * (c.air * rise + c.landing);
    let lean = product(turn(X, roll), turn(Y, pitch));
    // Solve in the support frame so the knees fold away from a steep face
    // rather than straight through it. The upper body banks independently.
    let normal = scale(up, dot(up, up).sqrt().recip());
    let frame = Joint::new(unit([-normal[1], normal[0], 0., 1. + normal[2]]), shift);
    let local = frame.inverse();
    for i in [3, 6] {
        p[i] = local.concat(p[i]);
    }
    p[0].p[2] -= 5. * c.landing;
    // Keep the heel and bracing glove in reach, even when standing.
    let seat = [
        -3. + 2. * c.upright,
        (3. - 3. * c.upright) * uphill_side,
        seat_height(c.upright),
    ];
    p[0] = Joint::new(
        towards(p[0].q, turn(Z, 0.32 * uphill_side), weight),
        add(p[0].pos(), scale(sub(seat, p[0].pos()), weight)),
    );
    stand(p, weight, free_leg);
    for j in &mut p[..7] {
        *j = frame.concat(*j);
    }
    let chest = p[0].transform([0., 0., 4.]);
    pivot(&mut p[7..], lean, chest);
    if !c.carry && (c.air > 0. || c.landing > 0.) {
        for (i, side) in [(11, 1.), (14, -1.)] {
            if c.landing > 0. {
                let q = product(turn(X, side * 0.35 * c.landing), turn(Y, -0.3 * c.landing));
                let shoulder = p[i].pos();
                pivot(&mut p[i..i + 3], q, shoulder);
            }
            // Offset the two shoulders and trail each elbow behind its
            // shoulder. Aim for absolute angles: adding to a raised arm
            // (e.g. on a duck jump) would sweep it over the helmet.
            let phase = c.orbit + if side < 0. { 2.45 } else { 0. };
            let (sin, cos) = phase.sin_cos();
            let radius = 6. + 8. * c.strafe.abs();
            let spread = side * (57. - 6. * rise + 0.72 * radius * cos) - 11. * c.strafe;
            let upper = product(
                turn(Z, (10. * side + radius * cos).to_radians()),
                product(
                    turn(Y, (8. + radius * sin).to_radians()),
                    turn(X, spread.to_radians()),
                ),
            );
            let curl = -23. + radius * 0.65 * (phase - 0.65).sin();
            let lower = product(
                upper,
                product(turn(Y, curl.to_radians()), turn(X, side * 0.12)),
            );
            for (j, goal) in (i..i + 3).zip([upper, lower, lower]) {
                p[j].q = towards(p[j].q, goal, c.air);
            }
            attach(p, i + 1, i, [0., 0., -11.]);
            attach(p, i + 2, i + 1, [0., 0., -11.]);
        }
    }
    if weight > 0. {
        brace::upper(p, frame, uphill_side, weight, c);
    }
    brace::scrape(p, c, feet, uphill_side)
}

pub(super) fn legs(p: &mut Pose, weight: f32) {
    stand(p, weight, [0.; 2]);
}
/// `free`: a leg that carries nothing may be lifted as high as the hip.
fn stand(p: &mut Pose, weight: f32, free: [f32; 2]) {
    // Intersect both legs' vertical reach intervals before compromising
    // either plant. Keep ankles below their hips so the knee pole is defined.
    // Ease off full extension as the knees take the load.
    let max_reach = 27. - weight;
    let mut lower: f32 = -12.;
    let mut upper: f32 = 12.;
    for (i, side) in [(1, 1.), (4, -1.)] {
        attach(p, i, 0, [0., 5. * side, -1.]);
        let [x, y, z] = sub(p[i + 2].pos(), p[i].pos());
        lower = lower.max(z + 5. - 40. * free[i / 4]);
        upper = upper.min(z + (max_reach * max_reach - x * x - y * y).max(0.).sqrt());
    }
    let dz = 0f32.min(upper).max(lower).min(12.);
    p[0].p[2] += dz;
    for (i, side) in [(1, 1.), (4, -1.)] {
        p[i].p[2] += dz;
        // An impossible step or ledge releases the lower boot, never a link.
        let mut delta = sub(p[i + 2].pos(), p[i].pos());
        delta[2] = delta[2].min(40. * free[i / 4] - 5.);
        let reach = dot(delta, delta).sqrt().max(max_reach);
        let pos = add(p[i].pos(), scale(delta, max_reach / reach));
        p[i + 2] = Joint::new(p[i + 2].q, pos);
        let pole = p[0].rotate([1., side * 0.42 * weight, 0.]);
        bend(p, i, 13.5, pole);
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Node, Target, landing::Forecast};
use std::collections::BTreeSet;
use wosnext::simulation::Player;

fn score(p: Player, t: Target) -> [f32; 3] {
    let [x, y, z] = t.delta(p);
    let [u, v, w] = p.vel;
    let d = (x * x + y * y).sqrt().max(1.);
    let closing = (x * u + y * v) / d;
    let across = (x * v - y * u).abs() / d;
    let height = z - p.vel[2].max(0.).powi(2) / 1600.;
    let energy = (u * u + v * v + w * w) / 1600. - z;
    let near = (1. - d / 1200.).clamp(0., 1.);
    let cost = d + height.max(0.) * (0.6 + 2. * near) + near * z.abs() * 0.6;
    [
        cost - closing * 0.36 + across * 0.12,
        cost - energy * 0.85 - closing * 0.1,
        cost - 0.22 * w - 0.35 * p.speed(),
    ]
}

pub(super) fn cell(p: Player) -> [i32; 6] {
    let [x, y, z] = p.pos;
    let [u, v, w] = p.vel;
    [x / 96., y / 96., z / 64., u / 100., v / 100., w / 100.].map(|a| a.floor() as i32)
}

// A coarse corridor and the direction of travel distinguish different
// approaches even when several paths are currently aiming at the same gate.
pub(super) fn corridor(p: Player) -> [i32; 4] {
    let [x, y, z] = p.pos;
    let sector = (p.vel[1].atan2(p.vel[0]) / std::f32::consts::FRAC_PI_4).round() as i32;
    [
        (x / 640.).floor() as i32,
        (y / 640.).floor() as i32,
        (z / 384.).floor() as i32,
        sector.rem_euclid(8),
    ]
}

pub(super) fn keep(
    nodes: Vec<Node>,
    target: Target,
    width: usize,
    forecast: &Forecast<'_>,
) -> Vec<Node> {
    select(nodes, target, width, forecast, false, 0).0
}

pub(super) fn select(
    nodes: Vec<Node>,
    target: Target,
    width: usize,
    forecast: &Forecast<'_>,
    diversify: bool,
    spare: usize,
) -> (Vec<Node>, Vec<Node>, usize) {
    let scores: Vec<_> = nodes
        .iter()
        .map(|n| {
            let p = n.state.p;
            let [forward, energy, up] = score(p, target);
            // Gradually turn off landing pressure close to the gate: flying
            // straight through is better than finding another surface there.
            let risk = forecast.penalty(p) * ((target.distance(p) - 400.) / 700.).clamp(0., 1.);
            let miss = target.passage.map_or(0., |passage| passage.miss(p));
            let arc = target.passage.map_or(0., |passage| passage.lift_deficit(p));
            [
                forward + 0.8 * risk + 1.5 * miss,
                energy + 0.5 * risk,
                up + 0.1 * risk + arc,
            ]
        })
        .collect();
    let mut order = [0, 1, 2].map(|axis| {
        let mut indexes: Vec<_> = (0..nodes.len()).collect();
        indexes.sort_by(|&i, &j| scores[i][axis].total_cmp(&scores[j][axis]));
        indexes.into_iter()
    });
    let mut seen = BTreeSet::new();
    let mut selected = vec![false; nodes.len()];
    let mut routes = BTreeSet::new();
    // Distinct ramp chains must not collapse just because they reach the
    // same coarse airspace. Fine-cell deduplication still applies throughout.
    let route = |i: usize| (nodes[i].via, corridor(nodes[i].state.p));
    let alternatives = if diversify || spare > 0 {
        order[0].as_slice().to_vec()
    } else {
        Vec::new()
    };
    let mut taken = 0;
    if diversify {
        // Limit this quota so a bad but distant branch cannot crowd out
        // the ordinary forward/energy/lift winners.
        for &i in &alternatives {
            let key = route(i);
            if !routes.contains(&key) && seen.insert(cell(nodes[i].state.p)) {
                selected[i] = true;
                routes.insert(key);
                taken += 1;
                if taken >= width / 3 {
                    break;
                }
            }
        }
    }
    // A pure distance sort tends to fill the beam with nearly identical
    // low, fast lines. Give every fourth slot to energy and one to lift.
    for axis in [0, 1, 0, 2].into_iter().cycle().take(width - taken) {
        let Some(i) = order[axis].find(|&i| seen.insert(cell(nodes[i].state.p))) else {
            break;
        };
        selected[i] = true;
        if diversify || spare > 0 {
            routes.insert(route(i));
        }
    }
    let kept_routes = routes.len();
    // Save exact unused nodes ranked by merit, one per coarse corridor
    // before filling from distinct fine cells. Preserve original tie order.
    let mut reserve = BTreeSet::new();
    if spare > 0 {
        for distinct in [true, false] {
            for &i in &alternatives {
                if reserve.len() >= spare {
                    break;
                }
                let key = route(i);
                if (!distinct || !routes.contains(&key)) && seen.insert(cell(nodes[i].state.p)) {
                    reserve.insert(i);
                    routes.insert(key);
                }
            }
        }
    }
    let mut live = Vec::with_capacity(width);
    let mut backups = Vec::with_capacity(reserve.len());
    for (i, n) in nodes.into_iter().enumerate() {
        if selected[i] {
            live.push(n);
        } else if reserve.contains(&i) {
            backups.push(n);
        }
    }
    (live, backups, kept_routes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nearby_steering_shares_a_lane_but_different_headings_and_heights_do_not() {
        let mut p = Player {
            pos: [123., 456., 30.],
            vel: [1000., 1., 0.],
            ..Player::default()
        };
        let lane = corridor(p);
        p.vel[1] = -1.;
        assert_eq!(corridor(p), lane);
        p.vel[0] = -1000.;
        assert_ne!(corridor(p), lane);
        p.vel[0] = 1000.;
        p.pos[2] += 500.;
        assert_ne!(corridor(p), lane);
    }
}

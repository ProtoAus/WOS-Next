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

fn cell(p: Player) -> [i32; 6] {
    let [x, y, z] = p.pos;
    let [u, v, w] = p.vel;
    [x / 96., y / 96., z / 64., u / 100., v / 100., w / 100.].map(|a| a.floor() as i32)
}

pub(super) fn keep(
    mut nodes: Vec<Node>,
    target: Target,
    width: usize,
    forecast: &Forecast<'_>,
) -> Vec<Node> {
    let scores: Vec<_> = nodes
        .iter()
        .map(|n| {
            let p = n.state.p;
            let [forward, energy, up] = score(p, target);
            // Gradually turn off landing pressure close to the gate: flying
            // straight through is better than finding another surface there.
            let risk = forecast.penalty(p) * ((target.distance(p) - 400.) / 700.).clamp(0., 1.);
            [forward + 0.8 * risk, energy + 0.5 * risk, up + 0.1 * risk]
        })
        .collect();
    let mut order = [0, 1, 2].map(|axis| {
        let mut indexes: Vec<_> = (0..nodes.len()).collect();
        indexes.sort_by(|&i, &j| scores[i][axis].total_cmp(&scores[j][axis]));
        indexes.into_iter()
    });
    let mut seen = BTreeSet::new();
    let mut selected = vec![false; nodes.len()];
    // A pure distance sort tends to fill the beam with nearly identical
    // low, fast lines. Give every fourth slot to energy and one to lift.
    for axis in [0, 1, 0, 2].into_iter().cycle().take(width) {
        let Some(i) = order[axis].find(|&i| seen.insert(cell(nodes[i].state.p))) else {
            break;
        };
        selected[i] = true;
    }
    let mut flags = selected.into_iter();
    nodes.retain(|_| flags.next().unwrap());
    nodes
}

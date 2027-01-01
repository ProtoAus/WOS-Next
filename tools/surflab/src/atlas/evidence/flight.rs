// SPDX-License-Identifier: GPL-2.0-or-later
//! Test a short traversal with entirely synthetic controls after an observed launch.
//! The launch state is known. Future reference positions, times and inputs are not.
use super::super::{Atlas, Chart, add, dot, len, mul, sub};
use super::{Id, endpoint};
use crate::{
    adviser::SPAN,
    sim::{Engine, Guide, Sample},
};
use std::collections::{BTreeMap, BTreeSet};
use wosnext::{
    Result,
    commands::Input,
    simulation::{Cmd, Player},
};
const STEPS: usize = 128;
const HOLD: usize = 8;
const BUDGET: usize = 4;
impl Atlas {
    // Score a hypothetical gravity-only path (zero steering and no obstruction).
    // Nearest approach to the finite face, not a point on its infinite plane.
    pub(super) fn flight(&self, source: usize, launch: &Player) -> Vec<usize> {
        let cmd = Cmd::native_defaults();
        let pos = launch.pos.map(f64::from);
        let vel = launch.vel.map(f64::from);
        let horizon = STEPS as f64 * f64::from(cmd.dt);
        let mut rows = vec![];
        for (i, node) in self.patches.iter().enumerate() {
            if !self.in_range(source, i) {
                continue;
            }
            let mut cost = f64::INFINITY;
            for &side in &node.members {
                let f = &self.faces[side];
                let normal = f.plane.n;
                let g = f64::from(cmd.gravity) * normal[2];
                let gap = f.plane.gap(pos) - f.plane.support();
                let toward = dot(normal, vel);
                // Positive descending intersection, or point of closest plane approach.
                let delta = toward * toward + 2. * g * gap;
                let root = (toward + delta.max(0.).sqrt()) / g;
                let t = root.clamp(0., horizon);
                let feet = add(
                    add(pos, mul(vel, t)),
                    [0., 0., -0.5 * f64::from(cmd.gravity) * t * t],
                );
                let touching = sub(feet, mul(normal, f.plane.support()));
                let miss = len(sub(touching, f.nearest(touching)));
                let penalty = if root <= 0. || delta < 0. { 256. } else { 0. };
                cost = cost.min(miss + penalty + t * 15.);
            }
            rows.push((i, cost));
        }
        rows.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        rows.into_iter().take(8).map(|a| a.0).collect()
    }
}
fn control(launch: Player, p: Player, turn: f32, k: usize, policy: usize) -> Result<Input> {
    let yaw = |p: Player| p.vel[1].atan2(p.vel[0]).to_degrees();
    let direction = if policy == 0 { yaw(launch) } else { yaw(p) };
    let angle = direction + 90. * turn.signum();
    let held = (k as f32) < turn.abs();
    let duck = match policy {
        0 | 1 => launch.ducked,
        2 => 0,
        _ => 1,
    };
    let cmd = Cmd {
        forward: if held { 450. } else { 0. },
        duck,
        ..Cmd::default()
    };
    Input::capture([0., angle], &cmd)
}
fn landing(atlas: &Atlas, frames: &[Sample]) -> Option<usize> {
    let begin = frames.iter().position(|s| s.p.boarding != 0)?;
    let part = frames.get(begin..begin + HOLD)?;
    if part.iter().any(|s| s.p.boarding == 0) {
        return None;
    }
    let ids: Vec<_> = part[..4]
        .iter()
        .map(|s| atlas.identify(&s.p, s.normal))
        .collect();
    if let Id::Patch(j) = endpoint(&ids, true) {
        Some(j)
    } else {
        None
    }
}

impl Chart {
    pub fn explore(&self, engine: &mut Engine, g: &Guide) -> Result<()> {
        for (policy, label) in ["constant", "feedback", "standing", "duck"]
            .into_iter()
            .enumerate()
        {
            println!("policy={label}");
            self.evaluate_bank(engine, g, policy)?;
        }
        Ok(())
    }
    fn evaluate_bank(&self, engine: &mut Engine, g: &Guide, policy: usize) -> Result<()> {
        let mut approaches = 0;
        let mut offered = 0;
        let mut tested = 0;
        let mut landed = 0;
        let mut revisits = 0;
        let mut seen = BTreeSet::new();
        let mut coverage = [[0; 3]; 4];
        let mut guided = [0; 4];
        let mut costs = [0; 4];
        let before = engine.steps;
        for (&key, at) in &g.starts {
            let k = key - SPAN - 1;
            let p = at.p;
            if p.boarding != 0
                || p.grounded != 0
                || p.speed() < 1.
                || p.teleports != g.frames[k - 1].teleports
            {
                continue;
            }
            let ids: Vec<_> = (k - 4..k)
                .map(|tick| self.atlas.identify(&g.frames[tick], g.normals[tick]))
                .collect();
            let Id::Patch(a) = endpoint(&ids, false) else {
                continue;
            };
            approaches += 1;
            let links = &self.graph[a];
            let flight = self.atlas.flight(a, &p);
            let methods = [&links.random, &links.near, &links.surface, &flight];
            // Same open-loop bank per launch. Each policy gets the same number of
            // steering slots aimed toward its top-ranked targets. Native rollouts
            // below also check the whole bank so ranking misses aren't hidden.
            let menu = [0., -6., 6., -16., 16., -32., 32., -64., 64.];
            let mut actions = vec![];
            for method in &methods {
                let mut slots = vec![];
                for &target in method.iter().take(BUDGET) {
                    let d = sub(self.atlas.patches[target].centre, p.pos.map(f64::from));
                    let yaw = d[1].atan2(d[0]) - f64::from(p.vel[1]).atan2(f64::from(p.vel[0]));
                    let angle = (yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                        - std::f64::consts::PI;
                    let desired = angle * f64::from(p.speed()) / 30.;
                    let i = (0..menu.len())
                        .filter(|i| !slots.contains(i))
                        .min_by(|&i, &j| {
                            (f64::from(menu[i]) - desired)
                                .abs()
                                .total_cmp(&(f64::from(menu[j]) - desired).abs())
                        })
                        .unwrap();
                    slots.push(i);
                }
                actions.push(slots);
            }
            let mut results = BTreeMap::new();
            for (j, turn) in menu.into_iter().enumerate() {
                let origin = engine.steps;
                let proposal = |player, tick| control(p, player, turn, tick, policy);
                let frames = engine.launch(at, k, g.zero, STEPS, proposal)?;
                let step_cost = engine.steps - origin;
                let next = landing(&self.atlas, &frames);
                // Rewind and independently replay a successful local continuation.
                if let Some(b) = next {
                    let again = engine.launch(at, k, g.zero, STEPS, proposal)?;
                    if again != frames || landing(&self.atlas, &again) != Some(b) {
                        return Err("non-repeatable landing".into());
                    }
                    if a == b {
                        revisits += 1;
                    } else {
                        landed += 1;
                        seen.insert((a, b));
                    }
                }
                results.insert(j, (next, step_cost));
                tested += 1;
            }
            let distinct: BTreeSet<_> = results
                .values()
                .filter_map(|&(next, _)| next)
                .filter(|&t| t != a)
                .collect();
            offered += distinct.len();
            for (m, method) in methods.iter().enumerate() {
                for (q, budget) in [1, 4, 8].into_iter().enumerate() {
                    coverage[m][q] += method
                        .iter()
                        .take(budget)
                        .filter(|t| distinct.contains(t))
                        .count();
                }
                for &j in &actions[m] {
                    let (dest, work) = results[&j];
                    costs[m] += work;
                    if let Some(b) = dest
                        && method.iter().take(BUDGET).any(|&n| n == b)
                    {
                        guided[m] += 1;
                    }
                }
            }
            println!(
                "source={a} launch={} distinct_landing_patches={distinct:?}",
                k - g.zero
            );
        }
        println!(
            "launches={} usable={approaches} trials={tested} new_patch_landings={landed} revisits={revisits} destinations={offered} unique_edges={} steps_with_rechecks={}",
            g.starts.len(),
            seen.len(),
            engine.steps - before
        );
        for (i, label) in ["Shuffle", "Proximity", "Surface", "Ballistic"]
            .iter()
            .enumerate()
        {
            let [one, four, eight] = coverage[i];
            println!(
                "{label} k1={one} k4={four} k8={eight} guided={} logical_steps={}",
                guided[i], costs[i]
            );
        }
        Ok(())
    }
}

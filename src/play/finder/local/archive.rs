// SPDX-License-Identifier: GPL-2.0-or-later
//! For legs where the winning line looks worse for a while. A beam advances
//! all its riders together and drops whoever is behind. This keeps the most
//! energetic rider seen in every place, direction and speed, for the whole
//! leg, and returns to the ones it has tried least.
use super::steering::Sampler;
use super::*;
use std::collections::HashMap;

type Key = ([i16; 3], i8, i8, i8);
pub(super) struct Archive {
    nodes: Vec<Node>,
    visits: Vec<u32>,
    cells: HashMap<Key, usize>,
    /// Coarser cells fill slower: patience traded against precision.
    grain: f32,
}
/// A node with its snapshot and inputs takes about 2.5 KB.
const LIMIT: usize = 120_000;
/// Stretches of a leg that are sampled and thinned separately.
const PARTS: usize = 40;
fn energy(n: &Node, gravity: f32) -> f32 {
    n.p.mechanical_energy(gravity)
}

impl Archive {
    pub fn new(grain: f32) -> Self {
        Self {
            nodes: vec![],
            visits: vec![],
            cells: HashMap::new(),
            grain,
        }
    }
    /// The same riders in other cells, scored again for a new plan.
    pub fn rebuild(self, grain: f32, mut rank: impl FnMut(&mut Node)) -> Self {
        let mut out = Self::new(grain);
        for mut n in self.nodes {
            rank(&mut n);
            out.add(n);
        }
        out
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    fn key(&self, n: &Node) -> Key {
        let p = n.p;
        let speed = p.speed();
        let sector = if speed < 40. {
            -1
        } else {
            (p.vel[1].atan2(p.vel[0]) / std::f32::consts::FRAC_PI_8).round() as i8
        };
        (
            p.pos.map(|v| (v / self.grain).floor() as i16),
            sector,
            (speed / 160.).min(100.) as i8,
            (p.vel[2] / 220.).round().clamp(-100., 100.) as i8,
        )
    }
    /// True when a rider got somewhere new, or got there clearly better.
    pub fn add(&mut self, n: Node) -> bool {
        let key = self.key(&n);
        if let Some(&i) = self.cells.get(&key) {
            let old = &self.nodes[i];
            // A departed clock always beats one still waiting on the pad.
            let better = (n.zero.is_some(), n.worth) > (old.zero.is_some(), old.worth + 3.);
            if better {
                // Everything after this place can now be done better too, so
                // it is almost as good as new.
                self.visits[i] /= 2;
                self.nodes[i] = n;
            }
            return better;
        }
        if self.nodes.len() >= LIMIT {
            self.thin();
        }
        self.cells.insert(key, self.nodes.len());
        self.nodes.push(n);
        self.visits.push(0);
        true
    }
    /// Out of room: drop the less energetic half of every stretch of the leg.
    fn thin(&mut self) {
        let part = self.parts();
        let mut parts = vec![vec![]; PARTS];
        for (i, n) in self.nodes.iter().enumerate() {
            parts[part(n.way)].push((n.worth, i));
        }
        let mut keep = vec![false; self.nodes.len()];
        for list in &mut parts {
            list.sort_by(|a, b| b.0.total_cmp(&a.0));
            for &(_, i) in &list[..list.len().div_ceil(2)] {
                keep[i] = true;
            }
        }
        let nodes = std::mem::take(&mut self.nodes);
        let visits = std::mem::take(&mut self.visits);
        self.cells.clear();
        for ((n, count), _) in nodes.into_iter().zip(visits).zip(keep).filter(|e| e.1) {
            self.cells.insert(self.key(&n), self.nodes.len());
            self.nodes.push(n);
            self.visits.push(count);
        }
    }
    /// The best approaches, no two from the same place at the same pace.
    pub fn nearest(&self, count: usize) -> Vec<Node> {
        let mut order: Vec<&Node> = self.nodes.iter().filter(|n| n.zero.is_some()).collect();
        order.sort_by(|a, b| a.reach.total_cmp(&b.reach));
        let mut places = BTreeSet::new();
        let mut out = vec![];
        for n in order {
            let place = (
                n.p.pos.map(|v| (v / 200.).floor() as i32),
                n.p.vel.map(|v| (v / 200.).round() as i32),
            );
            if out.len() < count && places.insert(place) {
                out.push(guided::clone(n));
            }
        }
        out
    }
    /// Someone going the same way through the same place with more energy.
    pub fn better(&self, p: &Player, gravity: f32) -> Option<&Node> {
        let least = p.mechanical_energy(gravity) + 6.;
        let same = |n: &&Node| {
            let q = n.p;
            distance(q.pos, p.pos) < 90.
                && distance(q.vel, p.vel) < 60. + 0.15 * p.speed()
                && n.zero.is_some()
        };
        let all = self.nodes.iter().filter(same);
        all.map(|n| (energy(n, gravity), n))
            .filter(|e| e.0 > least)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|e| e.1)
    }
    /// For every stretch of the leg, from its start on, the riders with the most
    /// height and speed to spend that can still land somewhere. No two from the same place at the same pace.
    pub fn charged(&self, count: usize, gravity: f32) -> Vec<Vec<Node>> {
        let part = self.parts();
        let mut parts: Vec<Vec<&Node>> = vec![vec![]; PARTS];
        for n in self.nodes.iter().filter(|n| n.alive && n.zero.is_some()) {
            parts[part(n.way)].push(n);
        }
        let pick = |mut all: Vec<&Node>| {
            let mut places = BTreeSet::new();
            let mut out = vec![];
            for lane in 0..2 {
                let value = |n: &Node| {
                    if lane == 0 {
                        energy(n, gravity)
                    } else {
                        n.worth
                    }
                };
                all.sort_by(|a, b| value(b).total_cmp(&value(a)));
                let most = count * (lane + 1) / 2;
                for n in &all {
                    let place = (
                        n.p.pos.map(|v| (v / 150.).floor() as i32),
                        n.p.vel.map(|v| (v / 200.).round() as i32),
                    );
                    if out.len() < most && places.insert(place) {
                        out.push(guided::clone(n));
                    }
                }
            }
            out
        };
        parts
            .into_iter()
            .rev()
            .map(pick)
            .filter(|v| !v.is_empty())
            .collect()
    }
    /// Which stretch of the leg a distance belongs to.
    fn parts(&self) -> impl Fn(f32) -> usize + use<> {
        let ways = self.nodes.iter().map(|n| n.way).filter(|w| *w < 9e5);
        let (least, most) = ways.fold((f32::INFINITY, 0f32), |(a, b), w| (a.min(w), b.max(w)));
        move |w: f32| {
            let t = (w - least) / (most - least).max(1.);
            ((t * PARTS as f32) as usize).min(PARTS - 1)
        }
    }
    /// The next riders to branch from. Half come from anywhere along the leg:
    /// height lost on the second ramp cannot be won back on the last one, so
    /// improving only the front would polish a line that is already too low.
    /// The other half push on from the front.
    pub fn pick(&mut self, count: usize, gravity: f32, random: &mut Sampler) -> Vec<Node> {
        let part = self.parts();
        let mut parts = vec![vec![]; PARTS];
        let power = random.uniform();
        let bored = 15. * (1. + 4. * random.uniform());
        for (i, n) in self.nodes.iter().enumerate() {
            let s = power * energy(n, gravity) + (1. - power) * n.worth
                - bored * (self.visits[i] as f32).sqrt()
                + 50. * random.uniform();
            parts[part(n.way)].push((s, i));
        }
        let filled: Vec<usize> = (0..PARTS).filter(|&i| !parts[i].is_empty()).collect();
        let mut out = vec![];
        for k in 0..count {
            let u = random.uniform();
            let u = if k % 2 == 0 { u } else { u * u * u };
            let list = &mut parts[filled[(u * filled.len() as f32) as usize]];
            let Some(best) = (0..list.len()).max_by(|&a, &b| list[a].0.total_cmp(&list[b].0))
            else {
                continue;
            };
            let (_, i) = list.swap_remove(best);
            self.visits[i] += 1;
            out.push(guided::clone(&self.nodes[i]));
        }
        out
    }
}

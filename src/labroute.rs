// SPDX-License-Identifier: GPL-2.0-or-later
//! How far is the next gate for a surfer, not for a laser pointer?
//!
//! A coarse field over the space a standing rider fits into, solved backwards
//! from the gate. Walls and reset triggers block it, useful teleports are
//! doors, height is dear to gain and cheap to lose, and open air costs more
//! than the space above a ramp. It is a hypothesis about the map: it orders a
//! search and suggests where to steer. The mover, the clock and the final
//! replay still decide everything.
use crate::V;
use std::{collections::BTreeMap, sync::Mutex};

/// What the planner may ask about a map. Feet positions, standing rider.
pub trait Space {
    /// Nothing solid and no reset trigger anywhere near this box. A cheap,
    /// conservative yes: no only means the cell needs individual checks.
    fn vacant(&self, lo: V, hi: V) -> bool;
    /// A rider can move straight from a to b. Same point: fits there.
    fn passes(&self, a: V, b: V) -> bool;
    /// What a rider falling from here meets first, no deeper than `depth`,
    /// and how far down it is.
    fn under(&self, at: V) -> (Under, f32);
    fn depth(&self) -> f32;
    /// Teleports worth taking: entry box and exit.
    fn warps(&self) -> Vec<(V, V, V)> {
        vec![]
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Under {
    /// Close enough to ride. Holds a rider up, or carries them higher.
    Ramp,
    /// A ramp further down: somewhere to fall to.
    Above,
    Floor,
    #[default]
    Nothing,
}

/// Lift is paid for with speed that must first be built up on a ramp.
const CLIMB: f32 = 1.7;
const DROP: f32 = 0.35;
/// Height lost per unit flown without anything to ride. Nobody hovers.
const SINK: f32 = 0.3;
/// A steep face is this far below a rider who is next to it.
const NEAR: f32 = 190.;
/// Cells in one field. About 160 MB at the limit, in the worker only.
const LIMIT: usize = 9_000_000;
/// The most that the next leg may add to one end of a gate.
const BEYOND: f32 = 5000.;
const NONE: u8 = 255;
const WARP: u8 = 254;
const SOLID: u8 = 255;
const UNKNOWN: u8 = 254;
/// The middle of a cell with nothing at all in it. Two of these side by side
/// share a face, an edge or a corner: no need to trace between their centres.
const EMPTY: u8 = 27;

fn span(from: V, to: V) -> f32 {
    glide(from, to, 0.)
}
fn glide(from: V, to: V, sink: f32) -> f32 {
    let [x, y, z] = std::array::from_fn(|i| to[i] - from[i]);
    let z = z + sink * x.hypot(y);
    let z = z * if z > 0. { CLIMB } else { DROP };
    (x * x + y * y + z * z).sqrt()
}
fn step(k: usize) -> [isize; 3] {
    [k % 3, k / 3 % 3, k / 9].map(|i| i as isize - 1)
}

/// Where earlier attempts died or stalled, in map space so a new field can
/// use it. Evidence makes a passage dearer, never impossible: a failure only
/// says something about the speed and height it was tried with.
#[derive(Clone, Default)]
pub struct Evidence(BTreeMap<[i32; 3], f32>);
impl Evidence {
    const BIN: f32 = 384.;
    fn bin(at: V) -> [i32; 3] {
        at.map(|v| (v / Self::BIN).floor() as i32)
    }
    pub fn blame(&mut self, at: V, weight: f32) {
        // The neighbourhood too, or the next plan is the same one, a step
        // to the side.
        let b = Self::bin(at);
        for k in 0..27 {
            let s = step(k);
            let w = self
                .0
                .entry(std::array::from_fn(|i| b[i] + s[i] as i32))
                .or_default();
            *w = (*w + if k == 13 { weight } else { 0.5 * weight }).min(6.);
        }
    }
    fn toll(&self, at: V) -> f32 {
        1. + self.0.get(&Self::bin(at)).copied().unwrap_or(0.)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub struct Field {
    origin: V,
    /// The grid's last cells can stick out of the world. Nobody surfs there.
    end: V,
    size: f32,
    dims: [usize; 3],
    /// Offset of the spot where a rider fits, or SOLID / UNKNOWN.
    spot: Vec<u8>,
    /// What lies below each opened cell. The dearest question, asked once.
    below: Vec<Option<(Under, u16)>>,
    cost: Vec<f32>,
    next: Vec<u8>,
    doors: BTreeMap<u32, u32>,
    /// Which neighbours of a cell are known to be in view, and which not.
    /// Large, and only the next plan for the same leg has a use for it.
    views: Mutex<Vec<[u32; 2]>>,
    pub cells: usize,
}

impl Field {
    /// Solve from `goals` (boxes) back to `start`. None when the gate cannot
    /// be reached at this resolution: the caller keeps its plain distance.
    pub fn solve(
        space: &impl Space,
        world: (V, V),
        start: V,
        goals: &[(V, V)],
        beyond: Option<&dyn Fn(V) -> Option<f32>>,
        evidence: &Evidence,
        like: Option<&Self>,
    ) -> Option<Self> {
        let warps = space.warps();
        // The same space with other costs: what was traced for the earlier
        // plan still holds.
        if let Some(old) = like.filter(|f| f.cell(start).is_some()) {
            let mut f = old.again();
            if f.fill(space, start, goals, beyond, &warps, evidence) {
                return Some(f);
            }
        }
        // Most legs stay near the straight line. Look at the whole map, at a
        // coarser grain, only when the local picture has no way through.
        [Some(5120.), Some(11000.), None]
            .into_iter()
            .find_map(|margin| {
                let mut f = Self::grid(world, start, goals, margin)?;
                f.fill(space, start, goals, beyond, &warps, evidence)
                    .then_some(f)
            })
    }
    fn again(&self) -> Self {
        let cells = self.cost.len();
        let mut views = std::mem::take(&mut *self.views.lock().unwrap());
        views.resize(cells, [0; 2]);
        Self {
            spot: self.spot.clone(),
            below: self.below.clone(),
            cost: vec![f32::INFINITY; cells],
            next: vec![NONE; cells],
            doors: BTreeMap::new(),
            views: Mutex::new(views),
            cells: 0,
            ..*self
        }
    }

    fn grid(world: (V, V), start: V, goals: &[(V, V)], margin: Option<f32>) -> Option<Self> {
        let (mut lo, mut hi) = world;
        if let Some(m) = margin {
            let pad = [m, m, m * 0.6];
            for i in 0..3 {
                let a = goals.iter().map(|g| g.0[i]).fold(start[i], f32::min);
                let b = goals.iter().map(|g| g.1[i]).fold(start[i], f32::max);
                lo[i] = lo[i].max(a - pad[i]);
                hi[i] = hi[i].min(b + pad[i]);
            }
        }
        if (0..3).any(|i| !(hi[i] - lo[i]).is_finite() || hi[i] <= lo[i]) {
            return None;
        }
        for size in [96., 128., 160., 224., 320.] {
            let dims = std::array::from_fn(|i| ((hi[i] - lo[i]) / size).ceil() as usize + 1);
            let cells = dims.iter().product();
            if cells <= LIMIT {
                return Some(Self {
                    origin: lo,
                    end: hi,
                    size,
                    dims,
                    spot: vec![UNKNOWN; cells],
                    below: vec![None; cells],
                    cost: vec![f32::INFINITY; cells],
                    next: vec![NONE; cells],
                    doors: BTreeMap::new(),
                    views: Mutex::new(vec![[0; 2]; cells]),
                    cells: 0,
                });
            }
        }
        None
    }

    fn cell(&self, at: V) -> Option<[usize; 3]> {
        let c: [f32; 3] = std::array::from_fn(|i| ((at[i] - self.origin[i]) / self.size).floor());
        (0..3)
            .all(|i| c[i] >= 0. && c[i] < self.dims[i] as f32)
            .then(|| c.map(|v| v as usize))
    }
    fn index(&self, [x, y, z]: [usize; 3]) -> usize {
        (z * self.dims[1] + y) * self.dims[0] + x
    }
    fn coords(&self, i: usize) -> [usize; 3] {
        let [x, y, _] = self.dims;
        [i % x, i / x % y, i / x / y]
    }
    fn beside(&self, c: [usize; 3], k: usize) -> Option<[usize; 3]> {
        let s = step(k);
        let n: [Option<usize>; 3] =
            std::array::from_fn(|i| c[i].checked_add_signed(s[i]).filter(|&v| v < self.dims[i]));
        Some([n[0]?, n[1]?, n[2]?])
    }
    fn place(&self, c: [usize; 3], spot: u8) -> V {
        let s = step(if spot == EMPTY { 13 } else { spot as usize });
        std::array::from_fn(|i| {
            self.origin[i] + (c[i] as f32 + 0.5 + s[i] as f32 * 0.32) * self.size
        })
    }
    /// Cells this box reaches into, none when it lies outside the grid.
    fn covered(&self, lo: V, hi: V) -> Vec<usize> {
        let span: [std::ops::Range<usize>; 3] = std::array::from_fn(|i| {
            let at = |v: f32| ((v - self.origin[i]) / self.size).clamp(0., self.dims[i] as f32);
            at(lo[i]).floor() as usize..at(hi[i]).ceil() as usize
        });
        let mut out = vec![];
        for z in span[2].clone() {
            for y in span[1].clone() {
                out.extend(span[0].clone().map(|x| self.index([x, y, z])));
            }
        }
        out
    }
    /// Find where a rider fits in a cell, once.
    fn open(&mut self, space: &impl Space, i: usize) -> Option<V> {
        let c = self.coords(i);
        if self.spot[i] == UNKNOWN {
            let centre = self.place(c, 13);
            let half = self.size * 0.5;
            self.spot[i] = if space.vacant(centre.map(|v| v - half), centre.map(|v| v + half)) {
                EMPTY
            } else {
                [13, 22, 4, 12, 14, 10, 16]
                    .into_iter()
                    .chain(0..27)
                    .find(|&k| {
                        let at = self.place(c, k);
                        space.passes(at, at)
                    })
                    .unwrap_or(SOLID)
            };
        }
        if self.spot[i] == SOLID {
            return None;
        }
        let at = self.place(c, self.spot[i]);
        if (0..3).any(|k| at[k] > self.end[k]) {
            self.spot[i] = SOLID;
        }
        (self.spot[i] != SOLID).then_some(at)
    }

    /// What a rider falling from this opened cell meets. Empty cells hand
    /// the question down, so a tall shaft is traced once, at its bottom.
    fn under(&mut self, space: &impl Space, i: usize) -> Under {
        if let Some((known, _)) = self.below[i] {
            return known;
        }
        let layer = self.dims[0] * self.dims[1];
        let limit = (space.depth() / self.size) as usize;
        let mut at = i;
        let mut steps = 0;
        let (kind, deep) = loop {
            if let Some(known) = self.below[at] {
                break known;
            }
            if steps == limit {
                break (Under::Nothing, 0);
            }
            if self.spot[at] != EMPTY || at < layer || self.open(space, at - layer).is_none() {
                let spot = self.place(self.coords(at), self.spot[at]);
                let (kind, drop) = space.under(spot);
                let found = (kind, (drop / 16.).min(4000.) as u16);
                self.below[at] = Some(found);
                break found;
            }
            at -= layer;
            steps += 1;
        };
        let deep = deep + (steps as f32 * self.size / 16.) as u16;
        let kind = match kind {
            Under::Ramp | Under::Above if f32::from(deep) * 16. > NEAR => Under::Above,
            kind => kind,
        };
        self.below[i] = Some((kind, deep));
        kind
    }

    fn fill(
        &mut self,
        space: &impl Space,
        start: V,
        goals: &[(V, V)],
        beyond: Option<&dyn Fn(V) -> Option<f32>>,
        warps: &[(V, V, V)],
        evidence: &Evidence,
    ) -> bool {
        // Buckets instead of a heap: costs only grow, and millions of cells.
        let width = self.size * 0.5;
        let mut queue: Vec<Vec<u32>> = vec![];
        let mut waiting = vec![false; self.cost.len()];
        let push = |queue: &mut Vec<Vec<u32>>, waiting: &mut [bool], cost: f32, i: usize| {
            waiting[i] = true;
            let b = (cost / width) as usize;
            if queue.len() <= b {
                queue.resize_with(b + 1, Vec::new);
            }
            queue[b].push(i as u32);
        };
        // A gate can be thousands of units tall. Cross it where the leg
        // behind it is easiest, not wherever it is touched first.
        let mut seeds = vec![];
        for &(lo, hi) in goals {
            for i in self.covered(lo, hi) {
                if let Some(at) = self.open(space, i) {
                    seeds.push((i, beyond.and_then(|f| f(at))));
                }
            }
        }
        let least = seeds
            .iter()
            .filter_map(|s| s.1)
            .fold(f32::INFINITY, f32::min);
        for (i, rest) in seeds {
            let cost = match rest {
                Some(rest) => (0.8 * (rest - least)).min(BEYOND),
                None if least.is_finite() => BEYOND,
                None => 0.,
            };
            if cost < self.cost[i] {
                self.cost[i] = cost;
                push(&mut queue, &mut waiting, cost, i);
            }
        }
        // Entry cells of each door, looked up when its exit is settled.
        let mut exits: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for (k, &(.., to)) in warps.iter().enumerate() {
            if let Some(c) = self.cell(to) {
                exits.entry(self.index(c) as u32).or_default().push(k);
            }
        }
        let mut views = std::mem::take(self.views.get_mut().unwrap());
        let home = self.cell(start).map(|c| self.index(c));
        let mut stop = f32::INFINITY;
        let mut b = 0;
        while b < queue.len() {
            let Some(i) = queue[b].pop() else {
                b += 1;
                continue;
            };
            let i = i as usize;
            let cost = self.cost[i];
            let c = self.coords(i);
            let here = self.place(c, self.spot[i]);
            if !std::mem::take(&mut waiting[i]) {
                continue; // already expanded at this cost
            }
            if cost > stop {
                break;
            }
            self.cells += 1;
            if let Some(list) = exits.get(&(i as u32)) {
                for &k in list {
                    let (lo, hi, _) = warps[k];
                    for j in self.covered(lo, hi) {
                        if self.open(space, j).is_some() && cost + 64. < self.cost[j] {
                            self.cost[j] = cost + 64.;
                            self.next[j] = WARP;
                            self.doors.insert(j as u32, i as u32);
                            push(&mut queue, &mut waiting, cost + 64., j);
                        }
                    }
                }
            }
            for k in (0..27).filter(|&k| k != 13) {
                let Some(n) = self.beside(c, k) else { continue };
                let j = self.index(n);
                if self.spot[j] == SOLID || self.cost[j] <= cost {
                    continue;
                }
                let Some(from) = self.open(space, j) else {
                    continue;
                };
                let base = cost + span(from, here);
                if base >= self.cost[j] {
                    continue;
                }
                let (toll, sink) = match self.under(space, j) {
                    Under::Ramp => (1., 0.),
                    Under::Above => (1.1, SINK),
                    Under::Floor => (1.4, if self.floored(j) { 0. } else { SINK }),
                    Under::Nothing => (1.7, SINK),
                };
                let total = cost + glide(from, here, sink) * toll * evidence.toll(from);
                let mut view = || {
                    let (known, bit) = (&mut views[i], 1 << k);
                    if (known[0] | known[1]) & bit == 0 {
                        known[usize::from(!space.passes(from, here))] |= bit;
                    }
                    known[0] & bit != 0
                };
                if total < self.cost[j]
                    && (self.spot[i] == EMPTY && self.spot[j] == EMPTY || view())
                {
                    self.cost[j] = total;
                    self.next[j] = (26 - k) as u8;
                    push(&mut queue, &mut waiting, total, j);
                }
            }
            // Keep going a while past the start: a surfer often has to begin
            // by going the wrong way, and that space needs values too.
            if stop.is_infinite() && home == Some(i) {
                stop = cost * 1.15 + 2500.;
            }
        }
        *self.views.get_mut().unwrap() = views;
        // The start itself may sit in a corner its cell centre can't see.
        self.cost(space, start).is_some()
    }

    fn floored(&self, i: usize) -> bool {
        self.below[i].is_some_and(|(_, deep)| f32::from(deep) * 16. < self.size * 0.75)
    }

    fn follow(&self, i: usize) -> Option<usize> {
        match self.next[i] {
            NONE => None,
            WARP => self.doors.get(&(i as u32)).map(|&j| j as usize),
            k => self
                .beside(self.coords(i), k as usize)
                .map(|c| self.index(c)),
        }
    }

    /// The best cell to measure from: this one, or a neighbour in plain view.
    /// Some authors drop the rider in through a tube with no room to either
    /// side, so look a little way down a straight fall as well.
    fn anchor(&self, space: &impl Space, at: V) -> Option<usize> {
        (0..4).find_map(|k| {
            let low = [at[0], at[1], at[2] - 0.75 * k as f32 * self.size];
            if k > 0 && !space.passes(at, low) {
                return None;
            }
            self.nearest(space, low)
        })
    }
    fn nearest(&self, space: &impl Space, at: V) -> Option<usize> {
        let c = self.cell(at)?;
        let usable = |i: usize| {
            self.cost[i].is_finite() && space.passes(at, self.place(self.coords(i), self.spot[i]))
        };
        let own = self.index(c);
        if usable(own) {
            return Some(own);
        }
        let mut near: Vec<_> = (0..27)
            .filter(|&k| k != 13)
            .filter_map(|k| {
                let i = self.index(self.beside(c, k)?);
                self.cost[i].is_finite().then(|| {
                    let to = self.place(self.coords(i), self.spot[i]);
                    (self.cost[i] + span(at, to), i)
                })
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.into_iter().map(|n| n.1).find(|&i| usable(i))
    }

    /// Estimated way left from here. None: outside the map's known space.
    pub fn cost(&self, space: &impl Space, at: V) -> Option<f32> {
        let i = self.anchor(space, at)?;
        // Measure against a cell further along, so the value falls smoothly
        // within a cell instead of in steps of one cell.
        let mut ahead = i;
        for _ in 0..2 {
            if self.next[ahead] == WARP {
                break;
            }
            ahead = self.follow(ahead).unwrap_or(ahead);
        }
        let spot = |i: usize| self.place(self.coords(i), self.spot[i]);
        let mark = spot(ahead);
        Some((self.cost[i] + span(at, mark) - span(spot(i), mark)).max(0.))
    }

    /// A point this far along the route, to aim at. Stops at a teleport.
    pub fn ahead(&self, space: &impl Space, at: V, reach: f32) -> Option<V> {
        let mut i = self.anchor(space, at)?;
        let mut from = at;
        let mut left = reach;
        loop {
            let to = self.place(self.coords(i), self.spot[i]);
            left -= (0..3)
                .map(|k| (to[k] - from[k]).powi(2))
                .sum::<f32>()
                .sqrt();
            from = to;
            if left <= 0. || self.next[i] == WARP {
                return Some(to);
            }
            let Some(n) = self.follow(i) else {
                return Some(to);
            };
            i = n;
        }
    }

    /// The whole estimated route, for reports and tests.
    pub fn path(&self, space: &impl Space, at: V) -> Vec<V> {
        let mut out = vec![];
        let mut i = self.anchor(space, at);
        while let Some(k) = i.filter(|_| out.len() < 4096) {
            out.push(self.place(self.coords(k), self.spot[k]));
            i = self.follow(k);
        }
        out
    }
    pub fn grain(&self) -> f32 {
        self.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Solid boxes, reset boxes and doors. Everything else is open air.
    #[derive(Default)]
    struct Boxes {
        solid: Vec<(V, V)>,
        reset: Vec<(V, V)>,
        ramps: Vec<(V, V)>,
        doors: Vec<(V, V, V)>,
    }
    fn meets(b: &(V, V), lo: V, hi: V) -> bool {
        (0..3).all(|i| lo[i] - 16. < b.1[i] && hi[i] + 16. > b.0[i])
    }
    impl Space for Boxes {
        fn vacant(&self, lo: V, hi: V) -> bool {
            !self
                .solid
                .iter()
                .chain(&self.reset)
                .any(|b| meets(b, lo, hi))
        }
        fn passes(&self, a: V, b: V) -> bool {
            (0..=16).all(|i| {
                let p = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * i as f32 / 16.);
                self.vacant(p, p)
            })
        }
        fn under(&self, at: V) -> (Under, f32) {
            let over = |r: &&(V, V)| {
                (0..2).all(|i| r.0[i] <= at[i] && at[i] <= r.1[i]) && r.1[2] <= at[2] + 8.
            };
            self.ramps
                .iter()
                .find(over)
                .map_or((Under::Nothing, 0.), |r| (Under::Ramp, at[2] - r.1[2]))
        }
        fn depth(&self) -> f32 {
            6000.
        }
        fn warps(&self) -> Vec<(V, V, V)> {
            self.doors.clone()
        }
    }
    const WORLD: (V, V) = ([-3000.; 3], [3000.; 3]);
    const GATE: [(V, V); 1] = [([-200., -200., -2200.], [200., 200., -1900.])];

    #[test]
    fn a_gate_under_the_floor_is_far_away_until_the_edge() {
        // Sandtrap2's opening: standing above the checkpoint is not progress.
        let space = Boxes {
            solid: vec![([-1500., -1500., -100.], [1500., 1500., 0.])],
            ..Default::default()
        };
        let f = Field::solve(
            &space,
            WORLD,
            [0., 0., 50.],
            &GATE,
            None,
            &Evidence::default(),
            None,
        )
        .unwrap();
        let cost = |x: f32, z: f32| f.cost(&space, [x, 0., z]).unwrap();
        assert!(cost(0., 50.) > cost(1000., 50.) + 500.);
        assert!(cost(1000., 50.) > cost(1700., 50.) + 300.);
        assert!(cost(1700., 50.) > cost(1700., -1000.));
        let to = f.ahead(&space, [0., 0., 50.], 900.).unwrap();
        assert!(to[0].abs().max(to[1].abs()) > 600. && to[2] > -200.);
        // Laser distance says the opposite, which is why the bot stood still.
        assert!(1950. < 1950f32.hypot(1700.));
    }

    #[test]
    fn walls_and_resets_block_but_a_door_shortens_the_way() {
        let shut = Boxes {
            solid: vec![([-3000., 900., -3000.], [3000., 1000., 1400.])],
            reset: vec![([-3000., 900., 1400.], [1500., 1000., 3000.])],
            ..Default::default()
        };
        let start = [0., 2000., 0.];
        let long =
            Field::solve(&shut, WORLD, start, &GATE, None, &Evidence::default(), None).unwrap();
        let way = long.path(&shut, start);
        assert!(way.iter().any(|p| p[0] > 1450. && p[2] > 1350.));
        let open = Boxes {
            doors: vec![(
                [-100., 1500., -100.],
                [100., 1700., 100.],
                [0., 500., -1000.],
            )],
            ..shut
        };
        let short =
            Field::solve(&open, WORLD, start, &GATE, None, &Evidence::default(), None).unwrap();
        assert!(short.cost(&open, start).unwrap() < 0.5 * long.cost(&open, start).unwrap());
    }

    #[test]
    fn a_sealed_gate_has_no_route_and_height_is_not_free() {
        let sealed = Boxes {
            solid: vec![([-3000., 900., -3000.], [3000., 1000., 3000.])],
            ..Default::default()
        };
        let at = [0., 2000., 0.];
        assert!(
            Field::solve(&sealed, WORLD, at, &GATE, None, &Evidence::default(), None).is_none()
        );
        let empty = Boxes::default();
        let f = Field::solve(&empty, WORLD, at, &GATE, None, &Evidence::default(), None).unwrap();
        let cost = |z: f32| f.cost(&empty, [0., 1500., z]).unwrap();
        // Below the gate every unit has to be climbed back.
        assert!(cost(-2900.) > cost(-2050.) + 400.);
    }

    #[test]
    fn a_tall_gate_is_crossed_where_the_next_leg_wants_it() {
        let space = Boxes::default();
        let tall = [([-200., -200., -2500.], [200., 200., 2000.])];
        let start = [0., 2400., 0.];
        let high = |at: V| Some(1.7 * (2000. - at[2]));
        let solve = |beyond: Option<&dyn Fn(V) -> Option<f32>>| {
            Field::solve(
                &space,
                WORLD,
                start,
                &tall,
                beyond,
                &Evidence::default(),
                None,
            )
            .unwrap()
        };
        let end = |f: &Field| f.path(&space, start).last().unwrap()[2];
        assert!(end(&solve(None)) < 0.);
        assert!(end(&solve(Some(&high))) > end(&solve(None)) + 400.);
    }

    #[test]
    fn level_flight_over_nothing_costs_more_than_falling_or_riding() {
        let gate = [([-200., -200., 0.], [200., 200., 300.])];
        let from = [0., 2400., 100.];
        let air = Boxes::default();
        // Something to ride is solid, or the field would look right past it.
        let long = vec![([-3000., -3000., -100.], [3000., 3000., -60.])];
        let ride = Boxes {
            ramps: long.clone(),
            solid: long,
            ..Default::default()
        };
        let cost = |s: &Boxes| {
            Field::solve(s, WORLD, from, &gate, None, &Evidence::default(), None)
                .unwrap()
                .cost(s, from)
                .unwrap()
        };
        let (air, ride) = (cost(&air), cost(&ride));
        assert!(air > 1.6 * ride, "{air} {ride}");
    }

    #[test]
    fn ramps_attract_and_evidence_moves_the_next_plan_elsewhere() {
        let space = Boxes {
            ramps: vec![
                ([-3000., 500., -2600.], [-600., 2600., -2500.]),
                ([600., 500., -2600.], [3000., 2600., -2500.]),
            ],
            solid: vec![([-600., 500., -3000.], [600., 600., 3000.])],
            ..Default::default()
        };
        let start = [-250., 2400., 0.];
        let first = Field::solve(
            &space,
            WORLD,
            start,
            &GATE,
            None,
            &Evidence::default(),
            None,
        )
        .unwrap();
        let way = first.path(&space, start);
        assert!(way.iter().any(|p| p[0] < -600.));
        let mut evidence = Evidence::default();
        for p in &way {
            if p[0] < -500. {
                evidence.blame(*p, 2.);
            }
        }
        let second =
            Field::solve(&space, WORLD, start, &GATE, None, &evidence, Some(&first)).unwrap();
        let other = second.path(&space, start);
        assert!(other.iter().any(|p| p[0] > 600.), "{other:?}");
        // Dearer, never forbidden.
        assert!(second.cost(&space, [-1500., 700., 0.]).is_some());
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Compile a bounded, immutable set of convex solids from the same decoded
//! snapshot as rendering. No disk offsets, VM references or BSP tree walks
//! survive into a frame. Queries use a balanced, stackless bounding tree.
use super::*;
use crate::{
    material::{Footing, Footings},
    pack::{Bytes, check},
};
use std::array::from_fn;
mod platforms;
mod probe;
mod sound;
#[cfg(test)]
mod tests;
#[cfg(feature = "box3d")]
mod wreck;

const EPS: f32 = 1. / 32.;
const WORLD: f32 = 1_048_576.;
const BLOCK: usize = 1 | 2 | 8 | 0x4000 | 0x10000; // solid, window, grate, moveable, playerclip
// Compact movement bits from bridge.h, not raw BSP contents.
const WATER: i32 = 1;
const SLIME: i32 = 2;
const LADDER: i32 = 8;
pub(super) const SOLID: i32 = 16;

#[derive(Clone, Copy)]
struct Bounds {
    lo: V,
    hi: V,
}
impl Bounds {
    fn player(height: f32) -> Self {
        Self {
            lo: [-16., -16., 0.],
            hi: [16., 16., height],
        }
    }
    fn sweep(self, a: V, b: V) -> Self {
        Self {
            lo: from_fn(|i| a[i].min(b[i]) + self.lo[i] - EPS),
            hi: from_fn(|i| a[i].max(b[i]) + self.hi[i] + EPS),
        }
    }
    fn overlaps(self, b: Self) -> bool {
        (0..3).all(|i| self.lo[i] <= b.hi[i] && b.lo[i] <= self.hi[i])
    }
    fn union(self, b: Self) -> Self {
        Self {
            lo: from_fn(|i| self.lo[i].min(b.lo[i])),
            hi: from_fn(|i| self.hi[i].max(b.hi[i])),
        }
    }
}
struct Plane {
    normal: V,
    dist: f32,
}
// Older or rotated brushes need not have all six axial bevels. Obtain
// missing bounds from triples of their actual half spaces. A nonnegative
// combination of plane inequalities is itself a conservative inequality;
// use the tightest such combination whose normal is the requested axis.
fn support(planes: &[Plane], axis: usize, sign: f64) -> Result<f32> {
    let u = (axis + 1) % 3;
    let v = (axis + 2) % 3;
    let minor = |a: &Plane, b: &Plane| {
        (a.normal[u] as f64 * b.normal[v] as f64 - a.normal[v] as f64 * b.normal[u] as f64) * sign
    };
    let mut best = f64::INFINITY;
    for (i, a) in planes.iter().enumerate() {
        for (j, b) in planes.iter().enumerate().skip(i + 1) {
            let z = minor(a, b);
            for c in &planes[j + 1..] {
                let (x, y) = (minor(b, c), minor(c, a));
                let det = sign
                    * (x * a.normal[axis] as f64
                        + y * b.normal[axis] as f64
                        + z * c.normal[axis] as f64);
                if det.abs() > 1e-8 && x * det >= 0. && y * det >= 0. && z * det >= 0. {
                    best =
                        best.min((x * a.dist as f64 + y * b.dist as f64 + z * c.dist as f64) / det);
                }
            }
        }
    }
    check(best.abs() < WORLD as f64, "unbounded collision brush")?;
    Ok(best as f32 + EPS)
}
struct Solid {
    bounds: Bounds,
    start: usize,
    end: usize,
    event: Option<usize>,
    contents: i32,
    /// One triangle of the ground. Its first plane is the side to see.
    terrain: bool,
}
struct Node {
    bounds: Bounds,
    skip: usize,
    first: usize,
    count: usize,
}
#[derive(Default)]
pub(crate) struct Hulls {
    nodes: Vec<Node>,
    solids: Vec<Solid>,
    planes: Vec<Plane>,
    // One byte per plane, separate so physics retains its compact plane stride.
    sounds: Vec<Footing>,
    gold: Option<super::gold::Clip>,
    event_root: usize,
    platforms: Option<Box<Hulls>>,
    riders: Vec<Rider>,
}
/// Solids that move with a train, by entity. They pass through nothing they
/// meet and push nobody.
struct Rider {
    train: usize,
    shift: V,
    contact_shift: V,
    hulls: Hulls,
}

pub(super) struct Builder<'a> {
    f: &'a Files,
    surfaces: &'a Footings,
    nodes: Vec<u32>,
    leaves: Vec<u32>,
    brushes: Vec<u32>,
    side: usize,
    index: usize,
    work: usize,
    pass: u32,
    hulls: Hulls,
}
impl<'a> Builder<'a> {
    pub fn new(f: &'a Files, surfaces: &'a Footings) -> Result<Self> {
        let wide = crate::maps::wide(f);
        let side = if f.contains_key("@wide19") { 16 } else { 8 };
        let index = if f.contains_key("@wide17") { 4 } else { 2 };
        let count = |key: &str, stride: usize, max: usize| -> Result<usize> {
            let size = f.get(key).ok_or("missing brush collision lump")?.len();
            check(
                size.is_multiple_of(stride) && size / stride <= max,
                "bad collision lump size",
            )?;
            Ok(size / stride)
        };
        count("17", index, 8 << 20)?;
        count("19", side, 4 << 20)?;
        Ok(Self {
            f,
            surfaces,
            side,
            index,
            pass: 0,
            work: 0,
            nodes: vec![0; count("5", if wide { 48 } else { 32 }, 1 << 20)?],
            leaves: vec![0; count("10", if wide { 56 } else { 32 }, 1 << 20)?],
            brushes: vec![0; count("18", 12, 262144)?],
            hulls: Hulls::default(),
        })
    }
    fn brush(&mut self, id: usize, origin: V, event: Option<usize>) -> Result<()> {
        let mark = self.brushes.get_mut(id).ok_or("bad leaf brush")?;
        if *mark == self.pass {
            return Ok(());
        }
        *mark = self.pass;
        let b = self.f["18"].span(id * 12, 12)?;
        let bits = b.u(8)?;
        let mut contents = 0;
        for (mask, kind) in [
            (BLOCK, SOLID),
            (0x20, WATER),
            (0x10, SLIME),
            (0x20000000, LADDER),
        ] {
            if bits & mask != 0 {
                contents |= kind;
            }
        }
        if event.is_none() && contents == 0 {
            return Ok(());
        }
        let n = b.u(4)?;
        let start = self.hulls.planes.len();
        check(
            (4..=4096).contains(&n) && start + n <= 4 << 20 && self.hulls.solids.len() < 262144,
            "bad convex brush size",
        )?;
        let sides = self.f["19"].span(b.u(0)? * self.side, n * self.side)?;
        let mut bounds = Bounds {
            lo: [-WORLD; 3],
            hi: [WORLD; 3],
        };
        for (slot, side) in sides.chunks_exact(self.side).enumerate() {
            let id = if self.side == 16 {
                side.u(0)?
            } else {
                side.h(0)?
            };
            let p = self.f["1"].span(id * 20, 20)?;
            let normal = p.vec3(0)?;
            let len2 = dot(normal, normal);
            check((0.98..=1.02).contains(&len2), "invalid brush normal")?;
            let inv = 1. / len2.sqrt();
            let normal = scale(normal, inv);
            let dist = p.f(12)? * inv + dot(origin, normal);
            check(dist.abs() < WORLD, "invalid brush distance")?;
            // VBSP puts the six axial bounds first. Some generated edge
            // bevels collapse onto a duplicate axis, at a distance even
            // outside the brush. They must not shrink or invert its box.
            let bevel = side[if self.side == 16 { 12 } else { 6 }] != 0;
            if slot >= 6 && bevel && normal.iter().any(|n| n.abs() == 1.) {
                continue;
            }
            for i in 0..3 {
                if normal[i] == 1. {
                    bounds.hi[i] = bounds.hi[i].min(dist)
                }
                if normal[i] == -1. {
                    bounds.lo[i] = bounds.lo[i].max(-dist)
                }
            }
            self.hulls.planes.push(Plane { normal, dist });
            let texinfo = if self.side == 16 {
                side.u(4)?
            } else {
                side.h(2)?
            };
            self.hulls
                .sounds
                .push(if bevel || (self.side == 8 && texinfo == 0xffff) {
                    Footing::default()
                } else {
                    self.surfaces.get(texinfo, false)
                });
        }
        let end = self.hulls.planes.len();
        for i in 0..3 {
            for sign in [-1., 1.] {
                if (if sign < 0. {
                    -bounds.lo[i]
                } else {
                    bounds.hi[i]
                }) < WORLD
                {
                    continue;
                }
                check(
                    n <= 96 && self.hulls.planes.len() < 4 << 20,
                    "missing bevel budget",
                )?;
                self.work += n * n * n / 6;
                check(self.work <= 16 << 20, "collision bevel budget")?;
                let dist = support(&self.hulls.planes[start..end], i, sign)?;
                if sign < 0. {
                    bounds.lo[i] = -dist;
                } else {
                    bounds.hi[i] = dist;
                }
                let mut normal = ZERO;
                normal[i] = sign as f32;
                self.hulls.planes.push(Plane { normal, dist });
                self.hulls.sounds.push(Footing::default());
            }
            if bounds.lo[i] > bounds.hi[i] {
                // Contradictory parallel planes enclose the empty set (seen
                // in compiled bevel debris). Never swap them or widen a
                // zero-volume remnant into a wall with the player's hull.
                self.hulls.planes.truncate(start);
                self.hulls.sounds.truncate(start);
                return Ok(());
            }
        }
        self.hulls.solids.push(Solid {
            bounds,
            start,
            end: self.hulls.planes.len(),
            event,
            contents,
            terrain: false,
        });
        Ok(())
    }
    /// The middle of a model's box, where its entity stands.
    pub fn middle(&self, model: usize, origin: V) -> Result<V> {
        let at = model.checked_mul(48).ok_or("bad model id")?;
        let (lo, hi) = (self.f["14"].vec3(at)?, self.f["14"].vec3(at + 12)?);
        Ok(add(origin, scale(add(lo, hi), 0.5)))
    }
    pub fn model(&mut self, model: usize, origin: V, event: Option<usize>) -> Result<()> {
        self.pass += 1;
        let head = self.f["14"].i(model
            .checked_mul(48)
            .and_then(|i| i.checked_add(36))
            .ok_or("bad model id")?)?;
        let wide = crate::maps::wide(self.f);
        let mut stack = vec![head];
        while let Some(id) = stack.pop() {
            self.work += 1;
            check(self.work <= 16 << 20, "collision tree budget")?;
            if id >= 0 {
                let mark = self
                    .nodes
                    .get_mut(id as usize)
                    .ok_or("bad collision node")?;
                check(*mark != self.pass, "cyclic collision tree")?;
                *mark = self.pass;
                let at = id as usize * if wide { 48 } else { 32 };
                stack.extend([self.f["5"].i(at + 4)?, self.f["5"].i(at + 8)?]);
            } else {
                let id = (!id) as usize;
                let mark = self.leaves.get_mut(id).ok_or("bad collision leaf")?;
                if *mark == self.pass {
                    continue;
                }
                *mark = self.pass;
                let leaves = &self.f["10"];
                let (first, n) = if wide {
                    (leaves.u(id * 56 + 44)?, leaves.u(id * 56 + 48)?)
                } else {
                    (leaves.h(id * 32 + 24)?, leaves.h(id * 32 + 26)?)
                };
                self.work += n;
                check(self.work <= 16 << 20, "collision reference budget")?;
                let refs = self.f["17"].span(first * self.index, n * self.index)?;
                for r in refs.chunks_exact(self.index) {
                    self.brush(
                        if self.index == 4 { r.u(0)? } else { r.h(0)? },
                        origin,
                        event,
                    )?;
                }
            }
        }
        Ok(())
    }
    /// Solid models in the map, at their exact shape. A map is still good to
    /// play without them.
    pub fn props(&mut self) {
        let batches = crate::scene::pieces(self.f).unwrap_or_else(|e| {
            eprintln!("models are not solid: {e}");
            vec![]
        });
        for batch in batches {
            for piece in batch.list {
                let start = self.hulls.planes.len();
                if start + piece.planes.len() > 4 << 20 || self.hulls.solids.len() >= 262_144 {
                    eprintln!("too many solid models: the rest can be walked through");
                    return;
                }
                let planes = &batch.planes[piece.planes];
                let planes = planes.iter().map(|&(normal, dist)| Plane { normal, dist });
                self.hulls.planes.extend(planes);
                self.hulls
                    .sounds
                    .resize(self.hulls.planes.len(), piece.sound);
                self.hulls.solids.push(Solid {
                    bounds: Bounds {
                        lo: piece.lo,
                        hi: piece.hi,
                    },
                    start,
                    end: self.hulls.planes.len(),
                    event: None,
                    contents: SOLID,
                    terrain: false,
                });
            }
        }
    }
    pub fn finish(mut self) -> Result<Hulls> {
        check(
            self.hulls
                .solids
                .iter()
                .any(|b| b.event.is_none() && b.contents & SOLID != 0),
            "no solid brush collision; use --preview",
        )?;
        // Trigger volumes often span the entire course. They should not
        // enlarge or be visited by the many solid traces in each tick.
        let solids = &mut self.hulls.solids;
        let mut split = 0;
        for i in 0..solids.len() {
            if solids[i].event.is_none() {
                solids.swap(i, split);
                split += 1;
            }
        }
        let triggers = solids.len() - split;
        self.hulls.build(0, split);
        self.hulls.event_root = self.hulls.nodes.len();
        if triggers > 0 {
            self.hulls.build(split, triggers);
        }
        Ok(self.hulls)
    }
}

pub(super) struct Hit {
    pub time: f32,
    // Select a face at actual contact, then return a backed-off time. Using
    // the safety margin to rank hits makes grazing faces win through corners.
    pub contact: f32,
    pub normal: V,
    pub distance: f32,
    pub contents: i32,
    pub stuck: bool,
    pub all_solid: bool,
    pub(super) sound: Footing,
}
impl Default for Hit {
    fn default() -> Self {
        Self {
            time: 1.,
            contact: f32::INFINITY,
            normal: ZERO,
            distance: 0.,
            contents: 0,
            stuck: false,
            all_solid: false,
            sound: Footing::default(),
        }
    }
}
impl Hit {
    /// Take what another set of solids, moved by so much, has in the way.
    fn nearer(&mut self, other: Self, shift: V) {
        let stuck = self.stuck || other.stuck;
        if other.all_solid
            || !self.all_solid
                && (other.contact < self.contact
                    || other.stuck && other.contact > 1. && self.contact > 1.)
        {
            *self = Self {
                distance: other.distance + dot(shift, other.normal),
                ..other
            };
        }
        self.stuck = stuck;
    }
}
impl Hulls {
    pub(super) fn from_gold(gold: super::gold::Clip) -> Self {
        Self {
            gold: Some(gold),
            ..Default::default()
        }
    }
    fn build(&mut self, first: usize, count: usize) {
        let slice = &mut self.solids[first..first + count];
        let bounds = slice.iter().fold(slice[0].bounds, |a, b| a.union(b.bounds));
        let i = self.nodes.len();
        self.nodes.push(Node {
            bounds,
            skip: 0,
            first,
            count,
        });
        if count > 6 {
            let size = sub(bounds.hi, bounds.lo);
            let axis = (0..3).max_by(|&a, &b| size[a].total_cmp(&size[b])).unwrap();
            let centre = |b: &Solid| b.bounds.hi[axis] + b.bounds.lo[axis];
            slice.select_nth_unstable_by(count / 2, |a, b| centre(a).total_cmp(&centre(b)));
            self.nodes[i].count = 0;
            self.build(first, count / 2);
            self.build(first + count / 2, count - count / 2);
        }
        self.nodes[i].skip = self.nodes.len();
    }
    fn query<'a>(
        &'a self,
        bounds: Bounds,
        events: bool,
        visit: impl FnMut(&'a Solid, &'a [Plane]),
    ) {
        self.visit(bounds, events, &mut Budget::<false>(0), visit);
    }
    fn visit<'a, const AUDIO: bool>(
        &'a self,
        bounds: Bounds,
        events: bool,
        budget: &mut Budget<AUDIO>,
        mut visit: impl FnMut(&'a Solid, &'a [Plane]),
    ) {
        let (mut i, end) = if events {
            (self.event_root, self.nodes.len())
        } else {
            (0, self.event_root)
        };
        while i < end && budget.take(1) {
            let node = &self.nodes[i];
            if !bounds.overlaps(node.bounds) {
                i = node.skip;
                continue;
            }
            for b in &self.solids[node.first..node.first + node.count] {
                if bounds.overlaps(b.bounds) {
                    if !budget.take(b.end - b.start) {
                        return;
                    }
                    visit(b, &self.planes[b.start..b.end]);
                }
            }
            i += 1;
        }
    }
    pub(super) fn add_rider(
        &mut self,
        f: &Files,
        e: &Entity,
        train: usize,
        surfaces: &Footings,
    ) -> Result<()> {
        let id = field(e, "model").strip_prefix('*').map(str::parse);
        if let Some(Ok(id)) = id
            && field(e, "solidity") != "1"
            && field(e, "StartDisabled") != "1"
        {
            let mut builder = Builder::new(f, surfaces)?;
            builder.model(id, vector(e, "origin").unwrap_or(ZERO), None)?;
            if !builder.hulls.solids.is_empty() {
                self.riders.push(Rider {
                    train,
                    shift: ZERO,
                    contact_shift: ZERO,
                    hulls: builder.finish()?,
                });
            }
        }
        Ok(())
    }
    pub(super) fn ride(&mut self, trains: impl Iterator<Item = (usize, V)>) {
        self.position_trains(trains, false);
    }
    // Audio observes the completed tick. Keep the transform used in movement,
    // not the one that logic just advanced to for the next tick.
    pub(super) fn position_trains(
        &mut self,
        trains: impl Iterator<Item = (usize, V)>,
        moved: bool,
    ) {
        if self.riders.is_empty() {
            return;
        }
        for (train, shift) in trains {
            for r in self.riders.iter_mut().filter(|r| r.train == train) {
                r.contact_shift = if moved { r.shift } else { shift };
                r.shift = shift;
            }
        }
    }
    pub fn contents(&self, at: V) -> i32 {
        let mut bits = 0;
        self.query(Bounds { lo: at, hi: at }, false, |solid, planes| {
            if planes.iter().all(|p| dot(at, p.normal) <= p.dist) {
                bits |= solid.contents;
            }
        });
        bits
    }
    /// The chase near plane needs clearance, not just a clear centre ray.
    pub(crate) fn camera_reach(&self, pivot: V, end: V) -> f32 {
        let hit = if let Some(gold) = &self.gold {
            // Legacy hulls are already expanded around a crouched player's
            // centre; trace converts feet to centre internally.
            let feet = |p| add(p, [0., 0., -18.]);
            gold.trace(feet(pivot), feet(end), 36., Default::default())
        } else {
            self.sweep(pivot, end, [-4.; 3], [4.; 3], false)
        };
        if hit.stuck || hit.all_solid {
            0.
        } else {
            hit.time.clamp(0., 1.)
        }
    }
    pub(super) fn trace(&self, a: V, b: V, height: f32) -> Hit {
        let hull = Bounds::player(height);
        self.sweep(a, b, hull.lo, hull.hi, false)
    }
    // The mover can ask for a full hull, a single foot quadrant, or a point.
    pub(super) fn sweep(&self, a: V, b: V, lo: V, hi: V, ladder: bool) -> Hit {
        self.sweep_with(a, b, Bounds { lo, hi }, ladder, &mut Budget::<false>(0))
    }
    fn sweep_with<const AUDIO: bool>(
        &self,
        a: V,
        b: V,
        hull: Bounds,
        ladder: bool,
        budget: &mut Budget<AUDIO>,
    ) -> Hit {
        let mut hit = Hit::default();
        if let Some(gold) = &self.gold {
            if AUDIO {
                return hit;
            } // No Source materials on legacy hulls.
            return gold.trace(a, b, hull.hi[2], hit);
        }
        let bounds = hull.sweep(a, b);
        if let Some(platforms) = &self.platforms {
            platforms.floor_trace(hull, a, b, &mut hit, budget);
        }
        let mask = if ladder { SOLID | LADDER } else { SOLID };
        self.visit(bounds, false, budget, |solid, planes| {
            if solid.contents & mask == 0 || hit.all_solid {
                return;
            }
            let (mut enter, mut leave) = (-1f32, f32::INFINITY);
            let mut safe = 0.;
            let mut normal = [0.; 3];
            let mut distance = 0.;
            let mut inside = true;
            let mut ends_inside = true;
            let mut side = 0;
            for (index, plane) in planes.iter().enumerate() {
                let n = plane.normal;
                let d = plane.expanded(hull);
                let (x, y) = (dot(a, n) - d, dot(b, n) - d);
                // A descending probe ending exactly on a floor counts.
                // Tangent and separating moves on the face are still clear.
                if x >= 0. && (y > 0. || x == y) {
                    return;
                }
                if x < 0. && y < 0. {
                    continue;
                }
                if x >= 0. {
                    inside = false;
                    let t = x / (x - y);
                    if t > enter {
                        enter = t;
                        safe = if y == 0. {
                            1.
                        } else {
                            (x - EPS).max(0.) / (x - y)
                        };
                        normal = n;
                        distance = plane.dist;
                        side = index;
                    }
                } else {
                    ends_inside = false;
                    leave = leave.min(x / (x - y));
                }
                if enter >= leave {
                    return;
                }
            }
            if inside {
                hit.stuck = true;
                if ends_inside {
                    hit = Hit {
                        time: 0.,
                        contact: 0.,
                        stuck: true,
                        all_solid: true,
                        contents: solid.contents,
                        ..Hit::default()
                    };
                } else if hit.contact > 1. {
                    hit.contents = solid.contents;
                }
            } else if enter < hit.contact {
                hit.contact = enter;
                hit.time = safe;
                hit.normal = normal;
                hit.distance = distance;
                hit.contents = solid.contents;
                if AUDIO {
                    hit.sound = self.sounds[solid.start + side];
                }
            }
        });
        for r in &self.riders {
            if !budget.take(1) {
                break;
            }
            let shift = if AUDIO { r.contact_shift } else { r.shift };
            let other = r
                .hulls
                .sweep_with(sub(a, shift), sub(b, shift), hull, ladder, budget);
            hit.nearer(other, shift);
        }
        // A closer support might still be in the unvisited subtree.
        if AUDIO && budget.0 == 0 {
            Hit::default()
        } else {
            hit
        }
    }
    /// Search hints only: aim at the doorway in this room, not its far destination.
    /// Never steer at a broad, flat failure floor just because it also teleports.
    pub(super) fn gates(&self) -> impl Iterator<Item = (usize, V)> + '_ {
        self.solids.iter().filter_map(|s| {
            let id = s.event?;
            let Bounds { lo, hi } = s.bounds;
            let [x, y, z] = sub(hi, lo);
            (z >= 56. && x.min(y) <= 96. && x.max(y) >= 32.)
                .then_some((id, scale(add(lo, hi), 0.5)))
        })
    }
    pub fn events(&self, pos: V, height: f32, indices: &mut Vec<usize>) {
        indices.clear();
        let hull = Bounds::player(height);
        self.query(hull.sweep(pos, pos), true, |b, planes| {
            if planes
                .iter()
                .all(|p| dot(pos, p.normal) <= p.expanded(hull))
            {
                indices.push(b.event.unwrap());
            }
        });
        indices.sort_unstable();
        indices.dedup();
    }
}
/// Audio cannot stall a tick on thousands of overlapping solids. Physics
/// and renderer traversals compile without the limit or material reads.
struct Budget<const AUDIO: bool>(usize);
impl<const AUDIO: bool> Budget<AUDIO> {
    fn take(&mut self, work: usize) -> bool {
        if !AUDIO {
            return true;
        }
        self.0 = self.0.saturating_sub(work);
        self.0 != 0
    }
}
impl Plane {
    fn expanded(&self, hull: Bounds) -> f32 {
        let corner = from_fn(|i| {
            if self.normal[i] < 0. {
                hull.hi[i]
            } else {
                hull.lo[i]
            }
        });
        self.dist - dot(self.normal, corner)
    }
}

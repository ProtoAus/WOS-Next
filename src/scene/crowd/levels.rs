// SPDX-License-Identifier: GPL-2.0-or-later
//! Fewer triangles for copies that are far away. Points of a mesh are merged
//! into a neighbour, always the pair that changes least, and each level is
//! what is left when the next change would be larger than it allows. No point
//! moves, so a level is only another list of indices.
use super::*;
use std::{cmp::Ordering, collections::BinaryHeap};

/// How far, in units, each level may be from the whole mesh. The first only
/// joins what lies in one plane, which looks the same from anywhere.
pub(super) const ERRORS: [f32; 5] = [0.01, 0.25, 1., 4., 16.];
const MOST: f32 = ERRORS[ERRORS.len() - 1];
pub(super) type Levels = [Vec<u32>; ERRORS.len()];
const NONE: u32 = u32::MAX;
/// Normals closer than this are one. They are stored in steps of 1/127.
const SAME: f32 = 0.02;

struct Merge {
    cost: f32,
    from: u32,
    to: u32,
    age: u32,
}
impl PartialEq for Merge {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Merge {}
impl PartialOrd for Merge {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
// The cheapest first, and the same order on every machine.
impl Ord for Merge {
    fn cmp(&self, other: &Self) -> Ordering {
        (other.cost.total_cmp(&self.cost))
            .then(other.from.cmp(&self.from))
            .then(other.to.cmp(&self.to))
    }
}
fn less(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn length(v: V) -> f32 {
    dot(v, v).sqrt()
}
fn face([a, b, c]: [V; 3]) -> V {
    cross(less(b, a), less(c, a))
}
/// Weights of the corners at the place of a triangle that is nearest to `p`.
fn nearest(p: V, [a, b, c]: [V; 3]) -> [f32; 3] {
    let (ab, ac, ap) = (less(b, a), less(c, a), less(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0. && d2 <= 0. {
        return [1., 0., 0.];
    }
    let bp = less(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0. && d4 <= d3 {
        return [0., 1., 0.];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0. && d1 >= 0. && d3 <= 0. {
        let t = d1 / (d1 - d3);
        return [1. - t, t, 0.];
    }
    let cp = less(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0. && d5 <= d6 {
        return [0., 0., 1.];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0. && d2 >= 0. && d6 <= 0. {
        let t = d2 / (d2 - d6);
        return [1. - t, 0., t];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0. && d4 >= d3 && d5 >= d6 {
        let t = (d4 - d3) / (d4 - d3 + d5 - d6);
        return [0., 1. - t, t];
    }
    let all = va + vb + vc;
    if all <= 0. {
        return [1., 0., 0.];
    }
    [va / all, vb / all, vc / all]
}
/// A corner of the surface: one for every normal or texture seam at a point.
#[derive(Clone, Copy)]
struct Wedge {
    pos: V,
    normal: V,
    uv: [f32; 2],
    /// Wedges at one place are one point, whatever their normals are.
    point: u32,
    /// In the buffer.
    vertex: u32,
}
pub(super) struct Net {
    wedges: Vec<Wedge>,
    places: Vec<V>,
    tris: Vec<[u32; 3]>,
    alive: Vec<bool>,
    around: Vec<Vec<u32>>,
    /// The points next to each, in order, once for every triangle.
    rings: Vec<Vec<u32>>,
    /// How often a merge ended at a point. What was found out before is old.
    age: Vec<u32>,
    /// How far the surface at a point is from where it was.
    off: Vec<f32>,
}
/// Numbers for the different keys, in the order in which they first appear.
fn number<K: Ord>(keys: impl Iterator<Item = K>) -> (Vec<u32>, usize) {
    let mut seen = BTreeMap::new();
    let ids = keys
        .map(|key| {
            let next = seen.len() as u32;
            *seen.entry(key).or_insert(next)
        })
        .collect();
    (ids, seen.len())
}
fn root(up: &mut [u32], mut i: u32) -> u32 {
    while up[i as usize] != i {
        up[i as usize] = up[up[i as usize] as usize];
        i = up[i as usize];
    }
    i
}
fn join(up: &mut [u32], a: u32, b: u32) {
    let (a, b) = (root(up, a), root(up, b));
    up[a.max(b) as usize] = a.min(b);
}
/// A mesh cut into its loose parts.
pub(super) fn parts(verts: &[Vertex], indices: &[u32]) -> Vec<Net> {
    // Negative zero is zero.
    let bits = |x: f32| (x + 0.).to_bits();
    let (place, _) = number(verts.iter().map(|v| v.pos.map(bits)));
    let tris: Vec<[u32; 3]> = (indices.as_chunks::<3>().0.iter().copied())
        .filter(|t| {
            let [a, b, c] = t.map(|i| place[i as usize]);
            a != b && b != c && c != a
        })
        .collect();
    let normals: Vec<V> = tris
        .iter()
        .map(|t| {
            let n = face(t.map(|i| verts[i as usize].pos));
            scale(n, 1. / length(n).max(1e-12))
        })
        .collect();
    // Two triangles go on into each other where they have an edge in
    // opposite directions. Where more meet, as in a sheet with two sides,
    // those that bend least belong together.
    let mut edges = Vec::with_capacity(tris.len() * 3);
    for (t, tri) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (place[tri[k] as usize], place[tri[(k + 1) % 3] as usize]);
            edges.push((a.min(b), a.max(b), a > b, 3 * t as u32 + k as u32));
        }
    }
    edges.sort_unstable();
    let next = |corner: u32| corner / 3 * 3 + (corner + 1) % 3;
    let mut points: Vec<u32> = (0..3 * tris.len() as u32).collect();
    let mut loose: Vec<u32> = (0..tris.len() as u32).collect();
    let mut pairs = vec![];
    for edge in edges.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        let (there, back) = edge.split_at(edge.partition_point(|e| !e.2));
        pairs.clear();
        for a in there {
            for b in back {
                let (m, n) = (normals[a.3 as usize / 3], normals[b.3 as usize / 3]);
                let bend = dot(m, n);
                // Straight back is the other side of a sheet.
                if bend > -0.999 {
                    pairs.push((bend, a.3, b.3));
                }
            }
        }
        if pairs.len() > 1 {
            pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        }
        while let Some(&(_, a, b)) = pairs.first() {
            join(&mut points, a, next(b));
            join(&mut points, next(a), b);
            join(&mut loose, a / 3, b / 3);
            pairs.retain(|p| p.1 != a && p.2 != b);
        }
    }
    // Parts that only touch in a point are loose too.
    let (part, count) = number((0..tris.len() as u32).map(|t| root(&mut loose, t)));
    let mut members = vec![vec![]; count];
    for (t, &p) in part.iter().enumerate() {
        members[p as usize].push(t);
    }
    members
        .into_iter()
        .map(|members| {
            let corners = || members.iter().flat_map(|&t| (0..3).map(move |k| (t, k)));
            let (point, many) =
                number(corners().map(|(t, k)| root(&mut points, (3 * t + k) as u32)));
            let look = |(n, (t, k)): (usize, (usize, usize))| {
                let v = &verts[tris[t][k] as usize];
                (point[n], v.normal, v.uv.map(bits))
            };
            let (wedge, _) = number(corners().enumerate().map(look));
            let mut net = Net {
                wedges: vec![],
                places: vec![[0.; 3]; many],
                tris: wedge.as_chunks::<3>().0.to_vec(),
                alive: vec![true; members.len()],
                around: vec![vec![]; many],
                rings: vec![vec![]; many],
                age: vec![0; many],
                off: vec![0.; many],
            };
            for (n, (t, k)) in corners().enumerate() {
                let v = &verts[tris[t][k] as usize];
                net.places[point[n] as usize] = v.pos;
                if wedge[n] as usize == net.wedges.len() {
                    net.wedges.push(Wedge {
                        pos: v.pos,
                        normal: {
                            let n = from_fn(|i| f32::from(v.normal[i]));
                            scale(n, 1. / length(n).max(1.))
                        },
                        uv: v.uv,
                        point: point[n],
                        vertex: tris[t][k],
                    });
                }
                net.around[point[n] as usize].push(n as u32 / 3);
            }
            net
        })
        .collect()
}
impl Net {
    fn wedge(&self, i: u32) -> &Wedge {
        &self.wedges[i as usize]
    }
    fn points(&self, t: u32) -> [u32; 3] {
        self.tris[t as usize].map(|i| self.wedge(i).point)
    }
    fn look_around(&mut self, p: u32) {
        let mut ring = std::mem::take(&mut self.rings[p as usize]);
        ring.clear();
        for &t in &self.around[p as usize] {
            ring.extend(self.points(t).into_iter().filter(|&q| q != p));
        }
        ring.sort_unstable();
        self.rings[p as usize] = ring;
    }
    /// Which wedge at `to` takes the place of this one: the most alike.
    fn heir(&self, own: u32, to: u32) -> u32 {
        let v = self.wedge(own);
        let mut best = (f32::INFINITY, NONE);
        for &t in &self.around[to as usize] {
            let id = self.corner(t, to);
            let w = self.wedge(id);
            let turn = 1. - dot(v.normal, w.normal);
            let slide = (w.uv[0] - v.uv[0]).abs() + (w.uv[1] - v.uv[1]).abs();
            // Those in one triangle with it are its own side of an edge.
            let side = self.tris[t as usize].contains(&own);
            let cost = turn + slide * 1e-3 + if side { 0. } else { 0.5 };
            if cost < best.0 || cost == best.0 && id < best.1 {
                best = (cost, id);
            }
        }
        best.1
    }
    /// How far the surface moves if `from` goes to `to`. None: it would tear
    /// or fold over.
    fn cost(&self, from: u32, to: u32) -> Option<f32> {
        let here = self.places[from as usize];
        let there = self.places[to as usize];
        let own = &self.rings[from as usize];
        let other = &self.rings[to as usize];
        let shared = own.iter().filter(|&&q| q == to).count();
        if shared == 0 || shared > 2 {
            return None;
        }
        // An edge with one triangle is a border. It may only shrink along
        // itself, and stays as straight as the rest.
        let mut local = 0f32;
        let mut borders = 0;
        let mut last = NONE;
        for run in own.chunk_by(|a, b| a == b) {
            if run.len() > 2 {
                return None;
            }
            if run.len() == 1 {
                borders += 1;
                if run[0] != to {
                    last = run[0];
                }
            }
        }
        if borders > 0 {
            if borders != 2 || shared != 1 || last == NONE {
                return None;
            }
            let end = self.places[last as usize];
            let [a, b, _] = nearest(here, [there, end, end]);
            local = length(less(here, add(scale(there, a), scale(end, b))));
        }
        // More common neighbours than triangles: a tunnel would close.
        let common = own
            .chunk_by(|a, b| a == b)
            .filter(|run| other.binary_search(&run[0]).is_ok());
        if common.count() != shared {
            return None;
        }
        let span = length(less(here, there));
        let around = &self.around[from as usize];
        let mut left = false;
        let mut heir = (NONE, NONE);
        for &t in around {
            if self.points(t).contains(&to) {
                continue;
            }
            left = true;
            let old = self.tris[t as usize].map(|i| self.wedge(i));
            let lit = old.map(|w| w.normal);
            let new = old.map(|w| if w.point == from { there } else { w.pos });
            let old = old.map(|w| w.pos);
            let (n0, n1) = (face(old), face(new));
            let (a0, a1) = (length(n0), length(n1));
            let longest = (0..3)
                .map(|i| length(less(new[i], new[(i + 1) % 3])))
                .fold(0., f32::max);
            if a1 <= longest * longest * 1e-4 || a0 > 0. && dot(n0, n1) < 0.2 * a0 * a1 {
                return None;
            }
            // A side takes its light from its corners. Where they fit the new
            // side less well, it is wrong as far as the triangle is wide.
            let corner = self.corner(t, from);
            if heir.0 != corner {
                heir = (corner, self.heir(corner, to));
            }
            // Models may be wound either way.
            let way = if dot(self.wedge(corner).normal, n0) < 0. {
                -1.
            } else {
                1.
            };
            let (n0, n1) = (scale(n0, way / a0.max(1e-12)), scale(n1, way / a1));
            for (own, was) in self.tris[t as usize].into_iter().zip(lit) {
                let now = if own == corner {
                    self.wedge(heir.1).normal
                } else {
                    was
                };
                let more = length(less(now, n1)) - length(less(was, n0)) - SAME;
                local = local.max(0.5 * more * a1 / longest);
            }
        }
        if !left {
            return Some(local.max(span));
        }
        // Each vertex here, one for every normal or texture seam, has to find
        // its place, normal and texture again on what takes over its side.
        for (k, &t) in around.iter().enumerate() {
            let own = self.corner(t, from);
            if around[..k].iter().any(|&t| self.corner(t, from) == own) {
                continue;
            }
            let beside = |t: u32| !self.points(t).contains(&to);
            let kept = around
                .iter()
                .any(|&t| beside(t) && self.corner(t, from) == own);
            let was = *self.wedge(own);
            let mut heir = (NONE, NONE);
            let mut best = f32::INFINITY;
            for &t in around.iter().filter(|&&t| beside(t)) {
                let corner = self.corner(t, from);
                if kept && corner != own {
                    continue;
                }
                if heir.0 != corner {
                    heir = (corner, self.heir(corner, to));
                }
                let new =
                    self.tris[t as usize].map(|i| self.wedge(if i == corner { heir.1 } else { i }));
                let w = nearest(here, new.map(|w| w.pos));
                let place: V = from_fn(|i| (0..3).map(|k| w[k] * new[k].pos[i]).sum());
                let away = length(less(here, place));
                if away >= best {
                    continue;
                }
                let n: V = from_fn(|i| (0..3).map(|k| w[k] * new[k].normal[i]).sum());
                let turn = length(less(scale(n, 1. / length(n).max(1e-6)), was.normal));
                let uv: [f32; 2] = from_fn(|i| (0..3).map(|k| w[k] * new[k].uv[i]).sum());
                let slide = (uv[0] - was.uv[0]).hypot(uv[1] - was.uv[1]);
                let slide = (slide / self.grain(t)).min(span);
                best = best.min(away + 0.5 * span * turn + slide);
            }
            local = local.max(best);
            if self.off[from as usize] + local > MOST {
                return None;
            }
        }
        Some(local)
    }
    fn corner(&self, t: u32, point: u32) -> u32 {
        let t = self.tris[t as usize];
        t.into_iter()
            .find(|&i| self.wedge(i).point == point)
            .unwrap()
    }
    /// How much of the texture goes by in a unit.
    fn grain(&self, t: u32) -> f32 {
        let t = self.tris[t as usize].map(|i| self.wedge(i));
        let area = length(face(t.map(|w| w.pos)));
        let [a, b, c] = t.map(|w| w.uv);
        let uv = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        (uv.abs() / area.max(1e-6)).sqrt().max(1e-4)
    }
    fn merge(&mut self, from: u32, to: u32) {
        let around = std::mem::take(&mut self.around[from as usize]);
        let heirs: Vec<_> = around
            .iter()
            .map(|&t| {
                let own = self.corner(t, from);
                (own, self.heir(own, to))
            })
            .collect();
        for (&t, (own, heir)) in around.iter().zip(heirs) {
            let points = self.points(t);
            if points.contains(&to) {
                self.alive[t as usize] = false;
                for p in points.into_iter().filter(|&p| p != from) {
                    self.around[p as usize].retain(|&x| x != t);
                }
            } else {
                for i in &mut self.tris[t as usize] {
                    if *i == own {
                        *i = heir;
                    }
                }
                self.around[to as usize].push(t);
            }
        }
    }
    fn indices(&self) -> Vec<u32> {
        let left = self.tris.iter().zip(&self.alive).filter(|t| *t.1);
        left.flat_map(|t| t.0.map(|i| self.wedge(i).vertex))
            .collect()
    }
    fn weigh(&self, from: u32, to: u32, heap: &mut BinaryHeap<Merge>) {
        let cost = self.off[from as usize] + self.cost(from, to).unwrap_or(f32::INFINITY);
        if cost <= MOST {
            heap.push(Merge {
                cost,
                from,
                to,
                age: self.age[from as usize] + self.age[to as usize],
            });
        }
    }
    pub fn weight(&self) -> usize {
        self.tris.len()
    }
    /// The same part with fewer and fewer triangles, one list for each of ERRORS.
    pub fn levels(mut self) -> Levels {
        // What is smaller than the error altogether can go altogether.
        let ends = |start: f32, end: fn(f32, f32) -> f32| -> V {
            from_fn(|i| self.places.iter().fold(start, |m, p| end(m, p[i])))
        };
        let size = length(less(
            ends(f32::NEG_INFINITY, f32::max),
            ends(f32::INFINITY, f32::min),
        ));
        let mut heap = BinaryHeap::new();
        for p in 0..self.places.len() as u32 {
            self.look_around(p);
        }
        for p in 0..self.places.len() as u32 {
            for run in self.rings[p as usize].chunk_by(|a, b| a == b) {
                self.weigh(p, run[0], &mut heap);
            }
        }
        let mut list = vec![];
        ERRORS.map(|error| {
            while heap.peek().is_some_and(|m| m.cost <= error) {
                let Merge {
                    cost,
                    from,
                    to,
                    age,
                } = heap.pop().unwrap();
                if age != self.age[from as usize] + self.age[to as usize] {
                    continue;
                }
                // Something beside it may have changed since.
                let Some(now) = self.cost(from, to) else {
                    continue;
                };
                let now = self.off[from as usize] + now;
                if now > cost {
                    self.weigh(from, to, &mut heap);
                    continue;
                }
                self.merge(from, to);
                self.off[to as usize] = self.off[to as usize].max(now);
                self.age[from as usize] += 1;
                self.age[to as usize] += 1;
                self.look_around(to);
                list.clone_from(&self.rings[to as usize]);
                list.dedup();
                for &q in &list {
                    self.look_around(q);
                }
                for &q in &list {
                    self.weigh(to, q, &mut heap);
                    self.weigh(q, to, &mut heap);
                }
            }
            if size > error { self.indices() } else { vec![] }
        })
    }
}

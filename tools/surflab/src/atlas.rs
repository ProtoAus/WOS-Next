// SPDX-License-Identifier: GPL-2.0-or-later
//! Static navigation hypotheses, not collision certificates. No replay data in construction.
mod brush;
mod evidence;
#[cfg(test)]
mod tests;
use crate::sim::Guide;
use std::{collections::BTreeMap, path::Path};
use wosnext::{Result, commands::Map};

type Point = [f64; 3];
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn mul(a: Point, x: f64) -> Point {
    a.map(|v| v * x)
}
fn len(a: Point) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: Point) -> Point {
    mul(a, 1. / len(a))
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn segment(p: Point, a: Point, b: Point) -> Point {
    let v = sub(b, a);
    let f = dot(sub(p, a), v) / dot(v, v).max(1e-16);
    add(a, mul(v, f.clamp(0., 1.)))
}
#[derive(Clone, Copy)]
struct Plane {
    n: Point,
    d: f64,
}
impl Plane {
    fn slope(self) -> bool {
        (0.1..0.7).contains(&self.n[2])
    }
    fn gap(self, p: Point) -> f64 {
        dot(self.n, p) - self.d
    }
    fn support(self) -> f64 {
        16. * (self.n[0].abs() + self.n[1].abs())
    }
}
struct Face {
    plane: Plane,
    side: usize,
    polygon: Vec<Point>,
    lo: Point,
    hi: Point,
    area: f64,
    centre: Point,
}
impl Face {
    fn clip(plane: Plane, bounds: impl Iterator<Item = Plane>, side: usize) -> Option<Self> {
        if !plane.slope() {
            return None;
        }
        let u = unit(cross(plane.n, [0., 0., 1.]));
        let v = cross(plane.n, u);
        let origin = mul(plane.n, plane.d);
        const FAR: f64 = 131072.;
        let mut polygon: Vec<_> = [(-FAR, -FAR), (FAR, -FAR), (FAR, FAR), (-FAR, FAR)]
            .map(|(a, b)| add(origin, add(mul(u, a), mul(v, b))))
            .into();
        for bound in bounds {
            let mut a = *polygon.last()?;
            let mut input = std::mem::take(&mut polygon);
            for b in input.drain(..) {
                let (x, y) = (bound.gap(a), bound.gap(b));
                if (x > 1e-6) != (y > 1e-6) {
                    polygon.push(add(a, mul(sub(b, a), (x / (x - y)).clamp(0., 1.))));
                }
                if y <= 1e-6 {
                    polygon.push(b);
                }
                a = b;
            }
        }
        polygon.dedup_by(|a, b| len(sub(*a, *b)) < 1e-5);
        if polygon.len() < 3
            || polygon
                .iter()
                .flatten()
                .any(|x| !x.is_finite() || x.abs() >= 65536.)
        {
            return None;
        }
        let mut area = 0.;
        let mut moment = [0.; 3];
        for pair in polygon[1..].windows(2) {
            let a = polygon[0];
            let b = pair[0];
            let c = pair[1];
            let w = 0.5 * len(cross(sub(b, a), sub(c, a)));
            area += w;
            moment = add(moment, mul(add(a, add(b, c)), w / 3.));
        }
        if area < 32. {
            return None;
        }
        let centre = mul(moment, 1. / area);
        let lo =
            std::array::from_fn(|i| polygon.iter().map(|v| v[i]).fold(f64::INFINITY, f64::min));
        let hi = std::array::from_fn(|i| {
            polygon
                .iter()
                .map(|v| v[i])
                .fold(f64::NEG_INFINITY, f64::max)
        });
        Some(Self {
            plane,
            side,
            polygon,
            lo,
            hi,
            area,
            centre,
        })
    }
    fn edges(&self) -> impl Iterator<Item = (Point, Point)> + '_ {
        self.polygon
            .iter()
            .copied()
            .zip(self.polygon.iter().copied().cycle().skip(1))
    }
    fn nearest(&self, p: Point) -> Point {
        let q = sub(p, mul(self.plane.n, self.plane.gap(p)));
        if self
            .edges()
            .all(|(a, b)| dot(cross(sub(b, a), sub(q, a)), self.plane.n) >= -1e-5)
        {
            return q;
        }
        self.edges()
            .map(|(a, b)| segment(p, a, b))
            .min_by(|&x, &y| len(sub(x, q)).total_cmp(&len(sub(y, q))))
            .unwrap()
    }
    // Feet support is a corner for diagonal planes, a whole edge for cardinal normals.
    fn contact_error(&self, p: Point) -> Option<f64> {
        let gap = (self.plane.gap(p) - self.plane.support()).abs();
        if gap > 2.0 {
            return None;
        }
        let mut tip = p;
        for (i, component) in tip[..2].iter_mut().enumerate() {
            let n = self.plane.n[i];
            if n.abs() > 1e-6 {
                *component -= 16. * n.signum();
            }
        }
        let q = self.nearest(tip);
        for i in 0..2 {
            if self.plane.n[i].abs() <= 1e-6 {
                tip[i] = q[i].clamp(p[i] - 16., p[i] + 16.);
            }
        }
        let miss = len(sub(tip, self.nearest(tip)));
        (miss <= 6.).then_some(gap + miss)
    }
    fn touches(&self, other: &Self) -> bool {
        if (0..3).any(|i| self.hi[i] + 0.5 < other.lo[i] || other.hi[i] + 0.5 < self.lo[i]) {
            return false;
        }
        // Chained facets of a banked curve often don't have parallel normals.
        // Require a real shared edge, similar pitch and at most a 12 degree kink.
        if dot(self.plane.n, other.plane.n) < 0.9781476
            || (self.plane.n[2] - other.plane.n[2]).abs() > 0.035
        {
            return false;
        }
        let same_plane = self.plane.gap(other.centre).abs() < 0.125
            && other.plane.gap(self.centre).abs() < 0.125;
        // At least two separated points, not a shared corner.
        let mut first = None;
        for (a, b) in [(self, other), (other, self)] {
            for &p in &a.polygon {
                if len(sub(b.nearest(p), p)) < 0.5
                    && (same_plane || b.edges().any(|(x, y)| len(sub(segment(p, x, y), p)) < 0.5))
                {
                    let prior = *first.get_or_insert(p);
                    if len(sub(p, prior)) > 4. {
                        return true;
                    }
                }
            }
        }
        false
    }
}
struct Patch {
    members: Vec<usize>,
    centre: Point,
    area: f64,
    lo: Point,
    hi: Point,
}
struct Atlas {
    faces: Vec<Face>,
    owner: Vec<usize>,
    patches: Vec<Patch>,
}
fn root(parent: &mut [usize], i: usize) -> usize {
    let mut j = i;
    while parent[j] != j {
        parent[j] = parent[parent[j]];
        j = parent[j];
    }
    j
}
impl Atlas {
    fn new(faces: Vec<Face>) -> Self {
        let mut parent = (0..faces.len()).collect::<Vec<_>>();
        for (i, a) in faces.iter().enumerate() {
            for (j, b) in faces[..i].iter().enumerate() {
                if a.touches(b) {
                    let x = root(&mut parent, i);
                    let y = root(&mut parent, j);
                    parent[x.max(y)] = x.min(y);
                }
            }
        }
        let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for i in 0..faces.len() {
            groups.entry(root(&mut parent, i)).or_default().push(i);
        }
        let mut owner = vec![0; faces.len()];
        let patches = groups
            .into_values()
            .enumerate()
            .map(|(node, members)| {
                let mut area = 0.;
                let mut moment = [0.; 3];
                let mut lo = [f64::INFINITY; 3];
                let mut hi = [f64::NEG_INFINITY; 3];
                for &i in &members {
                    owner[i] = node;
                    let f = &faces[i];
                    area += f.area;
                    moment = add(moment, mul(f.centre, f.area));
                    for k in 0..3 {
                        lo[k] = lo[k].min(f.lo[k]);
                        hi[k] = hi[k].max(f.hi[k]);
                    }
                }
                Patch {
                    members,
                    centre: mul(moment, 1. / area),
                    area,
                    lo,
                    hi,
                }
            })
            .collect();
        Self {
            owner,
            faces,
            patches,
        }
    }
    fn surface(&self, i: usize) -> &Face {
        &self.faces[self.patches[i].members[0]]
    }
    fn distance(&self, i: usize, p: Point) -> f64 {
        self.patches[i]
            .members
            .iter()
            .map(|&j| len(sub(p, self.faces[j].nearest(p))))
            .fold(f64::INFINITY, f64::min)
    }
    fn in_range(&self, i: usize, j: usize) -> bool {
        let (a, b) = (&self.patches[i], &self.patches[j]);
        i != j
            && len(std::array::from_fn(|k| {
                (a.lo[k] - b.hi[k]).max(b.lo[k] - a.hi[k]).max(0.)
            })) <= 6144.
    }
    fn links(&self, i: usize) -> Links {
        let a = &self.patches[i];
        let n = self.surface(i).plane.n;
        let mut next = vec![];
        for (j, b) in self.patches.iter().enumerate() {
            if i == j {
                continue;
            }
            let d = sub(b.centre, a.centre);
            if !self.in_range(i, j) {
                continue;
            }
            let cost = self.distance(j, a.centre).min(self.distance(i, b.centre));
            let facing = dot(n, unit_or_zero(d));
            let opposed = dot(self.surface(j).plane.n, unit_or_zero(d));
            // Prefer large usable faces in free half-space. Penalise crossing
            // through the back of the support and steep uphill transfers.
            let rank = (cost + 0.25 * len(d) + 0.75 * d[2].max(0.) + 96.)
                * (1. + (-facing).max(0.) + opposed.max(0.))
                / (b.area.sqrt().clamp(32., 2048.)).sqrt();
            next.push((j, cost, rank));
        }
        let sorted = |value: fn(&(usize, f64, f64)) -> f64| {
            let mut rows = next.clone();
            rows.sort_by(|a, b| value(a).total_cmp(&value(b)).then(a.0.cmp(&b.0)));
            rows.into_iter().take(8).map(|x| x.0).collect()
        };
        let mut random = next.iter().map(|x| x.0).collect::<Vec<_>>();
        random.sort_by_key(|&j| crate::search::shuffle(j, i) as u32);
        random.truncate(8);
        Links {
            count: next.len(),
            random,
            near: sorted(|k| k.1),
            surface: sorted(|k| k.2),
        }
    }
    fn inventory(&self) -> Vec<Links> {
        (0..self.patches.len()).map(|i| self.links(i)).collect()
    }
}
fn unit_or_zero(a: Point) -> Point {
    mul(a, 1. / len(a).max(1e-9))
}
struct Links {
    count: usize,
    random: Vec<usize>,
    near: Vec<usize>,
    surface: Vec<usize>,
}

pub struct Chart {
    atlas: Atlas,
    graph: Vec<Links>,
    gates: Vec<brush::Gate>,
}
impl Chart {
    pub fn build(maps: &Path, map: &'static Map) -> Result<Self> {
        Self::prepare(maps, map, true)
    }
    pub fn prepare(maps: &Path, map: &'static Map, describe: bool) -> Result<Self> {
        let (faces, gates) = brush::load(maps, map)?;
        let atlas = Atlas::new(faces);
        let graph = atlas.inventory();
        if describe {
            let large = atlas.patches.iter().filter(|p| p.area >= 16384.).count();
            println!(
                "{} static world: facets={} patches={} large_patches={} proposed_edges={} (not verified routes)",
                map.name,
                atlas.faces.len(),
                atlas.patches.len(),
                large,
                graph.iter().map(|g| g.surface.len()).sum::<usize>()
            );
        }
        Ok(Self {
            atlas,
            graph,
            gates,
        })
    }
    // Fewest graph edges, not shortest motion time or a claim of reachability.
    fn path(&self, from: usize, to: usize) -> Result<Option<Vec<usize>>> {
        if from >= self.graph.len() || to >= self.graph.len() {
            return Err("unknown patch".into());
        }
        let mut queue = std::collections::VecDeque::from([from]);
        let mut parent = vec![None; self.graph.len()];
        parent[from] = Some(from);
        while let Some(i) = queue.pop_front() {
            if i == to {
                let mut route = vec![i];
                let mut p = i;
                while p != from {
                    p = parent[p].ok_or("incomplete graph path")?;
                    route.push(p);
                }
                route.reverse();
                return Ok(Some(route));
            }
            for &j in &self.graph[i].surface {
                if parent[j].is_none() {
                    parent[j] = Some(i);
                    queue.push_back(j);
                }
            }
        }
        Ok(None)
    }
    pub fn suggest(&self, from: usize, to: usize) -> Result<()> {
        match self.path(from, to)? {
            Some(route) => println!(
                "hypothetical directed patch path ({}, NOT physics-verified): {route:?}",
                route.len() - 1
            ),
            None => {
                println!("No chain in the top-eight proposals. This does not imply impossibility.")
            }
        }
        Ok(())
    }
    pub fn audit(&self, g: &Guide) -> Result<()> {
        evidence::audit(&self.atlas, &self.graph, g)
    }
    pub fn describe(&self, node: Option<usize>) -> Result<()> {
        let Self { atlas, graph, .. } = self;
        if let Some(i) = node {
            let a = atlas.patches.get(i).ok_or("no such patch index")?;
            let n = atlas.surface(i).plane.n;
            println!(
                "patch={i} facets={} slope={:.2} area={:.1} candidates={} top8={:?}",
                a.members.len(),
                n[2].acos().to_degrees(),
                a.area,
                graph[i].count,
                graph[i].surface
            );
        } else {
            let mut ids = (0..atlas.patches.len()).collect::<Vec<_>>();
            ids.sort_by(|&x, &y| atlas.patches[y].area.total_cmp(&atlas.patches[x].area));
            for i in ids.into_iter().take(5) {
                println!(
                    "patch={i} slope={:.2} area={:.0} top8={:?}",
                    atlas.surface(i).plane.n[2].acos().to_degrees(),
                    atlas.patches[i].area,
                    graph[i].surface
                );
            }
        }
        Ok(())
    }
}

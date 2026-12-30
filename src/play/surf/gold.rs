// SPDX-License-Identifier: GPL-2.0-or-later
//! The legacy map carries pre-expanded BSP trees instead of brush sides.
//! Hull 1 uses a standing centre 36 units above the feet, hull 3 uses 18.
use super::{Entity, Files, Result, V, ZERO, brush::Hit, dot, field, scale, sub};
use crate::pack::{Bytes, check};
#[cfg(test)]
mod tests;

struct Node {
    normal: V,
    dist: f32,
    children: [i16; 2],
}
pub(super) struct Clip {
    nodes: Vec<Node>,
    models: Vec<[i32; 2]>,
}
impl Clip {
    pub fn read(files: &Files, ents: &[Entity]) -> Result<Self> {
        let raw = files.get("@clipnodes").ok_or("missing legacy clipnodes")?;
        let roots = files.get("@cliproots").ok_or("missing legacy clip roots")?;
        check(
            !raw.is_empty() && raw.len() <= 32768 * 8 && raw.len().is_multiple_of(8),
            "bad clipnode count",
        )?;
        let mut nodes = Vec::with_capacity(raw.len() / 8);
        for n in raw.as_chunks::<8>().0 {
            let plane = files["1"].span(n.u(0)? * 20, 20)?;
            let normal = plane.vec3(0)?;
            let dist = plane.f(12)?;
            check(
                (0.998..=1.002).contains(&dot(normal, normal)) && dist.abs() <= 1_048_576.,
                "bad clip plane",
            )?;
            nodes.push(Node {
                normal,
                dist,
                children: [n.h(4)? as i16, n.h(6)? as i16],
            });
        }
        // Bound both work and stack depth before the first query, including
        // repeated descendants of a DAG. Reject cycles and invalid children.
        let mut budget = 131072usize;
        let mut models = vec![];
        let walls = ents
            .iter()
            .filter(|e| field(e, "classname") == "func_wall")
            .filter_map(|e| field(e, "model").strip_prefix('*')?.parse::<usize>().ok());
        for model in std::iter::once(0).chain(walls) {
            let roots = roots.span(model.checked_mul(8).ok_or("wall model")?, 8)?;
            let ids = [roots.i(0)?, roots.i(4)?];
            for root in ids {
                check(root >= 0, "missing legacy hull")?;
                let mut todo = vec![(root, 0usize)];
                while let Some((i, depth)) = todo.pop() {
                    if i < 0 {
                        continue;
                    }
                    check(depth < 96 && budget > 0, "legacy hull traversal budget")?;
                    budget -= 1;
                    let n = nodes.get(i as usize).ok_or("legacy hull child")?;
                    todo.extend(n.children.map(|c| (i32::from(c), depth + 1)));
                }
            }
            models.push(ids);
        }
        Ok(Self { nodes, models })
    }
    pub fn trace(&self, mut a: V, b: V, height: f32, mut hit: Hit) -> Hit {
        // Select the pre-expanded root by stance, not by the legacy hull's
        // compiled height. The mover's standing box is 62, not the old 72 units.
        let duck = height < super::STAND;
        let delta = sub(b, a);
        a[2] += if duck { 18. } else { 36. };
        for pair in &self.models {
            // Don't collide with a partition between two solid leaves. Only
            // an intervening open interval can give us a new entry face.
            let mut trace = Trace {
                start: a,
                delta,
                clear: false,
                hit: &mut hit,
            };
            self.visit(pair[usize::from(duck)], 0.0..1.0, ZERO, &mut trace);
            if !trace.clear {
                return Hit {
                    stuck: true,
                    all_solid: true,
                    time: 0.,
                    contact: 0.,
                    contents: super::brush::SOLID,
                    ..Hit::default()
                };
            }
        }
        hit.distance -= hit.normal[2] * if duck { 18. } else { 36. };
        hit
    }
    fn visit(&self, id: i32, t: std::ops::Range<f32>, entry: V, trace: &mut Trace<'_>) {
        if trace.clear && t.start >= trace.hit.contact {
            return;
        }
        if id < 0 {
            if id != -2 {
                trace.clear = true;
            } else if !trace.clear {
                trace.hit.stuck = true;
            } else {
                let hit = &mut trace.hit;
                hit.contents = super::brush::SOLID;
                let speed = -dot(trace.delta, entry);
                hit.normal = entry;
                hit.contact = t.start;
                hit.distance = dot(trace.start, entry) - speed * t.start;
                hit.time = if t.start == 1. {
                    1.
                } else {
                    (t.start - (1. / 32.) / speed.max(f32::EPSILON)).max(0.)
                };
            }
            return;
        }
        let n = &self.nodes[id as usize];
        let d = dot(trace.start, n.normal) - n.dist;
        let v = dot(trace.delta, n.normal);
        let x = d + v * t.start;
        let y = d + v * t.end;
        let back = x < 0.;
        let index = usize::from(back);
        let near = i32::from(n.children[index]);
        let reaches_face = t.end == 1. && y == 0. && x != 0.;
        if back == (y < 0.) && !reaches_face {
            self.visit(near, t, entry, trace);
            return;
        }
        let mid = (-d / v).clamp(t.start, t.end);
        self.visit(near, t.start..mid, entry, trace);
        let normal = if back { scale(n.normal, -1.) } else { n.normal };
        self.visit(i32::from(n.children[1 - index]), mid..t.end, normal, trace);
    }
}

struct Trace<'a> {
    start: V,
    delta: V,
    clear: bool,
    hit: &'a mut Hit,
}

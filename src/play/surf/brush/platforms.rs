// SPDX-License-Identifier: GPL-2.0-or-later
//! One-sided floor contacts for terrain and model-built courses. There are no fake
//! vertical walls between triangles and no hits on decorative non-solids.
use super::*;
#[cfg(test)]
mod tests;
impl Hulls {
    pub(in crate::play::surf) fn add_platforms(
        &mut self,
        files: &Files,
        models: bool,
        surfaces: &Footings,
    ) -> Result<()> {
        let mut mesh = Self::default();
        // Terrain can cover the whole level, but its raw vertices are already
        // in the BSP snapshot. Decode prop models only for unsupported starts.
        crate::scene::terrain(files, BLOCK, |tri, id, second| {
            mesh.floor_triangle(tri, surfaces.get(id, second))
        })?;
        if models && files.contains_key("props") {
            crate::scene::platforms(files, |tri, sound| mesh.floor_triangle(tri, sound))?;
        }
        if !mesh.solids.is_empty() {
            mesh.build(0, mesh.solids.len());
            mesh.event_root = mesh.nodes.len();
            self.platforms = Some(Box::new(mesh));
        }
        Ok(())
    }
    fn floor_triangle(&mut self, tri: [V; 3], sound: Footing) {
        if !tri.iter().flatten().all(|x| x.abs() < WORLD) {
            return;
        }
        let [a, b, c] = tri;
        let [x, y, z] = sub(b, a);
        let [u, v, w] = sub(c, a);
        let cross = [y * w - z * v, z * u - x * w, x * v - y * u];
        let len = dot(cross, cross).sqrt();
        if len < 0.01 || cross[2].abs() < 0.12 * len {
            return;
        }
        let n = scale(cross, cross[2].signum() / len);
        let start = self.planes.len();
        self.planes.push(Plane {
            normal: n,
            dist: dot(n, a),
        });
        for (p, q) in [(a, b), (b, c), (c, a)] {
            let [x, y, _] = sub(q, p);
            let normal = scale([y, -x, 0.], cross[2].signum());
            self.planes.push(Plane {
                normal,
                dist: dot(normal, p),
            });
        }
        let bounds = Bounds {
            lo: from_fn(|i| a[i].min(b[i]).min(c[i])),
            hi: from_fn(|i| a[i].max(b[i]).max(c[i])),
        };
        self.sounds.extend([sound; 4]);
        self.solids.push(Solid {
            bounds,
            start,
            end: start + 4,
            event: None,
            contents: SOLID,
        });
    }
    pub(super) fn floor_trace<const AUDIO: bool>(
        &self,
        hull: Bounds,
        a: V,
        b: V,
        hit: &mut Hit,
        budget: &mut Budget<AUDIO>,
    ) {
        self.visit(hull.sweep(a, b), false, budget, |solid, planes| {
            let n = planes[0].normal;
            let d = planes[0].expanded(hull);
            let x = dot(a, n) - d;
            let y = dot(b, n) - d;
            if x < -EPS || y > 0. || x <= y {
                return;
            }
            // Clip to the top vertex when the uphill support corner is
            // beyond the end of a ramp. Test the footprint at actual contact,
            // not at the backed-off time (which depends on approach speed).
            let mut contact = (x / (x - y)).max(0.);
            let mut time = ((x - EPS) / (x - y)).max(0.);
            let top = solid.bounds.hi[2];
            if a[2] + (b[2] - a[2]) * contact > top + EPS {
                if b[2] > top || a[2] <= b[2] {
                    return;
                }
                contact = (a[2] - top) / (a[2] - b[2]);
                time = (contact - EPS / (a[2] - b[2])).max(0.);
            }
            if contact >= hit.contact {
                return;
            }
            let p = add(a, scale(sub(b, a), contact));
            if !solid.bounds.overlaps(hull.sweep(p, p)) {
                return;
            }
            if planes[1..]
                .iter()
                .all(|edge| dot(p, edge.normal) <= edge.expanded(hull))
            {
                hit.normal = n;
                hit.time = if contact == 1. { 1. } else { time };
                hit.contact = contact;
                hit.distance = planes[0].dist;
                hit.contents = SOLID;
                if AUDIO {
                    hit.sound = self.sounds[solid.start];
                }
            }
        });
    }
}

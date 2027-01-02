// SPDX-License-Identifier: GPL-2.0-or-later
//! One-sided floor contacts for terrain and model-built courses. There are no fake
//! vertical walls between triangles and no hits on decorative non-solids.
use super::*;
#[cfg(test)]
mod tests;
impl Builder<'_> {
    /// Terrain as Momentum and the native mover have it: every triangle is a
    /// slab. Compared with 189 Momentum runs on 74 maps, the one-sided floors
    /// caught or dropped riders 71 times where these do not, and never the
    /// other way round.
    pub(in crate::play::surf) fn slabs(&mut self) -> Result<()> {
        let (hulls, surfaces) = (&mut self.hulls, self.surfaces);
        crate::scene::terrain(self.f, BLOCK, |tri, id, second| {
            hulls.slab(tri, surfaces.get(id, second))
        })
    }
}
/// Solid behind a terrain triangle, in BIH_ClipToTriangle.
const THICK: f32 = 4.;
/// Triangles steeper than this are no one-sided floor.
const STEEP: f32 = 0.12;
impl Hulls {
    /// Whether any ground is here as slabs.
    pub(in crate::play::surf) fn solid_terrain(&self) -> bool {
        self.solids.iter().any(|s| s.terrain)
    }
    /// The planes of BIH_TriangleNextPlane, in its order. Without the nine that
    /// pair an edge with a side of the player's box, the top of an overhang
    /// would hold a player who is still a body's width away from it.
    fn slab(&mut self, tri: [V; 3], sound: Footing) {
        let [a, b, c] = tri;
        let cross = |[x, y, z]: V, [u, v, w]: V| [y * w - z * v, z * u - x * w, x * v - y * u];
        // A Source face turns clockwise: this points out of the ground.
        let face = cross(sub(c, a), sub(b, a));
        let len = dot(face, face).sqrt();
        if !tri.iter().flatten().all(|x| x.abs() < WORLD) || len < 0.01 {
            return;
        }
        let n = scale(face, 1. / len);
        let start = self.planes.len();
        let mut plane = |normal: V, dist: f32| self.planes.push(Plane { normal, dist });
        plane(n, dot(n, a));
        plane(scale(n, -1.), THICK - dot(n, a));
        let edges = [(a, b, c), (b, c, a), (c, a, b)];
        let mut side = |axis: V, (p, q, other): (V, V, V)| {
            let out = cross(sub(q, p), axis);
            let size = dot(out, out).sqrt();
            if size < 1e-5 {
                return; // The edge runs along this axis.
            }
            let mut out = scale(out, 1. / size);
            if dot(out, sub(other, p)) > 0. {
                out = scale(out, -1.);
            }
            // Keep the back of the slab inside as well.
            plane(out, dot(out, p) + THICK * (-dot(out, n)).max(0.));
        };
        for e in edges {
            side(n, e);
        }
        for e in edges {
            for i in 0..3 {
                side(from_fn(|k| f32::from(u8::from(k == i))), e);
            }
        }
        let lo: V = from_fn(|i| a[i].min(b[i]).min(c[i]));
        let hi: V = from_fn(|i| a[i].max(b[i]).max(c[i]));
        for (sign, at) in [(1., hi), (-1., lo)] {
            for i in 0..3 {
                plane(from_fn(|k| if k == i { sign } else { 0. }), sign * at[i]);
            }
        }
        let end = self.planes.len();
        self.sounds.resize(end, sound);
        self.solids.push(Solid {
            bounds: Bounds { lo, hi },
            start,
            end,
            event: None,
            contents: SOLID,
            terrain: true,
        });
    }
    pub(in crate::play::surf) fn add_platforms(
        &mut self,
        files: &Files,
        models: bool,
        slabs: bool,
        surfaces: &Footings,
    ) -> Result<()> {
        let mut mesh = Self::default();
        // Terrain can cover the whole level, but its raw vertices are already
        // in the BSP snapshot. Decode prop models only for unsupported starts.
        if !slabs {
            crate::scene::terrain(files, BLOCK, |tri, id, second| {
                mesh.floor_triangle(tri, surfaces.get(id, second))
            })?;
        }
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
        if len < 0.01 || cross[2].abs() < STEEP * len {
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
            terrain: true,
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

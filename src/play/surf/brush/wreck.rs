// SPDX-License-Identifier: GPL-2.0-or-later
//! Extract actual finite faces once at impact, not a copy of the whole map.
//! All vertices are relative to the crash. Never close a hole with a face on
//! the query boundary or turn the edge of a displacement into a solid wall.
use super::*;

const LIMIT: usize = 2048;
const LO: V = [-720., -720., -1500.];
const HI: V = [720., 720., 520.];

struct Candidate<'a> {
    distance: f32,
    planes: &'a [Plane],
    terrain: bool,
    origin: V,
}
impl Hulls {
    fn nearby<'a>(&'a self, origin: V, terrain: bool, out: &mut Vec<Candidate<'a>>) {
        let bounds = Bounds {
            lo: add(origin, LO),
            hi: add(origin, HI),
        };
        self.query(bounds, false, |b, planes| {
            if b.contents & SOLID == 0 || planes.len() > 96 {
                return;
            }
            // A densely tessellated map mustn't crowd out a closer wall
            // simply because the BVH visited a different leaf first.
            if out.len() == 4096 {
                out.select_nth_unstable_by(LIMIT, |a, b| a.distance.total_cmp(&b.distance));
                out.truncate(LIMIT);
            }
            let d = sub(
                from_fn(|j| origin[j].max(b.bounds.lo[j]).min(b.bounds.hi[j])),
                origin,
            );
            out.push(Candidate {
                distance: dot(d, d),
                planes,
                terrain,
                origin,
            });
        });
    }

    pub(crate) fn wreck_mesh(&self, origin: V) -> Vec<[V; 3]> {
        let mut near = Vec::new();
        self.nearby(origin, false, &mut near);
        if let Some(t) = &self.platforms {
            t.nearby(origin, true, &mut near);
        }
        for r in &self.riders {
            r.hulls.nearby(sub(origin, r.shift), false, &mut near);
        }
        near.sort_unstable_by(|a, b| a.distance.total_cmp(&b.distance));
        let mut result = Vec::new();
        let (mut poly, mut scratch) = (Vec::with_capacity(16), Vec::with_capacity(16));
        let mut work = 65_536usize;
        for c in near {
            let planes = c.planes;
            // Platform side planes bound the triangle, but are not faces.
            for (face, p) in
                planes
                    .iter()
                    .enumerate()
                    .take(if c.terrain { 1 } else { planes.len() })
            {
                if work < planes.len() || result.len() == LIMIT {
                    return result;
                }
                work -= planes.len();
                let n = p.normal;
                let d = p.dist - dot(n, c.origin);
                let z = (0..3)
                    .max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()))
                    .unwrap();
                if n[z].abs() < 0.001 {
                    continue;
                }
                let (x, y) = ((z + 1) % 3, (z + 2) % 3);
                let point = |u, v| {
                    let mut q = ZERO;
                    q[x] = u;
                    q[y] = v;
                    q[z] = (d - n[x] * u - n[y] * v) / n[z];
                    q
                };
                poly.clear();
                poly.extend([
                    point(LO[x], LO[y]),
                    point(HI[x], LO[y]),
                    point(HI[x], HI[y]),
                    point(LO[x], HI[y]),
                ]);
                if n[z] < 0. {
                    poly.reverse();
                }
                let mut axis = ZERO;
                axis[z] = 1.;
                clip(&mut poly, &mut scratch, axis, HI[z]);
                clip(&mut poly, &mut scratch, scale(axis, -1.), -LO[z]);
                for (i, q) in planes.iter().enumerate() {
                    if poly.len() < 3 {
                        break;
                    }
                    if i != face {
                        clip(
                            &mut poly,
                            &mut scratch,
                            q.normal,
                            q.dist - dot(q.normal, c.origin),
                        );
                    }
                }
                for edge in poly.get(1..).unwrap_or_default().windows(2) {
                    let [a, b, c] = sub(edge[0], poly[0]);
                    let [x, y, z] = sub(edge[1], poly[0]);
                    let area = [b * z - c * y, c * x - a * z, a * y - b * x];
                    if dot(area, area) > 0.01 && result.len() < LIMIT {
                        result.push([poly[0], edge[0], edge[1]]);
                    }
                }
            }
        }
        result
    }
}

fn clip(poly: &mut Vec<V>, scratch: &mut Vec<V>, normal: V, dist: f32) {
    let Some(mut a) = poly.last().copied() else {
        return;
    };
    scratch.clear();
    let mut da = dot(normal, a) - dist;
    for &b in poly.iter() {
        let db = dot(normal, b) - dist;
        if (da > 0.) != (db > 0.) {
            scratch.push(add(a, scale(sub(b, a), da / (da - db))));
        }
        if db <= 0. {
            scratch.push(b);
        }
        a = b;
        da = db;
    }
    std::mem::swap(poly, scratch);
}

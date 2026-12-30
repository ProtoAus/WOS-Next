// SPDX-License-Identifier: GPL-2.0-or-later
//! Bake Source surface marks against exactly the index ranges used by the world.
//! A BSP face number is not a group number (tools and submodels can be absent).
use super::*;

const MARK: u32 = 1 << 20;
const MODULATE: u32 = 1 << 21;
const CONTACT: f32 = 4.;

fn static_decal(e: &Entity) -> bool {
    field(e, "classname") == "infodecal" && fixed(e) && field(e, "targetname").is_empty()
}

pub(in crate::scene) fn face_table(f: &Files, es: &[Entity], len: usize) -> Vec<Option<usize>> {
    if f.contains_key("@version")
        && !wide(f)
        && maps::version(f) != 30
        && (f.get("45").is_some_and(|b| !b.is_empty()) || es.iter().any(static_decal))
    {
        vec![None; len]
    } else {
        vec![]
    }
}

fn sub(a: V, b: V) -> V {
    add(a, scale(b, -1.))
}

// s and t are the duals of the two edges at origin. This keeps the clipping
// planes independent of the texture range, including mirrored and tiled UVs.
struct Projector {
    origin: V,
    normal: V,
    s: V,
    t: V,
    uv0: [f32; 2],
    uv1: [f32; 2],
    triangle: bool,
}
impl Projector {
    fn decal(origin: V, normal: V, [w, h]: [f32; 2]) -> Self {
        // Keep lettering upright on walls. On floors +X is right, +Y is up.
        let right = if normal[2].abs() > 0.999 {
            norm(cross([0., 1., 0.], normal))
        } else {
            norm(cross([0., 0., 1.], normal))
        };
        let down = cross(right, normal);
        Self {
            origin: sub(origin, add(scale(right, w * 0.5), scale(down, h * 0.5))),
            normal,
            s: scale(right, w.recip()),
            t: scale(down, h.recip()),
            uv0: [0.; 2],
            uv1: [1.; 2],
            triangle: false,
        }
    }
    fn overlay(q: &[u8]) -> Result<Vec<Self>> {
        let normal = norm(q.vec3(340)?);
        let u = [q.f(288)?, q.f(300)?, q.f(312)?];
        let u = norm(sub(u, scale(normal, dot(normal, u))));
        let v = scale(cross(normal, u), if q.f(324)? == 1. { -1. } else { 1. });
        let mut corners = [[0.; 3]; 4];
        for (i, corner) in corners.iter_mut().enumerate() {
            let [x, y, _] = q.vec3(280 + i * 12)?;
            *corner = add(scale(u, x), scale(v, y));
        }
        // c0->c3 is texture S, c0->c1 is texture T. Most overlays are affine;
        // split a trapezoid at c1-c3 rather than replacing it with a rectangle.
        let [a, b, c, d] = corners;
        let skew = sub(sub(c, b), sub(d, a));
        let triangle = dot(skew, skew) > 1e-8;
        let start = [q.f(264)?, q.f(272)?];
        let end = [q.f(268)?, q.f(276)?];
        let mut out = Vec::with_capacity(2);
        for (p, x, y, uv0, uv1) in [(a, d, b, start, end), (c, b, d, end, start)] {
            let (x, y) = (sub(x, p), sub(y, p));
            let det = dot(x, cross(y, normal));
            check(det.is_finite() && det.abs() > 1e-6, "collapsed overlay")?;
            out.push(Self {
                origin: add(q.vec3(328)?, p),
                normal,
                s: scale(cross(y, normal), det.recip()),
                t: scale(cross(normal, x), det.recip()),
                uv0,
                uv1,
                triangle,
            });
            if !triangle {
                break;
            }
        }
        Ok(out)
    }
}

#[derive(Clone, Copy, Default)]
struct ClipVertex {
    pos: V,
    local: V,
    light: [f32; 2],
}
impl ClipVertex {
    fn lerp(self, b: Self, t: f32) -> Self {
        let mix = |a, b| a + t * (b - a);
        Self {
            pos: from_fn(|i| mix(self.pos[i], b.pos[i])),
            local: from_fn(|i| mix(self.local[i], b.local[i])),
            light: from_fn(|i| mix(self.light[i], b.light[i])),
        }
    }
}

// A triangle gains at most one vertex per clipping plane. Interpolate the
// receiver's atlas coordinates as well as its position at each crossing.
fn clip(input: &[ClipVertex], output: &mut [ClipVertex; 9], plane: V, offset: f32) -> usize {
    let mut a = input[input.len() - 1];
    let mut da = dot(a.local, plane) + offset;
    let mut count = 0;
    for &b in input {
        let db = dot(b.local, plane) + offset;
        if (da < 0. && db > 0.) || (da > 0. && db < 0.) {
            // Use the same endpoint first on both sides of a shared edge.
            let Some(dst) = output.get_mut(count) else {
                return 0;
            };
            *dst = if da > 0. {
                a.lerp(b, da / (da - db))
            } else {
                b.lerp(a, db / (db - da))
            };
            count += 1;
        }
        if db >= 0. {
            let Some(dst) = output.get_mut(count) else {
                return 0;
            };
            *dst = b;
            count += 1;
        }
        (a, da) = (b, db);
    }
    count
}

fn face_normal([a, b, c]: [Vertex; 3]) -> V {
    // Source faces wind clockwise; even a valid face can begin with three
    // collinear surfedges. Use the compiled triangles, not that first triple.
    norm(cross(sub(c.pos, a.pos), sub(b.pos, a.pos)))
}

impl Scene {
    fn mark_triangle(&mut self, tri: [Vertex; 3], p: &Projector, depth: Option<f32>) {
        let normal = face_normal(tri);
        if dot(normal, p.normal) <= 0.001 {
            return;
        }
        let mut a = &mut [ClipVertex::default(); 9];
        let mut b = &mut [ClipVertex::default(); 9];
        for (dst, v) in a.iter_mut().zip(tri) {
            let d = sub(v.pos, p.origin);
            *dst = ClipVertex {
                pos: v.pos,
                local: [dot(d, p.s), dot(d, p.t), dot(d, p.normal)],
                light: v.light,
            };
        }
        let mut len = 3;
        let mut cut = |plane, offset| {
            len = clip(&a[..len], b, plane, offset);
            std::mem::swap(&mut a, &mut b);
            len >= 3
        };
        if !cut([1., 0., 0.], 0.) || !cut([0., 1., 0.], 0.) {
            return;
        }
        if p.triangle {
            if !cut([-1., -1., 0.], 1.) {
                return;
            }
        } else if !cut([-1., 0., 0.], 1.) || !cut([0., -1., 0.], 1.) {
            return;
        }
        if let Some(z) = depth
            && (!cut([0., 0., -1.], z) || !cut([0., 0., 1.], z))
        {
            return;
        }
        let mut normal = pack_normal(normal);
        normal[3] = -64; // world.vert: mark depth bias, not RNM or a billboard
        let first = self.vertices.len() as u32;
        self.vertices.extend(a[..len].iter().map(|v| Vertex {
            pos: v.pos,
            light: v.light,
            uv: from_fn(|i| p.uv0[i] + v.local[i] * (p.uv1[i] - p.uv0[i])),
            colour: [1.; 3],
            normal,
        }));
        for i in 2..len as u32 {
            self.indices.extend([first, first + i - 1, first + i]);
        }
    }
    fn receiver_mark(
        &mut self,
        group: usize,
        material: usize,
        patches: &[Projector],
        depth: Option<f32>,
    ) {
        let start = self.indices.len();
        let receiver = &self.groups[group];
        for i in (receiver.start..receiver.end).step_by(3) {
            let tri = from_fn(|j| self.vertices[self.indices[i + j] as usize]);
            for p in patches {
                self.mark_triangle(tri, p, depth);
            }
        }
        if self.indices.len() != start {
            self.groups.push(Group {
                material,
                prop: false,
                sky_layer: false,
                clusters: self.groups[group].clusters.clone(),
                start,
                end: self.indices.len(),
            });
        }
    }
}

// Explicit overlays already name their receiving faces. Only infodecals need
// a spatial search. Bounds must cover the *displaced* mesh, not its BSP plane.
struct Receiver {
    group: usize,
    lo: V,
    hi: V,
    displaced: bool,
}
impl Receiver {
    fn near(&self, p: V, radius: f32) -> bool {
        (0..3).all(|i| p[i] >= self.lo[i] - radius && p[i] <= self.hi[i] + radius)
    }
}
impl Scene {
    fn decal_receivers(&self, f: &Files, faces: &[Option<usize>]) -> Result<Vec<Receiver>> {
        let mut out = vec![];
        let world = &f["14"];
        for (face, &receiver) in faces
            .iter()
            .enumerate()
            .skip(world.u(40)?)
            .take(world.u(44)?)
        {
            let Some(group) = receiver else { continue };
            let flags = f["6"].u(f["7"].h(face * 56 + 10)? * 72 + 64)?;
            if flags & 0x2000 != 0 {
                // SURF_NODECALS
                continue;
            }
            let g = &self.groups[group];
            let mut lo = [f32::INFINITY; 3];
            let mut hi = [f32::NEG_INFINITY; 3];
            for &idx in &self.indices[g.start..g.end] {
                let p = self.vertices[idx as usize].pos;
                for i in 0..3 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
            }
            out.push(Receiver {
                group,
                lo,
                hi,
                displaced: f["7"].h(face * 56 + 12)? != 65535,
            });
        }
        Ok(out)
    }
    fn contact(&self, candidates: &[&Receiver], origin: V) -> Option<(V, V, bool)> {
        let mut hit = None;
        let mut best = CONTACT;
        for r in candidates {
            let g = &self.groups[r.group];
            for indices in self.indices[g.start..g.end].as_chunks::<3>().0 {
                let tri = indices.map(|i| self.vertices[i as usize]);
                let n = face_normal(tri);
                let dist = dot(sub(origin, tri[0].pos), n);
                if dist.abs() > best || dot(n, n) < 0.99 {
                    continue;
                }
                // The perpendicular foot must be inside the triangle, not just
                // inside a bounding box or somewhere on an infinite plane.
                if (0..3).all(|i| {
                    let a = tri[i].pos;
                    let edge = sub(tri[(i + 1) % 3].pos, a);
                    dot(cross(edge, sub(origin, a)), n) <= 0.001
                }) {
                    hit = Some((sub(origin, scale(n, dist)), n, r.displaced));
                    best = dist.abs();
                }
            }
        }
        hit
    }
}

fn mark_material(lib: &mut Library, f: &Files, name: &str) -> Result<(Material, [f32; 2])> {
    let id = lib.get(f, name)?;
    let mut m = lib.materials[id];
    check(m.diffuse != 0, "missing decal texture")?;
    let v = read_vmt(name, |file| {
        f.get(file)
            .map(|bytes| Vmt::parse(bytes, f.contains_key("@hdr")))
            .transpose()
    })?;
    let mut flags = m.surface.params[0] as u32 | MARK | (1 << 22);
    if v.shader == "decalmodulate" {
        flags |= MODULATE;
        m.mode = 1; // multiply the already lit destination, not two lightmaps
    }
    m.surface.params[0] = flags as f32;
    m.alpha = true;
    let tex = &lib.textures[m.diffuse as usize];
    let size = v.value("$decalscale", 1.);
    let size = if size > 0. { size } else { 1. };
    Ok((m, [tex.w as f32 * size, tex.h as f32 * size]))
}

fn overlay(
    q: &[u8],
    f: &Files,
    faces: &[Option<usize>],
) -> Result<(String, Vec<Projector>, Vec<usize>)> {
    let count = q.h(6)? & 0x3fff;
    check((1..=64).contains(&count), "overlay face count")?;
    let ti = f["6"].span(q.h(4)? * 72, 72)?;
    let td = f["2"].span(ti.u(68)? * 32, 32)?;
    let name = key(f["43"].z(f["44"].u(td.u(12)? * 4)?)?);
    let mut groups = Vec::with_capacity(count);
    for i in 0..count {
        if let Some(group) = *faces.get(q.u(8 + i * 4)?).ok_or("overlay face index")?
            && !groups.contains(&group)
        {
            groups.push(group);
        }
    }
    Ok((name, Projector::overlay(q)?, groups))
}

// Charge complete records before clipping; never truncate a mark midway.
fn accept(
    scene: &Scene,
    groups: impl Iterator<Item = usize>,
    work: &mut usize,
    limit: usize,
) -> bool {
    let indices: usize = groups
        .map(|i| {
            let g = &scene.groups[i];
            g.end - g.start
        })
        .sum();
    if indices > 96 * 1024 || indices > *work || scene.vertices.len() >= limit {
        return false;
    }
    *work -= indices;
    true
}

impl Scene {
    pub(in crate::scene) fn project_marks(
        &mut self,
        f: &Files,
        es: &[Entity],
        faces: &[Option<usize>],
    ) -> Result<()> {
        let bytes = f.get("45").map_or(&[][..], Vec::as_slice);
        let overlay_count = bytes.len() / 352;
        let mut overlays: Vec<&[u8]> = bytes
            .as_chunks::<352>()
            .0
            .iter()
            .take(4096)
            .map(|r| r.as_slice())
            .collect();
        overlays.sort_by_key(|q| q[7] >> 6); // stable within each authored render order
        let decals = es.iter().filter(|e| static_decal(e));
        let decal_count = decals.clone().count();
        let receivers = if decal_count == 0 {
            vec![]
        } else {
            self.decal_receivers(f, faces)?
        };
        let mut cache = BTreeMap::new();
        let mut last = None;
        let mut material = |lib: &mut Library, name: String| {
            let &(m, size) = cache
                .entry(name.clone())
                .or_insert_with(|| {
                    mark_material(lib, f, &name)
                        .map_err(|err| eprintln!("mark {name}: {err}"))
                        .ok()
                })
                .as_ref()?;
            // Scene sorts mark draws by material index. Share adjacent runs,
            // but never reorder an overlapping A/B/A stack into A/A/B.
            if let Some((prev, id)) = &last
                && *prev == name
            {
                return Some((*id, size));
            }
            let id = lib.materials.len();
            lib.materials.push(m);
            last = Some((name, id));
            Some((id, size))
        };
        let (mut baked_overlays, mut baked_decals, mut unattached, mut missing) = (0, 0, 0, 0);
        let start = self.indices.len();
        let limit = self.vertices.len() + 512 * 1024;
        let mut work = 4_000_000usize;
        for q in overlays {
            let Ok((name, patches, groups)) = overlay(q, f, faces) else {
                continue;
            };
            if !accept(self, groups.iter().copied(), &mut work, limit) {
                continue;
            }
            let Some((id, _)) = material(&mut self.lib, name) else {
                missing += 1;
                continue;
            };
            let before = self.indices.len();
            for group in groups {
                self.receiver_mark(group, id, &patches, None);
            }
            if self.indices.len() > before {
                baked_overlays += 1;
            } else {
                unattached += 1;
            }
        }
        // Bound the broad-phase scan separately from the triangle/output limits.
        let scans = (32_000_000 / receivers.len().max(1)).min(4096);
        for e in decals.take(scans) {
            let Ok(origin) = vec(field(e, "origin")) else {
                continue;
            };
            // Prove there is a receiver before loading or cloning the material.
            let nearby: Vec<_> = receivers
                .iter()
                .filter(|r| r.near(origin, CONTACT))
                .collect();
            if !accept(self, nearby.iter().map(|r| r.group), &mut work, limit) {
                continue;
            }
            let Some((pos, normal, displaced)) = self.contact(&nearby, origin) else {
                unattached += 1;
                continue;
            };
            let Some((id, size)) = material(&mut self.lib, key(field(e, "texture"))) else {
                missing += 1;
                continue;
            };
            if !size.iter().all(|x| (0.01..=16384.).contains(x)) {
                continue;
            }
            let patch = [Projector::decal(pos, normal, size)];
            let depth = if displaced {
                size[0].min(size[1]) * 0.5
            } else {
                0.125
            };
            let radius = (0.5 * size[0].hypot(size[1])).hypot(depth);
            let candidates: Vec<_> = receivers
                .iter()
                .filter(|r| r.displaced == displaced && r.near(pos, radius))
                .collect();
            if !accept(self, candidates.iter().map(|r| r.group), &mut work, limit) {
                continue;
            }
            let before = self.indices.len();
            for r in candidates {
                self.receiver_mark(r.group, id, &patch, Some(depth));
            }
            if self.indices.len() > before {
                baked_decals += 1;
            } else {
                unattached += 1;
            }
        }
        let rejected =
            overlay_count + decal_count - baked_overlays - baked_decals - unattached - missing;
        let tris = (self.indices.len() - start) / 3;
        eprintln!(
            "marks: {baked_overlays}/{overlay_count} overlays, {baked_decals}/{decal_count} infodecals, {tris} triangles, {unattached} unattached, {missing} missing material, {rejected} rejected"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipped_edges_preserve_receiver_lighting() {
        let vert = |x: f32, y: f32| ClipVertex {
            pos: [x, y, 10.],
            local: [x, y, 0.],
            light: [x * 0.25 + 0.5, y * 0.5],
        };
        let tri = [vert(-1., 0.), vert(1., 0.), vert(1., 1.)];
        let mut out = [ClipVertex::default(); 9];
        let n = clip(&tri, &mut out, [1., 0., 0.], 0.);
        assert_eq!(n, 4);
        for v in &out[..n] {
            assert!(v.pos[0] >= 0.);
            assert_eq!(v.light, vert(v.pos[0], v.pos[1]).light);
        }
        assert!(out[..n].iter().any(|v| v.pos == [0., 0.5, 10.]));
    }
}

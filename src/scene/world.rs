// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
mod grid;
pub(super) mod standin;
pub(super) use grid::corner;
pub(crate) use grid::terrain;
#[cfg(test)]
mod terrain_tests;
#[cfg(test)]
mod tests;
// Source compiled triangle lists preserve collinear T-junction vertices.
// Strata also stores complete curved patch meshes with *local* indices here.
struct Primitive {
    first: usize,
    count: usize,
    vertices: usize,
    vertex_count: usize,
    wide: bool,
}
fn primitive(f: &Files, face: &[u8]) -> Result<Option<Primitive>> {
    let Some(data) = f.get("37").filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let (n, index) = if wide(f) {
        (face.u(48)? >> 1, face.u(52)?)
    } else {
        (face.h(48)? & 32767, face.h(50)?)
    };
    if n != 1 {
        return Ok(None);
    }
    let wide = f["@primver"][0] == 1;
    let width = if wide { 4 } else { 2 };
    let d = data.span(index * width * 5, width * 5)?;
    if d[0] != 0 {
        return Ok(None);
    }
    let field = |i: usize| if wide { d.u(4 * i) } else { d.h(2 * i) };
    let p = Primitive {
        first: field(1)?,
        count: field(2)?,
        vertices: field(3)?,
        vertex_count: field(4)?,
        wide,
    };
    if p.count == 0 || p.count % 3 != 0 {
        return Ok(None);
    }
    f["39"].span(p.first * width, p.count * width)?;
    if p.vertex_count != 0 {
        f["38"].span(p.vertices * 12, p.vertex_count * 12)?;
    }
    Ok(Some(p))
}
fn leaf_faces(f: &Files, count: usize) -> Result<Vec<Vec<i32>>> {
    let mut clusters = vec![vec![]; count];
    let wide = wide(f);
    for l in f["10"].chunks_exact(if wide { 56 } else { 32 }) {
        let (c, first, n) = if wide {
            (l.i(4)?, l.u(36)?, l.u(40)?)
        } else {
            (l.h(4)? as i16 as i32, l.h(20)?, l.h(22)?)
        };
        if c < 0 {
            continue;
        }
        for i in first..first + n {
            let face = if wide {
                f["16"].u(i * 4)?
            } else {
                f["16"].h(i * 2)?
            };
            let t = clusters.get_mut(face).ok_or("invalid leaf face")?;
            if t.last() != Some(&c) {
                t.push(c)
            }
        }
    }
    Ok(clusters)
}
pub(super) fn rotate(p: V, angles: V) -> V {
    rotation(angles)(p)
}
pub(super) fn rotation(angles: V) -> impl Fn(V) -> V {
    let [(sp, cp), (sy, cy), (sr, cr)] = angles.map(|a| a.to_radians().sin_cos());
    move |[x, y, z]| {
        let a = cp * x + sp * (sr * y + cr * z);
        let b = cr * y - sr * z;
        [
            cy * a - sy * b,
            sy * a + cy * b,
            -sp * x + cp * (sr * y + cr * z),
        ]
    }
}
impl Scene {
    pub(super) fn fallback(&mut self, name: &str, error: &str) -> usize {
        if let Some(id) = self.missing.get(name) {
            return *id;
        }
        eprintln!("unresolved material {name}: {error}");
        // Never silently another installed material with the same basename: a
        // plain one of its kind, with a record of its own for the inventory.
        let kind = standin::kind(name);
        let diffuse = match self.standins.get(&kind) {
            Some(tex) => *tex,
            None => {
                let tex = self.lib.textures.len() as u32;
                self.lib.textures.push(standin::texture(kind));
                self.standins.insert(kind, tex);
                tex
            }
        };
        let shade = standin::shade(name);
        let glass = kind == standin::Kind::Glass;
        let id = self.lib.materials.len();
        self.lib.materials.push(Material {
            diffuse,
            tint: [shade, shade, shade, if glass { 0.3 } else { 1. }],
            alpha: glass,
            cutoff: if kind == standin::Kind::Nothing {
                0.5
            } else {
                0.
            },
            ..Default::default()
        });
        self.missing.insert(name.into(), id);
        id
    }
    fn surface(&mut self, f: &Files, name: &str) -> usize {
        if let Some(id) = self.missing.get(name) {
            return *id;
        }
        self.lib
            .get(f, name)
            .unwrap_or_else(|err| self.fallback(name, &err.to_string()))
    }
    fn skybox(&mut self, f: &Files, name: &str) {
        if name.is_empty() {
            return;
        }
        // Source sky face normals: rt +X, lf -X, bk +Y, ft -Y, up +Z, dn -Z.
        // Sky is view-relative and forced to the far plane in the vertex shader.
        let axes = [
            ([1., 0., 0.], [0., -1., 0.]),
            ([-1., 0., 0.], [0., 1., 0.]),
            ([0., 1., 0.], [1., 0., 0.]),
            ([0., -1., 0.], [-1., 0., 0.]),
            ([0., 0., 1.], [0., -1., 0.]),
            ([0., 0., -1.], [0., -1., 0.]),
        ];
        for (i, (normal, right)) in axes.into_iter().enumerate() {
            let key = format!("skybox/{name}{}", maps::SKY[i]);
            let down = if i == 4 {
                [1., 0., 0.]
            } else if i == 5 {
                [-1., 0., 0.]
            } else {
                [0., 0., -1.]
            };
            let corner = |u: f32, v: f32| {
                add(
                    normal,
                    add(scale(right, 2. * u - 1.), scale(down, 2. * v - 1.)),
                )
            };
            let src = match self.lib.get(f, &key) {
                Ok(id) => id,
                Err(err) => {
                    // A plain sky instead of a black hole.
                    let id = self.fallback(&key, &err.to_string());
                    let diffuse = self.lib.textures.len() as u32;
                    self.lib.textures.push(standin::sky(corner));
                    self.lib.materials[id] = Material {
                        diffuse,
                        ..Default::default()
                    };
                    id
                }
            };
            let mut m = self.lib.materials[src];
            let tex = &self.lib.textures[m.diffuse as usize];
            let vscale = if i < 4 && tex.w == tex.h * 2 { 2. } else { 1. };
            m.mode = 6;
            m.alpha = false;
            m.cutoff = 0.;
            let material = self.lib.materials.len();
            self.lib.materials.push(m);
            let start = self.indices.len();
            let base = self.vertices.len() as u32;
            for [u, v] in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
                self.vertices.push(Vertex {
                    pos: corner(u, v),
                    uv: [u, v * vscale],
                    light: [-1., -1.],
                    colour: [1.; 3],
                    normal: [0; 4],
                });
            }
            self.indices
                .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            self.groups.push(Group {
                material,
                prop: false,
                sky_layer: true,
                clusters: vec![-1],
                start,
                end: self.indices.len(),
            });
        }
    }
    pub(super) fn world(
        &mut self,
        f: &Files,
        es: &[Entity],
        patches: &[Option<LightPatch>],
    ) -> Result<()> {
        let live = !self.lights.lamps.is_empty();
        let mut brushes = BTreeMap::from([(0, ([0.; 3], [0.; 3], None))]);
        // Faces that a train carries, by train and material.
        let mut riders = BTreeMap::<_, Vec<u32>>::new();
        for e in es {
            let class = field(e, "classname");
            let origin = vec(field(e, "origin")).unwrap_or_default();
            if !matches!(
                class,
                "func_brush"
                    | "func_wall"
                    | "func_wall_toggle"
                    | "func_illusionary"
                    | "func_door"
                    | "func_door_rotating"
                    | "func_button"
                    | "func_rot_button"
                    | "func_rotating"
                    | "func_movelinear"
                    | "func_breakable"
                    | "func_breakable_surf"
                    | "func_water_analog"
                    | "func_tracktrain"
                    | "func_train"
                    | "func_detail"
                    | "func_physbox"
                    | "func_conveyor"
                    | "func_lod"
                    | "func_reflective_glass"
                    | "func_monitor"
                    | "func_plat"
                    | "func_tank"
            ) {
                continue;
            }
            if field(e, "rendermode") == "10"
                || field(e, "StartDisabled") == "1"
                || field(e, "rendermode") != "0" && field(e, "renderamt") == "0"
            {
                continue;
            }
            if let Some(id) = field(e, "model")
                .strip_prefix('*')
                .and_then(|s| s.parse::<usize>().ok())
                && id > 0
                && id < f["14"].len() / 48
            {
                let angles = if class == "func_door" {
                    [0.; 3]
                } else {
                    vec(field(e, "angles")).unwrap_or_default()
                };
                let train = live.then(|| crowd::train(es, e)).flatten();
                brushes.insert(id, (origin, angles, train));
            }
        }
        let mut clusters = leaf_faces(f, patches.len())?;
        let mut receivers = fixtures::decals::face_table(f, es, patches.len());
        let wide = wide(f);
        let mut corners = Vec::new();
        let mut sky_mask = None;
        for (id, (origin, angles, train)) in brushes {
            let mo = f["14"].span(id * 48, 48)?;
            for face in mo.u(40)?..mo.u(40)? + mo.u(44)? {
                let q = f["7"].span(face * 56, 56)?;
                let ti = f["6"].span(q.h(10)? * 72, 72)?;
                let td = f["2"].span(ti.u(68)? * 32, 32)?;
                let name = key(f["43"].z(f["44"].u(td.u(12)? * 4)?)?);
                let portal = ti.u(64)? & 6 != 0 || name.starts_with("tools/toolsskybox");
                let colour_tool = matches!(name.as_str(), "tools/toolsblack" | "tools/toolswhite");
                if !portal
                    && ((name.starts_with("tools/") && !colour_tool) || ti.u(64)? & 0x80 != 0)
                {
                    continue;
                }
                let material = if portal {
                    // Draw the authored sky boundaries into depth only. Merely
                    // omitting them reveals parts of other stages behind them.
                    self.sky += 1;
                    *sky_mask.get_or_insert_with(|| {
                        let i = self.lib.materials.len();
                        self.lib.materials.push(Material {
                            mode: 8,
                            ..Default::default()
                        });
                        i
                    })
                } else if colour_tool {
                    let shade = if name.ends_with("black") { 0. } else { 1. };
                    if let Some(id) = self.lib.materials.iter().position(|m| {
                        m.diffuse == 0 && m.mode == 1 && m.tint == [shade, shade, shade, 1.]
                    }) {
                        id
                    } else {
                        let id = self.lib.materials.len();
                        self.lib.materials.push(Material {
                            mode: 1,
                            frames: 1,
                            normal: 1,
                            tint: [shade, shade, shade, 1.],
                            ..Default::default()
                        });
                        id
                    }
                } else {
                    self.surface(f, &name)
                };
                let first = self.vertices.len() as u32;
                let start = self.indices.len();
                let mut mid = [0.; 3];
                let count = q.h(8)?;
                if count < 3 {
                    continue;
                }
                corners.clear();
                for k in 0..count {
                    let local = grid::corner(f, q, k, wide)?;
                    mid = add(mid, scale(local, 1. / count as f32));
                    corners.push(local);
                }
                let vertex =
                    |local: V, delta: V, alpha: f32, grid: Option<[f32; 2]>| -> Result<Vertex> {
                        let p = add(local, delta);
                        let pos = add(
                            origin,
                            if angles == [0.; 3] {
                                p
                            } else {
                                rotate(p, angles)
                            },
                        );
                        let proj = |off: usize| -> Result<f32> {
                            Ok(dot(local, ti.vec3(off)?) + ti.f(off + 12)?)
                        };
                        let uv = [
                            proj(0)? / td.u(16)?.max(1) as f32,
                            proj(16)? / td.u(20)?.max(1) as f32,
                        ];
                        // VRAD writes displacement luxels in row-major grid order
                        // from startPosition, independent of the texture axes.
                        let light = match (patches[face], grid) {
                            (None, _) => [-2.; 2],
                            (Some(patch), Some(st)) => patch.uv(st),
                            (Some(patch), None) => patch.projected([
                                proj(32)? - q.i(28)? as f32,
                                proj(48)? - q.i(32)? as f32,
                            ]),
                        };
                        Ok(Vertex {
                            pos,
                            uv,
                            light,
                            colour: [alpha, if grid.is_some() { 0. } else { 1. }, 1.],
                            normal: [0; 4],
                        })
                    };
                let disp = q.h(12)?;
                if disp != 65535 && count == 4 {
                    let d = grid::displacement(f, disp, wide)?;
                    let grid = grid::Grid::new(f, d, corners.as_slice().try_into().unwrap())?;
                    let n = grid.n;
                    for y in 0..=n {
                        for x in 0..=n {
                            let (base, delta, alpha, uv) = grid.sample(x, y)?;
                            self.vertices.push(vertex(base, delta, alpha, Some(uv))?);
                            if x < n && y < n {
                                self.indices.extend(grid.cell(x, y).map(|i| first + i));
                            }
                        }
                    }
                    // Centred differences on the actual displaced mesh. A packed
                    // normal shared by adjacent triangles also drives triplanar UVs.
                    for y in 0..=n {
                        for x in 0..=n {
                            let at = |x: usize, y: usize| {
                                self.vertices[first as usize + y * (n + 1) + x].pos
                            };
                            let du = add(
                                at((x + 1).min(n), y),
                                scale(at(x.saturating_sub(1), y), -1.),
                            );
                            let dv = add(
                                at(x, (y + 1).min(n)),
                                scale(at(x, y.saturating_sub(1)), -1.),
                            );
                            self.vertices[first as usize + y * (n + 1) + x].normal =
                                pack_normal(cross(du, dv));
                        }
                    }
                    self.displacements += 1;
                } else if let Some(prim) = primitive(f, q)? {
                    if prim.vertex_count > 0 {
                        for i in prim.vertices..prim.vertices + prim.vertex_count {
                            self.vertices
                                .push(vertex(f["38"].vec3(i * 12)?, [0.; 3], 0., None)?);
                        }
                    } else {
                        for &v in &corners {
                            self.vertices.push(vertex(v, [0.; 3], 0., None)?);
                        }
                    }
                    for j in prim.first..prim.first + prim.count {
                        let local = if prim.wide {
                            f["39"].u(j * 4)?
                        } else {
                            f["39"].h(j * 2)?
                        };
                        check(
                            local < self.vertices.len() - first as usize,
                            "primitive vertex index",
                        )?;
                        self.indices.push(first + local as u32);
                    }
                } else {
                    for (k, &v) in corners.iter().enumerate() {
                        self.vertices.push(vertex(v, [0.; 3], 0., None)?);
                        if k >= 2 {
                            self.indices
                                .extend([first, first + k as u32 - 1, first + k as u32]);
                        }
                    }
                }
                if disp == 65535 || count != 4 {
                    // T-junction repair can leave the first three surfedges
                    // collinear. The whole winding gives a stable plane for
                    // reflective faces and includes the inline model rotation.
                    let edges = corners.windows(2);
                    let mut n = [0.; 3];
                    for e in edges {
                        n = add(
                            n,
                            cross(
                                add(e[1], scale(corners[0], -1.)),
                                add(e[0], scale(corners[0], -1.)),
                            ),
                        );
                    }
                    if angles != [0.; 3] {
                        n = rotate(n, angles);
                    }
                    let n = pack_normal(n);
                    for v in &mut self.vertices[first as usize..] {
                        v.normal = n;
                    }
                }
                // Negative W is directional lighting; positive W is reserved
                // for billboard expansion. Flat pages need no RNM samples.
                if ti.u(64)? & 0x800 != 0 && patches[face].is_some() {
                    for v in &mut self.vertices[first as usize..] {
                        v.normal[3] = -127;
                    }
                }
                if let Some(train) = train
                    && !portal
                {
                    riders
                        .entry((train, material))
                        .or_default()
                        .extend(self.indices.drain(start..));
                    continue;
                }
                let mut cs = std::mem::take(&mut clusters[face]);
                if cs.is_empty() {
                    cs.push(cluster(f, add(mid, origin))?);
                }
                if !portal && let Some(receiver) = receivers.get_mut(face) {
                    *receiver = Some(self.groups.len());
                }
                self.groups.push(Group {
                    material,
                    prop: false,
                    sky_layer: false,
                    clusters: cs,
                    start,
                    end: self.indices.len(),
                });
            }
        }
        for ((train, material), indices) in riders {
            let still = crowd::Place::new([0.; 3], [0.; 3], [1.; 3]);
            self.crowd
                .add_rider(train, vec![(material, indices, 0)], still);
        }
        if !receivers.is_empty() {
            self.project_marks(f, es, &receivers)?;
        }
        if self.sky > 0 {
            self.skybox(f, &key(field(&es[0], "skyname")));
        }
        Ok(())
    }
}

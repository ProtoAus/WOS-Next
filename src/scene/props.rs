// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
#[cfg(test)]
mod lamp_tests;
mod pieces;
pub(crate) use pieces::pieces;
#[cfg(test)]
mod tests;
struct Mesh {
    material: usize,
    verts: Vec<Vertex>,
    indices: Vec<u32>,
    // Strip-group order in a VHV is not VVD vertex order.
    bake_order: Vec<usize>,
    mesh_id: usize,
}
struct Instance {
    name: String,
    pos: V,
    light_origin: Option<V>,
    angles: V,
    scale: V,
    clusters: Vec<i32>,
    train: Option<usize>,
}
// One slot per distinct model, in first-use order. Material indices and
// texture IDs belong to the main thread, not the first worker to finish.
#[derive(Default)]
struct Model<'a> {
    path: &'a str,
    names: Vec<String>,
    meshes: Vec<Mesh>,
    /// The box around all of it.
    span: (V, V),
    error: Option<String>,
}
impl Model<'_> {
    /// Whether this copy needs nothing of its own but a place.
    fn shared(&self, f: &Files, id: usize, lib: &Library) -> bool {
        !["", "hdr_"]
            .iter()
            .any(|kind| f.contains_key(&format!("sp_{kind}{id}.vhv")))
            && self.meshes.iter().all(|m| {
                let m = &lib.materials[m.material];
                !m.alpha && !m.additive
            })
    }
    /// The model as it is, lit by nothing, and a ball around it.
    fn plain(&self, vertices: &mut Vec<Vertex>) -> (crowd::Meshes, (V, f32)) {
        let mut meshes = vec![];
        for m in &self.meshes {
            meshes.push((m.material, m.indices.clone(), vertices.len() as i32));
            vertices.extend(m.verts.iter().map(|v| Vertex {
                normal: pack_normal(v.colour),
                colour: [0.; 3],
                light: [-3., 0.],
                ..*v
            }));
        }
        let centre = scale(add(self.span.0, self.span.1), 0.5);
        let far = |v: &Vertex| {
            let d = add(v.pos, scale(centre, -1.));
            dot(d, d)
        };
        let verts = self.meshes.iter().flat_map(|m| &m.verts);
        let radius = verts.map(far).fold(0., f32::max).sqrt();
        (meshes, (centre, radius))
    }
}
fn model(f: &Files, path: &str, names: &mut Vec<String>) -> Result<Vec<Mesh>> {
    let mdl = f.get(path).ok_or_else(|| format!("missing model {path}"))?;
    let root = path.strip_suffix(".mdl").ok_or("model name")?;
    let vtx = f
        .get(&format!("{root}.dx90.vtx"))
        .ok_or("missing dx90.vtx")?;
    let vvd = f.get(&format!("{root}.vvd")).ok_or("missing vvd")?;
    check(
        mdl.span(0, 4)? == b"IDST"
            && (44..=49).contains(&mdl.u(4)?)
            && vvd.span(0, 4)? == b"IDSV"
            && vtx.u(0)? == 7,
        "model version",
    )?;
    check(
        mdl.u(8)? == vtx.u(16)? && mdl.u(8)? == vvd.u(8)?,
        "model checksum",
    )?;
    let materials = crate::mounts::model_materials(f, mdl)?;
    let mut order = Vec::new();
    let vertices = vvd.u(16)?;
    check(vertices < 2_000_000, "vertex budget")?;
    for i in 0..vvd.u(48)? {
        let fix = vvd.span(vvd.u(52)? + 12 * i, 12)?;
        let first = fix.u(4)?;
        let count = fix.u(8)?;
        check(
            first + count <= vertices && order.len() + count <= vertices,
            "VVD fixup",
        )?;
        order.extend(first..first + count);
    }
    let extra = if mdl.u(4)? >= 49 { 8 } else { 0 };
    let body = mdl.u(236)?;
    let model = body + mdl.u(body + 12)?;
    let b = vtx.u(32)?;
    let m = b + vtx.u(b + 4)?;
    let lod = m + vtx.u(m + 4)?;
    check(
        mdl.u(232)? >= 1 && mdl.u(body + 4)? >= 1 && vtx.u(lod)? == mdl.u(model + 72)?,
        "unsupported body group",
    )?;
    let mut meshes = vec![];
    for mi in 0..vtx.u(lod)? {
        let mesh = model + mdl.u(model + 76)? + mi * 116;
        let index = mdl.u(mesh)?;
        let index = if index < mdl.u(220)? && mdl.u(224)? > 0 {
            mdl.h(mdl.u(228)? + 2 * index)?
        } else {
            index
        };
        let name = materials.get(index).ok_or("MDL material")?;
        let stem = name
            .rsplit('/')
            .next()
            .unwrap_or(name)
            .trim_end_matches(".vmt");
        if matches!(
            stem,
            "nodraw" | "toolsnodraw" | "paintclip" | "debugempty" | "no_material"
        ) {
            continue;
        }
        // Preserve requests made before a later malformed strip, too.
        names.push(name.clone());
        let first = mdl.u(mesh + 12)?;
        let mut verts = vec![];
        for j in 0..mdl.u(mesh + 8)? {
            let id = if order.is_empty() {
                first + j
            } else {
                *order.get(first + j).ok_or("VVD fixup index")?
            };
            let v = vvd.span(vvd.u(56)? + id * 48, 48)?;
            verts.push(Vertex {
                pos: v.vec3(16)?,
                uv: [v.f(40)?, v.f(44)?],
                colour: v.vec3(28)?,
                normal: [0; 4],
                light: [0.; 2],
            });
        }
        let vmesh = lod + vtx.u(lod + 4)? + mi * 9;
        let mut indices = vec![];
        let mut bake_order = vec![];
        for j in 0..vtx.u(vmesh)? {
            let group = vmesh + vtx.u(vmesh + 4)? + j * (25 + extra);
            let n = vtx.u(group + 8)?;
            let data = group + vtx.u(group + 12)?;
            let lookup = group + vtx.u(group + 4)?;
            let strips = vtx.u(group + 16)?;
            for k in 0..vtx.u(group)? {
                let vertex = vtx.h(lookup + 9 * k + 4)?;
                check(vertex < verts.len(), "bad VTX lighting remap")?;
                bake_order.push(vertex);
            }
            if n == 0 || strips == 0 {
                continue;
            }
            let mut remap = vec![];
            for k in 0..n {
                let id = vtx.h(data + 2 * k)?;
                check(id < vtx.u(group)?, "bad VTX index")?;
                let vertex = vtx.h(lookup + 9 * id + 4)?;
                check(vertex < verts.len(), "bad VVD index")?;
                remap.push(vertex as u32);
            }
            for si in 0..strips {
                let strip = group + vtx.u(group + 20)? + si * (27 + extra);
                let start = vtx.u(strip + 4)?;
                let count = vtx.u(strip)?;
                let part = remap.get(start..start + count).ok_or("VTX strip range")?;
                match vtx.span(strip + 18, 1)?[0] & 3 {
                    // Older compilers also write a single unflagged triangle
                    // list spanning the entire strip group (including MDL49).
                    0 if strips == 1 && start == 0 && count == n && n % 3 == 0 => {
                        indices.extend_from_slice(part)
                    }
                    1 if count % 3 == 0 => indices.extend_from_slice(part),
                    2 => {
                        for (k, t) in part.windows(3).enumerate() {
                            if t[0] != t[1] && t[0] != t[2] && t[1] != t[2] {
                                indices.extend([t[k & 1], t[1 - (k & 1)], t[2]]);
                            }
                        }
                    }
                    _ => return Err("unsupported VTX primitive".into()),
                }
            }
        }
        meshes.push(Mesh {
            material: 0, // resolved in order after the parallel decode
            verts,
            indices,
            mesh_id: mi,
            bake_order,
        });
    }
    Ok(meshes)
}
/// Baked LOD0 lighting from this BSP only. Preserve separate mesh records,
/// including the slots of hidden meshes. Missing or mismatched data falls back
/// to the ambient cube instead of applying another prop's lighting.
struct Baked {
    data: Vec<u8>,
    offsets: Vec<usize>,
    stride: usize,
}
impl Baked {
    fn read(f: &Files, id: usize, checksum: usize, meshes: &[Mesh]) -> Result<Self> {
        let hdr = format!("sp_hdr_{id}.vhv");
        let ldr = format!("sp_{id}.vhv");
        let key = if f.contains_key(&hdr) && (f.contains_key("@hdr") || !f.contains_key(&ldr)) {
            hdr
        } else {
            ldr
        };
        let data = read_embedded(f, &key)?;
        let stride = data.u(12)?;
        let n = data.u(20)?;
        check(
            data.u(0)? == 2
                && data.u(4)? == checksum
                && matches!(stride, 4 | 12)
                && (1..=1024).contains(&n),
            "VHV header",
        )?;
        let mut records = vec![];
        for i in 0..n {
            let h = data.span(40 + 28 * i, 28)?;
            if h.u(0)? == 0 {
                records.push((h.u(4)?, h.u(8)?));
            }
        }
        let mut offsets = vec![];
        for mesh in meshes {
            let &(count, offset) = records.get(mesh.mesh_id).ok_or("VHV mesh")?;
            check(
                count == mesh.bake_order.len() && offset >= 40 + 28 * n,
                "VHV count",
            )?;
            data.span(offset, count * stride)?;
            offsets.push(offset);
        }
        Ok(Self {
            data,
            offsets,
            stride,
        })
    }
    fn apply(&self, i: usize, m: &Mesh, verts: &mut [Vertex]) {
        let offset = self.offsets[i];
        for (&idx, sample) in m
            .bake_order
            .iter()
            .zip(self.data[offset..].chunks_exact(self.stride))
        {
            // VRAD emits either BGRA or three BGRA basis samples. A flat
            // normal uses the mean of the encoded channels, not of alpha.
            let v = &mut verts[idx];
            v.colour = from_fn(|k| {
                sample
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| c[2 - k] as f32)
                    .sum::<f32>()
                    * (2. / (255. * (self.stride / 4) as f32))
            });
            v.light = [-3.; 2];
        }
    }
}
fn ambient(f: &Files, id: usize, pos: V) -> Result<[V; 6]> {
    let wide = wide(f);
    let stride = if wide { 56 } else { 32 };
    let leaf = f["10"].span(id * stride, stride)?;
    if f["52"].is_empty() || f["56"].is_empty() {
        return Ok([[0.42; 3]; 6]);
    }
    let index = &f["52"];
    let (count, first) = if index.len() == 8 * (f["10"].len() / stride) {
        (index.u(id * 8)?, index.u(id * 8 + 4)?)
    } else {
        (index.h(id * 4)?, index.h(id * 4 + 2)?)
    };
    if count == 0 {
        return Ok([[0.; 3]; 6]);
    }
    let samples = f["56"].span(first * 28, count * 28)?.as_chunks::<28>().0;
    let mut lo = [0.; 3];
    let mut hi = [0.; 3];
    for k in 0..3 {
        (lo[k], hi[k]) = if wide {
            (leaf.f(12 + 4 * k)?, leaf.f(24 + 4 * k)?)
        } else {
            (
                leaf.h(8 + 2 * k)? as i16 as f32,
                leaf.h(14 + 2 * k)? as i16 as f32,
            )
        };
    }
    Ok(lamps::blend(samples, lo, hi, pos))
}

// The pinned v20 pack carries ambient samples and world lamps but no VHV.
// Get the authored illumination point, falling back to the MDL illumination
// centre. Dynamic props may be planted in solid space; try above and below.
fn illumination(f: &Files, inst: &Instance, dynamic: bool) -> Option<(V, [V; 6], i32)> {
    // studiohdr_t: eye position at 80, then the model illumination point.
    let local = f.get(&inst.name)?.vec3(92).ok()?;
    let offset = world::rotate(from_fn(|k| local[k] * inst.scale[k]), inst.angles);
    let model = add(inst.pos, offset);
    let samples = [24., 0., -24., -48.]
        .into_iter()
        .take(if dynamic { 4 } else { 0 })
        .map(|dz| add(inst.pos, [0., 0., dz]));
    inst.light_origin
        .into_iter()
        .chain([model])
        .chain(samples)
        .find_map(|p| {
            let id = leaf(f, p).ok()?;
            if id == 0 || f.get("52")?.h(4 * id).ok()? == 0 {
                return None;
            }
            Some((p, ambient(f, id, p).ok()?, leaf_cluster(f, id).ok()?))
        })
}

// Visit the BSP cells intersected by this segment, including narrow
// walls. Reject broken or cyclic trees conservatively and bound the work.
fn clear_lamp_path(f: &Files, a: V, b: V) -> bool {
    let (Some(nodes), Some(planes), Some(leaves)) = (f.get("5"), f.get("1"), f.get("10")) else {
        return false;
    };
    let (node_size, leaf_size) = if wide(f) { (48, 56) } else { (32, 32) };
    let mut stack = [(0i32, [0.; 3], [0.; 3]); 64];
    stack[0] = (0, a, b);
    let mut count = 1;
    for _ in 0..1024 {
        if count == 0 {
            return true;
        }
        count -= 1;
        let (n, start, end) = stack[count];
        if n < 0 {
            if leaves.u((!n) as usize * leaf_size).unwrap_or(1) & 1 != 0 {
                return false;
            }
            continue;
        }
        let off = n as usize * node_size;
        let Ok(q) = nodes.u(off) else {
            return false;
        };
        let (Ok(dir), Ok(offset)) = (planes.vec3(q * 20), planes.f(q * 20 + 12)) else {
            return false;
        };
        let Ok(front) = nodes.i(off + 4) else {
            return false;
        };
        let Ok(back) = nodes.i(off + 8) else {
            return false;
        };
        let da = dot(start, dir) - offset;
        let db = dot(end, dir) - offset;
        if da >= 0. && db >= 0. {
            stack[count] = (front, start, end);
        } else if da < 0. && db < 0. {
            stack[count] = (back, start, end);
        } else {
            if count + 1 == stack.len() {
                return false;
            }
            let mid = add(start, scale(add(end, scale(start, -1.)), da / (da - db)));
            let (x, y) = if da >= 0. {
                (front, back)
            } else {
                (back, front)
            };
            stack[count] = (y, mid, end);
            count += 1;
            stack[count] = (x, start, mid);
        }
        count += 1;
    }
    false
}
struct Placement<'a> {
    id: usize,
    instance: &'a Instance,
    meshes: &'a [Mesh],
    vertices: usize,
    cube: [V; 6],
    probe: V,
    cluster: i32,
    baked: bool,
}
// Non-baked models need the direct component as well as the leaf's
// indirect cube. Strata has a different record; retain its existing path.
fn source_lamps(f: &Files) -> bool {
    f.get("@lightver").is_some_and(|v| v.first() == Some(&0))
        && f.get("56").is_some_and(|v| !v.is_empty())
}
struct Lamp {
    pos: V,
    power: V,
    cluster: i32,
    dir: V,
    cone: Option<V>,
    falloff: V,
    radius: f32,
}
impl Lamp {
    fn read(l: &[u8], authored: bool) -> Result<Option<Self>> {
        let kind = l.u(40)?;
        if authored {
            if kind > 2 || l.u(44)? != 0 || l.u(76)? & 1 != 0 {
                return Ok(None);
            }
        } else if kind != 1 {
            return Ok(None);
        }
        let cone = match (authored, kind) {
            (true, 0) => Some([1., 0., 1.]),
            (true, 2) => {
                let mut cone = l.vec3(48)?;
                if cone[2] == 0. {
                    cone[2] = 1.;
                }
                Some(cone)
            }
            _ => None,
        };
        let falloff = if !authored || kind == 0 {
            [0., 0., 1.]
        } else {
            l.vec3(64)?
        };
        // Validate immutable properties once, not at every corner.
        let dir = l.vec3(24)?;
        let power = l.vec3(12)?;
        if power.iter().any(|x| x.abs() > lamps::LIMIT)
            || cone.is_some_and(|edge| {
                let len2 = dot(dir, dir);
                len2 <= 0. || len2 > lamps::LIMIT || edge.iter().any(|x| x.abs() > lamps::LIMIT)
            })
        {
            return Ok(None);
        }
        Ok(Some(Self {
            pos: l.vec3(0)?,
            power,
            cluster: l.i(36)?,
            dir,
            cone,
            falloff,
            radius: if authored { l.f(60)? } else { 0. },
        }))
    }
}
mod lamps;
mod ramp;
struct Lighting<'a> {
    files: &'a Files,
    vis: &'a Pvs,
    static_count: usize,
    sun: Option<(V, V)>,
    lights: &'a [Lamp],
}
struct PropTable<'a> {
    data: &'a [u8],
    base: usize,
    width: usize,
    version: u8,
    records: &'a [u8],
    stride: usize,
    count: usize,
}
impl<'a> PropTable<'a> {
    fn read(f: &'a Files) -> Result<Self> {
        let data = f.get("props").ok_or("missing static props")?.as_slice();
        let version = f
            .get("@sprp")
            .and_then(|v| v.first())
            .copied()
            .unwrap_or(10);
        let base = 4 + data.u(0)? * 128;
        let width = if version >= 12 { 4 } else { 2 };
        let table = base + 4 + data.u(base)? * width;
        let count = data.u(table)?;
        let records = &data[table + 4..];
        let stride = records.len().checked_div(count).unwrap_or(1);
        check(
            count == 0 || ((56..=100).contains(&stride) && count <= 100000),
            "sprp stride/count",
        )?;
        Ok(Self {
            data,
            base,
            width,
            version,
            records,
            stride,
            count,
        })
    }
    fn iter(&self) -> impl Iterator<Item = &'a [u8]> {
        self.records.chunks_exact(self.stride).take(self.count)
    }
    fn name(&self, p: &[u8]) -> Result<String> {
        let start = 4 + 128 * p.h(24)?;
        check(start < self.base, "bad prop name index")?;
        Ok(key(self.data.span(start, 128)?.z(0)?))
    }
}
/// Fallback for courses built from solid models instead of world brushes.
/// Reuse the checked render decoder. Group instances so fallback collision
/// decodes each model at most once, with its own triangle budget.
pub(crate) fn platforms(f: &Files, mut emit: impl FnMut([V; 3], Footing)) -> Result<()> {
    let table = PropTable::read(f)?;
    let mut groups = BTreeMap::new();
    for p in table.iter() {
        // SOLID_VPHYSICS only. Don't give decorative instances a floor.
        if p[30] != 6 {
            continue;
        }
        let name = table.name(p)?;
        groups.entry(name).or_insert_with(Vec::new).push(p);
    }
    let mut triangle_budget = 256_000;
    for (name, instances) in groups.into_iter().take(256) {
        let Ok(meshes) = model(f, &name, &mut vec![]) else {
            continue;
        };
        let sound = Footing::model(f, &name);
        for p in instances {
            let origin = p.vec3(0)?;
            let rot = world::rotation(p.vec3(12)?);
            let factors = prop_scale(p, table.version)?;
            for mesh in &meshes {
                let tris = mesh.indices.as_chunks::<3>().0;
                if tris.len() > triangle_budget {
                    return Ok(());
                }
                triangle_budget -= tris.len();
                for tri in tris {
                    emit(
                        tri.map(|i| {
                            let pos = mesh.verts[i as usize].pos;
                            add(origin, rot(from_fn(|k| pos[k] * factors[k])))
                        }),
                        sound,
                    );
                }
            }
        }
    }
    Ok(())
}
fn prop_scale(p: &[u8], version: u8) -> Result<V> {
    Ok((if version >= 12 {
        p.vec3(p.len() - 12)?
    } else if version >= 11 {
        [p.f(p.len() - 4)?; 3]
    } else {
        [1.; 3]
    })
    .map(|x| if x > 0. && x <= 64. { x } else { 1. }))
}
/// The groups of one model, the middle of its box and half its edges.
type Boxed = (std::ops::Range<usize>, V, [V; 3]);
impl Scene {
    pub(super) fn props(&mut self, f: &Files, ents: &[Entity]) -> Result<Vec<Boxed>> {
        let mut instances = vec![];
        let live = !self.lights.lamps.is_empty();
        let table = PropTable::read(f)?;
        let PropTable {
            data: sprp,
            width,
            base,
            count,
            stride,
            version,
            ..
        } = table;
        for p in table.iter() {
            let mut clusters = vec![];
            for k in p.h(26)?..p.h(26)? + p.h(28)? {
                let idx = if width == 4 {
                    sprp.u(base + 4 + 4 * k)?
                } else {
                    sprp.h(base + 4 + 2 * k)?
                };
                let c = leaf_cluster(f, idx)?;
                if c >= 0 {
                    clusters.push(c)
                }
            }
            let name = table.name(p)?;
            // In the SDK v10 record byte 31 is padding; flags live at 64.
            let flags = if version == 10 && stride == 72 {
                p[64]
            } else {
                p[31]
            };
            instances.push(Instance {
                name,
                light_origin: if flags & 2 != 0 && !f.contains_key("@version") {
                    Some(p.vec3(44)?)
                } else {
                    None
                },
                pos: p.vec3(0)?,
                angles: p.vec3(12)?,
                scale: prop_scale(p, version)?,
                clusters,
                train: None,
            });
        }
        for e in ents.iter().filter(|e| {
            matches!(
                field(e, "classname"),
                "prop_dynamic"
                    | "prop_dynamic_override"
                    | "prop_physics"
                    | "prop_physics_multiplayer"
                    | "prop_physics_override"
                    | "prop_static"
            ) && field(e, "StartDisabled") != "1"
                && field(e, "model").ends_with(".mdl")
        }) {
            let pos = vec(field(e, "origin")).unwrap_or_default();
            let angles = vec(field(e, "angles")).unwrap_or_default();
            let scale = [field(e, "modelscale")
                .parse::<f32>()
                .ok()
                .filter(|x| *x > 0. && *x <= 64.)
                .unwrap_or(1.); 3];
            instances.push(Instance {
                name: key(field(e, "model")),
                light_origin: None,
                pos,
                angles,
                scale,
                clusters: vec![],
                train: live.then(|| crowd::train(ents, e)).flatten(),
            });
        }
        let (workers, profile) = loading::config();
        let start = Instant::now();
        let mut lookup = BTreeMap::new();
        let mut models = vec![];
        for inst in &instances {
            lookup.entry(inst.name.as_str()).or_insert_with(|| {
                models.push(Model {
                    path: &inst.name,
                    ..Default::default()
                });
                models.len() - 1
            });
        }
        loading::batches(workers.min(models.len()), models.iter_mut(), |slot| {
            match model(f, slot.path, &mut slot.names) {
                Ok(meshes) => {
                    let mut span = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
                    for v in meshes.iter().flat_map(|m| &m.verts) {
                        span.0 = from_fn(|i| span.0[i].min(v.pos[i]));
                        span.1 = from_fn(|i| span.1[i].max(v.pos[i]));
                    }
                    (slot.meshes, slot.span) = (meshes, span);
                }
                Err(e) => slot.error = Some(e.to_string()),
            }
            Ok(())
        })?;
        let decoded = Instant::now();
        for slot in &mut models {
            for (i, name) in slot.names.drain(..).enumerate() {
                let material = self
                    .lib
                    .get(f, &name)
                    .unwrap_or_else(|err| self.fallback(&name, &err.to_string()));
                if let Some(m) = slot.meshes.get_mut(i) {
                    m.material = material;
                }
            }
            if let Some(error) = &slot.error {
                eprintln!("skip model {}: {error}", slot.path);
            }
        }
        let resolved = Instant::now();
        let env = ents
            .iter()
            .find(|e| field(e, "classname") == "light_environment");
        let lit = |key: &str, default: V| -> V {
            let Some(e) = env else { return default };
            let vals = field(e, key)
                .split_whitespace()
                .filter_map(|s| s.parse::<f32>().ok())
                .collect::<Vec<_>>();
            if vals.len() < 4 {
                return default;
            }
            from_fn(|i| (vals[i] / 255.).clamp(0., 1.).powf(2.2) * (vals[3] / 255.).clamp(0., 4.))
        };
        let sky = lit("_ambient", [0.12; 3]);
        let sun = lit("_light", [0.; 3]);
        let angles = env
            .and_then(|e| vec(field(e, "angles")).ok())
            .unwrap_or_default();
        let pitch = env
            .and_then(|e| field(e, "pitch").parse::<f32>().ok())
            .unwrap_or(angles[0]);
        let (sp, cp) = pitch.to_radians().sin_cos();
        let (sy, cy) = angles[1].to_radians().sin_cos();
        let dir = [-cp * cy, -cp * sy, -sp];
        let mut lights = vec![];
        let light_size = if f.get("@lightver").is_some_and(|v| v[0] > 0) {
            100
        } else {
            88
        };
        // A map without a version entry has lamps with their own falloff too.
        let authored = source_lamps(f) || (!f.contains_key("@version") && f.contains_key("56"));
        for l in f["15"].chunks_exact(light_size) {
            if let Some(lamp) = Lamp::read(l, authored)? {
                lights.push(lamp);
            }
        }
        // Bound expanded geometry and uploads even on densely forested maps.
        const MAX_VERTICES: usize = (512 << 20) / std::mem::size_of::<Vertex>();
        const MAX_INDICES: usize = (192 << 20) / std::mem::size_of::<u32>();
        // Admission, groups, offsets and leaf errors remain in BSP order. Each
        // worker writes directly to its own final range; no scene-sized copy.
        let versioned = f.contains_key("@version");
        let sunlight = versioned && self.sky > 0 && env.is_some();
        let mut jobs = Vec::with_capacity(instances.len());
        let mut copies = vec![vec![]; if live { models.len() } else { 0 }];
        let mut riders = vec![];
        let mut boxes = vec![];
        let first = self.vertices.len();
        let mut total = first;
        for (id, inst) in instances.iter().enumerate() {
            let meshes = &models[lookup[inst.name.as_str()]].meshes;
            let vertices = meshes.iter().map(|m| m.verts.len()).sum::<usize>();
            if meshes.is_empty()
                || total + vertices > MAX_VERTICES
                || self.indices.len() + meshes.iter().map(|m| m.indices.len()).sum::<usize>()
                    > MAX_INDICES
            {
                self.skipped_props += 1;
                continue;
            }
            self.props_drawn += 1;
            let centre = inst.pos;
            let l = leaf(f, centre)?;
            let c = leaf_cluster(f, l)?;
            let sample = if !versioned || authored {
                illumination(f, inst, id >= count)
            } else {
                None
            };
            let (probe, mut cube, probe_cluster) =
                sample.unwrap_or_else(|| (centre, ambient(f, l, centre).unwrap_or_default(), c));
            // Leaf cube samples are linear radiance (mantissa * 2^exp),
            // unlike the normalized lightmap. Baked VHV vertices still win.
            if !versioned || authored {
                cube = cube.map(|v| scale(v, 255.));
            }
            let dark = |x: &[V; 6]| x.iter().all(|v| dot(*v, *v) < 0.00001);
            if versioned && dark(&cube) {
                for z in [8., 32., 72., 144.] {
                    let p = add(centre, [0., 0., z]);
                    cube = ambient(f, leaf(f, p)?, p).unwrap_or_default();
                    if authored {
                        cube = cube.map(|v| scale(v, 255.));
                    }
                    if !dark(&cube) {
                        break;
                    }
                }
            }
            let slot = lookup[inst.name.as_str()];
            let place = crowd::Place::new(inst.pos, inst.angles, inst.scale);
            if live && dark(&cube) && models[slot].shared(f, id, &self.lib) {
                if let Some(train) = inst.train {
                    riders.push((slot, train, place));
                    continue;
                }
                copies[slot].push(place);
                continue;
            }
            let (middle, edges) = place.span(models[slot].span);
            boxes.push((
                self.groups.len()..self.groups.len() + meshes.len(),
                middle,
                edges,
            ));
            if versioned && dark(&cube) {
                cube = [if live { [0.; 3] } else { sky }; 6];
            }
            jobs.push(Placement {
                id,
                instance: inst,
                meshes,
                vertices,
                cube,
                probe,
                cluster: probe_cluster,
                baked: false,
            });
            for m in meshes {
                let start = self.indices.len();
                self.indices
                    .extend(m.indices.iter().map(|i| i + total as u32));
                total += m.verts.len();
                self.groups.push(Group {
                    prop: true,
                    sky_layer: false,
                    material: m.material,
                    clusters: if inst.clusters.is_empty() {
                        vec![c]
                    } else {
                        inst.clusters.clone()
                    },
                    start,
                    end: self.indices.len(),
                });
            }
        }
        let planned = Instant::now();
        self.vertices.try_reserve_exact(total - first)?;
        self.vertices.resize(total, Vertex::default());
        // At most four simultaneous VHV decompressions. Small maps don't
        // amortize a second worker launch. No worker calls SDL or the mover.
        let lanes = if total - first < 32768 {
            1
        } else {
            workers.min(4).min(jobs.len())
        };
        let lighting = Lighting {
            files: f,
            vis: &self.vis,
            static_count: count,
            sun: sunlight.then_some((sun, dir)),
            lights: &lights,
        };
        lighting.expand(&mut jobs, &mut self.vertices[first..], lanes)?;
        let placed = jobs.len();
        let baked_count = jobs.iter().filter(|job| job.baked).count();
        drop(jobs);
        for (model, copies) in models.iter().zip(copies) {
            if !copies.is_empty() {
                let (meshes, ball) = model.plain(&mut self.vertices);
                self.crowd.add(&meshes, ball, copies);
            }
        }
        for (slot, train, place) in riders {
            let (meshes, _) = models[slot].plain(&mut self.vertices);
            self.crowd.add_rider(train, meshes, place);
        }
        if profile {
            let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1000.;
            eprintln!(
                "load_props models={} instances={} vertices={} lanes={lanes} decode_ms={:.3} materials_ms={:.3} plan_ms={:.3} transform_ms={:.3}",
                models.len(),
                placed,
                total - first,
                ms(start, decoded),
                ms(decoded, resolved),
                ms(resolved, planned),
                planned.elapsed().as_secs_f64() * 1000.
            );
        }
        if count > 0 {
            eprintln!("static prop lighting: {baked_count}/{count} baked");
        }
        Ok(boxes)
    }
    /// The lists that maps have leave out some of what a model reaches into, and
    /// the models that aren't built in have none. There they would vanish.
    /// What stands in the miniature sky is always drawn.
    pub(super) fn complete(&mut self, f: &Files, boxes: Vec<Boxed>) -> Result<()> {
        if self.vis.len() == 0 {
            return Ok(());
        }
        for (groups, middle, edges) in boxes {
            let groups = &mut self.groups[groups];
            let clusters = &groups[0].clusters;
            if groups[0].sky_layer || clusters.contains(&-1) {
                continue;
            }
            let mut clusters = clusters.clone();
            reach(f, middle, edges, &mut clusters)?;
            for group in groups {
                group.clusters.clone_from(&clusters);
            }
        }
        Ok(())
    }
}
impl Lighting<'_> {
    fn expand(
        &self,
        jobs: &mut [Placement<'_>],
        mut dst: &mut [Vertex],
        lanes: usize,
    ) -> Result<()> {
        let f = self.files;
        let versioned = f.contains_key("@version");
        let authored = source_lamps(f);
        let source_lights = (!versioned && f.contains_key("56")) || authored;
        let work = jobs.iter_mut().map(|j| {
            let out = dst.split_off_mut(..j.vertices);
            (j, out)
        });
        loading::batches(lanes, work, |(job, out)| {
            let mut out = out.ok_or("short prop vertex range")?;
            let inst = job.instance;
            let centre = job.probe;
            let mut cube = job.cube;
            let bake = if versioned && job.id < self.static_count {
                f.get(&inst.name)
                    .and_then(|d| d.u(8).ok())
                    .and_then(|sum| Baked::read(f, job.id, sum, job.meshes).ok())
            } else {
                None
            };
            job.baked = bake.is_some();
            let rot = world::rotation(inst.angles);
            // VHV already includes direct light. Animated and sunlit models
            // keep their existing per-vertex path, including sun response.
            let policy = if !source_lights {
                lamps::Policy::Nearest
            } else if job.id < self.static_count && bake.is_none() && self.sun.is_none() {
                lamps::Policy::Fold
            } else {
                lamps::Policy::Direct
            };
            let mut direct = lamps::Selection::default();
            for lamp in self.lights {
                if !seen(self.vis, job.cluster, lamp.cluster) {
                    continue;
                }
                let delta = from_fn(|k| lamp.pos[k] - centre[k]);
                let d2 = dot(delta, delta);
                if d2 >= 1500. * 1500. {
                    continue;
                }
                let share = lamp.factor(delta, d2);
                if share > 0. && (!source_lights || clear_lamp_path(f, centre, lamp.pos)) {
                    direct.offer(lamp, delta, share, &mut cube, policy);
                }
            }
            let ramp = (policy == lamps::Policy::Fold).then(|| ramp::PropRamp::from_cube(cube));
            for (i, m) in job.meshes.iter().enumerate() {
                let mesh = out
                    .split_off_mut(..m.verts.len())
                    .ok_or("short prop mesh range")?;
                if let Some(data) = &bake {
                    data.apply(i, m, mesh);
                }
                for (vert, dst) in m.verts.iter().zip(mesh) {
                    dst.pos = add(inst.pos, rot(from_fn(|i| vert.pos[i] * inst.scale[i])));
                    dst.uv = vert.uv;
                    let n = rot(vert.colour);
                    dst.normal = pack_normal(n);
                    // Only vertices actually addressed by strip remapping
                    // have baked colour. Others still need ambient lighting.
                    if dst.light[0] == -3. {
                        continue;
                    }
                    if let Some(ramp) = &ramp {
                        dst.colour = ramp.shade(n);
                        dst.light = [-3., 0.];
                        continue;
                    }
                    let mut colour = lamps::along(&cube, n);
                    if let Some((sun, dir)) = self.sun {
                        colour = add(colour, scale(sun, 0.25 * dot(n, dir).max(0.)));
                    }
                    if versioned {
                        colour = colour.map(|v| v.max(0.018));
                    }
                    colour = direct.shade(dst.pos, n, colour);
                    // Match unbumped VertexLitGeneric: interpolate encoded
                    // lighting and multiply in display space, like a VHV.
                    dst.colour = if source_lights {
                        dst.light[0] = -3.;
                        colour.map(lamps::display)
                    } else {
                        colour
                    };
                }
            }
            Ok(())
        })?;
        check(dst.is_empty(), "unused prop vertex range")
    }
}

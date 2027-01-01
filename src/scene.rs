// SPDX-License-Identifier: GPL-2.0-or-later
use crate::loading::{self, Pvs, seen};
use std::time::Instant;
mod emitters;
#[cfg(test)]
mod loading_tests;
mod probes;
mod props;
mod rooms;
mod sky_mips;
pub(crate) use props::{pieces, platforms};
pub(crate) use world::terrain;
mod world;
use crate::{
    maps::{self, wide},
    material::*,
    pack::*,
};
use std::{array::from_fn, collections::BTreeMap};
pub type V = [f32; 3];

#[derive(Clone, Copy, PartialEq)]
pub struct Layers {
    pub world: bool,
    pub props: bool,
    pub particles: bool,
}
impl Layers {
    pub const ALL: Self = Self {
        world: true,
        props: true,
        particles: true,
    };
}
pub fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn add(a: V, b: V) -> V {
    from_fn(|i| a[i] + b[i])
}
pub fn scale(a: V, s: f32) -> V {
    a.map(|x| x * s)
}
pub(crate) fn vec(s: &str) -> Result<V> {
    let vals = s
        .split_whitespace()
        .map(str::parse)
        .collect::<std::result::Result<Vec<f32>, _>>()?;
    check(
        vals.len() == 3 && vals.iter().all(|x| x.is_finite()),
        "bad entity vector",
    )?;
    Ok([vals[0], vals[1], vals[2]])
}
fn rgbexp(d: &[u8]) -> V {
    let s = 2f32.powi(d[3] as i8 as i32) / 255.;
    from_fn(|i| d[i] as f32 * s)
}
const ATLAS: usize = 4096;
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Vertex {
    pub pos: V,
    pub uv: [f32; 2],
    pub light: [f32; 2],
    pub colour: V,
    pub normal: [i8; 4],
}
fn pack_normal(n: V) -> [i8; 4] {
    let l = 127. / dot(n, n).max(1e-16).sqrt();
    [
        (n[0] * l).round() as i8,
        (n[1] * l).round() as i8,
        (n[2] * l).round() as i8,
        0,
    ]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
mod atmosphere;
pub(crate) mod crowd;
mod fixtures;
mod frustum;
pub(crate) mod lights;
mod mirror;
mod skid;
mod trails;
pub(crate) use trails::LIFT;
pub use trails::Path;
#[cfg(all(test, feature = "rooms"))]
pub(crate) use trails::queue_rider;
mod tree;
mod weather;
mod zones;
pub(crate) use atmosphere::Atmosphere;
pub use frustum::Frustum;
pub use mirror::{Behind, Mirror};
pub(crate) use rooms::Room;
pub(crate) use weather::{particle_materials, prepare_particles};
struct Group {
    material: usize,
    prop: bool,
    sky_layer: bool,
    clusters: Vec<i32>,
    start: usize,
    end: usize,
}
/// Glows that a train carries.
#[derive(Default)]
pub struct Glows {
    /// Which train, the first corner and where that was built.
    list: Vec<(usize, usize, V)>,
    /// All corners from the first glow to the last, and where they start.
    pub corners: Vec<Vertex>,
    pub first: usize,
    /// Corners to send again.
    pub changed: std::ops::Range<usize>,
}
impl Glows {
    fn keep(&mut self, vertices: &[Vertex]) {
        let firsts = || self.list.iter().map(|g| g.1);
        if let (Some(first), Some(last)) = (firsts().min(), firsts().max()) {
            self.corners = vertices[first..last + 4].to_vec();
            self.first = first;
        }
    }
    fn follow(&mut self, logic: &crate::play::surf::Logic, part: f32) {
        for &(train, first, place) in &self.list {
            let at = first - self.first;
            let Some((_, shift)) = logic.trains(part).find(|t| t.0 == train) else {
                continue;
            };
            let place = add(place, shift);
            if self.corners[at].pos != place {
                for v in &mut self.corners[at..at + 4] {
                    v.pos = place;
                }
                self.changed = if self.changed.is_empty() {
                    at..at + 4
                } else {
                    self.changed.start.min(at)..self.changed.end.max(at + 4)
                };
            }
        }
    }
}
impl Group {
    // Refracting models (ice, bottles) show the finished solid scene and
    // nothing else, so they can keep depth like solid ones. That settles
    // their own walls and what is in front of them pixel by pixel. Panes in
    // the map stay in the sorted list: a mask may make them invisible.
    fn keeps_depth(&self, m: &Material) -> bool {
        self.prop && m.mode == 4 && !m.additive
    }
}
// World faces and models show one side only, unless $nocull says otherwise.
// Water has its own faces for the view from below. Decals, sky, weather and
// billboards show both.
fn one_sided(m: &Material) -> bool {
    matches!(m.mode, 0 | 1 | 2 | 3 | 4 | 7 | 13 | 14)
        && m.surface.params[0] as u32 & ((1 << 22) | (1 << 21)) == 0
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Draw {
    pub first: u32,
    pub count: u32,
    pub base: u32,
    pub normal: u32,
    pub frames: u32,
    pub mode: u32,
    pub point: u32,
    pub alpha: u32,
    pub second: u32,
    pub sky_layer: u32,
    pub tint: [f32; 4],
    pub cutoff: f32,
    pub scroll: [f32; 2],
    pub surface: Surface,
}
pub struct Scene {
    pub lib: Library,
    pub atmosphere: Atmosphere,
    pub glows: Glows,
    turning: Option<atmosphere::Turning>,
    pub atlas: u32,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    groups: Vec<Group>,
    bounds: Vec<frustum::Bound>,
    frustum: Option<Frustum>,
    emit: Vec<emitters::Emitter>,
    vis: Pvs,
    pub cluster: i32,
    pub props_drawn: usize,
    pub skipped_props: usize,
    pub displacements: usize,
    pub sky: usize,
    pub missing: BTreeMap<String, usize>,
    pub draws: Vec<Draw>,
    // Retain cached opaque visibility as the eye moves within one cell.
    transparent: Vec<(usize, f32)>,
    opaque_end: (usize, usize),
    pub(crate) opaque_dirty: bool,
    sorted_eye: V,
    pub visible: Vec<u32>,
    pub effects: Vec<Vertex>,
    pub sprite_count: usize,
    zones: zones::Overlay,
    trails: trails::Trails,
    layers: Layers,
    mirrors: mirror::Mirrors,
    tree: tree::Tree,
    pub(crate) rooms: Vec<rooms::Room>,
    pub(crate) lights: lights::Lights,
    pub(crate) crowd: crowd::Crowd,
}
fn leaf(f: &Files, p: V) -> Result<usize> {
    let mut n = 0i32;
    let nodes = &f["5"];
    let planes = &f["1"];
    let stride = if wide(f) { 48 } else { 32 };
    for _ in 0..256 {
        if n < 0 {
            return Ok((!n) as usize);
        }
        let off = n as usize * stride;
        let q = nodes.u(off)? * 20;
        let back = dot(p, planes.vec3(q)?) < planes.f(q + 12)?;
        n = nodes.i(off + 4 + 4 * back as usize)?;
    }
    Err("BSP tree depth".into())
}
fn leaf_cluster(f: &Files, id: usize) -> Result<i32> {
    if wide(f) {
        f["10"].i(id * 56 + 4)
    } else {
        Ok(f["10"].h(id * 32 + 4)? as i16 as i32)
    }
}
pub(crate) fn cluster(f: &Files, p: V) -> Result<i32> {
    leaf_cluster(f, leaf(f, p)?)
}
/// Add every cluster that a box reaches into: its middle and half its edges.
fn reach(f: &Files, middle: V, edges: [V; 3], clusters: &mut Vec<i32>) -> Result<()> {
    let (nodes, planes) = (&f["5"], &f["1"]);
    let stride = if wide(f) { 48 } else { 32 };
    let mut stack = vec![0i32];
    // A broken tree may lead back to itself.
    for _ in 0..1 << 20 {
        let Some(n) = stack.pop() else {
            return Ok(());
        };
        if n < 0 {
            let c = leaf_cluster(f, !n as usize)?;
            if c >= 0 && !clusters.contains(&c) {
                clusters.push(c);
            }
            continue;
        }
        let off = n as usize * stride;
        let q = nodes.u(off)? * 20;
        let normal = planes.vec3(q)?;
        let side = dot(middle, normal) - planes.f(q + 12)?;
        // One more unit: what lies flush with a face is seen from both sides.
        let reach = edges.iter().map(|&e| dot(e, normal).abs()).sum::<f32>() + 1.;
        if side > -reach {
            stack.push(nodes.i(off + 4)?);
        }
        if side < reach {
            stack.push(nodes.i(off + 8)?);
        }
    }
    Err("BSP tree size".into())
}
// P2883. Preserve the flat page and all three directional samples. Normalize each
// channel before crossing the sRGB curve, then keep the directional energy shares.
fn rnm(samples: [[u8; 4]; 3], flat: V) -> (V, V) {
    let pages = samples.map(|sample| rgbexp(&sample));
    let mut weights = [0.; 3];
    let mut mean = [0.; 3];
    for c in 0..3 {
        let total = pages[0][c] + pages[1][c] + pages[2][c];
        if total <= 0. {
            continue;
        }
        let k = flat[c].powf(1. / 2.2) * 1.5 / total;
        for i in 0..3 {
            let a = (k * pages[i][c]).min(1.);
            let lin = if a <= 0.04045 {
                a / 12.92
            } else {
                ((a + 0.055) / 1.055).powf(2.4)
            };
            weights[i] += lin * [0.2126, 0.7152, 0.0722][c];
            mean[c] += lin / 3.;
        }
    }
    let sum = weights.iter().sum::<f32>();
    (
        mean,
        if sum > 0. {
            scale(weights, 1. / sum)
        } else {
            [1. / 3.; 3]
        },
    )
}

/// Internal texture format, shared with gpu_texture. Four bytes per luxel,
/// like the HDR path, but retain ten bits for each filtered channel.
pub(crate) const LDR_PAGE: u32 = 100;

// The compatibility renderer uses this lower (non-standard) sRGB breakpoint
// when baking CPU lightmaps. Keep it separate from the shader's sRGB curve.
fn legacy_channel(x: f32) -> f32 {
    if x == 1. {
        // The original transfer promotes the final multiply/subtract to
        // double. f32 alone rounds white one ULP below 1 and selects the
        // wrong shared exponent, clamping the brightest mantissa to 511.
        1.
    } else if x <= 0.00031308 {
        x * 12.92
    } else {
        (1.055 * x.powf(1. / 2.4) - 0.055).max(0.)
    }
}

// RNM writes its mean through an RGBExp32 sample before the normal page
// conversion. The exponent is shared, so dark channels also depend on the
// brightest channel. Avoid log2 in both conversions (positive IEEE floats).
fn encode_mean(mean: V) -> V {
    let linear = mean.map(|x| (2. * legacy_channel(x)).powf(2.2));
    let peak = linear.into_iter().fold(0., f32::max);
    if peak == 0. {
        return [0.; 3];
    }
    let step = f32::from_bits(((peak.to_bits() >> 23) + 1).clamp(1, 247) << 23) / 255.;
    linear.map(|x| (x / step).round().min(255.) * step)
}

// The original RGB9E5 lightmap reader and page writer both stop at -1
// on dark samples. Preserve their rounding on either side of lightstyle
// accumulation. Style 'm' is 12 * 22, with one overbright bit.
fn shared_exponent(v: V) -> V {
    let peak = v.into_iter().fold(0., f32::max);
    let biased = ((peak.to_bits() >> 23) + 1).clamp(126, 142);
    let unit = f32::from_bits((biased - 9) << 23);
    v.map(|x| (x / unit).round().clamp(0., 511.) * unit)
}
fn pack_ldr(sample: V) -> [u8; 4] {
    let page =
        shared_exponent(sample.map(legacy_channel)).map(|x| (x * (128. * 264.)).floor() / 65536.);
    let [r, g, b] = shared_exponent(page).map(|x| (x * 1024.).min(1023.) as u32);
    (r | g << 10 | b << 20 | 3 << 30).to_le_bytes()
}

// Locally repeated luxels are common, especially along walls and borders.
// Match all source bytes, including the presence of the directional pages;
// a collision in the small per-stripe table only costs a recomputation.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Luxel {
    flat: [u8; 4],
    pages: Option<[[u8; 4]; 3]>,
}
type Encoded = ([u8; 4], [u8; 4]);
const SLOT_BITS: u32 = 9;
type LuxelCache = [Option<(Luxel, Encoded)>; 1 << SLOT_BITS];
impl Luxel {
    fn encode(self, hdr: bool) -> Encoded {
        let flat = rgbexp(&self.flat);
        let (mean, weights) = match self.pages {
            Some(pages) => rnm(pages, flat),
            None => (flat, [1. / 3.; 3]),
        };
        let colour = if hdr {
            let [r, g, b] = flat.map(|x| (255. * (0.5 * x.powf(1. / 2.2))).round() as u8);
            [r, g, b, 128]
        } else if self.pages.is_some() {
            pack_ldr(encode_mean(mean))
        } else {
            pack_ldr(flat)
        };
        let [r, g, b] = weights.map(|x| (255. * x).round() as u8);
        (colour, [r, g, b, 85])
    }

    fn lookup(self, hdr: bool, cache: &mut LuxelCache) -> Encoded {
        let mut key = u32::from_le_bytes(self.flat);
        if let Some([a, b, c]) = self.pages {
            key ^= u32::from_le_bytes(a).rotate_left(7)
                ^ u32::from_le_bytes(b).rotate_left(13)
                ^ u32::from_le_bytes(c).rotate_left(21);
        }
        let index = key.wrapping_mul(0x9e37_79b9) >> (u32::BITS - SLOT_BITS);
        let slot = &mut cache[index as usize];
        if let Some((sample, value)) = *slot
            && sample == self
        {
            return value;
        }
        let value = self.encode(hdr);
        *slot = Some((self, value));
        value
    }
}

// A patch spans texel *centres*. Source stores the number of intervals,
// not the number of samples. Keep the original extents even when downsampling.
#[derive(Clone, Copy)]
struct LightPatch {
    origin: [f32; 2],
    span: [f32; 2],
    extent: [f32; 2],
}
impl LightPatch {
    fn uv(self, grid: [f32; 2]) -> [f32; 2] {
        from_fn(|i| self.origin[i] + grid[i].clamp(0., 1.) * self.span[i])
    }
    fn projected(self, local: [f32; 2]) -> [f32; 2] {
        self.uv(from_fn(|i| local[i] / self.extent[i].max(1.)))
    }
}
// Keep both boundaries of each face in a reduced atlas. Halving a two-luxel
// strip must not collapse it or bleed into the next face's filter padding.
fn reduced(samples: usize, stride: usize) -> usize {
    (samples - 1).div_ceil(stride) + 1
}
fn source_sample(i: usize, samples: usize, packed: usize) -> usize {
    let steps = (packed - 1).max(1);
    ((i.clamp(1, packed) - 1) * (samples - 1) + steps / 2) / steps
}
type LightAtlas = (Texture, Texture, Vec<Option<LightPatch>>);
struct Bake<'a> {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    sw: usize,
    sh: usize,
    bump: bool,
    block: &'a [u8],
}
fn lightmap(f: &Files, workers: usize) -> Result<LightAtlas> {
    let faces = &f["7"];
    let light = &f["8"];
    let mut plan = vec![];
    let mut patches = vec![None; faces.len() / 56];
    let hdr = f.contains_key("@hdr");
    for (i, face) in faces.as_chunks::<56>().0.iter().enumerate() {
        let addr = face.i(20)?;
        if addr < 0 || light.is_empty() || face.i(36)? < 0 || face.i(40)? < 0 {
            continue;
        }
        let (w, h) = (face.u(36)? + 1, face.u(40)? + 1);
        check(w <= 16384 && h <= 16384, "lightmap extent")?;
        plan.push((h, w, i, addr as usize));
    }
    plan.sort_unstable();
    let mut stride = 1usize;
    // Preserve native luxels when possible. For very large bakes select a
    // single coarser level for the whole atlas, preserving the endpoints.
    let height = loop {
        let (mut x, mut y, mut row) = (1, 2, 0);
        for &(sh, sw, _, _) in plan.iter().rev() {
            let (w, h) = (reduced(sw, stride), reduced(sh, stride));
            if w + 2 > ATLAS {
                y = ATLAS;
                break;
            }
            if x + w >= ATLAS {
                x = 1;
                y += row + 2;
                row = 0
            }
            row = row.max(h);
            x += w + 2;
        }
        if y + row < ATLAS {
            break y + row + 1;
        }
        stride *= 2;
        check(stride <= 64, "light atlas budget")?;
    };
    if stride > 1 {
        eprintln!("lightmap reduction {stride}:1");
    }
    let (mut x, mut y, mut row) = (1, 2, 0);
    // Layout and input bounds checks remain serial and deterministic.
    let mut work = Vec::with_capacity(plan.len());
    let mut samples = 0;
    let mut row_starts = vec![(0, 0)];
    for (sh, sw, id, addr) in plan.into_iter().rev() {
        let (w, h) = (reduced(sw, stride), reduced(sh, stride));
        if x + w >= ATLAS {
            x = 1;
            y += row + 2;
            row = 0;
            row_starts.push((y - 1, work.len()));
        }
        check(y + h < ATLAS, "light atlas full")?;
        row = row.max(h);
        patches[id] = Some(LightPatch {
            origin: [
                (x as f32 + 0.5) / ATLAS as f32,
                (y as f32 + 0.5) / height as f32,
            ],
            span: [
                (w - 1) as f32 / ATLAS as f32,
                (h - 1) as f32 / height as f32,
            ],
            extent: [(sw - 1) as f32, (sh - 1) as f32],
        });
        let ti = faces.h(56 * id + 10)? * 72;
        let bump = f["6"].u(ti + 64)? & 0x800 != 0;
        let block = light.span(addr, sw * sh * if bump { 16 } else { 4 })?;
        work.push(Bake {
            x: x - 1,
            y: y - 1,
            w,
            h,
            sw,
            sh,
            bump,
            block,
        });
        samples += w * h;
        x += w + 2;
    }
    // Split at atlas scanlines, not face boundaries: each worker owns both
    // output planes in its stripe, including the duplicated one-texel border.
    // Neutral padding, including the unused sentinel row above the atlas.
    let neutral = if hdr {
        [128; 4]
    } else {
        (512u32 | 512 << 10 | 512 << 20 | 3 << 30).to_le_bytes()
    };
    let mut rgba = neutral.repeat(ATLAS * height);
    let mut direction = vec![85u8; ATLAS * height * 4];
    let workers = if samples < 64 * 1024 {
        1
    } else {
        workers.clamp(1, 8)
    };
    let stripe = if workers == 1 {
        height
    } else {
        height.div_ceil(workers * 4)
    };
    let bytes = stripe * ATLAS * 4;
    let stripes = rgba
        .chunks_mut(bytes)
        .zip(direction.chunks_mut(bytes))
        .enumerate();
    loading::batches(workers, stripes, |(id, (rgba, direction))| {
        let top = id * stripe;
        // The format is fixed for this stripe. No shared state between workers.
        let mut cache = [None; 1 << SLOT_BITS];
        // A stripe can bisect a packed row. Start at the first face of
        // that row, not at the beginning of the entire atlas for every job.
        let row = row_starts.partition_point(|&(y, _)| y <= top) - 1;
        for &Bake {
            x,
            y,
            w,
            h,
            sw,
            sh,
            bump,
            block,
        } in &work[row_starts[row].1..]
        {
            if y >= top + stripe {
                break;
            }
            let samples = block.as_chunks::<4>().0;
            let page = sw * sh;
            for line in top.max(y)..(y + h + 2).min(top + stripe) {
                let row_start = source_sample(line - y, sh, h) * sw;
                for i in 1..=w {
                    let src = row_start + source_sample(i, sw, w);
                    let dst = 4 * ((line - top) * ATLAS + x + i);
                    let sample = Luxel {
                        flat: samples[src],
                        pages: bump.then(|| from_fn(|k| samples[src + (k + 1) * page])),
                    };
                    let (colour, weights) = sample.lookup(hdr, &mut cache);
                    rgba[dst..dst + 4].copy_from_slice(&colour);
                    direction[dst..dst + 4].copy_from_slice(&weights);
                }
                // Replicate the already encoded edge instead of evaluating
                // RGBExp and the directional pages twice on narrow strips.
                let left = 4 * ((line - top) * ATLAS + x);
                let right = left + 4 * w;
                for plane in [&mut *rgba, &mut *direction] {
                    plane.copy_within(left + 4..left + 8, left);
                    plane.copy_within(right..right + 4, right + 4);
                }
            }
        }
        Ok(())
    })?;
    let mut flat = Texture::rgba(ATLAS as u32, height as u32, rgba);
    if !hdr {
        flat.fmt = LDR_PAGE;
    }
    Ok((
        flat,
        Texture::rgba(ATLAS as u32, height as u32, direction),
        patches,
    ))
}
impl Scene {
    // Explicit diagnostics only: hashing the output is not part of load timing.
    pub fn loader_report(&self) -> String {
        let atlas = self.atlas as usize;
        let light = hash(&self.lib.textures[atlas].levels[0]);
        let dir = hash(&self.lib.textures[atlas + 1].levels[0]);
        let vis = hash(&self.vis.data);
        format!(
            r#"{{"vertices":{},"indices":{},"materials":{},"clusters":{},"light":"{light}","direction":"{dir}","pvs":"{vis}"}}"#,
            self.vertices.len(),
            self.indices.len(),
            self.lib.materials.len(),
            self.vis.len()
        )
    }
    pub fn load(f: &Files) -> Result<Self> {
        Self::with_library(f, Library::new())
    }
    // A menu has no BSP, entities or lighting. Share the normal device,
    // texture binder and transition path, with no indexed geometry to draw.
    pub fn menu() -> Self {
        let mut s = Self::empty(Library::new(), 0, Pvs::default(), Atmosphere::default());
        s.vertices.push(Vertex::default()); // non-empty GPU allocation
        s
    }
    fn empty(lib: Library, atlas: u32, vis: Pvs, atmosphere: Atmosphere) -> Self {
        Self {
            lib,
            atmosphere,
            turning: None,
            glows: Default::default(),
            atlas,
            vis,
            vertices: vec![],
            indices: vec![],
            groups: vec![],
            bounds: vec![],
            frustum: None,
            emit: vec![],
            cluster: -2,
            draws: vec![],
            transparent: vec![],
            opaque_end: (0, 0),
            opaque_dirty: true,
            sorted_eye: [0.; 3],
            visible: vec![],
            effects: vec![],
            sprite_count: 0,
            zones: Default::default(),
            trails: Default::default(),
            layers: Layers::ALL,
            mirrors: Default::default(),
            tree: Default::default(),
            rooms: vec![],
            lights: Default::default(),
            crowd: Default::default(),
            props_drawn: 0,
            skipped_props: 0,
            displacements: 0,
            sky: 0,
            missing: BTreeMap::new(),
        }
    }
    pub(crate) fn with_library(f: &Files, mut lib: Library) -> Result<Self> {
        let (workers, profile) = loading::config();
        let start = Instant::now();
        let ents = entities(f)?;
        let before_light = Instant::now();
        let (lm, direction, patches) = lightmap(f, workers)?;
        let before_vis = Instant::now();
        let vis = Pvs::decode(&f["4"], workers)?;
        let before_world = Instant::now();
        let atlas = lib.textures.len() as u32;
        lib.textures.extend([lm, direction]);
        let mut s = Self::empty(lib, atlas, vis, Atmosphere::read(&ents));
        s.turning = atmosphere::Turning::read(&ents);
        s.lights = lights::Lights::read(f, &ents)?;
        if !s.lights.lamps.is_empty() {
            // The walls of these maps are models, and what the map says about who
            // sees whom leaves out towers in plain view. Everything is there.
            s.vis = Pvs::default();
        }
        s.world(f, &ents, &patches)?;
        s.tree = tree::Tree::read(f)?;
        check(!s.indices.is_empty(), "no drawable level geometry")?;
        let live = !s.lights.lamps.is_empty();
        if f.contains_key("@version") && (live || !wide(f)) && maps::version(f) != 30 {
            s.fixtures(f, &ents)?;
        }
        let before_props = Instant::now();
        let boxes = s.props(f, &ents)?;
        s.crowd.finish(&s.vertices)?;
        let after_props = Instant::now();
        s.project_sky(f, &ents)?;
        s.complete(f, boxes)?;
        s.reflections(f)?;
        s.find_rooms(f, workers)?;
        s.emitters(f, &ents)?;
        // Map-wide water_lod_control overrides each material's WaterLOD range.
        if let Some(lod) = ents
            .iter()
            .find(|e| field(e, "classname") == "water_lod_control")
        {
            let distance = |name| {
                field(lod, name)
                    .parse::<f32>()
                    .ok()
                    .filter(|v| (0.0..=65536.).contains(v))
            };
            if let (Some(start), Some(end)) = (
                distance("cheapwaterstartdistance"),
                distance("cheapwaterenddistance"),
            ) && end > start
            {
                for material in &mut s.lib.materials {
                    if material.mode == 3 {
                        material.surface.detail_params[..2].copy_from_slice(&[start, end]);
                    }
                }
            }
        }
        s.dust(f, &ents)?;
        if let Err(err) = s.weather(f, &ents) {
            eprintln!("particle bake: {err}");
        }
        s.filter_sky_materials();
        s.groups.sort_by_key(|g| {
            let m = s.lib.materials[g.material];
            let layer = if m.mode == 8 {
                0
            } else if (m.surface.params[0] as u32) & (1 << 20) != 0 {
                2
            } else if !m.alpha {
                1
            } else if m.additive {
                4
            } else {
                3
            };
            (!g.sky_layer, layer, g.material)
        });
        let before_bounds = Instant::now();
        s.bounds = frustum::Bound::all(&s, workers)?;
        for &(_, first, _) in &s.glows.list {
            let own = |g: &Group| s.indices[g.start] as usize == first;
            if let Some(id) = s.groups.iter().position(own) {
                s.groups[id].clusters = vec![-1];
                s.bounds[id].radius = f32::INFINITY;
            }
        }
        s.glows.keep(&s.vertices);
        s.find_water();
        if profile {
            eprintln!(
                "load_bounds_ms {:.3}",
                before_bounds.elapsed().as_secs_f64() * 1000.
            );
        }
        if profile {
            let end = Instant::now();
            let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1000.;
            eprintln!(
                "load_cpu {{\"thread_limit\":{workers},\"entities_ms\":{:.3},\"light_ms\":{:.3},\"pvs_ms\":{:.3},\"world_ms\":{:.3},\"props_ms\":{:.3},\"finish_ms\":{:.3},\"scene_ms\":{:.3}}}",
                ms(start, before_light),
                ms(before_light, before_vis),
                ms(before_vis, before_world),
                ms(before_world, before_props),
                ms(before_props, after_props),
                ms(after_props, end),
                ms(start, end)
            );
        }
        let tally = |mask: u32| {
            s.lib
                .materials
                .iter()
                .filter(|m| (m.surface.params[0] as u32) & mask != 0)
                .count()
        };
        eprintln!(
            "materials: {} bump, {} paired, {} modulated, {} probe, {} Phong, {} animated, {} additive",
            tally(1),
            tally(8192),
            tally(2),
            tally(4),
            tally(512),
            s.lib
                .materials
                .iter()
                .filter(|m| m.surface.sequence > 1)
                .count(),
            tally(1024)
        );
        eprintln!(
            "scene: {} vertices, {} triangles, {} materials, {} emitters, {} clusters",
            s.vertices.len(),
            s.indices.len() / 3,
            s.lib.materials.len(),
            s.emit.len(),
            s.vis.len()
        );
        Ok(s)
    }
    // A sky_camera identifies a separate miniature area of the BSP. Section
    // these clusters out of the normal PVS. Give them their own depth buffer
    // lifetime: squeezing the miniature into the last few depth values makes
    // unrelated props intersect and lets the back sides of clouds show through.
    fn project_sky(&mut self, f: &Files, ents: &[Entity]) -> Result<()> {
        let Some(cam) = ents.iter().find(|e| field(e, "classname") == "sky_camera") else {
            return Ok(());
        };
        let Ok(pos) = vec(field(cam, "origin")) else {
            return Ok(());
        };
        let size = field(cam, "scale")
            .parse::<f32>()
            .ok()
            .filter(|x| *x >= 1. && *x <= 512.)
            .unwrap_or(16.);
        let stride = if wide(f) { 56 } else { 32 };
        let area = |l: &[u8]| -> Result<usize> {
            Ok(if wide(f) {
                l.u(8)? & 131071
            } else {
                l.h(6)? & 511
            })
        };
        let area_at = |p| -> Result<usize> { area(f["10"].span(leaf(f, p)? * stride, stride)?) };
        let sky = area_at(pos)?;
        if sky == 0 || sky == area_at(maps::spawn(f)?.0)? {
            return Ok(());
        }
        let mut regions = std::collections::BTreeSet::new();
        for (id, l) in f["10"].chunks_exact(stride).enumerate() {
            if area(l)? == sky {
                let c = leaf_cluster(f, id)?;
                if c >= 0 {
                    regions.insert(c);
                }
            }
        }
        let mut transformed = vec![false; self.vertices.len()];
        for group in &mut self.groups {
            if group.sky_layer {
                continue;
            }
            if !group.clusters.iter().any(|c| regions.contains(c))
                || group
                    .clusters
                    .iter()
                    .any(|c| *c >= 0 && !regions.contains(c))
            {
                continue;
            }
            if self.lib.materials[group.material].mode == 8 {
                // The miniature's own sky opens onto the distant cube.
                group.end = group.start;
                continue;
            }
            for &id in &self.indices[group.start..group.end] {
                let idx = id as usize;
                if transformed[idx] {
                    continue;
                }
                transformed[idx] = true;
                let v = &mut self.vertices[idx];
                v.pos = scale(add(v.pos, scale(pos, -1.)), size);
            }
            group.sky_layer = true;
            group.clusters = vec![-1];
        }
        Ok(())
    }
    /// Lamps and whatever else moves, as the map's logic has them now. Without
    /// it a lamp that hangs on the player goes with the view.
    pub fn follow(&mut self, logic: Option<&crate::play::surf::Logic>, part: f32, eye: V, feet: V) {
        if self.lights.lamps.is_empty() {
            return;
        }
        let Some(logic) = logic else {
            return self.lights.carry(eye);
        };
        self.lights.follow(logic.lamps(part, feet));
        self.crowd.follow(logic.trains(part));
        self.glows.follow(logic, part);
    }
    pub fn atmosphere_for_view(&self, forward: V) -> Atmosphere {
        let mut env = self.atmosphere;
        if let Some(turning) = &self.turning {
            env.world_fog[..3].copy_from_slice(&turning.colour(forward));
        }
        if !self.lights.lamps.is_empty() && env.sky_fog[3] == 0. {
            // What is far away in these maps ends in fog, and so does the sky.
            (env.sky_fog, env.sky_range) = (env.world_fog, env.world_range);
        }
        if self.cluster < 0 {
            env.world_fog[3] = 0.;
            env.sky_fog[3] = 0.;
        }
        env
    }
    pub fn update(
        &mut self,
        files: &Files,
        eye: V,
        lock: bool,
        layers: Layers,
        camera: Option<Frustum>,
    ) -> Result<bool> {
        let c = if lock && self.cluster != -2 {
            self.cluster
        } else {
            cluster(files, eye)?
        };
        let same = match (&self.frustum, &camera) {
            (None, None) => true,
            (Some(old), Some(new)) => old.covers(new),
            _ => false,
        };
        // r_lockpvs freezes the leaf row, never the view direction.
        if c == self.cluster && self.layers == layers && same {
            if self.transparent.is_empty() || self.sorted_eye == eye {
                return Ok(false);
            }
            return Ok(self.sort_transparent(eye, false));
        }
        self.frustum = camera;
        self.cluster = c;
        self.layers = layers;
        self.draws.clear();
        self.visible.clear();
        self.sprite_count = 0;
        self.transparent.clear();
        let mut last = None;
        let mut draws = std::mem::take(&mut self.draws);
        let mut visible = std::mem::take(&mut self.visible);
        for id in 0..self.groups.len() {
            let g = &self.groups[id];
            let bound = &self.bounds[id];
            let material = &self.lib.materials[g.material];
            let limit = if material.mode == 12 {
                material.surface.params[3]
            } else {
                0.
            };
            let enabled = if g.prop {
                layers.props
            } else if material.mode == 12 {
                layers.particles
            } else {
                layers.world
            };
            if g.start == g.end
                || !enabled
                || !g.clusters.iter().any(|&i| seen(&self.vis, c, i))
                || camera
                    .as_ref()
                    .is_some_and(|frustum| !frustum.visible(bound, limit))
            {
                continue;
            }
            if material.mode == 12 {
                self.sprite_count += (g.end - g.start) / 6;
            }
            if material.alpha || material.additive {
                self.transparent.push((id, 0.));
            } else {
                self.append_group(id, eye, &mut last, &mut draws, &mut visible);
            }
        }
        self.draws = draws;
        self.visible = visible;
        self.opaque_end = (self.visible.len(), self.draws.len());
        self.opaque_dirty = true;
        self.sort_transparent(eye, true);
        if !self.crowd.is_empty() {
            self.gather(eye, layers.props);
        }
        Ok(true)
    }
    /// How much the card was told to draw.
    pub fn triangles(&self) -> usize {
        self.visible.len() / 3 + self.crowd.triangles()
    }
    pub fn batches(&self) -> usize {
        self.draws.len() + self.crowd.herds.len()
    }
    pub(crate) fn opaque_count(&self) -> usize {
        self.opaque_end.0
    }
    // Each visible group contributes once to exactly one of the two streams.
    // Reserve by material at load time, not the entire map twice.
    pub(crate) fn index_capacity(&self) -> [usize; 2] {
        let mut sizes = [0; 2];
        for g in &self.groups {
            let material = &self.lib.materials[g.material];
            sizes[usize::from(material.alpha || material.additive)] += g.end - g.start;
        }
        sizes
    }
    fn sort_transparent(&mut self, eye: V, rebuild: bool) -> bool {
        self.sorted_eye = eye;
        let mut ordered = true;
        let mut rebind = false;
        let mut prev = f32::INFINITY;
        for (id, key) in &mut self.transparent {
            let v = add(self.bounds[*id].centre, scale(eye, -1.));
            // The sky pass is rendered separately, but it still needs its
            // own blend order (e.g. overlapping grids in miniature worlds).
            let old = *key;
            let group = &self.groups[*id];
            let mat = &self.lib.materials[group.material];
            *key = if group.keeps_depth(mat) {
                f32::INFINITY // before everything that has to blend over it
            } else {
                dot(v, v)
            };
            if !rebuild && mat.mode == 14 && mat.surface.sequence > 1 {
                rebind |=
                    Self::shield_frame(&mat.surface, old) != Self::shield_frame(&mat.surface, *key);
            }
            ordered &= *key <= prev;
            prev = *key;
        }
        if !rebuild && ordered && !rebind {
            return false;
        }
        if !ordered {
            self.transparent
                .sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        }
        self.visible.truncate(self.opaque_end.0);
        self.draws.truncate(self.opaque_end.1);
        let mut last = None;
        let mut draws = std::mem::take(&mut self.draws);
        let mut visible = std::mem::take(&mut self.visible);
        for &(id, _) in &self.transparent {
            self.append_group(id, eye, &mut last, &mut draws, &mut visible);
        }
        self.draws = draws;
        self.visible = visible;
        // Rebinding a flipbook frame changes draw descriptors only. The
        // renderer consumes draws every frame; don't resend identical indices.
        rebuild || !ordered
    }
    fn shield_frame(surface: &crate::material::Surface, distance2: f32) -> u32 {
        let [s, b, min, max] = surface.emission;
        let layer = (distance2.sqrt() * s - b).clamp(min, max.max(min)).round() as u32;
        layer.min(surface.sequence.saturating_sub(1))
    }
    /// All of a draw but what it draws.
    fn describe(&self, material: usize, sky_layer: bool, glass: bool) -> Draw {
        let m = self.lib.materials[material];
        let mut surface = m.surface;
        if one_sided(&m) {
            surface.params[0] = (surface.params[0] as u32 | 1 << 23) as f32;
        }
        Draw {
            first: 0,
            count: 0,
            base: m.diffuse,
            normal: m.normal,
            frames: m.frames,
            mode: m.mode,
            point: m.point as u32,
            alpha: if glass {
                3
            } else if m.additive {
                2
            } else {
                m.alpha as u32
            },
            second: m.second,
            sky_layer: sky_layer as u32,
            tint: m.tint,
            cutoff: m.cutoff,
            scroll: m.scroll,
            surface,
        }
    }
    fn append_group(
        &self,
        id: usize,
        eye: V,
        last: &mut Option<(usize, bool, bool, bool)>,
        draws: &mut Vec<Draw>,
        visible: &mut Vec<u32>,
    ) {
        let g = &self.groups[id];
        let m = self.lib.materials[g.material];
        let cull = one_sided(&m);
        let glass = g.keeps_depth(&m);
        let key = (g.material, g.sky_layer, cull, glass);
        let flipbook = m.mode == 14 && m.surface.sequence > 1 && m.surface.emission[0] > 0.;
        if *last != Some(key) || flipbook {
            let mut draw = self.describe(g.material, g.sky_layer, glass);
            draw.first = visible.len() as u32;
            if flipbook {
                // Select a shared pair of frames from the face's distance.
                // The ordinary 2D texture table already owns each VTF frame.
                let v = add(self.bounds[id].centre, scale(eye, -1.));
                draw.base += Self::shield_frame(&draw.surface, dot(v, v));
                draw.second = draw.base;
                draw.surface.sequence = 1;
            }
            draws.push(draw);
            *last = Some(key)
        }
        visible.extend_from_slice(&self.indices[g.start..g.end]);
        draws.last_mut().unwrap().count += (g.end - g.start) as u32;
    }
}

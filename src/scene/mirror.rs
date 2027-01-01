// SPDX-License-Identifier: GPL-2.0-or-later
//! Water that shows the real scene: the level drawn once more by a camera
//! mirrored in the water. One water level per view, a half-size picture, and
//! only as often as asked. In between, the shader moves the last picture by
//! its own depth, so it stays in place while the player moves.
use super::*;
use frustum::Bound;
mod behind;
pub use behind::Behind;
#[cfg(test)]
mod tests;

const NONE: u32 = u32::MAX;
// The picture reaches a little past the screen: ripples and small turns look
// over its edge before the next one is drawn.
const OVERSCAN: f32 = 1.06;
const BORDER: f32 = 0.1;
// Redraw at once after a turn or a move that the border cannot hide.
const TURN: f32 = 2.;
const MOVE: f32 = 64.;
// Other water this near to the mirrored level still uses the picture.
const REACH: f32 = 128.;
// Keep a little of what is below the water, so there is no gap at a wall: this
// many units, and with distance this many pixels of the picture.
const SINK: f32 = 1.;
const EDGE: f32 = 3.;
// Slack around the water for the list of what is drawn, in half screens.
const SLACK: f32 = 0.25;
// Lines to look for water that is not behind a wall, across and down. A miss
// counts only after this many seconds: thin gaps are found by other lines.
const LINES: [u32; 2] = [7, 5];
const LINGER: f32 = 0.3;

/// All water faces on one plane.
struct Pool {
    normal: V,
    dist: f32,
    // Some of it asks for the scene, not just for a cubemap.
    real: bool,
    // Clusters that can be seen from any of its faces. Empty: all of them.
    seen: Vec<u8>,
    // When it was last in plain view, not behind a wall.
    shown: Option<Instant>,
}
impl Pool {
    fn in_sight(&self) -> bool {
        self.shown
            .is_some_and(|t| t.elapsed().as_secs_f32() < LINGER)
    }
}
// The level's own vertices are gone once the GPU has them.
struct Face {
    // None if it reflects nothing: water seen from below.
    pool: Option<usize>,
    // None if it is not flat.
    plane: Option<(V, f32)>,
    real: bool,
    corners: Vec<V>,
}
#[derive(Default)]
struct PoolMask {
    pool: Option<usize>,
    mask: selection::GroupMask,
}

#[derive(Default)]
pub(super) struct Mirrors {
    pools: Vec<Pool>,
    faces: Vec<Face>,
    // Face of a group, NONE for everything else.
    owner: Vec<u32>,
    draws: Vec<Draw>,
    visible: Vec<u32>,
    candidates: Vec<PoolMask>,
    // The list holds for every camera this one covers.
    list: Option<(usize, Frustum, Layers, bool)>,
    upload: bool,
    last: Option<Shot>,
    tries: u32,
}
struct Shot {
    pool: usize,
    eye: V,
    forward: V,
    tangent: f32,
    size: [u32; 2],
    taken: Instant,
    look: Look,
}
/// What the water shader needs to find a point in the last picture.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Look {
    eye: [f32; 4],     // w: 1 with a picture, 2 if all water uses it
    forward: [f32; 4], // w: distance of the mirrored plane
    right: [f32; 4],   // w: scale to the picture
    up: [f32; 4],
    plane: [f32; 4], // w: how far other water may be from it
    rect: [f32; 4],  // the drawn part, least and greatest corner
}
impl Look {
    /// Water of the scene on this plane shows the picture: hasMirror in
    /// world.frag.
    fn serves(&self, n: V, dist: f32) -> bool {
        let [x, y, z, reach] = self.plane;
        self.eye[3] > 0. && dot(n, [x, y, z]).abs() > 0.99 && (dist - self.forward[3]).abs() < reach
    }
}
/// One frame's request to gpu.c.
#[repr(C)]
pub struct Mirror {
    view: [[f32; 4]; 5],
    look: Look,
    draw: *const Draw,
    index: *const u32,
    count: u32,
    indices: u32,
    redraw: i32,
    upload: i32,
}
impl Mirror {
    pub(crate) fn redraws(&self) -> bool {
        self.redraw != 0
    }
}
impl Default for Mirror {
    fn default() -> Self {
        Self {
            view: Default::default(),
            look: Look::default(),
            draw: std::ptr::null(),
            index: std::ptr::null(),
            count: 0,
            indices: 0,
            redraw: 0,
            upload: 0,
        }
    }
}
fn wide4(v: V, w: f32) -> [f32; 4] {
    [v[0], v[1], v[2], w]
}
/// Screen bounds of a face, -1 to 1, or None if no part of it is on screen.
fn on_screen(points: &[V], view: &Frustum) -> Option<[f32; 4]> {
    let (eye, forward, right, up, tx) = view.axes();
    let ty = tx / view.aspect();
    let mut r = [f32::INFINITY, f32::INFINITY, -f32::INFINITY, -f32::INFINITY];
    let mut grow = |d: f32, x: f32, y: f32| {
        let (x, y) = (x / (d * tx), y / (d * ty));
        r = [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)];
    };
    let place = |p: &V| {
        let v = add(*p, scale(eye, -1.));
        [dot(v, forward), dot(v, right), dot(v, up)]
    };
    for (i, p) in points.iter().enumerate() {
        let a = place(p);
        if a[0] >= 1. {
            grow(a[0], a[1], a[2]);
        }
        // Faces are convex: lines between all corners reach every place where
        // the outline passes the eye.
        for q in &points[i + 1..] {
            let b = place(q);
            if (a[0] >= 1.) != (b[0] >= 1.) {
                let t = (1. - a[0]) / (b[0] - a[0]);
                grow(1., a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t);
            }
        }
    }
    (r[0] < 1. && r[1] < 1. && r[2] > -1. && r[3] > -1.)
        .then(|| [r[0].max(-1.), r[1].max(-1.), r[2].min(1.), r[3].min(1.)])
}
impl Scene {
    /// Collect the water planes once, after the groups have their final order.
    pub(super) fn find_water(&mut self) {
        let mut m = Mirrors {
            owner: vec![NONE; self.groups.len()],
            ..Default::default()
        };
        let mut planes = BTreeMap::new();
        for (id, g) in self.groups.iter().enumerate() {
            let mat = &self.lib.materials[g.material];
            if g.start == g.end || g.prop || mat.mode != 3 {
                continue;
            }
            let mut n = [0.; 3];
            for t in self.indices[g.start..g.end].as_chunks::<3>().0 {
                let [a, b, c] = t.map(|i| self.vertices[i as usize].pos);
                n = add(n, cross(add(c, scale(a, -1.)), add(b, scale(a, -1.))));
            }
            let len = dot(n, n).sqrt();
            if len < 1. {
                continue;
            }
            let n = scale(n, 1. / len);
            let d = dot(n, self.vertices[self.indices[g.start] as usize].pos);
            let mut corners = self.indices[g.start..g.end].to_vec();
            corners.sort_unstable();
            corners.dedup();
            let corners: Vec<V> = corners
                .iter()
                .map(|&i| self.vertices[i as usize].pos)
                .collect();
            let flat = corners.iter().all(|&c| (dot(n, c) - d).abs() < 0.5);
            let mut face = Face {
                pool: None,
                plane: flat.then_some((n, d)),
                real: false,
                corners,
            };
            m.owner[id] = m.faces.len() as u32;
            // phase.w: water seen from below reflects nothing here.
            if mat.surface.phase[3] > 0. {
                m.faces.push(face);
                continue;
            }
            let key = (
                n.map(|x| (x * 512.).round() as i32),
                (d * 2.).round() as i32,
            );
            let pool = *planes.entry(key).or_insert_with(|| {
                m.pools.push(Pool {
                    normal: n,
                    dist: d,
                    real: false,
                    seen: vec![0; self.vis.data.len() / self.vis.len().max(1)],
                    shown: None,
                });
                m.pools.len() - 1
            });
            // Bit 18: the material asks for a reflection of the scene.
            let real = mat.surface.params[0] as u32 & (1 << 18) != 0;
            m.pools[pool].real |= real;
            (face.pool, face.real) = (Some(pool), real);
            m.faces.push(face);
            let seen = &mut m.pools[pool].seen;
            for &c in &g.clusters {
                let stride = seen.len();
                let row = usize::try_from(c)
                    .ok()
                    .and_then(|c| self.vis.data.get(c * stride..(c + 1) * stride));
                match row {
                    Some(row) => {
                        for (a, b) in seen.iter_mut().zip(row) {
                            *a |= b;
                        }
                    }
                    // No cluster of its own, as in the 3D sky: sees everything.
                    _ => seen.clear(),
                }
            }
        }
        if !m.pools.is_empty() {
            eprintln!(
                "water: {} levels, {} reflect the scene",
                m.pools.len(),
                m.pools.iter().filter(|p| p.real).count()
            );
        }
        self.mirrors = m;
    }
    /// Room for every index the mirrored view could ever ask for.
    pub(crate) fn mirror_capacity(&self) -> usize {
        if self.mirrors.pools.is_empty() {
            return 0;
        }
        self.groups
            .iter()
            .filter(|g| self.reflected(g))
            .map(|g| g.end - g.start)
            .sum()
    }
    // No water or refracting glass inside the picture: both need a finished
    // scene of their own. Halos, dust and weather stay out as well.
    fn reflected(&self, g: &Group) -> bool {
        g.start != g.end
            && !matches!(
                self.lib.materials[g.material].mode,
                3 | 4 | 5 | 10 | 11 | 12
            )
    }
    /// A device that did not show the frame did not keep its picture either.
    pub(crate) fn forget_mirror(&mut self) {
        self.mirrors.last = None;
        self.mirrors.list = None;
    }
    /// The water with the largest share of the screen, and where it is.
    fn choose_pool(&mut self, view: &Frustum, all: bool) -> Option<(usize, [f32; 4])> {
        let m = &self.mirrors;
        let eye = view.axes().0;
        let mut found: Vec<(usize, f32, [f32; 4])> = vec![];
        for &(id, _) in &self.transparent {
            if m.owner[id] == NONE {
                continue;
            }
            let face = &m.faces[m.owner[id] as usize];
            let Some(pool) = face.pool.filter(|_| face.real || all) else {
                continue;
            };
            let p = &m.pools[pool];
            let height = dot(p.normal, eye) - p.dist;
            if height <= SINK {
                continue;
            }
            let Some(r) = on_screen(&face.corners, view) else {
                continue;
            };
            let area = (r[2] - r[0]) * (r[3] - r[1]);
            if let Some(f) = found.iter_mut().find(|f| f.0 == pool) {
                f.1 += area;
                f.2 = [
                    f.2[0].min(r[0]),
                    f.2[1].min(r[1]),
                    f.2[2].max(r[2]),
                    f.2[3].max(r[3]),
                ];
            } else {
                found.push((pool, area, r));
            }
        }
        // Two pools of about the same size must not take turns.
        if let Some(s) = &m.last {
            for f in found.iter_mut().filter(|f| f.0 == s.pool) {
                f.1 *= 2.;
            }
        }
        found.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
        self.mirrors.tries = self.mirrors.tries.wrapping_add(1);
        found.retain(|f| {
            let p = &self.mirrors.pools[f.0];
            let open = self.in_view(p, f.2, view);
            let p = &mut self.mirrors.pools[f.0];
            if open {
                p.shown = Some(Instant::now());
            }
            p.in_sight()
        });
        let kept = found.first()?;
        let m = &self.mirrors;
        // Water near the mirrored level uses the picture too, so draw its part.
        let level = &m.pools[kept.0];
        let mut r = kept.2;
        for f in &found {
            let p = &m.pools[f.0];
            if dot(p.normal, level.normal) > 0.99 && (p.dist - level.dist).abs() < REACH {
                r = [
                    r[0].min(f.2[0]),
                    r[1].min(f.2[1]),
                    r[2].max(f.2[2]),
                    r[3].max(f.2[3]),
                ];
            }
        }
        Some((kept.0, r))
    }
    /// Whether a line from the eye reaches the water inside these bounds.
    fn in_view(&self, p: &Pool, r: [f32; 4], view: &Frustum) -> bool {
        let (eye, forward, right, up, tx) = view.axes();
        let ty = tx / view.aspect();
        // Other places each time, spread evenly.
        let turn = self.mirrors.tries as f32;
        let (dx, dy) = ((turn * 0.618_034).fract(), (turn * 0.754_878).fract());
        // The middle first: the most likely place to succeed.
        let order = |i: u32, n: u32| (i / 2 + 1) * (i % 2) + (n - i / 2) * (1 - i % 2);
        (0..LINES[1]).any(|j| {
            (0..LINES[0]).any(|i| {
                let at = |i: u32, n: u32, d: f32| ((order(i, n) + n / 2) % n) as f32 + d;
                let x = r[0] + (r[2] - r[0]) * at(i, LINES[0], dx) / LINES[0] as f32;
                let y = r[1] + (r[3] - r[1]) * at(j, LINES[1], dy) / LINES[1] as f32;
                let ray = add(forward, add(scale(right, x * tx), scale(up, y * ty)));
                let fall = -dot(ray, p.normal);
                let height = dot(eye, p.normal) - p.dist;
                // Stop just above the water, which is a border in the tree too.
                fall > 1e-4
                    && self
                        .tree
                        .stop(eye, add(eye, scale(ray, (height - 0.5) / fall)))
                        .is_none()
            })
        })
    }
    /// `every`: seconds a picture may be used for, 0 to draw one each frame.
    /// `all`: also mirror water whose material asks for a cubemap only, and
    /// show the models of the 3D sky.
    pub(crate) fn mirror(
        &mut self,
        view: &Frustum,
        size: [u32; 2],
        every: f32,
        all: bool,
    ) -> Mirror {
        if self.mirrors.pools.is_empty() {
            return Mirror::default();
        }
        let (eye, forward, .., tangent) = view.axes();
        if let Some(s) = &self.mirrors.last {
            let gone = add(eye, scale(s.eye, -1.));
            if every > 0.
                && s.taken.elapsed().as_secs_f32() < every
                && s.size == size
                && s.look.eye[3] == 1. + f32::from(all)
                && s.tangent == tangent
                && dot(gone, gone) < MOVE * MOVE
                && dot(forward, s.forward) > TURN.to_radians().cos()
            {
                return Mirror {
                    look: s.look,
                    ..Default::default()
                };
            }
        }
        let Some((pool, r)) = self.choose_pool(view, all) else {
            self.mirrors.last = None;
            return Mirror::default();
        };
        let (n, dist) = (
            self.mirrors.pools[pool].normal,
            self.mirrors.pools[pool].dist,
        );
        let camera = view.mirrored(n, dist, OVERSCAN);
        let (at, f, rt, up, tx) = camera.axes();
        let ty = tx / camera.aspect();
        // Tilt the near plane onto the water: depth is the height above it,
        // scaled so that no point in view gets past the far end.
        let edge = EDGE * 4. * tx / size[0].max(1) as f32;
        let most = dot(n, f) + dot(n, rt).abs() * tx + dot(n, up).abs() * ty + edge;
        if most <= 1e-4 {
            self.mirrors.last = None;
            return Mirror::default();
        }
        let a = 0.999 / most;
        let height = dot(n, eye) - dist;
        // The picture is mirrored left to right, see Frustum::mirrored.
        let place = |x: f32, y: f32| [0.5 - 0.5 * x / OVERSCAN, 0.5 - 0.5 * y / OVERSCAN];
        let (p, q) = (place(r[2], r[3]), place(r[0], r[1]));
        let look = Look {
            eye: wide4(at, 1. + f32::from(all)),
            forward: wide4(f, dist),
            right: wide4(rt, 1. / tx),
            up: wide4(up, 1. / ty),
            plane: wide4(n, REACH),
            rect: [
                (p[0] - BORDER).max(0.),
                (p[1] - BORDER).max(0.),
                (q[0] + BORDER).min(1.),
                (q[1] + BORDER).min(1.),
            ],
        };
        // Everything the water can show is inside its own outline.
        let part = [
            look.rect[0] * 2. - 1.,
            1. - look.rect[3] * 2.,
            look.rect[2] * 2. - 1.,
            1. - look.rect[1] * 2.,
        ];
        self.fill_mirror(pool, camera.through(part), size[0] as f32 / 2., all);
        self.mirrors.last = Some(Shot {
            pool,
            eye,
            forward,
            tangent,
            size,
            taken: Instant::now(),
            look,
        });
        let m = &mut self.mirrors;
        Mirror {
            view: [
                wide4(at, 0.),
                wide4(f, 0.),
                look.right,
                look.up,
                wide4(scale(add(n, scale(f, edge)), a), a * (SINK - height)),
            ],
            look,
            draw: m.draws.as_ptr(),
            index: m.visible.as_ptr(),
            count: m.draws.len() as u32,
            indices: m.visible.len() as u32,
            redraw: 1,
            upload: std::mem::take(&mut m.upload) as i32,
        }
    }
    // The reflecting plane and the union of its water faces' visibility
    // rows are fixed. Never substitute the player's (or mirrored eye's) row.
    fn reflection_slot(&mut self, pool: usize) -> usize {
        if self.mirrors.candidates.is_empty() {
            // Budget 256 KiB of masks (always allow one). Make only the
            // directory here: masks are filled as pools come into view.
            let bytes = selection::GroupMask::bytes_for(self.groups.len());
            let slots = (256 * 1024 / bytes.max(1)).clamp(1, 64);
            self.mirrors
                .candidates
                .resize_with(slots.min(self.mirrors.pools.len()), PoolMask::default);
        }
        let slot = pool % self.mirrors.candidates.len();
        if self.mirrors.candidates[slot].pool != Some(pool) {
            // A collision replaces the old mask, reusing its allocation.
            let mut mask = std::mem::take(&mut self.mirrors.candidates[slot].mask);
            let level = &self.mirrors.pools[pool];
            mask.fill(&self.groups, |id, g| {
                self.reflected(g)
                    && self.bounds[id].above(level.normal, level.dist)
                    && g.clusters.iter().any(|&c| {
                        level
                            .seen
                            .get(c as usize / 8)
                            .is_none_or(|b| b & (1 << (c % 8)) != 0)
                    })
            });
            self.mirrors.candidates[slot] = PoolMask {
                pool: Some(pool),
                mask,
            };
        }
        slot
    }
    // As for the main view, the list has some slack and is seldom rebuilt, and
    // rather early than in one frame with the main list.
    fn fill_mirror(&mut self, pool: usize, camera: Frustum, pixels: f32, all: bool) {
        let part = if self.opaque_dirty { 1. } else { 0.6 };
        if self.mirrors.list.as_ref().is_some_and(|(p, old, l, a)| {
            *p == pool && *l == self.layers && *a == all && old.nearly_covers(&camera, part)
        }) {
            return;
        }
        let camera = camera.widened(SLACK);
        let mut draws = std::mem::take(&mut self.mirrors.draws);
        let mut visible = std::mem::take(&mut self.mirrors.visible);
        draws.clear();
        visible.clear();
        let slot = self.reflection_slot(pool);
        let eye = camera.axes().0;
        let mut last = None;
        let mut glass = vec![];
        for id in self.mirrors.candidates[slot].mask.groups() {
            let g = &self.groups[id];
            let bound: &Bound = &self.bounds[id];
            let layer = if g.prop {
                self.layers.props
            } else {
                self.layers.world
            };
            // Only the far sky, not the small models in front of it, as in
            // Source. They are often most of the triangles in view.
            let far = g.sky_layer && self.lib.materials[g.material].mode != 6;
            if !layer || far && !all || !camera.visible(bound, 0.) || !camera.notable(bound, pixels)
            {
                continue;
            }
            let m = &self.lib.materials[g.material];
            if m.alpha || m.additive {
                let v = add(bound.centre, scale(eye, -1.));
                glass.push((id, dot(v, v)));
            } else {
                self.append_group(id, eye, &mut last, &mut draws, &mut visible);
            }
        }
        glass.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        last = None;
        for (id, _) in glass {
            self.append_group(id, eye, &mut last, &mut draws, &mut visible);
        }
        let m = &mut self.mirrors;
        m.draws = draws;
        m.visible = visible;
        m.list = Some((pool, camera, self.layers, all));
        m.upload = true;
    }
}

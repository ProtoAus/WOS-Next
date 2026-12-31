// SPDX-License-Identifier: GPL-2.0-or-later
//! Static conservative group bounds. The camera can move inside a small
//! padded cell without rebuilding or re-uploading the visible index buffer.
use super::*;

#[cfg(test)]
mod bounds_tests;

pub(super) const CELL: f32 = 96.;
const TURN: f32 = 5.;
#[derive(Clone, Copy)]
pub struct Frustum {
    eye: V,
    forward: V,
    right: V,
    up: V,
    tangent: f32,
    aspect: f32,
    pub(super) width: f32,
    // Part of the view that counts, -1 to 1: left, bottom, right, top.
    window: [f32; 4],
    planes: [V; 4],
}
impl Frustum {
    pub fn new(eye: V, forward: V, right: V, up: V, tx: f32, aspect: f32, width: f32) -> Self {
        let window = [-1., -1., 1., 1.];
        Self {
            eye,
            forward,
            right,
            up,
            tangent: tx,
            aspect,
            width,
            window,
            planes: Self::sides(forward, right, up, [tx, tx / aspect], window),
        }
    }
    fn sides(forward: V, right: V, up: V, [tx, ty]: [f32; 2], w: [f32; 4]) -> [V; 4] {
        let side = |axis: V, tan: f32| {
            scale(
                add(scale(forward, tan), axis),
                (1. + tan * tan).sqrt().recip(),
            )
        };
        [
            side(right, tx * -w[0]),
            side(scale(right, -1.), tx * w[2]),
            side(up, ty * -w[1]),
            side(scale(up, -1.), ty * w[3]),
        ]
    }
    /// Only look at a part of the view.
    pub(super) fn through(mut self, window: [f32; 4]) -> Self {
        let size = [self.tangent, self.tangent / self.aspect];
        self.window = window;
        self.planes = Self::sides(self.forward, self.right, self.up, size, window);
        self
    }
    /// The same view from the other side of a plane. Mirroring alone would
    /// turn every triangle inside out; the reversed right axis undoes that and
    /// leaves the picture flipped left to right.
    pub(super) fn mirrored(&self, n: V, dist: f32, wider: f32) -> Self {
        let flip = |v: V| add(v, scale(n, -2. * dot(v, n)));
        let above = dot(self.eye, n) - dist;
        Self::new(
            add(self.eye, scale(n, -2. * above)),
            flip(self.forward),
            scale(flip(self.right), -1.),
            flip(self.up),
            self.tangent * wider,
            self.aspect,
            self.width,
        )
    }
    pub(super) fn aspect(&self) -> f32 {
        self.aspect
    }
    pub(super) fn axes(&self) -> (V, V, V, V, f32) {
        (self.eye, self.forward, self.right, self.up, self.tangent)
    }
    pub(super) fn covers(&self, other: &Self) -> bool {
        self.nearly_covers(other, 1.)
    }
    /// With only this part of the padding used up.
    pub(super) fn nearly_covers(&self, other: &Self, part: f32) -> bool {
        let delta = add(self.eye, scale(other.eye, -1.));
        let cosine = (TURN * part).to_radians().cos();
        self.aspect == other.aspect
            && other.tangent <= self.tangent
            && (0..2).all(|i| self.window[i] <= other.window[i])
            && (2..4).all(|i| self.window[i] >= other.window[i])
            && dot(delta, delta) <= (CELL * part).powi(2)
            && dot(self.forward, other.forward) >= cosine
            && dot(self.right, other.right) >= cosine
            && dot(self.up, other.up) >= cosine
    }
    pub(super) fn widened(self, by: f32) -> Self {
        let [l, b, r, t] = self.window;
        self.through([
            (l - by).max(-1.),
            (b - by).max(-1.),
            (r + by).min(1.),
            (t + by).min(1.),
        ])
    }
    /// Large enough for a picture this many pixels wide to show it.
    pub(super) fn notable(&self, b: &Bound, pixels: f32) -> bool {
        let p = add(b.centre, scale(self.eye, -1.));
        let near = (dot(p, p).sqrt() - CELL).max(0.);
        b.radius * pixels >= near * self.tangent
    }
    /// How many pixels a length covers at most, anywhere in these bounds.
    pub(super) fn size(&self, b: &Bound, length: f32) -> f32 {
        let p = add(b.centre, scale(self.eye, -1.));
        let near = (dot(p, p).sqrt() - b.radius).max(1.);
        length * self.width / (2. * self.tangent * near)
    }
    /// How much a pixel covers at a distance of one.
    pub(super) fn grain(&self) -> f32 {
        2. * self.tangent / self.width
    }
    /// In this very view, without the slack of the list.
    pub(super) fn shows(&self, b: &Bound) -> bool {
        let p = add(b.centre, scale(self.eye, -1.));
        let reach = -b.radius - 1.;
        dot(self.forward, p) >= reach && self.planes.iter().all(|&axis| dot(axis, p) >= reach)
    }
    pub(super) fn visible(&self, b: &Bound, max_dist: f32) -> bool {
        let p = add(b.centre, scale(self.eye, -1.));
        if max_dist > 0. && dot(p, p) > (b.radius + CELL + max_dist).powi(2) {
            return false;
        }
        // Each cached unit axis changes by at most TURN radians in norm.
        // A side plane combines two orthogonal axes with unit-length
        // coefficients, so the change is at most sqrt(2)*TURN. Padding
        // the signed distance also protects rays near wide-FOV corners.
        let sweep = std::f32::consts::SQRT_2 * TURN.to_radians() * dot(p, p).sqrt();
        let margin = b.radius + CELL + 1. + sweep;
        self.planes.iter().all(|&axis| dot(axis, p) >= -margin)
    }
}

pub(super) struct Bound {
    pub(super) centre: V,
    pub(super) radius: f32,
}
impl Bound {
    pub(super) fn above(&self, n: V, dist: f32) -> bool {
        dot(self.centre, n) + self.radius > dist
    }
    pub(super) fn from_box(lo: V, hi: V) -> Self {
        let half = scale(add(hi, scale(lo, -1.)), 0.5);
        Self {
            centre: add(lo, half),
            radius: dot(half, half).sqrt(),
        }
    }
    pub(super) fn all(scene: &Scene, workers: usize) -> Result<Vec<Self>> {
        #[cfg(feature = "goose")]
        if crate::goose::enabled(workers) && !scene.groups.is_empty() {
            // Goose splits a slice into equal contiguous runs. Material sort
            // clusters the costly static props, so stripe the input across
            // those runs, then read the boxes back in original group order.
            // Which thread actually executes a run never affects the result.
            let n = scene.groups.len();
            let lanes = workers.min(n);
            let mut ranges = Vec::with_capacity(n);
            for lane in 0..lanes {
                for g in scene.groups[lane..].iter().step_by(lanes) {
                    ranges.push(if matches!(scene.lib.materials[g.material].mode, 6 | 12) {
                        [0, 0]
                    } else {
                        [g.start as u32, g.end as u32]
                    });
                }
            }
            let boxes = crate::goose::bounds(&scene.vertices, &scene.indices, &ranges);
            let mut columns = Vec::with_capacity(lanes);
            let mut rest = boxes.as_slice();
            for lane in 0..lanes {
                let (col, tail) = rest.split_at((n - lane).div_ceil(lanes));
                columns.push(col.iter());
                rest = tail;
            }
            let mut out = Vec::with_capacity(n);
            for row in scene.groups.chunks(lanes) {
                for (g, col) in row.iter().zip(&mut columns) {
                    let &[lo, hi] = col.next().ok_or("incomplete Goose bounds")?;
                    out.push(if lo[0] <= hi[0] {
                        Self::from_box(lo, hi)
                    } else {
                        Self::build(scene, g)
                    });
                }
            }
            return Ok(out);
        }
        let mut out = Vec::with_capacity(scene.groups.len());
        out.resize_with(scene.groups.len(), || Self {
            centre: [0.; 3],
            radius: 0.,
        });
        let jobs = out.chunks_mut(32).zip(scene.groups.chunks(32));
        loading::batches(workers.min(jobs.len()), jobs, |(chunk, groups)| {
            for (b, g) in chunk.iter_mut().zip(groups) {
                *b = Self::build(scene, g);
            }
            Ok(())
        })?;
        Ok(out)
    }
    pub(super) fn build(scene: &Scene, g: &Group) -> Self {
        // View-relative sky and moving particles are not static meshes.
        let m = scene.lib.materials[g.material];
        if g.start == g.end || m.mode == 6 {
            return Self {
                centre: [0.; 3],
                radius: f32::INFINITY,
            };
        }
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let mut expand = 0f32;
        for &idx in &scene.indices[g.start..g.end] {
            let v = &scene.vertices[idx as usize];
            for i in 0..3 {
                lo[i] = lo[i].min(v.pos[i]);
                hi[i] = hi[i].max(v.pos[i]);
            }
            if m.mode == 12 {
                // Conservative time-independent bound on a moving seed.
                let t = v.light[1] * (v.normal[2] as f32 / 127.);
                let size = m.surface.emission;
                for i in 0..3 {
                    let d = v.colour[i] * t;
                    let drop = if i == 2 {
                        0.5 * m.surface.params[1] * t * t
                    } else {
                        0.
                    };
                    lo[i] = lo[i].min(v.pos[i] + d.min(0.) - drop.max(0.));
                    hi[i] = hi[i].max(v.pos[i] + d.max(0.) - drop.min(0.));
                }
                let motion = m.surface.params;
                let tail = if matches!(motion[2], 1. | 6.) {
                    if motion[0] > 0. {
                        motion[0] * 0.5
                    } else {
                        (dot(v.colour, v.colour).sqrt() + motion[1].abs() * t) * 0.0125
                    }
                } else {
                    0.
                };
                expand =
                    expand.max(2. * (size[0].max(size[1]) + t * size[2].abs()) + tail.max(64.));
            } else if m.mode == 11 {
                // Angular overlays have no fixed world-space radius.
                expand = f32::INFINITY;
            } else if v.normal[3] > 0 {
                expand = expand.max(v.light[0].hypot(v.light[1]) * 0.5);
            }
        }
        let half = scale(add(hi, scale(lo, -1.)), 0.5);
        Self {
            centre: add(lo, half),
            radius: dot(half, half).sqrt() + expand,
        }
    }
}

#[cfg(test)]
#[test]
fn cached_selection_includes_moving_corner_rays() {
    let make = |eye, angles, tx| {
        let rot = |v| world::rotate(v, angles);
        Frustum::new(
            eye,
            rot([1., 0., 0.]),
            rot([0., -1., 0.]),
            rot([0., 0., 1.]),
            tx,
            1.6,
            1920.,
        )
    };
    for tx in [0.25, 1.2, 4., 8.] {
        let base = make([0.; 3], [0.; 3], tx);
        let moved = make([0., 60., 70.], [3.4, 3.4, 0.], tx);
        assert!(base.covers(&moved));
        for x in [-tx, tx] {
            for y in [-tx / 1.6, tx / 1.6] {
                let ray = add(
                    moved.forward,
                    add(scale(moved.right, x), scale(moved.up, y)),
                );
                let centre = add(moved.eye, scale(ray, 5000.));
                assert!(base.visible(&Bound { centre, radius: 0. }, 0.));
                assert!(!base.visible(&Bound { centre, radius: 0. }, 1000.));
            }
        }
        assert!(!base.covers(&make([0.; 3], [0., 10., 0.], tx)));
        assert!(!base.covers(&make([0.; 3], [0.; 3], tx + 0.1)));
        assert!(!base.visible(
            &Bound {
                centre: [-8192., 0., 0.],
                radius: 128.
            },
            0.
        ));
    }
}

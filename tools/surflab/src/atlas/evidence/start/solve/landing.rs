// SPDX-License-Identifier: GPL-2.0-or-later
//! A free-flight estimate to stop a beam from collapsing onto the direct line
//! above a void. This ranks candidates; only native simulation can land them.
use crate::atlas::{Atlas, Face, add, dot, len, mul, sub};
use wosnext::simulation::Player;

/// Descending intersection with the hull-offset plane, ignoring steering.
fn intercept(gap: f64, normal_speed: f64, accel: f64) -> Option<f64> {
    if gap < -1. {
        return None;
    }
    let t =
        (normal_speed + (normal_speed * normal_speed + 2. * accel * gap.max(0.)).sqrt()) / accel;
    (0.03..=2.25).contains(&t).then_some(t)
}

// Bounds from Face::clip lie inside ±65536. Add the original 4096 margin
// on either side, giving 272 slabs of width 512 per axis.
const SLABS: usize = 272;
const MARGIN: f64 = 4096.;
fn row(axis: usize, cell: usize) -> usize {
    let local = if cell < SLABS { cell } else { SLABS - 1 };
    axis * SLABS + local
}
fn bucket(axis: usize, x: f64) -> usize {
    // The saturating cast clips negative cells to zero. This is monotone and
    // we use precisely the same rounding for both endpoints and the query.
    row(axis, (x / 512. + 136.) as usize)
}

pub(super) struct Forecast<'a> {
    faces: Vec<&'a Face>,
    masks: Vec<u64>,
}
impl<'a> Forecast<'a> {
    pub fn new(atlas: &'a Atlas) -> Self {
        let faces: Vec<_> = atlas.faces.iter().filter(|f| f.area >= 4096.).collect();
        let words = faces.len().div_ceil(64);
        // One bit per face per axis slab. At 4096 faces this is 408 KiB
        // per search, independent of face size. No allocations per player.
        let mut masks = vec![0; 3 * SLABS * words];
        for (i, f) in faces.iter().enumerate() {
            for axis in 0..3 {
                let lo = bucket(axis, f.lo[axis] - MARGIN);
                let hi = bucket(axis, f.hi[axis] + MARGIN);
                for r in lo..=hi {
                    masks[r * words + i / 64] |= 1 << (i % 64);
                }
            }
        }
        Self { faces, masks }
    }

    fn nearby(&self, pos: [f64; 3], mut visit: impl FnMut(&Face)) {
        let words = self.faces.len().div_ceil(64);
        let [x, y, z] = [0, 1, 2].map(|i| {
            let start = bucket(i, pos[i]) * words;
            &self.masks[start..start + words]
        });
        for word in 0..words {
            let mut bits = x[word] & y[word] & z[word];
            // Visit in atlas order, including tied landings. Coarse slabs
            // can admit extra faces, so retain the original closed-box test.
            while bits != 0 {
                let i = 64 * word + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let f = self.faces[i];
                if !(0..3).any(|j| pos[j] < f.lo[j] - MARGIN || pos[j] > f.hi[j] + MARGIN) {
                    visit(f);
                }
            }
        }
    }

    pub fn penalty(&self, p: Player) -> f32 {
        if p.boarding != 0 && p.grounded == 0 {
            return 0.;
        }
        let pos = p.pos.map(f64::from);
        let vel = p.vel.map(f64::from);
        let mut best = 850f64;
        self.nearby(pos, |f| {
            let n = f.plane.n;
            let speed = dot(n, vel);
            let Some(t) = intercept(f.plane.gap(pos) - f.plane.support(), speed, 800. * n[2])
            else {
                return;
            };
            let mut at = add(pos, mul(vel, t));
            at[2] -= 400. * t * t;
            for i in 0..2 {
                if n[i].abs() > 1e-6 {
                    at[i] -= 16. * n[i].signum();
                }
            }
            let miss = (0..3)
                .map(|i| (f.lo[i] - at[i]).max(at[i] - f.hi[i]))
                .fold(0., f64::max);
            if miss > best * 0.5 {
                return;
            }
            let miss = len(sub(f.nearest(at), at));
            let impact = 800. * n[2] * t - speed;
            best = best.min(2. * miss + impact * impact / 3200. + t * 20.);
        });
        best as f32
    }
}

#[cfg(test)]
mod checks;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn select_only_descending_approach() {
        assert_eq!(intercept(200., 0., 400.), Some(1.));
        assert_eq!(intercept(0., 200., 400.), Some(1.));
        assert_eq!(intercept(0., -200., 400.), None);
        assert_eq!(intercept(-10., 100., 400.), None);
        assert_eq!(intercept(10000., 0., 400.), None);
    }
}

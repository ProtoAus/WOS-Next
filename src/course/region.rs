// SPDX-License-Identifier: GPL-2.0-or-later
//! WOS sh_zones.qc: a filled ring extruded vertically. Some ends are concave.
use crate::{
    pack::{Result, check},
    scene::V,
};

type Point = [f32; 2];

pub(super) struct Region {
    ring: Vec<Point>,
    lo: V,
    hi: V,
}

fn edges(ring: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    ring.iter()
        .copied()
        .zip(ring.iter().copied().cycle().skip(1))
}

fn inside(ring: &[Point], [x, y]: Point) -> bool {
    let mut odd = false;
    for ([ax, ay], [bx, by]) in edges(ring) {
        if (ay > y) != (by > y) && x < ax + (y - ay) * (bx - ax) / (by - ay) {
            odd = !odd;
        }
    }
    odd
}

fn left(a: Point, b: Point, p: Point) -> bool {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) > 0.
}

fn overlap(ring: &[Point], probe: &[Point]) -> bool {
    ring.iter().any(|&v| inside(probe, v))
        || probe.iter().any(|&v| inside(ring, v))
        || edges(ring).any(|(a, b)| {
            edges(probe)
                .any(|(p, q)| left(p, q, a) != left(p, q, b) && left(a, b, p) != left(a, b, q))
        })
}

fn point_at(a: V, b: V, t: f32) -> V {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

impl Region {
    pub(super) fn outline(&self) -> (&[[f32; 2]], [f32; 2]) {
        (&self.ring, [self.lo[2], self.hi[2]])
    }

    pub(super) fn new(ring: Vec<Point>, bottom: f32, height: f32) -> Result<Self> {
        check(
            (3..=64).contains(&ring.len()) && height > 0.,
            "bad zone dimensions",
        )?;
        let mut lo = [ring[0][0], ring[0][1], bottom];
        let mut hi = [lo[0], lo[1], bottom + height];
        for p in &ring {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        check((0..3).all(|i| lo[i] < hi[i]), "empty zone")?;
        Ok(Self { ring, lo, hi })
    }

    pub(super) fn contains(&self, p: V) -> bool {
        (0..3).all(|i| self.lo[i] <= p[i] && p[i] <= self.hi[i]) && inside(&self.ring, [p[0], p[1]])
    }

    // run_zone_hull 1, run_zone_hull_live 0: fixed standing hull even while ducked.
    pub(super) fn touches(&self, a: V, b: V) -> bool {
        for i in 0..2 {
            if (a[i] + 16. < self.lo[i] && b[i] + 16. < self.lo[i])
                || (a[i] - 16. > self.hi[i] && b[i] - 16. > self.hi[i])
            {
                return false;
            }
        }
        let bottom = self.lo[2] - 62.;
        let top = self.hi[2];
        let dz = b[2] - a[2];
        let (p, q) = if dz == 0. {
            if a[2] < bottom || a[2] > top {
                return false;
            }
            (a, b)
        } else {
            let t = (bottom - a[2]) / dz;
            let u = (top - a[2]) / dz;
            let (enter, leave) = (t.min(u).max(0.), t.max(u).min(1.));
            if enter > leave {
                return false;
            }
            (point_at(a, b, enter), point_at(a, b, leave))
        };
        if inside(&self.ring, [p[0], p[1]]) || inside(&self.ring, [q[0], q[1]]) {
            return true;
        }
        // Sweep the footprint only between the two Z-clipped positions. Reflect
        // the six silhouette corners for the other three travel directions.
        let x = if q[0] >= p[0] { 16. } else { -16. };
        let y = if q[1] >= p[1] { 16. } else { -16. };
        let probe = [
            [p[0] - x, p[1] - y],
            [p[0] + x, p[1] - y],
            [q[0] + x, q[1] - y],
            [q[0] + x, q[1] + y],
            [q[0] - x, q[1] + y],
            [p[0] - x, p[1] + y],
        ];
        overlap(&self.ring, &probe)
    }

    // SV_RequiredContact orders multiple gates touched on one move. It does
    // not interpolate the clock: splits and finishes still use whole ticks.
    pub(super) fn contact(&self, a: V, b: V) -> f32 {
        if self.touches(a, a) {
            return 0.;
        }
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..12 {
            let mid = (lo + hi) * 0.5;
            if self.touches(a, point_at(a, b, mid)) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        hi
    }
}

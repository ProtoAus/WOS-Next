// SPDX-License-Identifier: GPL-2.0-or-later
//! Two independent ray tests on the displayed pose. The fitted solids are
//! deliberately NOT rejection volumes for the bevels of the detailed mesh.
use super::ASSET;
use super::rig::{Joint, Pose};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub bone: usize,
    pub distance: f32,
    pub normal: [f32; 3],
}

// Keep the ray in double precision so rotating a distant origin into each
// link's frame doesn't lose the fine detail we're testing against.
type V = [f64; 3];
type Contact = (f64, V);

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn along(a: V, b: V, t: f64) -> V {
    [a[0] + b[0] * t, a[1] + b[1] * t, a[2] + b[2] * t]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    let [x, y, z] = a;
    let [i, j, k] = b;
    [y * k - z * j, z * i - x * k, x * j - y * i]
}

#[derive(Clone, Copy)]
struct Ray {
    o: V,
    d: V,
}
impl Ray {
    fn local(self, joint: Joint) -> Option<Self> {
        let [x, y, z, w] = joint.q.map(f64::from);
        let q = [x, y, z];
        let norm = dot(q, q) + w * w;
        let pos = joint.pos().map(f64::from);
        if !((norm - 1.).abs() < 0.001 && pos.iter().all(|x| x.is_finite())) {
            return None;
        }
        // Conjugate rotation, without rounding a distant origin back to f32.
        let unrotate = |v| along(v, cross(q, along(cross(q, v), v, -w)), 2. / norm);
        Some(Self {
            o: unrotate(sub(self.o, pos)),
            d: unrotate(self.d),
        })
    }

    // Some iff the *interval* overlaps [0, limit]. From inside, return the
    // exit face even if it is beyond limit: a triangle can still be nearer.
    fn slab(self, bounds: Bounds, limit: f64) -> Option<Contact> {
        let (mut near, mut far) = (f64::NEG_INFINITY, f64::INFINITY);
        let (mut enter, mut leave) = (0, 0);
        for i in 0..3 {
            let (o, d) = (self.o[i], self.d[i]);
            if d == 0. {
                if o < bounds.lo[i] || o > bounds.hi[i] {
                    return None;
                }
                continue;
            }
            let a = (bounds.lo[i] - o) / d;
            let b = (bounds.hi[i] - o) / d;
            if a.min(b) > near {
                near = a.min(b);
                enter = i;
            }
            if a.max(b) < far {
                far = a.max(b);
                leave = i;
            }
            if near > far || far < 0. || near > limit {
                return None;
            }
        }
        let (t, axis) = if near >= 0. {
            (near, enter)
        } else {
            (far, leave)
        };
        let mut n = [0.; 3];
        n[axis] = -self.d[axis].signum();
        Some((t, n))
    }

    fn capsule(self, x: f64, low: f64, high: f64, radius: f64, limit: f64) -> Option<Contact> {
        let o = sub(self.o, [x, 0., 0.]);
        let d = self.d;
        let mut best = None;
        let mut consider = |t: f64| {
            if t >= 0. && t <= limit && best.is_none_or(|b| t < b) {
                best = Some(t);
            }
        };
        // Infinite Z cylinder, then the two outward hemispheres only. Do
        // not report an internal sphere surface when starting inside.
        let a = d[0] * d[0] + d[1] * d[1];
        let r2 = radius * radius;
        if a > 0. {
            let side = o[0] * d[1] - o[1] * d[0];
            let disc = a * r2 - side * side;
            if disc < 0. {
                return None;
            }
            let b = -(o[0] * d[0] + o[1] * d[1]);
            let s = disc.sqrt();
            for t in [(b - s) / a, (b + s) / a] {
                if (low..=high).contains(&(o[2] + t * d[2])) {
                    consider(t);
                }
            }
        }
        for (z, sign) in [(low, -1.), (high, 1.)] {
            let v = sub(o, [0., 0., z]);
            let side = cross(v, d);
            let disc = r2 - dot(side, side);
            if disc >= 0. {
                let b = -dot(v, d);
                let s = disc.sqrt();
                for t in [b - s, b + s] {
                    if sign * (v[2] + t * d[2]) >= 0. {
                        consider(t);
                    }
                }
            }
        }
        let t = best?;
        let [u, v, z] = along(o, d, t);
        Some((t, [u, v, z - z.clamp(low, high)]))
    }
}

#[derive(Clone, Copy)]
struct Bounds {
    lo: V,
    hi: V,
}

enum Proxy {
    Box(Bounds),
    Capsule {
        x: f64,
        low: f64,
        high: f64,
        radius: f64,
    },
}

// WOR1 local units. Fit to the shaft rather than the widest joint ring;
// use inset boxes for the flat boots, pelvis, flared chest and helmet.
fn proxy(bone: usize) -> Option<Proxy> {
    // Match the f32 inputs and wire coordinates at parallel/grazing edges.
    let capsule = |x: f32, low: f32, high: f32, radius: f32| Proxy::Capsule {
        x: x.into(),
        low: low.into(),
        high: high.into(),
        radius: radius.into(),
    };
    let cuboid = |lo: [f32; 3], hi: [f32; 3]| {
        Proxy::Box(Bounds {
            lo: lo.map(f64::from),
            hi: hi.map(f64::from),
        })
    };
    Some(match bone {
        0 => cuboid([-4.8, -7.5, -2.8], [4.8, 7.5, 3.8]),
        1 | 4 => capsule(0., -8.4, -0.65, 3.6),
        2 | 5 => capsule(0., -10.1, 0.6, 3.4),
        3 | 6 => cuboid([-4.8, -3.6, -4.], [7.8, 3.6, 0.9]),
        7 => cuboid([-5.25, -8., -1.], [5.25, 8., 16.75]),
        9 => capsule(0., -0.1, 0.1, 3.25),
        10 => cuboid([-5.9, -5.9, -4.8], [5.8, 5.9, 6.]),
        11 | 14 => capsule(0., -6.8, 1.15, 3.2),
        12 | 15 => capsule(0., -7.7, 0.1, 3.3),
        13 | 16 => capsule(0.6, -2.3, -1.7, 2.7),
        _ => return None, // Spine2 (8) has no faces.
    })
}

struct Triangle {
    a: V,
    ab: V,
    ac: V,
}
struct Part {
    bounds: Bounds,
    triangles: Vec<Triangle>,
}

fn mesh() -> &'static [Part; 17] {
    static PARTS: OnceLock<[Part; 17]> = OnceLock::new();
    PARTS.get_or_init(|| {
        let mut parts = std::array::from_fn(|_| Part {
            bounds: Bounds {
                lo: [f64::INFINITY; 3],
                hi: [f64::NEG_INFINITY; 3],
            },
            triangles: Vec::new(),
        });
        let field = |i| u32::from_le_bytes(ASSET[i..i + 4].try_into().unwrap()) as usize;
        let indices = 16 + 12 * field(4);
        let vertex = |i: usize| {
            let v = 16 + i * 12;
            let short = |k| i16::from_le_bytes([ASSET[v + k], ASSET[v + k + 1]]);
            let p = [0, 2, 4].map(|k| f64::from(short(k)) / 512.);
            (short(6) as usize, p)
        };
        for face in ASSET[indices..indices + field(8) * 2].as_chunks::<6>().0 {
            let [(bone, a), (j, b), (k, c)] =
                [0, 2, 4].map(|i| vertex(u16::from_le_bytes([face[i], face[i + 1]]) as usize));
            assert!(bone == j && bone == k, "Rider triangles must be rigid");
            let part = &mut parts[bone];
            for p in [a, b, c] {
                for (i, value) in p.into_iter().enumerate() {
                    // Outward rounding also covers the edge tolerance below.
                    part.bounds.lo[i] = part.bounds.lo[i].min(value - 1e-7);
                    part.bounds.hi[i] = part.bounds.hi[i].max(value + 1e-7);
                }
            }
            part.triangles.push(Triangle {
                a,
                ab: sub(b, a),
                ac: sub(c, a),
            });
        }
        parts
    })
}

impl Part {
    fn trace(&self, ray: Ray, mut limit: f64) -> Option<Contact> {
        if self.triangles.is_empty() {
            return None;
        }
        ray.slab(self.bounds, limit)?;
        let mut best = None;
        for &Triangle { a, ab, ac } in &self.triangles {
            // Two-sided Möller–Trumbore. Let neighbouring triangles both
            // claim a shared edge instead of leaving a roundoff crack.
            const EDGE: f64 = 1e-9;
            let p = cross(ray.d, ac);
            let det = dot(ab, p);
            if det == 0. {
                continue;
            }
            let s = sub(ray.o, a);
            let u = dot(s, p) / det;
            if !(-EDGE..=1. + EDGE).contains(&u) {
                continue;
            }
            let q = cross(s, ab);
            let v = dot(ray.d, q) / det;
            if v < -EDGE || u + v > 1. + EDGE {
                continue;
            }
            let t = dot(ac, q) / det;
            if t >= 0. && t <= limit && (best.is_none() || t < limit) {
                limit = t;
                best = Some((t, cross(ab, ac)));
            }
        }
        best
    }
}

/// Nearest two-sided surface in [0, max_distance], in pose units even for
/// non-unit directions. Inside a solid, take its exit. Normals oppose the
/// ray; equal distances prefer the lower bone index, then asset face order.
pub fn trace(
    pose: &Pose,
    origin: [f32; 3],
    dir: [f32; 3],
    max_distance: f32,
    precise: bool,
) -> Option<Hit> {
    let d = dir.map(f64::from);
    let length = dot(d, d).sqrt();
    if !(length > 0. && length.is_finite() && max_distance > 0. && max_distance.is_finite())
        || !origin.iter().all(|x| x.is_finite())
    {
        return None;
    }
    let ray = Ray {
        o: origin.map(f64::from),
        d: d.map(|x| x / length),
    };
    let parts = precise.then(mesh);
    let mut limit = f64::from(max_distance);
    let mut best = None;
    for (bone, &joint) in pose.iter().enumerate() {
        let local = ray.local(joint)?;
        let contact = if let Some(parts) = parts {
            parts[bone].trace(local, limit)
        } else {
            match proxy(bone) {
                Some(Proxy::Box(bounds)) => local.slab(bounds, limit),
                Some(Proxy::Capsule {
                    x,
                    low,
                    high,
                    radius,
                }) => local.capsule(x, low, high, radius, limit),
                None => continue,
            }
        };
        if let Some((t, n)) = contact
            && t <= limit
            && (best.is_none() || t < limit)
        {
            limit = t;
            best = Some((bone, n, dot(n, local.d)));
        }
    }
    let (bone, n, facing) = best?;
    let length = dot(n, n).sqrt();
    if length == 0. || !length.is_finite() {
        return None;
    }
    let scale = if facing > 0. { -1. } else { 1. } / length;
    let normal = pose[bone].rotate(n.map(|x| (x * scale) as f32));
    Some(Hit {
        bone,
        distance: limit as f32,
        normal,
    })
}

/// Wire view of the very same proxies as trace(..., false).
pub fn lines(pose: &Pose, mut draw: impl FnMut(usize, [f32; 3], [f32; 3])) {
    for (bone, &joint) in pose.iter().enumerate() {
        let point = |p: V| joint.transform(p.map(|x| x as f32));
        let mut line = |a, b| draw(bone, point(a), point(b));
        match proxy(bone) {
            Some(Proxy::Box(Bounds { lo, hi })) => {
                let corner = |bits: usize| {
                    std::array::from_fn(|i| if bits & (1 << i) == 0 { lo[i] } else { hi[i] })
                };
                for i in 0..8 {
                    for bit in [1, 2, 4] {
                        if i & bit == 0 {
                            line(corner(i), corner(i | bit));
                        }
                    }
                }
            }
            Some(Proxy::Capsule {
                x,
                low,
                high,
                radius,
            }) => {
                const D: f64 = std::f64::consts::FRAC_1_SQRT_2;
                const RING: [(f64, f64); 8] = [
                    (1., 0.),
                    (D, D),
                    (0., 1.),
                    (-D, D),
                    (-1., 0.),
                    (-D, -D),
                    (0., -1.),
                    (D, -D),
                ];
                let rim = |(u, v): (f64, f64), z| [x + u * radius, v * radius, z];
                for (i, &(u, v)) in RING.iter().enumerate() {
                    if i % 2 == 0 {
                        line(rim((u, v), low), rim((u, v), high));
                    }
                    for (z, r) in [(low, -radius), (high, radius)] {
                        let p = rim((u, v), z);
                        line(p, rim(RING[(i + 1) % 8], z));
                        if i % 2 == 0 {
                            let bend = rim((u * D, v * D), z + r * D);
                            line(p, bend);
                            line(bend, [x, 0., z + r]);
                        }
                    }
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests;

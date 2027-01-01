// SPDX-License-Identifier: GPL-2.0-or-later
//! Absolute model-space joints, shared by skinning, sockets and surface queries.
use super::ASSET;
pub mod contact;
pub mod stride;
use std::array::from_fn;
use std::f32::consts::FRAC_1_SQRT_2;

type V = [f32; 3];
type Q = [f32; 4];
pub type Pose = [Joint; 17];

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Joint {
    pub q: Q,
    pub p: [f32; 4],
}
const _: () = assert!(size_of::<Joint>() == 32);
const X: V = [1., 0., 0.];
const Y: V = [0., 1., 0.];
const Z: V = [0., 0., 1.];

fn add(a: V, b: V) -> V {
    from_fn(|i| a[i] + b[i])
}
fn sub(a: V, b: V) -> V {
    from_fn(|i| a[i] - b[i])
}
fn scale(a: V, s: f32) -> V {
    a.map(|x| x * s)
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross([x, y, z]: V, [a, b, c]: V) -> V {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}
fn product([x, y, z, w]: Q, [i, j, k, r]: Q) -> Q {
    [
        w * i + x * r + y * k - z * j,
        w * j - x * k + y * r + z * i,
        w * k + x * j - y * i + z * r,
        w * r - x * i - y * j - z * k,
    ]
}
fn unit(q: Q) -> Q {
    let s = q.iter().map(|x| x * x).sum::<f32>().sqrt().recip();
    q.map(|v| v * s)
}
fn turn(axis: V, angle: f32) -> Q {
    let (s, c) = (angle * 0.5).sin_cos();
    let [x, y, z] = scale(axis, s);
    [x, y, z, c]
}
impl Default for Joint {
    fn default() -> Self {
        Self::new([0., 0., 0., 1.], [0.; 3])
    }
}
impl Joint {
    /// Unit quaternion in xyzw order and a translation, with zero GPU padding.
    pub fn new(q: Q, [x, y, z]: V) -> Self {
        Self {
            q,
            p: [x, y, z, 0.],
        }
    }
    pub fn pos(self) -> V {
        [self.p[0], self.p[1], self.p[2]]
    }
    pub fn rotate(self, v: V) -> V {
        let [x, y, z, w] = self.q;
        let a = [x, y, z];
        add(v, scale(cross(a, add(cross(a, v), scale(v, w))), 2.))
    }
    pub fn transform(self, v: V) -> V {
        add(self.pos(), self.rotate(v))
    }
    pub fn inverse(self) -> Self {
        let [x, y, z, w] = self.q;
        let q = [-x, -y, -z, w];
        Self::new(q, Self::new(q, [0.; 3]).rotate(scale(self.pos(), -1.)))
    }
    pub fn concat(self, child: Self) -> Self {
        Self::new(product(self.q, child.q), self.transform(child.pos()))
    }
}

fn frame(index: usize) -> Pose {
    const SIZE: usize = size_of::<Pose>();
    let palette = &ASSET[ASSET.len() - 35 * SIZE..];
    let data = &palette.as_chunks::<SIZE>().0[index.min(34)];
    let words = data.as_chunks::<4>().0;
    from_fn(|j| {
        let at = |i: usize| f32::from_le_bytes(words[j * 8 + i]);
        Joint {
            q: from_fn(at),
            p: from_fn(|i| at(i + 4)),
        }
    })
}
pub(super) fn mix(a: &Pose, b: &Pose, f: f32) -> Pose {
    from_fn(|i| {
        let (a, b) = (a[i], b[i]);
        let d = (0..4).map(|k| a.q[k] * b.q[k]).sum::<f32>();
        let weight = if d < 0. { -f } else { f };
        Joint::new(
            unit(from_fn(|k| (1. - f) * a.q[k] + weight * b.q[k])),
            from_fn(|k| (1. - f) * a.p[k] + f * b.p[k]),
        )
    })
}
/// The original shader's raw, sign-correct nlerp. No hierarchy or root offset.
pub fn sample([a, b, f]: V) -> Pose {
    let first = frame(a as usize);
    if f > 0. {
        mix(&first, &frame(b as usize), f)
    } else {
        first
    }
}

// The five six-key loops were baked sparsely. Cubic tangents run through the
// wrap as well as the interior; neighbouring quaternions share a hemisphere.
fn gait(keys: V) -> Pose {
    let [a, b, t] = keys;
    let k = a as usize;
    let base = match k {
        1..=6 => 1,
        10..=33 => 10 + (k - 10) / 6 * 6,
        _ => return sample(keys),
    };
    let next = |i| base + (k - base + i) % 6;
    let key = |i| {
        let mut p = frame(next(i));
        // A little compression under the loaded leg; the run has a fixed hip.
        if base == 1 {
            p[0].p[2] -= [1.2, 0.55, 0.45][(next(i) - base) % 3];
        }
        p
    };
    if a != b && b as usize != next(1) {
        return sample(keys);
    }
    let mut p = if a == b || t == 0. {
        key(0)
    } else {
        cubic_pose([5, 0, 1, 2].map(key), t)
    };
    if base != 1 {
        // The walk, strafe and duck loops float during weight transfer.
        // Ease into double support and shift weight onto the planted leg.
        let lift = if matches!(base, 16 | 28) { 4. } else { 2. };
        for i in [3, 6] {
            let h = ((p[i].p[2] - 4.) / lift - 0.25).max(0.) / 0.75;
            p[i].p[2] = 4. + lift * h * h * (2. - h);
        }
        p[0].p[1] += 0.16 * (p[6].p[2] - p[3].p[2]);
    }
    p
}

fn cubic_pose([prev, a, b, next]: [Pose; 4], t: f32) -> Pose {
    let u = 1. - t;
    let cubic = |p, a, b, n| {
        a + t * t * (1. + 2. * u) * (b - a) + 0.5 * t * u * (u * (b - p) + t * (a - n))
    };
    from_fn(|j| {
        let (p, a, b, n) = (prev[j], a[j], b[j], next[j]);
        Joint::new(
            unit(from_fn(|i| cubic(p.q[i], a.q[i], b.q[i], n.q[i]))),
            from_fn(|i| cubic(p.p[i], a.p[i], b.p[i], n.p[i])),
        )
    })
}

// All four chains have equal-length links along local -Z. The hinge lies on
// the circle halfway to the target, in the half-plane selected by the pole.
fn bend(p: &mut Pose, root: usize, length: f32, pole: V) {
    let a = p[root].pos();
    let half = scale(sub(p[root + 2].pos(), a), 0.5);
    let d2 = dot(half, half);
    let normal = sub(pole, scale(half, dot(half, pole) / d2));
    let offset = scale(
        normal,
        ((length * length - d2).max(0.) / dot(normal, normal)).sqrt(),
    );
    let first = add(half, offset);
    let second = sub(half, offset);
    // Shortest arc from -Z; even at full flex no link points straight up.
    let align = |[x, y, z]: V| unit([y, -x, 0., length - z]);
    p[root].q = align(first);
    p[root + 1] = Joint::new(align(second), add(a, first));
}

fn attach(p: &mut Pose, child: usize, parent: usize, offset: V) {
    p[child] = Joint::new(p[child].q, p[parent].transform(offset));
}
fn connect(p: &mut Pose) {
    attach(p, 7, 0, [0., 0., 4.]);
    attach(p, 8, 7, [0., 0., 10.]);
    attach(p, 9, 7, [0., 0., 19.]);
    attach(p, 10, 9, [0., 0., 7.]);
    for (leg, arm, side) in [(1, 11, 1.), (4, 14, -1.)] {
        attach(p, arm, 7, [0., 11.4 * side, 13.]);
        attach(p, arm + 1, arm, [0., 0., -11.]);
        attach(p, arm + 2, arm + 1, [0., 0., -11.]);
        attach(p, leg, 0, [0., 5. * side, -1.]);
        // The running toe cuts through z=0 by up to 1.74 units. Use the
        // two bevelled sole ends, accounting for both pitch and roll.
        let boot = &mut p[leg + 2];
        boot.p[2] = boot.p[2].max(contact::sole(*boot));
        bend(p, leg, 13.5, X);
    }
}

// The hand origins are wrists. Centre the grip in the shell and point its
// +X axis along hand-local -Z, the direction from wrist to knuckles.
const PALM: V = [0.645, 0., -2.5];
const SOCKET: Q = [0., FRAC_1_SQRT_2, 0., FRAC_1_SQRT_2];
const SUPPORT: V = [12., 0., 0.];
/// Barrel frame on the right palm. The support palm is twelve units ahead.
pub fn grip(pose: &Pose) -> Joint {
    pose[16].concat(Joint::new(SOCKET, PALM))
}
fn hold(p: &mut Pose, grip: Joint) {
    let wrist = grip.concat(Joint::new(SOCKET, PALM).inverse());
    let mut right = wrist.pos();
    let mut left = add(right, grip.rotate(SUPPORT));
    // Tuck the whole device in, not just the support hand, at full reach.
    let delta = sub(left, p[11].pos());
    let reach = dot(delta, delta).sqrt();
    if reach > 21.75 {
        let tuck = scale(delta, 1. - 21.75 / reach);
        right = sub(right, tuck);
        left = sub(left, tuck);
    }
    p[13] = Joint::new(wrist.q, left);
    p[16] = Joint::new(wrist.q, right);
    bend(p, 11, 11., p[7].rotate([0.2, 1., -0.8]));
    bend(p, 14, 11., p[7].rotate([0.8, -1., -0.55]));
}

/// Seconds, Source pitch in degrees (positive down), signed lean toward +Y.
pub fn animate(keys: V, t: f32, pitch: f32, lean: f32, carry: bool) -> Pose {
    let mut p = gait(keys);
    let aim = pitch.clamp(-89., 89.).to_radians();
    let bank = lean.clamp(-1., 1.);
    let breath = (1.65 * t).sin();
    let sway = (1.03 * t).sin();
    if keys[0] == keys[1] && matches!(keys[0], 0. | 9.) {
        // Shift over the feet without locking the knees or moving the boots.
        p[0].p[1] += 0.46 * sway;
        if keys[0] == 0. {
            p[0].p[0] -= 0.5;
            p[0].p[2] -= 0.2;
        }
    }
    let chest = product(
        turn(X, -0.17 * bank + 0.009 * sway),
        turn(Y, 0.13 * aim - 0.009 * breath),
    );
    for j in &mut p[7..] {
        j.q = product(chest, j.q);
    }
    let look = product(
        turn(Z, 0.1 * bank + 0.022 * sway),
        turn(Y, 0.34 * aim + 0.014 * breath),
    );
    for j in &mut p[9..=10] {
        j.q = product(look, j.q);
    }
    if carry {
        // Bring the support shoulder forward; retain a little gait twist.
        let q = p[7].q;
        let stance = product(turn(Z, -0.52), unit([0., 0., -0.8 * q[2], q[3]]));
        for j in &mut p[7..=8] {
            j.q = product(stance, j.q);
        }
    }
    connect(&mut p);
    if carry {
        let center = scale(add(p[11].pos(), p[14].pos()), 0.5);
        let barrel = turn(Y, 0.34 * aim + 0.009 * breath);
        let palm = add(center, [11.6, -1.8, -2.5 + 0.2 * breath]);
        hold(&mut p, Joint::new(barrel, palm));
    }
    p
}

/// Blend final poses without telescoping the links during large stance changes.
pub fn blend(a: &Pose, b: &Pose, f: f32) -> Pose {
    if f <= 0. {
        return *a;
    }
    if f >= 1. {
        return *b;
    }
    let mut p = mix(a, b, f);
    let target = grip(&p);
    connect(&mut p);
    let held = |p: &Pose| {
        let d = sub(grip(p).transform(SUPPORT), p[13].transform(PALM));
        dot(d, d) < 0.0001
    };
    if held(a) && held(b) {
        hold(&mut p, target);
    }
    p
}

#[cfg(test)]
mod tests;

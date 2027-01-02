// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

pub(super) fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(super) fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(super) fn mul(a: V, k: f32) -> V {
    a.map(|x| x * k)
}
pub(super) fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(super) fn len(a: V) -> f32 {
    dot(a, a).sqrt()
}
pub(super) fn unit(a: V) -> V {
    mul(a, 1. / len(a).max(0.0001))
}
pub(super) fn cap(a: V, k: f32) -> V {
    if len(a) > k { mul(unit(a), k) } else { a }
}
pub(super) fn up(h: f32) -> V {
    [0., 0., h]
}
pub(super) fn flat(a: V) -> V {
    [a[0], a[1], 0.]
}
pub(super) fn look(yaw: f32, pitch: f32) -> V {
    let (s, c) = yaw.to_radians().sin_cos();
    let (p, q) = pitch.to_radians().sin_cos();
    [c * q, s * q, -p]
}
/// How tall the box of a rider is; 32 units wide either way.
pub fn height(r: Rider) -> f32 {
    if r.duck { 45. } else { 62. }
}
/// Where a swing is measured from.
pub fn chest(r: Rider) -> V {
    add(r.pos, up(height(r) - 17.))
}
pub fn reach(w: Weapon) -> f32 {
    match w {
        Weapon::Bat => 58.,
        Weapon::Stick => 96.,
        Weapon::Lance => 160.,
    }
}
/// The shaft `t` ms into a swing (110 to 250), hands and tip: a ball this
/// close to it is hit. `side`: 2 is a backhand.
pub fn shaft(r: Rider, w: Weapon, side: u8, t: u32) -> [V; 2] {
    let phase = (t as f32 - 180.) / 70. * if side == 2 { -1. } else { 1. };
    let pitch = r.pitch.clamp(-58., 58.);
    let lance = w == Weapon::Lance;
    let hand = add(
        chest(r),
        add(
            mul(look(r.yaw, pitch), 14. - 2. * phase * phase),
            mul(look(r.yaw + 90., 0.), phase * 5.),
        ),
    );
    let way = look(
        r.yaw + phase * if lance { 62. } else { 75. },
        pitch - if lance { 0. } else { 11. + 3. * phase * phase },
    );
    [hand, add(hand, mul(way, reach(w) - 14.))]
}
pub const NEAR: f32 = 14.;
/// Half the width of a ball as it meets walls and bodies.
pub const BALL: f32 = 3.6;
/// What lies about is yours once your own box touches this one round it.
pub fn pickup(kind: Kind) -> [V; 2] {
    match kind {
        Kind::Ball | Kind::Fire => [[-16., -16., -BALL], [16., 16., 64. - BALL]],
        _ => [[-32., -32., -4.], [32., 32., 90.]],
    }
}
pub(super) fn centre(r: Rider) -> V {
    add(r.pos, up(height(r) * 0.5))
}
pub(super) fn lerp(a: V, b: V, f: f32) -> V {
    add(a, mul(sub(b, a), f))
}
pub(super) fn clear(world: &impl World, a: V, b: V) -> bool {
    world.trace(a, b, 0.).is_none()
}

pub(super) fn pose(a: Rider, b: Rider, f: f32) -> Rider {
    let yaw = a.yaw + ((b.yaw - a.yaw + 180.).rem_euclid(360.) - 180.) * f;
    Rider {
        pos: lerp(a.pos, b.pos, f),
        vel: lerp(a.vel, b.vel, f),
        yaw,
        pitch: a.pitch + (b.pitch - a.pitch) * f,
        ..if f < 0.5 { a } else { b }
    }
}

// Samples are regular except for the first tick and discontinuities, which
// clear the ring. Never substitute a position from an earlier incarnation.
pub(super) fn sample<T: Copy>(
    h: &VecDeque<(u32, T)>,
    t: u32,
    mix: fn(T, T, f32) -> T,
) -> Option<T> {
    let &(last, v) = h.back()?;
    if t >= last {
        return Some(v);
    }
    let dt = last - t;
    let b = h.len().checked_sub(1 + (dt / STEP_MS) as usize)?;
    if h[b].0 == t {
        return Some(h[b].1);
    }
    let a = b.checked_sub(1)?;
    Some(mix(h[a].1, h[b].1, (t - h[a].0) as f32 / STEP_MS as f32))
}

impl Player {
    pub(super) fn at(&self, t: u32) -> Option<Rider> {
        sample(&self.history, t, pose)
    }
}

// Slab intersection in the moving body's frame, not a distance to its
// end-of-tick centre. Include the start when the projectile is already inside.
pub(super) fn body(a: V, b: V, from: Rider, to: Rider, radius: f32) -> Option<f32> {
    let a = sub(a, from.pos);
    let d = sub(sub(b, to.pos), a);
    let lo = [-16. - radius, -16. - radius, -radius];
    let hi = [16. + radius, 16. + radius, height(to) + radius];
    let (mut enter, mut exit) = (0f32, 1f32);
    for j in 0..3 {
        if d[j].abs() < 0.0001 {
            if a[j] < lo[j] || a[j] > hi[j] {
                return None;
            }
        } else {
            let l = (lo[j] - a[j]) / d[j];
            let h = (hi[j] - a[j]) / d[j];
            enter = enter.max(l.min(h));
            exit = exit.min(l.max(h));
            if enter > exit {
                return None;
            }
        }
    }
    Some(enter)
}

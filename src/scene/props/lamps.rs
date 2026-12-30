// SPDX-License-Identifier: GPL-2.0-or-later
//! Changed 2026-12-29: load-time Rust adaptation of the two GPL-2.0-or-later files
//! in ProtoAus/ftequakers, patch-3040 (6530f74b67fe5587725ff1106e9e60bc7ae30f37):
//!   plugins/hl2/vbsp_model_lamps.h — probe, selection and ambient light
//!   engine/shaders/vulkan/sys/model_lamps.h — unbumped corners and display
//!
//! Next uploads vertex colours, not packed lamps. Evaluate the two stages
//! here on the loading workers, keeping map access and visibility policy in
//! props.rs. In particular, reach applies at the probe, not again per vertex.
use super::{Lamp, V, add, dot, from_fn, rgbexp, scale};

type Cube = [V; 6];
pub(super) const LIMIT: f32 = 3.0e38;

// Interpolate decoded RGBExp samples in the caller's units. An exact match
// wins even if this leaf has several samples at the same point.
pub(super) fn blend(samples: &[[u8; 28]], lo: V, hi: V, point: V) -> Cube {
    let mut sides = [[0.; 3]; 6];
    let mut total = 0.;
    for s in samples {
        let delta = from_fn(|k| point[k] - (lo[k] + f32::from(s[24 + k]) / 255. * (hi[k] - lo[k])));
        let squared = dot(delta, delta);
        if squared < 1e-6 {
            sides = from_fn(|i| rgbexp(&s[4 * i..]));
            total = 1.;
            break;
        }
        let weight = squared.min(1e20).recip();
        total += weight;
        for (i, side) in sides.iter_mut().enumerate() {
            *side = add(*side, scale(rgbexp(&s[4 * i..]), weight));
        }
    }
    if total > 0. {
        for channel in sides.iter_mut().flatten() {
            let v = *channel / total;
            *channel = if v.abs() <= LIMIT { v } else { 0. };
        }
    }
    sides
}

pub(super) fn along(sides: &Cube, n: V) -> V {
    let mut colour = [0.; 3];
    for (axis, x) in n.into_iter().enumerate() {
        let face = 2 * axis + usize::from(x < 0.);
        colour = add(colour, scale(sides[face], x * x));
    }
    colour.map(|x| x.max(0.))
}

pub(super) fn display(x: f32) -> f32 {
    let x = x.max(0.);
    if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    }
}

impl Lamp {
    // Surface emitters are the unit-width, linear cone. No width means
    // unscaled angular distance, not an infinitely sharp inner edge.
    fn angular(&self, toward: V, vertex: bool) -> f32 {
        let Some([inner, outer, power]) = self.cone else {
            return 1.;
        };
        let mut f = -dot(self.dir, toward) - outer;
        if f <= 0. {
            return 0.;
        }
        if inner > outer {
            // The GPU would receive a prepacked reciprocal cone width.
            if vertex {
                f *= (inner - outer).recip();
            } else {
                f /= inner - outer;
            }
        }
        f = f.min(1.);
        if power == 1. {
            f
        } else {
            f.powf(power.max(0.)).min(1.)
        }
    }

    pub(super) fn factor(&self, delta: V, d2: f32) -> f32 {
        if d2 <= 1e-12 || !d2.is_finite() || d2 > LIMIT {
            return 0.;
        }
        let distance = d2.sqrt();
        if self.radius > 0. && distance > self.radius {
            return 0.;
        }
        let [a, b, c] = self.falloff;
        let sum = a + b * distance + c * d2;
        if sum <= 0. {
            return 0.;
        }
        let share = self.angular(delta.map(|x| x / distance), false) / sum;
        if share > 0. && share <= LIMIT {
            share
        } else {
            0.
        }
    }

    // P3040 ModelLight_Reach and ModelLight_Facing, ordinary Lambert.
    // Keep the shader's nested distance polynomial and finite colour bound.
    fn corner(&self, point: V, normal: V) -> V {
        let delta = from_fn(|i| self.pos[i] - point[i]);
        let d = dot(delta, delta).sqrt();
        let [a, b, c] = self.falloff;
        let sum = a + d * (b + d * c);
        if !(d > 0. && d.is_finite() && sum > 0.) {
            return [0.; 3];
        }
        let big = delta.map(f32::abs).into_iter().fold(0., f32::max);
        if big <= 1e-30 {
            return [0.; 3];
        }
        let scaled = delta.map(|x| x / big);
        let len = dot(scaled, scaled).sqrt();
        let toward = scaled.map(|x| x / len);
        let facing = dot(normal, toward).clamp(0., 1.);
        let amount = facing * (sum.max(1e-20).recip() * self.angular(toward, true));
        self.power.map(|v| v.clamp(0., 1e15) * amount)
    }
}

#[derive(Clone, Copy)]
struct Pick<'a> {
    lamp: &'a Lamp,
    toward: V,
    share: f32,
    strength: f32,
}
impl Pick<'_> {
    fn diffuse(&self, cube: &mut Cube) {
        let incident = scale(self.lamp.power, self.share);
        for (axis, x) in self.toward.into_iter().enumerate() {
            if x == 0. {
                continue;
            }
            let face = 2 * axis + usize::from(x < 0.);
            cube[face] = add(cube[face], scale(incident, x.abs()));
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Policy {
    Direct,  // unbumped corners, with excess lamps in the ambient cube
    Fold,    // static model: sample once and fold all lamps into the cube
    Nearest, // map without authored light data: nearest point lamps only
}

/// Four places per model. A new arrival only passes strictly weaker lamps;
/// the extra lamp contributes to the cube once, at its original probe angle.
#[derive(Default)]
pub(super) struct Selection<'a> {
    slots: [Option<Pick<'a>>; 4],
}
impl<'a> Selection<'a> {
    pub(super) fn offer(
        &mut self,
        lamp: &'a Lamp,
        delta: V,
        share: f32,
        cube: &mut Cube,
        policy: Policy,
    ) {
        let strength = if policy == Policy::Nearest {
            share
        } else {
            lamp.power.into_iter().fold(0., f32::max) * share
        };
        if !(strength > 0. && strength <= LIMIT) {
            return;
        }
        let d = dot(delta, delta).sqrt();
        let pick = Pick {
            lamp,
            toward: delta.map(|x| x / d),
            share,
            strength,
        };
        if policy == Policy::Fold {
            pick.diffuse(cube);
            return;
        }
        // Insert after all equally strong predecessors. Swapping down the
        // list one slot at a time would reverse ties after a stronger arrival.
        let at = self
            .slots
            .partition_point(|s| s.is_some_and(|held| held.strength >= strength));
        let spare = if at == self.slots.len() {
            Some(pick)
        } else {
            self.slots[at..].rotate_right(1);
            self.slots[at].replace(pick)
        };
        if policy == Policy::Direct
            && let Some(left) = spare
        {
            left.diffuse(cube);
        }
    }
    pub(super) fn shade(&self, point: V, normal: V, mut colour: V) -> V {
        for pick in self.slots.iter().flatten() {
            colour = add(colour, pick.lamp.corner(point, normal));
        }
        colour
    }
}

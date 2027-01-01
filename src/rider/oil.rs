// SPDX-License-Identifier: GPL-2.0-or-later
//! A single short-lived oil film. Probe once; leave unsupported wedges out
//! at steps. Use vertex colour for the wet meniscus instead of a material,
//! texture lookup or reflection pass.
use super::Fleck;
use crate::{
    play::surf::Hulls,
    scene::{V, Vertex, add, dot, scale},
};

const N: usize = 12;
#[derive(Clone, Copy)]
pub struct Spill {
    source: V,
    centre: V,
    normal: V,
    edge: [V; N],
    beads: [Option<V>; 5],
    landing: f32,
}
impl Spill {
    pub(super) fn on_map(map: &Hulls, source: V, spray: V) -> Option<Self> {
        let (floor, n) = map.visual_contact(source, add(add(source, spray), [0., 0., -110.]))?;
        if n[2] < 0.38 {
            return None;
        }
        let centre = add(floor, scale(n, 0.13));
        let supported = |x, y| {
            let offset = [x, y, -(n[0] * x + n[1] * y) / n[2]];
            let tip = add(centre, offset);
            let Some((hit, up)) =
                map.visual_contact(add(tip, scale(n, 2.)), add(tip, scale(n, -2.)))
            else {
                return None;
            };
            (dot(n, up) >= 0.995 && dot(add(tip, scale(hit, -1.)), n).abs() <= 0.3)
                .then_some(offset)
        };
        let edge = std::array::from_fn(|i| {
            let (s, c) = (i as f32 * std::f32::consts::TAU / N as f32).sin_cos();
            let r = [14., 12., 16., 13., 11., 17., 15., 12., 13., 11., 15., 12.][i];
            supported(r * c, 0.78 * r * s).unwrap_or_default()
        });
        let beads = [(-13., -8.), (-11., -10.), (16., 3.), (13., 9.), (5., -13.)]
            .map(|(x, y)| supported(x, y));
        Some(Self {
            source,
            centre,
            normal: n,
            edge,
            beads,
            landing: ((source[2] - floor[2]).max(0.) / 400.).sqrt(),
        })
    }
    pub fn draw(
        &self,
        age: f32,
        eye: V,
        out: &mut Vec<Vertex>,
        limit: usize,
        mut fleck: impl FnMut(&mut Vec<Vertex>, Fleck),
    ) {
        let dt = age - self.landing;
        let fade = ((2. - age) * 3.).clamp(0., 1.);
        if dt < 0.15 {
            for (i, offset) in self.edge.iter().step_by(2).enumerate() {
                let t = ((age - 0.021 * i as f32) / self.landing.max(0.01)).min(1.);
                if !(0. ..1.).contains(&t) {
                    continue;
                }
                let drop_at = |u: f32| {
                    add(
                        add(scale(self.source, 1. - u * u), scale(self.centre, u * u)),
                        scale(*offset, u * 0.88),
                    )
                };
                fleck(
                    out,
                    Fleck {
                        a: drop_at(t),
                        b: drop_at((t - 0.06).max(0.)),
                        radius: 0.48,
                        rgb: [0.04, 0.045, 0.08],
                        alpha: 0.95,
                    },
                );
                fleck(
                    out,
                    Fleck {
                        a: drop_at(t),
                        b: drop_at(t),
                        radius: 0.54,
                        rgb: [0.65, 0.84, 1.],
                        alpha: 0.8,
                    },
                );
            }
        }
        if dt <= 0. || fade <= 0. {
            return;
        }
        let size = 1. - (-8. * dt).exp();
        // A few landing beads with pinpoint highlights. Use the existing
        // radial fade; keep both quads tangent to the slope.
        let [nx, ny, nz] = self.normal;
        let bead_size = (dt * 14.).min(1.);
        for (offset, r) in self.beads.iter().zip([2.7, 1.2, 1.65, 3.1, 1.9]) {
            let Some(offset) = offset else { continue };
            if out.len() + 12 > limit {
                break;
            }
            for (shift, k, rgb) in [
                (0., 1., [0.013, 0.021, 0.04]),
                (0.23, 0.26, [0.71, 0.87, 0.98]),
            ] {
                let corner = |x, y| {
                    let (a, b) = (
                        (x * k + shift) * r * bead_size,
                        (y * k + shift) * 0.77 * r * bead_size,
                    );
                    Vertex {
                        pos: add(add(self.centre, *offset), [a, b, -(nx * a + ny * b) / nz]),
                        uv: [x, y],
                        light: [fade, 1.],
                        colour: rgb,
                        ..Default::default()
                    }
                };
                let (a, b, c, d) = (
                    corner(-1., -1.),
                    corner(1., -1.),
                    corner(1., 1.),
                    corner(-1., 1.),
                );
                out.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }
        let view = add(eye, scale(self.centre, -1.));
        let view = scale(view, 1. / dot(view, view).max(1.).sqrt());
        let grazing = 1. - dot(view, self.normal).abs().min(1.);
        let ink = [0.024, 0.032, 0.052];
        let v = |offset: V, r, colour: V, alpha: f32| Vertex {
            pos: add(self.centre, scale(offset, size * r)),
            light: [alpha * fade, 1.],
            colour,
            ..Default::default()
        };
        let middle = v([0.; 3], 0., ink, 0.97);
        let rim = |offset: V| {
            // Thin petrol-blue/purple film with a moving, broken white glint.
            let facing = dot(view, offset) / dot(offset, offset).max(1.).sqrt();
            let glint = (1. - (facing + 0.52).abs() * 6.).max(0.).powi(3);
            let sheen = add(
                [0.22 - 0.17 * facing, 0.24 + 0.18 * facing, 0.48],
                scale([0.6, 0.67, 0.65], glint),
            );
            [
                v(offset, 0.74, ink, 0.97),
                v(offset, 0.90, sheen, 0.52 + 0.30 * grazing),
                v(offset, 1., ink, 0.05),
            ]
        };
        let mut a = self.edge[N - 1];
        let mut left = rim(a);
        for b in self.edge {
            let right = rim(b);
            if a != [0.; 3] && b != [0.; 3] && out.len() + 15 <= limit {
                out.extend_from_slice(&[middle, left[0], right[0]]);
                for j in 0..2 {
                    out.extend_from_slice(&[
                        left[j],
                        left[j + 1],
                        right[j + 1],
                        left[j],
                        right[j + 1],
                        right[j],
                    ]);
                }
            }
            left = right;
            a = b;
        }
    }
}

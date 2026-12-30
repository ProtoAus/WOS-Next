// SPDX-License-Identifier: GPL-2.0-or-later
//! Unbaked static models get one lighting sample. A hanging brazier can
//! straddle its own lamp: evaluating inverse square falloff at every vertex
//! turns its rim white although the probe is far from the lamp.
use super::{V, add, dot, from_fn, lamps, scale};

pub(super) struct PropRamp {
    base: V,
    range: V,
    direction: V,
}
impl PropRamp {
    pub(super) fn from_cube(cube: [V; 6]) -> Self {
        let luma = |x| dot(x, [0.299, 0.587, 0.114]);
        let axis = from_fn(|i| luma(cube[2 * i]) - luma(cube[2 * i + 1]));
        let len = dot(axis, axis).sqrt();
        let (unlit, lit, direction) = if len > 1e-9 && len.is_finite() {
            let n = scale(axis, len.recip());
            (
                lamps::along(&cube, scale(n, -1.)),
                lamps::along(&cube, n),
                n,
            )
        } else {
            let mean = scale(cube.into_iter().fold([0.; 3], add), 1. / 6.);
            (mean, mean, [0., 0., 1.])
        };
        // Encode the two endpoints, not their difference. Lift only the base.
        let mut base = unlit.map(|x| lamps::display(x.clamp(0., 1.)));
        let range = from_fn(|i| (lamps::display(lit[i].clamp(0., 1.)) - base[i]).max(0.));
        let lift = (16. / 255. - dot(base, [0.30, 0.59, 0.11])).max(0.);
        base = add(base, [lift; 3]);
        Self {
            base,
            range,
            direction,
        }
    }
    pub(super) fn shade(&self, n: V) -> V {
        let t = (0.5 + 0.5 * dot(n, self.direction)).clamp(0., 1.);
        add(self.base, scale(self.range, t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_are_encoded_before_interpolating_the_signed_axis() {
        let mut cube = [[0.04; 3]; 6];
        cube[3] = [0.64; 3];
        let ramp = PropRamp::from_cube(cube);
        for (normal, expected) in [
            ([0., 1., 0.], 0.22091636),
            ([0., -1., 0.], 0.82097985),
            ([1., 0., 0.], 0.5209481),
        ] {
            for sample in ramp.shade(normal) {
                assert!((sample - expected).abs() < 2e-5);
            }
        }
    }

    #[test]
    fn ambient_minimum_lifts_only_the_base() {
        let mut cube = [[0.; 3]; 6];
        let floor = 16. / 255.;
        let dark = PropRamp::from_cube(cube);
        assert_eq!(dark.shade([1., 0., 0.]), [floor; 3]);
        assert_eq!(dark.shade([0., 0., -1.]), [floor; 3]);
        cube[4] = [1.; 3];
        // Preserve specular headroom until after albedo multiplication.
        let lit = PropRamp::from_cube(cube);
        for sample in lit.shade([0., 0., 1.]) {
            assert!((sample - (1. + floor)).abs() < 2e-5);
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Metal sliding on a ramp. Evaluate a tiny fan analytically in the moving
//! contact frame. No simulation, history, lifetime list or random stream; a
//! cut, a lift-off or losing the rider releases the whole effect immediately.
use super::rig::{
    self,
    contact::{self, Contact, Plane, Scrape},
};
use crate::{
    play::Game,
    scene::{V, add, dot, scale},
};

#[derive(Clone, Copy, Debug)]
pub struct Skid {
    marks: Scrape,
    back: V,
    strength: f32,
    phase: f32,
}

/// One screen-facing soft spot (a == b) or a glowing streak. The lab and
/// world renderers consume identical geometry in their own coordinate frames.
pub struct Fleck {
    pub a: V,
    pub b: V,
    pub radius: f32,
    pub rgb: V,
    pub alpha: f32,
}

pub(super) fn support(game: &Game, (s, c): (f32, f32), carry: bool) -> Option<Contact> {
    let n = game.ramp_normal()?;
    if !(0.12..0.70).contains(&n[2]) {
        return None;
    }
    let normal = [c * n[0] + s * n[1], c * n[1] - s * n[0], n[2]];
    let point = scale(normal, -16. * (n[0].abs() + n[1].abs()));
    Some(Contact {
        feet: [Some(Plane { normal, point }); 2],
        ramp: 1.,
        upright: if game.player.ducked == 0 { 1. } else { 0. },
        carry,
        ..Default::default()
    })
}
impl Skid {
    pub fn new(marks: Scrape, velocity: V, alpha: f32, id: u32) -> Option<Self> {
        let n = marks.normal;
        let along = add(velocity, scale(n, -dot(velocity, n)));
        let speed2 = dot(along, along);
        let steep = (0.12..0.70).contains(&n[2]);
        if !(steep || marks.slide && n[2] >= 0.70)
            || speed2 <= 140. * 140.
            || !speed2.is_finite()
            || alpha <= 0.
        {
            return None;
        }
        let speed = speed2.sqrt();
        Some(Self {
            marks,
            back: scale(along, -1. / speed),
            strength: ((speed - 140.) / 420.).min(1.) * alpha.min(1.),
            phase: (id % 37) as f32 * 0.163,
        })
    }

    pub fn world(
        mut marks: Scrape,
        feet: V,
        (s, c): (f32, f32),
        velocity: V,
        alpha: f32,
        id: u32,
    ) -> Option<Self> {
        let turn = |[x, y, z]: V| [c * x - s * y, s * x + c * y, z];
        let place = |v| add(feet, turn(v));
        marks.normal = turn(marks.normal);
        marks.hand = marks.hand.map(place);
        marks.boot = place(marks.boot);
        marks.second_boot = marks.second_boot.map(place);
        Self::new(marks, velocity, alpha, id)
    }

    /// First person has no visible mesh. Reuse the mover's current plane and
    /// the same rig at the interpolated feet; never cast more rays for FX.
    pub fn local(game: &Game, carry: bool) -> Option<Self> {
        let p = &game.player;
        if game.watching() || p.teleports != game.prev.teleports || dot(p.vel, p.vel) <= 140. * 140.
        {
            return None;
        }
        let (s, c) = p.yaw.to_radians().sin_cos();
        let support = support(game, (s, c), carry)?;
        let mut pose = rig::sample([0.; 3]);
        let marks = contact::apply(&mut pose, &support)?;
        Self::world(marks, game.feet(game.render_alpha), (s, c), p.vel, 0.8, 0)
    }

    pub fn emit(&self, time: f32, mut push: impl FnMut(Fleck)) {
        let n = self.marks.normal;
        let [a, b, c] = self.back;
        let side = [
            b * n[2] - c * n[1],
            c * n[0] - a * n[2],
            a * n[1] - b * n[0],
        ];
        let phase = self.phase + time * 6.5;
        let gain = self.strength;
        let boot = self.marks.boot;
        // Only the boot stirs dust. Two broad, faint puffs instead of smoke.
        for offset in [0., 0.5] {
            let u = (phase * 0.55 + offset).fract();
            let at = add(
                boot,
                add(scale(self.back, 3. + u * 23.), scale(n, 1.2 + u * 5.)),
            );
            push(Fleck {
                a: at,
                b: at,
                radius: 4. + u * 8.,
                rgb: [0.84, 0.76, 0.62],
                alpha: gain * if self.marks.slide { 0.34 } else { 0.18 } * (1. - u),
            });
        }
        // Share the same 16-fleck budget across all three ducked plants.
        let three = self.marks.hand.is_some() && self.marks.second_boot.is_some();
        for (i, mark) in [Some(boot), self.marks.hand, self.marks.second_boot]
            .into_iter()
            .flatten()
            .enumerate()
        {
            let origin = add(mark, scale(n, 0.45));
            let t = phase + i as f32 * 0.37;
            let flash = 1. - (t.fract() - 0.5).abs() * 0.55;
            for (radius, rgb, opacity) in
                [(6.8, [1., 0.31, 0.035], 0.59), (2.1, [1., 1., 0.84], 1.)]
            {
                push(Fleck {
                    a: origin,
                    b: origin,
                    radius: radius * flash,
                    rgb,
                    alpha: gain * opacity,
                });
            }
            // Spread, normal kick and speed. Stagger phases so a contact
            // stays hot even at low FPS. Trails get thinner as they cool.
            for (j, [spread, kick, length]) in [
                [-8., 3., 18.],
                [3., 6., 23.],
                [-2., 10., 15.],
                [8., 2., 13.],
                [-5., 1., 26.],
            ]
            .into_iter()
            .take(if three { [3, 3, 2][i] } else { 5 })
            .enumerate()
            {
                let u = (t * (0.84 + j as f32 * 0.08) + j as f32 * 0.39).fract();
                let velocity = add(scale(self.back, length), scale(side, spread));
                let at = |f: f32| {
                    add(
                        origin,
                        add(scale(velocity, f), scale(n, kick * f * (1. - 0.68 * f))),
                    )
                };
                push(Fleck {
                    a: at((u - 0.23).max(0.)),
                    b: at(u),
                    radius: 0.26 - 0.14 * u,
                    rgb: [1., 0.95 - 0.59 * u, 0.55 * (1. - u)],
                    alpha: gain * (1. - u * u),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Scrape {
        Scrape {
            slide: false,
            boot: [1., 0., 0.],
            second_boot: None,
            hand: Some([2., 3., 4.]),
            normal: [0., -0.8, 0.6],
        }
    }
    #[test]
    fn only_tangential_sliding_on_steep_faces_produces_sparks() {
        let mut p = sample();
        for v in [[0.; 3], [130., 0., 0.], scale(p.normal, 850.)] {
            assert!(Skid::new(p, v, 1., 0).is_none());
        }
        for z in [0., 0.7, 1.] {
            p.normal = [0., (1f32 - z * z).sqrt(), z];
            assert!(Skid::new(p, [750., 0., 0.], 1., 0).is_none());
            // A slide over a floor is the one thing that does there.
            let slides = Scrape { slide: true, ..p };
            assert_eq!(Skid::new(slides, [750., 0., 0.], 1., 0).is_some(), z > 0.);
        }
    }
    #[test]
    fn emitters_track_every_contact_and_have_a_fixed_budget() {
        for (hand, duck) in [(true, false), (false, false), (true, true), (false, true)] {
            let mut p = sample();
            p.second_boot = duck.then_some([3., 1., 2.]);
            if !hand {
                p.hand = None;
            }
            let skid = Skid::world(p, [3., 8., 0.], (1., 0.), [0., 720., 0.], 1., 1).unwrap();
            assert_eq!(skid.marks.boot, [3., 9., 0.]);
            assert_eq!(skid.marks.second_boot, duck.then_some([2., 11., 2.]));
            assert_eq!(skid.marks.hand, hand.then_some([0., 10., 4.]));
            for t in 0..40 {
                let mut n = 0;
                skid.emit(t as f32 / 60., |f| {
                    assert!(f.b[1] <= f.a[1] && f.radius > 0. && (0.0..=1.).contains(&f.alpha));
                    n += 1;
                });
                assert_eq!(n, if hand || duck { 16 } else { 9 });
            }
        }
    }
}

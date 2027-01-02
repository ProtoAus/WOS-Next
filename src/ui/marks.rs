// SPDX-License-Identifier: GPL-2.0-or-later
//! Monochrome menu ink. Reserve the last strip of the existing R8 glyph
//! texture. Each symbol is a single ordinary cached glyph, not a draw list.
use super::{Colour, Ui};
use crate::video::{ATLAS_H, ATLAS_W};

const CELL: u32 = 48;
pub(crate) const HEIGHT: u32 = CELL + 2;
#[derive(Copy, Clone)]
pub(super) enum Mark {
    Wave,
    Radio,
    Map,
    Book,
    Calendar,
    Cup,
    Rider,
    People,
    Close,
    Search,
    Play,
    Clock,
    Left,
    Right,
    Layers,
    Medal,
    // A match (combat.rs).
    Skull,
    Bomb,
    Bat,
    Stick,
    Lance,
    Flame,
    Star,
    Aim,
    Ball,
    Seam,
    // Buttons of a controller (pad.rs).
    Cross,
    Circle,
    Square,
    Triangle,
    PadUp,
    PadDown,
    PadLeft,
    PadRight,
}
/// Distance to a rod from `a` to `b` that is `r` thick at either end.
fn rod([x, y]: [f32; 2], a: [f32; 2], b: [f32; 2], r: [f32; 2]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let p = [x - a[0], y - a[1]];
    let t = ((p[0] * d[0] + p[1] * d[1]) / (d[0] * d[0] + d[1] * d[1])).clamp(0., 1.);
    (p[0] - t * d[0]).hypot(p[1] - t * d[1]) - (r[0] + (r[1] - r[0]) * t)
}
fn star(x: f32, y: f32) -> f32 {
    const K: [f32; 2] = [0.809_017, -0.587_785_25];
    let (r, inner) = (11., 0.45);
    let mut p = [(x - 12.).abs(), 12.8 - y];
    for k in [K, [-K[0], K[1]]] {
        let over = 2. * (k[0] * p[0] + k[1] * p[1]).max(0.);
        p = [p[0] - over * k[0], p[1] - over * k[1]];
    }
    p = [p[0].abs(), p[1] - r];
    let b = [-inner * K[1], inner * K[0] - 1.];
    let h = ((p[0] * b[0] + p[1] * b[1]) / (b[0] * b[0] + b[1] * b[1])).clamp(0., r);
    (p[0] - b[0] * h).hypot(p[1] - b[1] * h) * (p[1] * b[0] - p[0] * b[1]).signum()
}

impl Mark {
    fn origin(self) -> (usize, usize) {
        (
            1 + self as usize * (HEIGHT as usize),
            (ATLAS_H - HEIGHT + 1) as usize,
        )
    }
    fn paths(self) -> &'static [&'static [(u8, u8)]] {
        match self {
            Self::Radio => &[
                &[(5, 5), (2, 9), (2, 15), (5, 19)],
                &[(8, 8), (6, 11), (6, 13), (8, 16)],
                &[(16, 8), (18, 11), (18, 13), (16, 16)],
                &[(19, 5), (22, 9), (22, 15), (19, 19)],
            ],
            Self::Map => &[
                &[
                    (2, 6),
                    (9, 3),
                    (15, 6),
                    (22, 3),
                    (22, 18),
                    (15, 21),
                    (9, 18),
                    (2, 21),
                    (2, 6),
                ],
                &[(9, 3), (9, 18)],
                &[(15, 6), (15, 21)],
            ],
            Self::Book => &[&[
                (12, 6),
                (8, 4),
                (2, 4),
                (2, 19),
                (8, 19),
                (12, 21),
                (16, 19),
                (22, 19),
                (22, 4),
                (16, 4),
                (12, 6),
                (12, 21),
            ]],
            Self::Calendar => &[
                &[
                    (3, 6),
                    (4, 5),
                    (20, 5),
                    (21, 6),
                    (21, 20),
                    (20, 21),
                    (4, 21),
                    (3, 20),
                    (3, 6),
                ],
                &[(8, 3), (8, 7)],
                &[(16, 3), (16, 7)],
                &[(3, 10), (21, 10)],
                &[(9, 15), (11, 17), (15, 13)],
            ],
            // The ribbon. The disc is filled below.
            Self::Medal => &[
                &[(6, 2), (18, 2), (14, 9), (10, 9), (6, 2)],
                &[(12, 2), (12, 9)],
            ],
            Self::Cup => &[
                &[
                    (6, 4),
                    (18, 4),
                    (17, 11),
                    (15, 14),
                    (12, 15),
                    (9, 14),
                    (7, 11),
                    (6, 4),
                ],
                &[(6, 6), (2, 6), (3, 10), (7, 12)],
                &[(18, 6), (22, 6), (21, 10), (17, 12)],
                &[(12, 15), (12, 20)],
                &[(8, 21), (16, 21)],
            ],
            Self::Rider => &[
                &[
                    (3, 9),
                    (5, 5),
                    (12, 3),
                    (19, 5),
                    (21, 9),
                    (20, 17),
                    (16, 20),
                    (8, 20),
                    (4, 17),
                    (3, 9),
                ],
                &[(7, 10), (9, 12), (15, 12), (17, 10)],
            ],
            Self::People => &[
                &[
                    (2, 20),
                    (2, 18),
                    (4, 15),
                    (7, 14),
                    (11, 14),
                    (14, 15),
                    (16, 18),
                    (16, 20),
                ],
                &[(16, 4), (19, 6), (19, 9), (17, 11)],
                &[(18, 14), (21, 16), (22, 19)],
            ],
            Self::Close => &[&[(6, 6), (18, 18)], &[(6, 18), (18, 6)]],
            Self::Search => &[&[(16, 16), (21, 21)]],
            Self::Clock => &[&[(12, 6), (12, 12), (16, 14)]],
            Self::Left => &[&[(15, 5), (8, 12), (15, 19)]],
            Self::Right => &[&[(9, 5), (16, 12), (9, 19)]],
            Self::Aim => &[
                &[(12, 1), (12, 7)],
                &[(12, 17), (12, 23)],
                &[(1, 12), (7, 12)],
                &[(17, 12), (23, 12)],
            ],
            Self::Layers => &[
                &[(2, 8), (12, 3), (22, 8), (12, 13), (2, 8)],
                &[(2, 12), (12, 17), (22, 12)],
                &[(2, 16), (12, 21), (22, 16)],
            ],
            _ => &[],
        }
    }
    /// The filled ones: how far outside them this is.
    fn solid(self, x: f32, y: f32) -> Option<f32> {
        let p = [x, y];
        let disc = |cx: f32, cy: f32, r: f32| (x - cx).hypot(y - cy) - r;
        let ring = |cx, cy, r, w: f32| disc(cx, cy, r).abs() - w;
        Some(match self {
            Self::Skull => {
                let jaw = (x - 12.).abs() - 4.9;
                let jaw = jaw.max((y - 16.5).abs() - 5.3);
                let holes = disc(8.3, 11., 2.6)
                    .min(disc(15.7, 11., 2.6))
                    .min(rod(p, [12., 13.8], [12., 15.2], [0.3, 1.1]))
                    .min(rod(p, [10.4, 18.6], [10.4, 23.], [0.55; 2]))
                    .min(rod(p, [13.6, 18.6], [13.6, 23.], [0.55; 2]));
                disc(12., 10.2, 9.).min(jaw).max(-holes)
            }
            Self::Bomb => {
                let shine = ring(9.5, 14.5, 5., 0.7).max(x + y - 20.5);
                disc(9.8, 14.8, 8.2)
                    .max(-shine)
                    .min(rod(p, [14.6, 9.8], [16.2, 8.2], [2.3; 2]))
                    .min(rod(p, [16.4, 8.], [18.8, 4.6], [0.8; 2]))
                    .min(rod(p, [18.8, 4.6], [22., 3.2], [0.8, 1.5]))
            }
            Self::Bat => rod(p, [2.9, 21.1], [3.1, 20.9], [1.9; 2])
                .min(rod(p, [3., 21.], [11., 13.], [1., 1.25]))
                .min(rod(p, [11., 13.], [16., 8.], [1.25, 2.8]))
                .min(rod(p, [16., 8.], [20.4, 3.6], [2.8, 2.9])),
            Self::Stick => rod(p, [2.4, 21.6], [8.4, 15.6], [1.7; 2]).min(rod(
                p,
                [8., 16.],
                [22., 2.],
                [1., 0.9],
            )),
            Self::Lance => rod(p, [1.8, 22.2], [17., 7.], [1.2, 0.9])
                .min(rod(p, [4.6, 14.6], [9.4, 19.4], [0.9; 2]))
                .min(rod(p, [16.4, 7.6], [22.6, 1.4], [2.6, 0.1])),
            Self::Flame => {
                let body = rod(p, [12., 15.4], [14.4, 1.6], [7.4, 0.2]).min(rod(
                    p,
                    [9.4, 15.8],
                    [6.6, 7.4],
                    [5., 0.2],
                ));
                body.max(-rod(p, [12., 18.2], [13., 10.6], [3.2, 0.2]))
            }
            Self::Star => star(x, y),
            Self::Ball => disc(12., 12., 11.),
            Self::Seam => ring(-2.6, 12., 9.6, 0.85)
                .min(ring(26.6, 12., 9.6, 0.85))
                .max(disc(12., 12., 10.6)),
            Self::Cross => {
                rod(p, [4., 4.], [20., 20.], [1.5; 2]).min(rod(p, [20., 4.], [4., 20.], [1.5; 2]))
            }
            Self::Circle => ring(12., 12., 8.8, 1.5),
            Self::Square => ((x - 12.).abs().max((y - 12.).abs()) - 8.).abs() - 1.5,
            Self::Triangle => rod(p, [12., 3.5], [21.5, 20.], [1.5; 2])
                .min(rod(p, [21.5, 20.], [2.5, 20.], [1.5; 2]))
                .min(rod(p, [2.5, 20.], [12., 3.5], [1.5; 2])),
            Self::PadUp | Self::PadDown | Self::PadLeft | Self::PadRight => {
                let (a, b) = (x - 12., y - 12.);
                let bar = |u: f32, v: f32| (u.abs() - 4.).max(v.abs() - 11.);
                let plus = bar(a, b).min(bar(b, a));
                // The arm that is meant is solid, the others only an outline.
                let arm = match self {
                    Self::PadUp => bar(a, b).max(b + 3.),
                    Self::PadDown => bar(a, b).max(3. - b),
                    Self::PadLeft => bar(b, a).max(a + 3.),
                    _ => bar(b, a).max(3. - a),
                };
                arm.min((plus + 0.9).abs() - 0.9)
            }
            _ => return None,
        })
    }
    fn alpha(self, x: f32, y: f32) -> u8 {
        if let Some(d) = self.solid(x, y) {
            return (255. * (0.5 - 2. * d).clamp(0., 1.)) as u8;
        }
        let ring = |cx: f32, cy: f32, r: f32| ((x - cx).hypot(y - cy) - r).abs();
        let mut d = match self {
            Self::Radio => ring(12., 12., 1.),
            Self::Search => ring(10.5, 10.5, 7.),
            Self::Clock => ring(12., 12., 9.5),
            Self::Aim => ring(12., 12., 7.).min(ring(12., 12., 0.4)),
            Self::People => ring(9., 7.5, 4.),
            // A solid disc with a darker rim inside, so that it reads at 14 px.
            Self::Medal => {
                let r = (x - 12.).hypot(y - 16.);
                (r - 5.6).max(0.45 - (r - 3.6).abs()).max(0.)
            }
            Self::Play => {
                return (255.
                    * (0.25 + ((x - 5.).min((20. - x) * 0.58 - (y - 12.).abs())) * 2.)
                        .clamp(0., 1.)) as u8;
            }
            // Two rising swells from the original HTML masthead. Evaluate
            // only at atlas creation, with a half-texel coverage fringe.
            Self::Wave => {
                let swell = |u: f32| {
                    let t = u.clamp(0., 1.);
                    t * t * (3. - 2. * t)
                };
                let a = 20. - 16. * swell((x + 2.) / 24.);
                let b = 21. - 17. * swell((x - 3.) / 20.);
                let c = 21. - 14. * swell((x - 8.) / 17.);
                let d = 21. - 14. * swell((x - 13.) / 12.);
                return (255.
                    * (0.5 + 1.65 * (y - a).min(b - y).max((y - c).min(d - y))).clamp(0., 1.))
                    as u8;
            }
            _ => 24.,
        };
        for line in self.paths() {
            for p in line.windows(2) {
                let (u, v) = (p[0].0 as f32, p[0].1 as f32);
                let (dx, dy) = (p[1].0 as f32 - u, p[1].1 as f32 - v);
                let t = (((x - u) * dx + (y - v) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
                let (a, b) = (x - u - t * dx, y - v - t * dy);
                d = d.min((a * a + b * b).sqrt());
            }
        }
        (255. * ((1.35 - d) * 2.).clamp(0., 1.)) as u8
    }
}

pub(super) const TABS: [Mark; 7] = [
    Mark::Radio,
    Mark::Map,
    Mark::Book,
    Mark::Calendar,
    Mark::Cup,
    Mark::Rider,
    Mark::People,
];
const OTHER: [Mark; 9] = [
    Mark::Wave,
    Mark::Close,
    Mark::Search,
    Mark::Play,
    Mark::Clock,
    Mark::Left,
    Mark::Right,
    Mark::Layers,
    Mark::Medal,
];
const MATCH: [Mark; 10] = [
    Mark::Skull,
    Mark::Bomb,
    Mark::Bat,
    Mark::Stick,
    Mark::Lance,
    Mark::Flame,
    Mark::Star,
    Mark::Aim,
    Mark::Ball,
    Mark::Seam,
];
const PAD: [Mark; 8] = [
    Mark::Cross,
    Mark::Circle,
    Mark::Square,
    Mark::Triangle,
    Mark::PadUp,
    Mark::PadDown,
    Mark::PadLeft,
    Mark::PadRight,
];
const _: () = assert!(
    (TABS.len() + OTHER.len() + MATCH.len() + PAD.len()) * HEIGHT as usize <= ATLAS_W as usize
);

pub(crate) fn install(bitmap: &mut [u8]) {
    for m in TABS.into_iter().chain(OTHER).chain(MATCH).chain(PAD) {
        let (x, y) = m.origin();
        for j in 0..CELL as usize {
            let start = (y + j) * ATLAS_W as usize + x;
            for (i, p) in bitmap[start..start + CELL as usize].iter_mut().enumerate() {
                *p = m.alpha(i as f32 * 0.5 + 0.25, j as f32 * 0.5 + 0.25);
            }
        }
    }
}
impl Ui {
    pub(super) fn mark(&mut self, m: Mark, [x, y]: [f32; 2], size: f32, col: Colour) {
        let (u, v) = m.origin();
        let (w, h) = (ATLAS_W as f32, ATLAS_H as f32);
        let size = size.round();
        self.quad(
            [
                (x - size * 0.5).round(),
                (y - size * 0.5).round(),
                size,
                size,
            ],
            [u as f32 / w, v as f32 / h, CELL as f32 / w, CELL as f32 / h],
            col,
            [0.; 4],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icons_use_only_the_reserved_strip_and_keep_a_gutter() {
        let border = (ATLAS_H - HEIGHT) as usize * ATLAS_W as usize;
        let mut bitmap = vec![0; (ATLAS_W * ATLAS_H) as usize];
        bitmap[..border].fill(47);
        install(&mut bitmap);
        assert!(bitmap[..border].iter().all(|&a| a == 47));
        for m in TABS.into_iter().chain(OTHER).chain(MATCH).chain(PAD) {
            let (x, y) = m.origin();
            let mut lit = 0;
            for j in 0..CELL as usize {
                let start = (j + y) * ATLAS_W as usize + x;
                assert_eq!(bitmap[start - 1], 0);
                assert_eq!(bitmap[start + CELL as usize], 0);
                lit += bitmap[start..start + CELL as usize]
                    .iter()
                    .filter(|&&a| a > 120)
                    .count();
            }
            assert!(lit > 70);
        }
    }
}

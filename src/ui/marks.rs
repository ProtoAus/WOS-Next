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
            Self::Layers => &[
                &[(2, 8), (12, 3), (22, 8), (12, 13), (2, 8)],
                &[(2, 12), (12, 17), (22, 12)],
                &[(2, 16), (12, 21), (22, 16)],
            ],
            _ => &[],
        }
    }
    fn alpha(self, x: f32, y: f32) -> u8 {
        let ring = |cx: f32, cy: f32, r: f32| ((x - cx).hypot(y - cy) - r).abs();
        let mut d = match self {
            Self::Radio => ring(12., 12., 1.),
            Self::Search => ring(10.5, 10.5, 7.),
            Self::Clock => ring(12., 12., 9.5),
            Self::People => ring(9., 7.5, 4.),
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
const OTHER: [Mark; 8] = [
    Mark::Wave,
    Mark::Close,
    Mark::Search,
    Mark::Play,
    Mark::Clock,
    Mark::Left,
    Mark::Right,
    Mark::Layers,
];
const _: () = assert!((TABS.len() + OTHER.len()) * HEIGHT as usize <= ATLAS_W as usize);

pub(crate) fn install(bitmap: &mut [u8]) {
    for m in TABS.into_iter().chain(OTHER) {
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
        for m in TABS.into_iter().chain(OTHER) {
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

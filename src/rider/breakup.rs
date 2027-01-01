// SPDX-License-Identifier: GPL-2.0-or-later
//! A single impact opens up to three mechanical mounts. Keep both ends of
//! each wire in bone space, so it stretches *between* the moving pieces.
use super::{rig::Pose, skid::Fleck};
use crate::scene::{V, add, dot, scale};

#[derive(Clone, Copy, Default)]
pub(super) struct Breaks([Option<Mount>; 3]);
#[derive(Clone, Copy)]
struct Mount {
    socket: usize,
    part: usize,
    anchor: V,
}
impl Breaks {
    pub(super) fn impact(pose: &Pose, loss: f32, left: bool) -> Self {
        let mount = |socket: usize, part: usize| Mount {
            socket,
            part,
            anchor: pose[socket].inverse().transform(pose[part].pos()),
        };
        // A glancing stop keeps every joint. A hard hit sheds the leading
        // arm, then the opposite leg; only the biggest hits lose the helmet.
        Self([
            (loss >= 640.).then(|| mount(7, if left { 11 } else { 14 })),
            (loss >= 1050.).then(|| mount(0, if left { 4 } else { 1 })),
            (loss >= 1650.).then(|| mount(7, 9)),
        ])
    }
    pub(super) fn mask(self) -> u32 {
        self.0
            .into_iter()
            .flatten()
            .fold(0, |n, m| n | (1 << m.part))
    }
    pub(super) fn flash(self, pose: &Pose, age: f32, world: impl Fn(V) -> V) -> Option<Flash> {
        if self.0[0].is_none() || !(0.04..0.31).contains(&age) {
            return None;
        }
        Some(Flash {
            age,
            gaps: self.0.map(|m| {
                m.map(|m| {
                    [
                        world(pose[m.socket].transform(m.anchor)),
                        world(pose[m.part].pos()),
                    ]
                })
            }),
        })
    }
}

#[derive(Clone, Copy)]
pub struct Flash {
    age: f32,
    gaps: [Option<[V; 2]>; 3],
}
impl Flash {
    pub fn emit(&self, mut push: impl FnMut(Fleck)) {
        // Three strikes, timed with audio.c. Change the kinks at 60 Hz,
        // rather than at the display rate. A paused lab frame is stable.
        let Some((i, t)) = [0.05, 0.145, 0.245]
            .into_iter()
            .enumerate()
            .map(|(i, t)| (i, self.age - t))
            .find(|(_, dt)| (0. ..0.052).contains(dt))
        else {
            return;
        };
        let strength = [1., 0.62, 0.87][i] * (1. - t * 11.);
        let mut seed = 0x64b3_1f21u32 ^ (self.age * 60.) as u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as f32 / 32768. - 1.
        };
        for &[a, b] in self.gaps.iter().flatten() {
            let delta = add(b, scale(a, -1.));
            let len = dot(delta, delta).sqrt();
            if !(1. ..78.).contains(&len) {
                continue;
            }
            let mut last = a;
            let halo = [0.11, 0.46, 1.];
            let white = [0.85, 1., 1.];
            for p in [a, b] {
                push(Fleck {
                    a: p,
                    b: p,
                    radius: 3.8,
                    rgb: halo,
                    alpha: strength * 0.8,
                });
                push(Fleck {
                    a: p,
                    b: p,
                    radius: 1.55,
                    rgb: white,
                    alpha: strength,
                });
            }
            for j in 1..=5 {
                let point = if j == 5 {
                    b
                } else {
                    add(
                        add(a, scale(delta, j as f32 * 0.2)),
                        scale([noise(), noise(), noise()], (len * 0.17).min(3.5)),
                    )
                };
                for (radius, rgb, alpha) in [(0.75, halo, 0.5), (0.16, white, 1.)] {
                    push(Fleck {
                        a: last,
                        b: point,
                        radius,
                        rgb,
                        alpha: strength * alpha,
                    });
                }
                if j == 2 {
                    let fork = add(
                        point,
                        scale([noise(), noise(), noise()], len.min(15.) * 0.38),
                    );
                    push(Fleck {
                        a: point,
                        b: fork,
                        radius: 0.13,
                        rgb: [0.52, 0.86, 1.],
                        alpha: strength * 0.88,
                    });
                }
                last = point;
            }
        }
    }
}

#[test]
fn wires_follow_both_sockets_and_flicker_three_times() {
    let mut pose = super::rig::sample([0.; 3]);
    assert_eq!(Breaks::impact(&pose, 600., true).mask(), 0);
    let parts = Breaks::impact(&pose, 1200., true);
    assert_eq!(parts.mask(), (1 << 11) | (1 << 4));
    let start = pose[11].pos();
    pose[7].p[0] += 2.;
    pose[11].p[1] += 16.;
    let mut flashes = 0;
    let mut lit = false;
    for tick in 0..400 {
        let mut count = 0;
        if let Some(flash) = parts.flash(&pose, tick as f32 / 1000., |p| p) {
            let [a, b] = flash.gaps[0].unwrap();
            assert!((a[0] - start[0] - 2.).abs() < 0.001);
            assert_eq!(b, pose[11].pos());
            flash.emit(|_| count += 1);
        }
        if count > 0 && !lit {
            flashes += 1;
        }
        lit = count > 0;
        assert!(count <= 45);
    }
    assert_eq!(flashes, 3);
}

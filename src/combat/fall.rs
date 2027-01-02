// SPDX-License-Identifier: GPL-2.0-or-later
//! Knocked-out bodies. Solve one short flight per knockout from the launch the
//! server sent, then only sample it: live play, spectators and replays see the
//! same fall, and no solver runs per frame. Never part of a verdict.
use super::*;
use std::f32::consts::{FRAC_PI_2, TAU};

const STEP: f32 = 1. / 60.;
const STEPS: usize = 180;
/// Hips above the feet, the pivot of the tumble.
pub(crate) const HIPS: f32 = 34.;

/// One body at one moment, in world space.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Body {
    pub id: u32,
    pub hips: V,
    /// Where it ends up, for a camera that has to choose a side.
    pub rest: V,
    pub yaw: f32,
    pub axis: V,
    pub angle: f32,
    pub ground: V,
    /// 0 in the air, 1 once it lies still.
    pub landed: f32,
    pub age: f32,
    pub fade: f32,
    pub bat: Option<(V, V)>,
}

/// Sweep a small cube: how far it gets, 0 to 1, and the normal it meets.
pub(super) trait Sweep: Fn(V, V, f32) -> Option<(f32, V)> {}
impl<F: Fn(V, V, f32) -> Option<(f32, V)>> Sweep for F {}

struct Path {
    at: Vec<V>,
    land: Option<(f32, V)>,
}
impl Path {
    fn solve(sweep: &impl Sweep, mut p: V, mut v: V, radius: f32) -> Self {
        let mut at = Vec::with_capacity(STEPS + 1);
        at.push(p);
        let mut land = None;
        for n in 1..=STEPS {
            v[2] -= 800. * STEP;
            let end = add(p, scale(v, STEP));
            let Some((part, normal)) = sweep(p, end, radius) else {
                p = end;
                at.push(p);
                continue;
            };
            if dot(normal, normal) < 0.5 {
                // Started inside something. Stay where the hit was.
                land.get_or_insert((n as f32 * STEP, [0., 0., 1.]));
                break;
            }
            p = add(add(p, scale(sub(end, p), part)), scale(normal, 0.05));
            let into = dot(v, normal).min(0.);
            let hard = into < -160.;
            v = add(v, scale(normal, -into * if hard { 1.32 } else { 1. }));
            v = scale(v, if hard { 0.78 } else { 0.94 });
            at.push(p);
            if normal[2] > 0.7 {
                land.get_or_insert((n as f32 * STEP, normal));
                if length(v) < 24. {
                    break;
                }
            }
        }
        Self { at, land }
    }
    fn sample(&self, t: f32) -> V {
        let t = (t.max(0.) / STEP).min((self.at.len() - 1) as f32);
        let i = t as usize;
        let a = self.at[i];
        let b = self.at[(i + 1).min(self.at.len() - 1)];
        add(a, scale(sub(b, a), t.fract()))
    }
}

pub(super) struct Fall {
    pub id: u32,
    pub ko_ms: u32,
    yaw: f32,
    axis: V,
    turn: f32,
    body: Path,
    bat: Option<Path>,
}
impl Fall {
    pub fn new(sweep: &impl Sweep, r: Rider, bat: bool) -> Self {
        let hips = add(r.pos, [0., 0., if r.duck { 22. } else { HIPS }]);
        let body = Path::solve(sweep, hips, r.launch, 8.);
        let [x, y, _] = r.launch;
        let flat = x.hypot(y).max(0.001);
        // Over the top towards where it flies; land flat, never on the feet.
        let axis = [-y / flat, x / flat, 0.];
        let turn = body.land.map_or(6.8, |(t, _)| {
            (FRAC_PI_2 + TAU * (t * 0.9).round().min(3.)) / t.max(0.2)
        });
        let bat = bat.then(|| {
            let side = scale(axis, if r.id % 2 == 0 { 130. } else { -130. });
            let v = add(add(scale(r.launch, 0.75), side), [0., 0., 110.]);
            Path::solve(sweep, add(hips, [0., 0., 8.]), v, 3.)
        });
        Self {
            id: r.id,
            ko_ms: r.ko_ms,
            yaw: r.yaw,
            axis,
            turn,
            body,
            bat,
        }
    }
    pub fn at(&self, now: u32) -> Body {
        let age = now.saturating_sub(self.ko_ms) as f32 * 0.001;
        let (land, ground) = self.body.land.unwrap_or((f32::INFINITY, [0., 0., 1.]));
        let rest = (age - land).max(0.);
        let rock = if rest > 0. {
            0.2 * (-6. * rest).exp() * (rest * 17.).sin()
        } else {
            0.
        };
        Body {
            id: self.id,
            hips: self.body.sample(age),
            rest: self.body.sample(3.),
            yaw: self.yaw,
            axis: self.axis,
            angle: self.turn * age.min(land) + rock,
            ground,
            landed: (rest / 0.22).min(1.),
            age,
            fade: ((7. - age) * 2.).clamp(0., 1.),
            bat: self.bat.as_ref().map(|path| {
                let (land, _) = path.land.unwrap_or((age, [0.; 3]));
                let (s, c) = (age.min(land) * 15. + self.yaw).sin_cos();
                let lift = (1. - (age - land).max(0.) * 5.).clamp(0., 1.);
                let flat = [c, s * 0.6 + 0.8 * (1. - lift), s * 0.8 * lift];
                (path.sample(age), scale(flat, 1. / length(flat)))
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launch_matches_the_old_arc_and_never_depends_on_the_frame_rate() {
        let r = Rider {
            id: 4,
            pos: [100., 0., 0.],
            launch: [0., 280., 430.],
            ko_ms: 500,
            ..Default::default()
        };
        let fall = Fall::new(&|_, _, _| None, r, true);
        let top = fall.at(500 + 537);
        // 430^2 / (2 * 800) = 115 units over the hips, 150 along.
        assert!((top.hips[2] - HIPS - 115.).abs() < 5., "{top:?}");
        assert!((top.hips[1] - 150.).abs() < 1. && top.hips[0] == 100.);
        assert_eq!(top.landed, 0.);
        assert_eq!(fall.at(500).hips, [100., 0., HIPS]);
        // Tips the head along the launch, not back towards the hitter.
        assert_eq!(fall.axis, [-1., 0., 0.]);
        let end = fall.at(60_000);
        assert!(end.fade == 0. && end.hips.into_iter().all(f32::is_finite));
        let (_, axis) = end.bat.unwrap();
        assert!((length(axis) - 1.).abs() < 0.001);
    }
    #[test]
    fn lands_flat_on_the_floor_and_stays_there() {
        // A floor at 0 and a wall across the way at y = 220.
        let sweep = |a: V, b: V, r: f32| {
            let part = |from: f32, to: f32| (from - r) / (from - to);
            if b[2] < r && b[2] < a[2] {
                Some((part(a[2], b[2]).clamp(0., 1.), [0., 0., 1.]))
            } else if b[1] > 220. - r && b[1] > a[1] {
                Some((
                    ((220. - r - a[1]) / (b[1] - a[1])).clamp(0., 1.),
                    [0., -1., 0.],
                ))
            } else {
                None
            }
        };
        let r = Rider {
            id: 4,
            launch: [0., 280., 430.],
            ko_ms: 1,
            ..Default::default()
        };
        let fall = Fall::new(&sweep, r, true);
        for age in (0..7000).step_by(7) {
            let b = fall.at(1 + age);
            assert!(b.hips[2] > 7.9 && b.hips[1] < 212.1, "{b:?}");
        }
        let end = fall.at(4000);
        assert_eq!(end.landed, 1.);
        assert!(length(sub(end.hips, end.rest)) < 0.001 && end.hips[2] < 9.);
        // On its back or front: a quarter turn and whole ones.
        assert!((end.angle.cos()).abs() < 0.001 && end.angle.sin() > 0.99);
    }
}

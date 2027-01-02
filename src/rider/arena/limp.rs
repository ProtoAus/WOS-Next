// SPDX-License-Identifier: GPL-2.0-or-later
//! A body that was struck. The solver starts with the torso driven away from
//! the spot the bat met and the limbs still behind, and every step is kept:
//! live play, spectators and replays all see the same fall. Never part of a
//! verdict. Without the solver combat/fall.rs turns the body as one piece.
use super::{super::rig, *};
#[cfg(feature = "box3d")]
use crate::rider::doll::{Doll, PARTS};

/// Joints in the axes of the map, from the hips.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub(super) pose: rig::Pose,
    pub hips: V,
}
impl Shape {
    /// From joints that are in the map.
    pub(super) fn new(mut pose: rig::Pose) -> Self {
        let hips = pose[0].pos();
        shift(&mut pose, scale(hips, -1.));
        Self { pose, hips }
    }
    #[cfg(test)]
    pub(crate) fn lowest(&self) -> f32 {
        let low = self.pose.iter().map(|j| j.p[2]).fold(f32::MAX, f32::min);
        self.hips[2] + low
    }
}
pub(super) fn shift(pose: &mut rig::Pose, by: V) {
    for j in pose {
        for (x, d) in j.p.iter_mut().zip(by) {
            *x += d;
        }
    }
}
/// A pose around its feet, put into the map.
pub(super) fn placed(pose: &rig::Pose, feet: V, yaw: f32) -> rig::Pose {
    let (s, c) = (0.5 * yaw).sin_cos();
    let root = rig::Joint::new([0., 0., s, c], feet);
    pose.map(|j| root.concat(j))
}

/// Everything a strike needs to know, in the map.
#[derive(Clone, Copy, Debug)]
pub struct Strike {
    pub feet: V,
    pub yaw: f32,
    pub pitch: f32,
    pub duck: bool,
    pub before: V,
    pub after: V,
    pub spot: V,
}

#[derive(Default)]
pub struct Limp {
    frames: Vec<rig::Pose>,
    #[cfg(feature = "box3d")]
    doll: Option<Doll>,
}
impl Limp {
    /// Five seconds; most bodies lie still long before.
    #[cfg(feature = "box3d")]
    const MOST: usize = 300;
    const RATE: f32 = 60.;

    #[cfg(feature = "box3d")]
    pub fn struck(s: &Strike, mut mesh: Vec<[V; 3]>) -> Self {
        let keys = if s.duck {
            [9., 9., 0.]
        } else {
            [7., 34., 0.35]
        };
        let pose = rig::animate(keys, 0., s.pitch, 0., false);
        let pose = placed(&pose, s.feet, s.yaw.to_radians());
        let doll = Doll::struck(&pose, &motion(&pose, s), &mut mesh);
        Self {
            frames: if doll.is_some() { vec![pose] } else { vec![] },
            doll,
        }
    }
    #[cfg(not(feature = "box3d"))]
    pub fn struck(_: &Strike, _: Vec<[V; 3]>) -> Self {
        Self::default()
    }
    #[cfg(feature = "box3d")]
    fn solve(&mut self, frames: usize) {
        while let Some(doll) = &mut self.doll
            && self.frames.len() < frames
        {
            self.frames.push(doll.step());
            if !doll.awake() || self.frames.len() >= Self::MOST {
                self.doll = None;
            }
        }
    }
    /// Only one body at a time can be solved: the rest of this one, at once.
    pub fn finish(&mut self) {
        #[cfg(feature = "box3d")]
        self.solve(Self::MOST);
    }
    /// None if there is no solver. A few steps ahead each picture, so that a
    /// slow one never has many to catch up with.
    pub fn at(&mut self, age: f32) -> Option<Shape> {
        let clock = age.max(0.) * Self::RATE;
        let i = clock as usize;
        #[cfg(feature = "box3d")]
        self.solve((i + 2).max(self.frames.len() + 2));
        let last = self.frames.len().checked_sub(1)?;
        let (a, b) = (&self.frames[i.min(last)], &self.frames[(i + 1).min(last)]);
        Some(Shape::new(rig::mix(a, b, clock.fract())))
    }
}

/// Velocity and spin of each part just after the strike. The torso takes the
/// push, most of all where it was struck; arms, shins and forearms are still
/// where they were and get pulled along.
#[cfg(feature = "box3d")]
fn motion(pose: &rig::Pose, s: &Strike) -> [[f32; 6]; PARTS.len()] {
    const TORSO: usize = 5;
    const TRAIL: f32 = 0.45;
    const FIRST: f32 = 0.4;
    const SPIN: f32 = 9.5;
    let at = PARTS.map(|(bone, _, up)| pose[bone].transform([0., 0., up]));
    let mass = |parts: std::ops::Range<usize>| PARTS[parts].iter().map(|p| p.1).sum::<f32>();
    let (all, torso) = (mass(0..PARTS.len()), mass(0..TORSO));
    let mut middle = [0.; 3];
    for (p, part) in at.iter().zip(PARTS) {
        middle = along(middle, *p, part.1 / all);
    }
    let push = sub(s.after, s.before);
    let lever = sub(s.spot, middle);
    let cross = |a: V, b: V| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    // A body some forty units across.
    let spin = scale(cross(lever, push), 1. / 420.);
    let spin = scale(spin, (SPIN / dot(spin, spin).sqrt().max(0.001)).min(1.));
    let near = (0..TORSO)
        .min_by(|&a, &b| {
            let far = |i: usize| dot(sub(at[i], s.spot), sub(at[i], s.spot));
            far(a).total_cmp(&far(b))
        })
        .unwrap();
    // The same momentum altogether, whoever has how much of it.
    let share = (all - (all - torso) * TRAIL) / torso;
    let own = PARTS[near].1;
    std::array::from_fn(|i| {
        if i >= TORSO {
            let v = along(s.before, push, TRAIL);
            return [v[0], v[1], v[2], 0., 0., 0.];
        }
        let k = if i == near {
            share + FIRST
        } else {
            share - FIRST * own / (torso - own)
        };
        let v = add(along(s.before, push, k), cross(spin, sub(at[i], middle)));
        [v[0], v[1], v[2], spin[0], spin[1], spin[2]]
    })
}

#[cfg(all(test, feature = "box3d"))]
mod tests {
    use super::*;
    fn floor() -> Vec<[V; 3]> {
        let p = |x: f32, y: f32| [x * 3000., y * 3000., 0.];
        vec![
            [p(-1., -1.), p(1., -1.), p(1., 1.)],
            [p(-1., -1.), p(1., 1.), p(-1., 1.)],
        ]
    }
    fn strike(high: f32) -> Strike {
        Strike {
            feet: [0., 0., 0.5],
            yaw: 180.,
            pitch: 0.,
            duck: false,
            before: [0.; 3],
            after: [320., 220., 330.],
            spot: [-10., 0., high],
        }
    }
    #[test]
    fn the_whole_body_gets_the_push_and_the_spot_decides_the_turn() {
        let pose = placed(&rig::sample([0.; 3]), [0.; 3], 0.);
        for high in [14., 50.] {
            let s = strike(high);
            let m = motion(&pose, &s);
            let all: f32 = PARTS.iter().map(|p| p.1).sum();
            let sum = |k: usize| m.iter().zip(PARTS).map(|(v, p)| v[k] * p.1).sum::<f32>() / all;
            for k in 0..3 {
                assert!((sum(k) - s.after[k]).abs() < 30., "{k}: {}", sum(k));
            }
            // Low takes the legs from under it, high throws the head back.
            assert!(
                if high > 40. {
                    m[0][4] > 1.
                } else {
                    m[0][4] < -1.
                },
                "{m:?}"
            );
        }
    }
    #[test]
    fn a_struck_body_flies_bends_and_comes_to_rest_on_the_floor() {
        let _lock = crate::rider::SOLVER_TEST
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut limp = Limp::struck(&strike(50.), floor());
        let start = limp.at(0.).unwrap();
        let peak = limp.at(0.4).unwrap();
        assert!(peak.hips[2] > start.hips[2] + 40. && peak.hips[0] > 90. && peak.hips[1] > 50.);
        // Not one stiff piece: the joints have moved against each other.
        let bent = |s: &Shape| {
            let (a, b) = (s.pose[3].pos(), s.pose[13].pos());
            dot(sub(a, b), sub(a, b)).sqrt()
        };
        assert!((bent(&peak) - bent(&start)).abs() > 1.);
        limp.finish();
        let end = limp.at(9.).unwrap();
        assert!(end.hips[2] < 16. && end.lowest() > -6., "{:?}", end.hips);
        // The same moment twice is the same picture.
        assert_eq!(limp.at(0.4).unwrap().hips, peak.hips);
        // At surfing speed it does not fall through the floor.
        let fast = Strike {
            before: [2400., 0., -900.],
            after: [2700., 200., -100.],
            ..strike(40.)
        };
        let mut limp = Limp::struck(&fast, floor());
        for i in 0..240 {
            let s = limp.at(i as f32 / 60.).unwrap();
            let out = s.hips[0].abs() > 2900.;
            assert!(out || s.hips[2] > 0., "{i}: {:?}", s.hips);
        }
    }
    #[test]
    #[ignore = "release-only cost of one knockout, run in isolation"]
    fn cost() {
        let _lock = crate::rider::SOLVER_TEST
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let t = std::time::Instant::now();
        let mut limp = Limp::struck(&strike(50.), floor());
        let begun = t.elapsed();
        limp.finish();
        eprintln!(
            "start {begun:?}, all {} steps {:?}",
            limp.frames.len(),
            t.elapsed()
        );
    }
}

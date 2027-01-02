// SPDX-License-Identifier: GPL-2.0-or-later
//! What a picture of a match needs to remember from the last one: the plants
//! of the feet, the hand on the ramp, the weight of the bat. Presentation
//! only, on the time of the snapshot shown; a cut or a replay starts afresh.
use super::*;
use crate::{play::surf::Hulls, rider::terrain};

/// The barrel trails the hands: a damped spring on a point 30 units up the
/// shaft, moved by changes of speed and by turning. Body axes.
#[derive(Default)]
pub(super) struct Sway {
    lag: V,
    rate: V,
    /// A smoothed velocity; none before the first picture.
    pace: Option<V>,
    facing: [f32; 2],
}
impl Sway {
    const ARM: f32 = 30.;
    fn step(&mut self, dt: f32, r: &Rider, axis: V, stiff: f32, damp: f32) {
        let facing = [r.yaw, r.pitch];
        let Some(pace) = self.pace else {
            self.pace = Some(r.vel);
            self.facing = facing;
            return;
        };
        if dt <= 0. {
            return;
        }
        let turned: [f32; 2] = std::array::from_fn(|i| {
            let d = (facing[i] - self.facing[i] + 180.).rem_euclid(360.) - 180.;
            d.to_radians().clamp(-0.5, 0.5)
        });
        self.facing = facing;
        // A point that stays where it is, seen from a body that turns.
        let [x, y, z] = scale(axis, Self::ARM);
        let [yaw_by, pitch_by] = turned;
        self.lag = add(
            self.lag,
            [y * yaw_by - z * pitch_by, -x * yaw_by, x * pitch_by],
        );
        let (s, c) = r.yaw.to_radians().sin_cos();
        let d = scale(sub(r.vel, pace), 1. / 0.05);
        let size = dot(d, d).sqrt();
        let push = scale(d, (4000. / size.max(1.)).min(1.));
        let push = [
            push[0] * c + push[1] * s,
            push[1] * c - push[0] * s,
            push[2],
        ];
        self.pace = Some(along(pace, sub(r.vel, pace), 1. - (-dt / 0.05).exp()));
        let steps = (dt / 0.008).ceil().max(1.);
        let h = dt / steps;
        for _ in 0..steps as u32 {
            let pull = add(scale(self.lag, -stiff), scale(self.rate, -damp));
            self.rate = along(self.rate, sub(pull, push), h);
            self.lag = along(self.lag, self.rate, h);
        }
    }
    /// Share of the shaft's own direction to add to it. Never past `limit`.
    fn shown(&self, limit: f32) -> V {
        let v = scale(self.lag, 1. / Self::ARM);
        let size = dot(v, v).sqrt();
        scale(v, limit * (size / limit).tanh() / size.max(1e-4))
    }
}

#[derive(Default)]
pub(super) struct Member {
    seen: Option<f32>,
    /// Nothing to ease from: first seen in this picture.
    pub fresh: bool,
    posed: f32,
    motion: playback::Motion,
    terrain: terrain::Tracker,
    legs: rig::Pose,
    pub scrape: Option<rig::contact::Scrape>,
    sway: Sway,
    /// 1: the left hand is off the bat, for a ball.
    pub ball: f32,
    /// 1: sat on the floor, dizzy.
    pub seat: f32,
    /// Steps walked, for the bounce in first person.
    pub pace: f32,
    pub footing: f32,
    /// How they were drawn last, and what they held.
    pub shape: Option<Last>,
}
/// Joints in the map, the feet they stood on, and the weapon in hand.
#[derive(Clone, Copy)]
pub(super) struct Last {
    pub pose: rig::Pose,
    pub feet: V,
    pub weapon: (Weapon, V, V),
}
impl Member {
    /// Seconds since the last picture; 0 after a cut.
    pub fn clock(&mut self, t: f32) -> f32 {
        let dt = self.seen.map_or(-1., |s| t - s);
        self.seen = Some(t);
        if (0.0..0.24).contains(&dt) {
            self.fresh = false;
            return dt;
        }
        *self = Self {
            seen: self.seen,
            fresh: true,
            ..Default::default()
        };
        0.
    }
    pub fn sway(&mut self, dt: f32, r: &Rider, axis: V, view: bool) -> V {
        let (stiff, damp, limit) = if view {
            (1000., 24., 0.5)
        } else {
            (700., 21., 0.42)
        };
        self.sway.step(dt, r, axis, stiff, damp);
        self.sway.shown(limit)
    }
    pub fn braced(&self) -> f32 {
        self.terrain.braced()
    }
    pub fn sliding(&self) -> f32 {
        self.terrain.sliding()
    }
    pub fn planted(&self) -> f32 {
        self.terrain.planted()
    }
    /// The stance of every other surfer: stride, carve, hand on the bank. No
    /// more often than they are solved, whatever the frame rate; but the one
    /// the camera follows in every picture, or its feet slip under it.
    pub fn stand(
        &mut self,
        r: &Rider,
        t: f32,
        pitch: f32,
        map: Option<&Hulls>,
        own: Option<Own>,
    ) -> rig::Pose {
        let since = t - self.posed;
        if own.is_none() && self.posed != 0. && (0.0..1. / 144.).contains(&since) {
            return self.legs;
        }
        self.posed = t;
        let beat = t + (r.id % 227) as f32 * 0.073;
        self.legs = self.motion.base(r.duck, beat, pitch, 0);
        self.scrape = self.terrain.conform(
            &mut self.legs,
            terrain::Step {
                feet: r.pos,
                yaw: r.yaw.to_radians().sin_cos(),
                velocity: r.vel,
                carry: false,
                ducked: r.duck,
                footing: own.and_then(|o| o.footing).unwrap_or(terrain::Footing {
                    grounded: r.ground.then_some(true),
                    ..Default::default()
                }),
            },
            t,
            map,
        );
        self.legs
    }
}

/// A piece of the barrel's path: the near and the far end of two moments.
pub(crate) struct Ribbon {
    pub quad: [V; 4],
    pub alpha: [f32; 2],
}
#[derive(Clone, Copy)]
pub(super) struct Sweep {
    pub at: u32,
    pub id: u32,
    pub line: [V; 2],
}
#[derive(Default)]
pub struct Crew {
    round: u32,
    members: Vec<(u32, u32, Member)>,
    /// Those who were just knocked out, as they were at that moment.
    out: Vec<(u32, u32, Last)>,
    pub(crate) ribbons: Vec<Ribbon>,
    /// Where shafts were, for `hitboxes`.
    pub(super) sweeps: Vec<Sweep>,
    pub(crate) skids: Vec<(f32, super::super::Skid)>,
}
impl Crew {
    pub(super) fn begin(&mut self, s: &Snapshot) {
        self.ribbons.clear();
        self.skids.clear();
        if self.round != s.round {
            // Nothing of the last round is left standing in this one.
            self.round = s.round;
            self.members.clear();
            self.out.clear();
            self.sweeps.clear();
        }
        let down = |id: u32| s.rider(id).filter(|r| !r.alive);
        self.out
            .retain(|&(id, ko, _)| down(id).is_some_and(|r| r.ko_ms == ko));
        for (id, life, m) in &self.members {
            if let Some(r) = down(*id).filter(|r| r.life == *life)
                && let Some(shape) = m.shape
            {
                self.out.push((*id, r.ko_ms, shape));
            }
        }
        self.members
            .retain(|(id, life, _)| s.rider(*id).is_some_and(|r| r.alive && r.life == *life));
    }
    pub(super) fn last(&self, id: u32) -> Option<Last> {
        self.out.iter().find(|o| o.0 == id).map(|o| o.2)
    }
    /// Lent out while the rider is drawn.
    pub(super) fn take(&mut self, r: &Rider) -> Member {
        match self.members.iter().position(|m| m.0 == r.id) {
            Some(i) => self.members.swap_remove(i).2,
            None => Member::default(),
        }
    }
    pub(super) fn keep(&mut self, r: &Rider, m: Member) {
        self.members.push((r.id, r.life, m));
    }
}

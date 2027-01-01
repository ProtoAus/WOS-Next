// SPDX-License-Identifier: GPL-2.0-or-later
//! Feet point down the previous heading until it is their turn to step.
//! Heading here is the rider's, never the orbit camera's.
use super::rig::{self, Pose};

/// Two footfalls per six-key stride. Match the walk sound cadence at
/// 80 units per contact, with a 3.5 footfall/s ceiling. Don't walk in place.
pub(super) fn advance(distance: f32, dt: f32) -> f32 {
    (distance * (3. / 80.)).min(dt * 10.5)
}
#[derive(Default)]
pub(super) struct Turn {
    last: Option<f32>,
    planted: [f32; 2],
    swing: Option<Swing>,
    next: usize,
}
struct Swing {
    start: f32,
    target: f32,
}
fn delta(a: f32, b: f32) -> f32 {
    (b - a + 180.).rem_euclid(360.) - 180.
}

impl Turn {
    pub fn step(&mut self, p: &mut Pose, yaw: f32, still: bool, t: f32) {
        const DURATION: f32 = 0.145;
        if !still || self.last.is_none_or(|at| !(0. ..0.25).contains(&(t - at))) {
            self.planted = [yaw; 2];
            self.swing = None;
            self.last = still.then_some(t);
            return;
        }
        self.last = Some(t);
        if let Some(s) = &self.swing
            && t - s.start >= DURATION
        {
            self.planted[self.next] = s.target;
            self.next ^= 1;
            self.swing = None;
        }
        if self.swing.is_none() {
            let lag = self.planted.map(|a| delta(a, yaw));
            if lag[self.next ^ 1].abs() > lag[self.next].abs() {
                self.next ^= 1;
            }
            if lag[self.next].abs() >= 18. {
                self.swing = Some(Swing {
                    start: t,
                    target: yaw,
                });
            }
        }
        let mut heading = self.planted;
        let mut lift = [0.; 2];
        if let Some(s) = &self.swing {
            let f = ((t - s.start) / DURATION).clamp(0., 1.);
            let i = self.next;
            heading[i] += delta(heading[i], s.target) * (f * f * (3. - 2. * f));
            lift[i] = 3.25 * (std::f32::consts::PI * f).sin().powi(2);
        }
        // Limit twist during a very fast mouse flick so knees never cross.
        let relative = heading.map(|a| delta(yaw, a).clamp(-42., 42.).to_radians());
        rig::contact::turn_feet(p, relative, lift);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_stride_at_different_refresh_rates() {
        for fps in [30, 60, 144, 240] {
            let dt = 1. / fps as f32;
            let keys = (0..fps).map(|_| advance(160. * dt, dt)).sum::<f32>();
            assert!((keys - 6.).abs() < 0.001);
            assert_eq!(advance(0., dt), 0.);
            assert!(advance(1000., dt) <= 10.5 * dt);
        }
    }
    #[test]
    fn turning_plants_one_boot_at_a_time_and_wraps() {
        let mut turn = Turn::default();
        let mut step = |yaw, t| {
            let mut p = rig::sample([0.; 3]);
            turn.step(&mut p, yaw, true, t);
            [p[3].pos(), p[6].pos()]
        };
        let start = step(359., 0.);
        let across = step(1., 0.01);
        for i in 0..2 {
            assert!((across[i][2] - start[i][2]).abs() < 0.001);
        }
        step(30., 0.02);
        let mid = step(30., 0.09);
        assert!(mid[0][2] > start[0][2] + 3. && (mid[1][2] - start[1][2]).abs() < 0.001);
        assert!(mid[1][0].abs() > 2.);
        step(30., 0.18);
        let other = step(30., 0.25);
        assert!(other[1][2] > start[1][2] + 3. && (other[0][2] - start[0][2]).abs() < 0.001);
        assert_eq!(step(30., 0.34), start);
    }
}

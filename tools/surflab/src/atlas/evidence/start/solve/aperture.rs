// SPDX-License-Identifier: GPL-2.0-or-later
//! Some stages thread several rings. Their teleport models bound the *rim*,
//! not a solid disk. Treat repeated, aligned thin reset volumes as soft
//! aiming hints only. The mover decides whether a crossing was possible.
use super::Chart;
use wosnext::{V, simulation::Player};

#[derive(Clone, Copy)]
pub(super) struct Passage {
    axis: usize,
    sign: f32,
    points: [V; 5],
    count: usize,
}
impl Passage {
    pub fn detect(chart: &Chart, name: &str, start: V, end: V) -> Option<Self> {
        let axis = usize::from((end[1] - start[1]).abs() > (end[0] - start[0]).abs());
        let side = 1 - axis;
        let span = end[axis] - start[axis];
        if span.abs() < 1. {
            return None;
        }
        let sign = span.signum();
        let mut points = [end; 5];
        let mut count = 0;
        for g in &chart.gates {
            let size = g.extent[side];
            let at = (g.centre[axis] - start[axis]) / span;
            if g.target.eq_ignore_ascii_case(name)
                && g.extent[axis] <= 80.
                && (160.0..=640.).contains(&size)
                && (g.extent[2] - size).abs() < 16.
                && (0.1..0.95).contains(&at)
                && (g.centre[side] - start[side] - at * (end[side] - start[side])).abs() < size
            {
                if count == points.len() - 1 {
                    return None;
                }
                points[count] = g.centre;
                count += 1;
            }
        }
        if count < 2 {
            return None;
        }
        points[..count].sort_by(|a, b| (a[axis] * sign).total_cmp(&(b[axis] * sign)));
        Some(Self {
            axis,
            sign,
            points,
            count,
        })
    }

    pub fn aim(self, p: Player) -> V {
        self.points[..self.count]
            .iter()
            .copied()
            .find(|v| (v[self.axis] - p.pos[self.axis]) * self.sign > 0.)
            .unwrap_or(self.points[self.count])
    }

    // Keep a high approach in a separate ranking lane even when the
    // current ballistic estimate misses: a carve can still add lift.
    pub fn lift_deficit(self, p: Player) -> f32 {
        let [x, y, z] = self.aim(p);
        let d = (p.pos[0] - x).hypot(p.pos[1] - y);
        let lift = (p.pos[2] - z) + 0.55 * p.vel[2];
        if d < 1200. {
            -lift.clamp(-550., 0.)
        } else {
            0.
        }
    }

    pub fn miss(self, p: Player) -> f32 {
        let a = self.axis;
        let b = 1 - a;
        let goal = self.aim(p);
        let gap = (goal[a] - p.pos[a]) * self.sign;
        let speed = p.vel[a] * self.sign;
        if gap > 1050. || speed < 100. {
            return 0.;
        }
        let t = (gap / speed).clamp(0., 1.4);
        let lateral = p.pos[b] + t * p.vel[b] - goal[b];
        let height = p.pos[2] + 36. + t * (p.vel[2] - 400. * t) - goal[2];
        let near = ((1050. - gap) / 600.).clamp(0., 1.);
        (lateral.hypot(height) - 45.).max(0.) * near
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aim_ahead_in_travel_order_and_account_for_gravity() {
        let course = Passage {
            axis: 1,
            sign: -1.,
            count: 2,
            points: [
                [10., 500., 36.],
                [10., 100., 36.],
                [10., -500., 36.],
                [0.; 3],
                [0.; 3],
            ],
        };
        let mut p = Player {
            pos: [10., 1000., 0.],
            vel: [0., -1000., 200.],
            ..Default::default()
        };
        assert_eq!(course.miss(p), 0.);
        p.vel[2] = -200.;
        assert!(course.miss(p) > 100.);
        p.pos[1] = 499.;
        assert_eq!(course.aim(p), course.points[1]);
        p.pos[1] = 99.;
        assert_eq!(course.aim(p), course.points[2]);
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Give each real split its own search window, never its own main clock.
use super::{
    Action, HOP, LAST, LAUNCH, Node, Player, ROUNDS, Search, Target, landing, pilot, rank,
};
use std::collections::BTreeSet;
use wosnext::Result;

// Leave room for a full terminal replay even when the last leg stalls.
const LIMIT: usize = wosnext::labfeed::MAX_STEPS as usize - LAST;
const APPROACH_RADIUS: f32 = 3200.;

#[derive(Clone, Copy)]
enum Strategy {
    Direct,
    Carve,
    Lift { setback: f32 },
}

impl Search<'_> {
    // Main's stage clock uses the feet; the standalone launch menu normally
    // steers until the hull clears the pad. Corners are a steering hint only.
    pub(super) fn over_pad(&self, p: Player) -> bool {
        let course = &self.world.course;
        let (track, stage) = course.attempt().leg();
        let [x, y, z] = p.pos;
        [-16., 16.].into_iter().any(|i| {
            [-16., 16.]
                .into_iter()
                .any(|j| course.start_contains(track, stage, [x + i, y + j, z]))
        })
    }

    /// Continue from a gate that was already reached, or from rest.
    pub(super) fn deep(
        &mut self,
        start: Player,
        mut crossing: Option<Node>,
    ) -> Result<Option<Node>> {
        let forecast = landing::Forecast::new(&self.world.chart.atlas);
        if let Some(n) = &crossing {
            self.target = self.aim(n)?;
        }
        loop {
            let width = if self.target.passage.is_some() {
                56
            } else {
                24
            };
            let mut best = None;
            let mut advanced = None;
            for (width, strategy) in [(width, Strategy::Direct), (40, Strategy::Carve)] {
                self.feed.width = width;
                self.feed.round = 0;
                let beam = self.departures(start, crossing.as_ref())?;
                if beam.is_empty() {
                    break;
                }
                self.publish(&beam, vec![])?;
                let mut approach = None;
                advanced = self.window(beam, strategy, &forecast, &mut best, &mut approach)?;
                if advanced.is_none()
                    && let (Some(beam), Some(near)) = (approach, best.as_ref())
                {
                    // The gate centre may be well beyond a raised landing.
                    // Estimate the lip from the failed approach, in coarse bins.
                    let setback = (self.target.distance(near.state.p) / 100.).floor() * 100.;
                    self.feed.width = 60;
                    advanced = self.window(
                        beam,
                        Strategy::Lift { setback },
                        &forecast,
                        &mut best,
                        &mut None,
                    )?;
                }
                if advanced.is_some() {
                    break;
                }
            }
            let Some(n) = advanced else {
                return Ok(best.or(crossing));
            };
            if n.finished() {
                return Ok(Some(n));
            }
            self.target = self.aim(&n)?;
            crossing = Some(n);
        }
    }

    fn aim(&self, n: &Node) -> Result<Target> {
        let a = n.state.attempt;
        Target::from_map(
            self.world.chart,
            &self.world.course,
            a.leg(),
            a.checkpoints(),
            n.state.p,
        )
    }

    fn departures(&mut self, start: Player, crossing: Option<&Node>) -> Result<Vec<Node>> {
        // Preserve a flying checkpoint. Only a sampled start needs a run-up.
        if let Some(n) = crossing
            && !n.state.attempt.stage_waits()
        {
            return Ok(vec![self.copy_running(n)?]);
        }
        let mut beam = Vec::new();
        for yaw in self.headings(crossing.map_or(start, |n| n.state.p)) {
            for jump in [usize::MAX, 24, 40, 65] {
                if self.stats.steps + LAUNCH > LIMIT {
                    return Ok(beam);
                }
                if let Some(n) = self.launch_from(yaw, jump, crossing)? {
                    beam.push(n);
                }
            }
        }
        Ok(beam)
    }

    fn window(
        &mut self,
        mut beam: Vec<Node>,
        strategy: Strategy,
        forecast: &landing::Forecast<'_>,
        best: &mut Option<Node>,
        approach: &mut Option<Vec<Node>>,
    ) -> Result<Option<Node>> {
        let width = self.feed.width;
        let mut near = f32::INFINITY;
        let mut stalled = 0;
        let mut arrived: Option<Node> = None;
        let mut extra = 0;
        for round in 1..=ROUNDS {
            self.feed.round = round;
            let mut next = Vec::new();
            for n in &beam {
                let mut actions = pilot::menu(n, self.world.chart, self.target);
                if n.state.p.boarding != 0 && !matches!(strategy, Strategy::Direct) {
                    // Aim just past perpendicular into the board. Short pulses
                    // let a fast ride trade speed for a rising exit at the lip.
                    let [x, y, _] = n.contact.tail[3].normal;
                    let [u, v, _] = n.state.p.vel;
                    let sign = (x * v - y * u).signum();
                    let deg = if matches!(strategy, Strategy::Carve) {
                        93.
                    } else {
                        92.5
                    };
                    for k in [3, 7, 11, HOP] {
                        actions.push(Action::Carve(sign * deg, k));
                    }
                    for k in [2, 5, 9] {
                        actions.push(Action::Carve(sign * (deg + 4.), k));
                    }
                }
                for a in actions {
                    if self.stats.steps + HOP > LIMIT {
                        return Ok(arrived);
                    }
                    let Some(child) = self.branch(n, a)? else {
                        continue;
                    };
                    let now = child.state.attempt;
                    if child.finished() || now.checkpoints() > n.state.attempt.checkpoints() {
                        return Ok(Some(child));
                    }
                    if now.leg() == n.state.attempt.leg() {
                        next.push(child);
                        continue;
                    }
                    // Teleports can carry a hard fall onto the next pad. Keep
                    // the crossing, but allow a few rounds for a softer one.
                    let vz = child.state.p.vel[2];
                    if vz == 0. || (arrived.is_none() && vz > -300.) {
                        return Ok(Some(child));
                    }
                    if arrived
                        .as_ref()
                        .is_none_or(|n| vz.abs() < n.state.p.vel[2].abs())
                    {
                        arrived = Some(child);
                    }
                }
            }
            if arrived.is_some() {
                extra += 1;
                if extra >= 5 {
                    break;
                }
            }
            if next.is_empty() {
                break;
            }
            let candidates = self.feed.candidates(&next);
            beam = match strategy {
                Strategy::Direct => rank::keep(next, self.target, width, forecast),
                _ => keep(next, self.target, width, forecast, strategy),
            };
            self.publish(&beam, candidates)?;
            self.retain_closest(&beam, best)?;
            let distance = beam
                .iter()
                .map(|n| self.target.distance(n.state.p))
                .fold(f32::INFINITY, f32::min);
            if matches!(strategy, Strategy::Carve)
                && approach.is_none()
                && distance < APPROACH_RADIUS
            {
                *approach = Some(
                    beam.iter()
                        .map(|n| self.copy_running(n))
                        .collect::<Result<_>>()?,
                );
            }
            if distance + 24. < near {
                near = distance;
                stalled = 0;
            } else {
                stalled += 1;
            }
            if stalled >= 10 {
                break;
            }
        }
        Ok(arrived)
    }
}

// Round-robin four objectives over distinct motion cells. The most direct
// ride can bottom out long before a slower, higher ride clears the next wall.
fn keep(
    nodes: Vec<Node>,
    target: Target,
    width: usize,
    forecast: &landing::Forecast<'_>,
    strategy: Strategy,
) -> Vec<Node> {
    let scores: Vec<_> = nodes
        .iter()
        .map(|n| {
            let p = n.state.p;
            let [x, y, z] = target.delta(p);
            let [u, v, w] = p.vel;
            let d = x.hypot(y).max(1.);
            let closing = (x * u + y * v) / d;
            let risk = forecast.penalty(p) * ((d - 400.) / 700.).clamp(0., 1.);
            let cost = d - 0.4 * closing;
            // Gravity is only a ranking estimate. All accepted motion, including
            // the final landing, comes from the normal native branch simulation.
            let energy = (u * u + v * v + w * w) / 1600. - z;
            if let Strategy::Lift { setback } = strategy {
                let time = ((d - setback) / closing.max(150.)).clamp(0., 1.3);
                let gap = z - w * time + 400. * time * time;
                let peak = z - w.max(0.).powi(2) / 1600.;
                let slope = w + 0.3 * closing;
                return [
                    cost + 0.45 * risk - 0.8 * energy,
                    cost * 0.5 + peak + 0.6 * z - 1.2 * slope,
                    0.3 * cost + 1.45 * gap - 0.6 * energy,
                    0.26 * cost - 0.85 * energy + 0.6 * peak + 0.5 * gap - 0.4 * w,
                ];
            }
            [
                cost + 0.65 * risk + 0.7 * z.max(0.),
                cost + 0.45 * risk - 0.85 * energy,
                cost + 1.1 * z - 1.5 * w,
                cost - 0.85 * energy + 0.8 * z - w,
            ]
        })
        .collect();
    let mut sorted = [0, 1, 2, 3].map(|k| {
        let mut order: Vec<_> = (0..nodes.len()).collect();
        order.sort_by(|&i, &j| scores[i][k].total_cmp(&scores[j][k]));
        order.into_iter()
    });
    let mut seen = BTreeSet::new();
    let mut taken = vec![false; nodes.len()];
    for k in [0, 1, 2, 3].into_iter().cycle().take(width) {
        let Some(i) = sorted[k].find(|&i| seen.insert(rank::cell(nodes[i].state.p))) else {
            break;
        };
        taken[i] = true;
    }
    nodes
        .into_iter()
        .zip(taken)
        .filter_map(|(n, t)| t.then_some(n))
        .collect()
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Short from-rest searches. This module receives a map + route, never a tape.
//! All decisions are made from the graph, game state or measured contact so far.
mod solve;
use super::super::Chart;
use super::super::{len, sub};
use super::{Id, endpoint};
use std::{collections::BTreeSet, path::Path};
use wosnext::{
    Result, check,
    checker::Checker,
    commands::{Input, Map, Route, Tape},
    course::Course,
    simulation::{self, Cmd, Player},
};
const BUDGET: usize = 240;
const HEADINGS: usize = 16;
const HOLD: usize = 8;
unsafe extern "C" {
    fn motion_ramp_normal(n: *mut f32);
}

#[derive(Copy, Clone, PartialEq, Debug)]
enum Policy {
    Fan,
    Nearby,
    Graph,
    Approach,
    Hybrid,
}
impl Policy {
    fn approach(self) -> bool {
        matches!(self, Self::Approach | Self::Hybrid)
    }
}
#[derive(Copy, Clone)]
struct Goal {
    patch: Option<usize>,
    yaw: f32,
}
#[derive(Clone, Debug, PartialEq)]
struct Trial {
    chain: Vec<usize>,
    transfers: Vec<(usize, usize)>,
    ticks: usize,
    finish: Option<u32>,
    terminal: Player,
    trace: Vec<Player>,
}
fn angle(x: f32) -> f32 {
    (x + 180.).rem_euclid(360.) - 180.
}
fn heading(a: [f32; 3], b: [f64; 3]) -> f32 {
    ((b[1] - a[1] as f64).atan2(b[0] - a[0] as f64) as f32).to_degrees()
}
fn steering(p: Player, yaw: f32, jump: bool, duck: bool) -> Result<Input> {
    let current = p.vel[1].atan2(p.vel[0]).to_degrees();
    let delta = angle(yaw - current);
    // In air an almost perpendicular wish can still change horizontal speed.
    let wish = if p.grounded != 0 || p.speed() < 20. {
        yaw
    } else if delta.abs() < 0.75 {
        current
    } else {
        current + delta.signum() * 90.
    };
    let cmd = Cmd {
        forward: 450.,
        jump: i32::from(jump),
        duck: i32::from(duck),
        ..Cmd::default()
    };
    wosnext::labsteer::drive(p, angle(wish), cmd)
}
struct TrialWorld<'a> {
    checker: Checker,
    course: Course,
    route: Route,
    chart: &'a Chart,
    map: &'static Map,
}
impl TrialWorld<'_> {
    fn fly(&mut self, goal: Goal, style: usize, policy: Policy) -> Result<Trial> {
        let mut p = self.checker.start_pose(self.route)?;
        self.course.reset();
        if self.route != Route::MAIN {
            check(self.course.arm(0, self.route.start()), "invalid stage")?;
        }
        self.course.restart();
        check(self.route.at_start(&self.course), "bad from-rest launch")?;
        let mut cmd = Cmd::native_defaults();
        cmd.maxvelocity = self.course.max_velocity();
        let mut chain = Vec::new();
        let mut held = Vec::new();
        let mut transfers = vec![];
        let mut exit = None;
        let mut air = 0;
        let mut bridge = None;
        let mut target = goal;
        let mut inputs = vec![];
        let mut trace = vec![];
        let mut timed = 0;
        let mut finish = None;
        let mut baseline_teleports = None;
        let mut jumped = false;
        for k in 0..BUDGET {
            let was = self.course.attempt();
            // The first approach can be straight, or a jump with a steering correction.
            let approach = policy.approach() && (policy == Policy::Approach || chain.is_empty());
            let launch_at = if approach { [0, 22, 40, 62][style] } else { 12 };
            let jump = style != 0 && !jumped && p.grounded != 0 && k >= launch_at;
            jumped |= jump;
            let mut yaw = target.yaw;
            if let Some(i) = target.patch
                && style >= 2
                && !approach
            {
                let a = heading(p.pos, self.chart.atlas.patches[i].centre);
                yaw = angle(yaw + angle(a - yaw).clamp(-42., 42.));
            }
            if !chain.is_empty() && p.boarding != 0 && policy == Policy::Graph {
                // Follow the motion tangent while riding rather than pulling toward the far face.
                yaw = p.vel[1].atan2(p.vel[0]).to_degrees();
            }
            if approach && let Some(i) = target.patch {
                if p.boarding != 0 {
                    yaw = p.vel[1].atan2(p.vel[0]).to_degrees();
                } else if p.grounded == 0 && p.speed() > 70. {
                    // Aim a quarter-second ahead on the closest finite polygon, not its centre.
                    let look = super::super::add(
                        p.pos.map(f64::from),
                        super::super::mul(p.vel.map(f64::from), 0.25),
                    );
                    let nearest = self.chart.atlas.patches[i]
                        .members
                        .iter()
                        .map(|&j| self.chart.atlas.faces[j].nearest(look))
                        .min_by(|&a, &b| len(sub(a, look)).total_cmp(&len(sub(b, look))))
                        .unwrap();
                    let desired = heading(p.pos, nearest);
                    yaw = angle(yaw + angle(desired - yaw).clamp(-45., 45.));
                }
            }
            let input = steering(p, yaw, jump, style == 3 && jumped)?;
            input.apply(&mut p, &mut cmd);
            inputs.push(input);
            // Checker world guard held; only validated commands and stock map parameters.
            unsafe { simulation::step(&mut p, &cmd, Some(&mut self.course), None) };
            check(
                p.pos.iter().chain(&p.vel).all(|x| x.is_finite()),
                "invalid simulated movement",
            )?;
            trace.push(p);
            let Ok(done) = self.route.finished(was.running(), &self.course) else {
                break;
            };
            if was.running() {
                timed += 1;
            }
            if done {
                finish = Some(timed);
                break;
            }
            if !self.course.attempt().running() {
                continue;
            }
            let start_tp = *baseline_teleports.get_or_insert(p.teleports);
            if start_tp != p.teleports {
                break;
            }
            if p.boarding == 0 {
                if !held.is_empty() {
                    exit = if held.len() >= HOLD && !held.iter().any(|&(_, floor)| floor) {
                        let last = held
                            .iter()
                            .rev()
                            .take(4)
                            .rev()
                            .map(|&(id, _)| id)
                            .collect::<Vec<_>>();
                        match endpoint(&last, false) {
                            Id::Patch(node) => Some(node),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    held.clear();
                    air = 0;
                }
                if p.grounded != 0 {
                    exit = None;
                }
                air += 1;
                continue;
            }
            if held.is_empty() {
                bridge = if air >= 3 { exit.take() } else { None };
            }
            let mut n = [0.; 3];
            unsafe { motion_ramp_normal(n.as_mut_ptr()) };
            held.push((self.chart.atlas.identify(&p, n), p.grounded != 0));
            if held.len() == HOLD {
                let first = held[..4].iter().map(|&(id, _)| id).collect::<Vec<_>>();
                if let Id::Patch(i) = endpoint(&first, true)
                    && !held.iter().any(|&(_, floor)| floor)
                {
                    if let Some(source) = bridge.take()
                        && source != i
                    {
                        transfers.push((source, i));
                    }
                    if chain.last() == Some(&i) {
                        continue;
                    }
                    chain.push(i);
                    if policy != Policy::Fan {
                        let flight;
                        let list = if policy == Policy::Approach {
                            flight = self.chart.atlas.flight(i, &p);
                            &flight
                        } else if policy == Policy::Graph {
                            &self.chart.graph[i].surface
                        } else {
                            &self.chart.graph[i].near
                        };
                        if let Some(&j) =
                            list.iter()
                                .filter(|j| !chain.contains(j))
                                .min_by(|&&a, &&b| {
                                    let cost = |v: usize| {
                                        angle(
                                            heading(p.pos, self.chart.atlas.patches[v].centre)
                                                - p.vel[1].atan2(p.vel[0]).to_degrees(),
                                        )
                                        .abs()
                                    };
                                    cost(a).total_cmp(&cost(b))
                                })
                        {
                            target = Goal {
                                patch: Some(j),
                                yaw: heading(p.pos, self.chart.atlas.patches[j].centre),
                            };
                        }
                    }
                }
            }
        }
        let ticks = inputs.len();
        if let Some(elapsed_ticks) = finish {
            let tape = Tape {
                map: self.map,
                route: self.route,
                from: None,
                elapsed_ticks,
                inputs,
            };
            self.checker.verify(&Tape::decode(&tape.encode()?)?)?;
        }
        Ok(Trial {
            chain,
            transfers,
            ticks,
            finish,
            terminal: p,
            trace,
        })
    }
}
impl Chart {
    fn goals(&self, p: Player, policy: Policy) -> Vec<Goal> {
        let mut ids = (0..self.atlas.patches.len()).collect::<Vec<_>>();
        let cost = |i: usize| {
            let patch = &self.atlas.patches[i];
            let point = p.pos.map(f64::from);
            let dist = self.atlas.distance(i, point);
            if policy == Policy::Nearby {
                return dist;
            }
            let rise = (patch.lo[2] - point[2]).max(0.);
            let turn = f64::from(angle(heading(p.pos, patch.centre) - p.yaw).abs());
            if policy.approach() {
                return (dist + rise * 3. + 32.) * (1. + turn / 60.);
            }
            let back = if self.atlas.surface(i).plane.gap(point) < 0. {
                2.
            } else {
                1.
            };
            (dist + rise * 2. + 0.1 * len(sub(point, patch.centre)) + 64.)
                * (1. + turn / 90.)
                * back
                / patch.area.sqrt().clamp(64., 1024.).sqrt()
        };
        ids.sort_by(|&a, &b| cost(a).total_cmp(&cost(b)).then(a.cmp(&b)));
        let mut goals = vec![];
        for k in 0..HEADINGS {
            let fan = Goal {
                patch: None,
                yaw: angle(p.yaw + k as f32 * 360. / HEADINGS as f32),
            };
            if policy == Policy::Fan {
                goals.push(fan);
                continue;
            }
            let patch = ids.get(k).copied();
            let Some(i) = patch else {
                goals.push(fan);
                continue;
            };
            let yaw = if policy.approach() {
                let pos = p.pos.map(f64::from);
                let nearest = self.atlas.patches[i]
                    .members
                    .iter()
                    .map(|&j| self.atlas.faces[j].nearest(pos))
                    .min_by(|&a, &b| len(sub(a, pos)).total_cmp(&len(sub(b, pos))))
                    .unwrap();
                let point = super::super::add(
                    super::super::mul(nearest, 0.85),
                    super::super::mul(self.atlas.patches[i].centre, 0.15),
                );
                heading(p.pos, point)
            } else {
                heading(p.pos, self.atlas.patches[i].centre)
            };
            goals.push(Goal { patch, yaw });
        }
        goals
    }
    pub fn discover(&self, maps: &Path, map: &'static Map, route: Route) -> Result<()> {
        let mut world = TrialWorld {
            checker: Checker::open(maps, map)?,
            course: Course::load(maps, map.name)?,
            map,
            route,
            chart: self,
        };
        let p = world.checker.start_pose(route)?;
        println!(
            "{} {} from rest, {} ticks maximum per trial, no reference input",
            map.name, route, BUDGET
        );
        for policy in [
            Policy::Fan,
            Policy::Nearby,
            Policy::Graph,
            Policy::Approach,
            Policy::Hybrid,
        ] {
            let mut flights = 0;
            let mut nodes = BTreeSet::new();
            let mut links = BTreeSet::new();
            let (mut successful, mut multi, mut exact, mut best, mut finishes, mut work) =
                (0, 0, 0, 0, 0, 0);
            let goals = self.goals(p, policy);
            for &goal in &goals {
                for style in 0..4 {
                    let trial = world.fly(goal, style, policy)?;
                    work += trial.ticks;
                    if trial.finish.is_some() {
                        finishes += 1;
                    }
                    if !trial.chain.is_empty() {
                        let again = world.fly(goal, style, policy)?;
                        check(again == trial, "from-rest replay diverged")?;
                        successful += 1;
                        exact += usize::from(trial.chain.first().copied() == goal.patch);
                        best = best.max(trial.chain.len());
                        multi += usize::from(trial.chain.len() >= 2);
                        nodes.extend(trial.chain.iter().copied());
                        flights += usize::from(!trial.transfers.is_empty());
                        links.extend(trial.transfers.iter().copied());
                    }
                }
            }
            println!(
                "{policy:?} trials={} landed={successful} intended={exact} multi={multi} longest={best} nodes={} flights={flights} edges={} finishes={finishes} logical_steps={work}",
                goals.len() * 4,
                nodes.len(),
                links.len()
            );
        }
        Ok(())
    }
}

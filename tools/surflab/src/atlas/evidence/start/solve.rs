// SPDX-License-Identifier: GPL-2.0-or-later
//! Bounded search from rest. Geometry suggests actions, never player states.
//! Every child extends one exact prefix, including its timer and native events.
mod feed;
mod landing;
mod pilot;
mod rank;
use super::super::{Id, endpoint, stream::HOLD};
use super::{Chart, Policy, TrialWorld, angle, heading, steering};
use crate::{
    adviser,
    sim::{Sample, Snapshot},
};
use pilot::{Action, Target};
use std::path::Path;
use wosnext::{
    Result, check,
    checker::Checker,
    commands::{Input, Map, Route, Tape},
    course::Course,
    simulation::{self, Cmd, Player},
};

const HOP: usize = 14;
const ROUNDS: usize = 96;
const LAUNCH: usize = 200;

// A curved contact can end on a different patch from the one we boarded.
// Retain the last four live samples for the same endpoint vote as the audit.
#[derive(Clone, Copy, Default)]
struct Contact {
    held: usize,
    tail: [Sample; 4],
}

impl Contact {
    fn update(&mut self, before: Player, sample: Sample) -> bool {
        let p = sample.p;
        let invalid = p.teleports != before.teleports || p.grounded != 0;
        if invalid || p.boarding == 0 {
            let off = !invalid && self.held >= HOLD;
            self.held = 0;
            return off;
        }
        self.held += 1;
        self.tail.rotate_left(1);
        self.tail[3] = sample;
        false
    }

    fn exit_patch(&self, chart: &Chart) -> Option<usize> {
        let ids = self.tail.map(|s| chart.atlas.identify(&s.p, s.normal));
        match endpoint(&ids, false) {
            Id::Patch(id) => Some(id),
            _ => None,
        }
    }
}

struct Node {
    vis: feed::Trail,
    state: Snapshot,
    path: Vec<Input>,
    elapsed: u32,
    contact: Contact,
    exits: usize,
    off: bool,
}

#[derive(Default)]
struct Stats {
    steps: usize,
    launches: usize,
    exit_forks: usize,
}

struct Search<'a> {
    world: TrialWorld<'a>,
    target: Target,
    cmd: Cmd,
    stats: Stats,
    feed: feed::Feed,
}

impl Search<'_> {
    fn reset(&mut self) -> Result<Player> {
        let w = &mut self.world;
        let p = w.checker.start_pose(w.route)?;
        w.course.reset();
        if w.route != Route::MAIN {
            check(w.course.arm(0, w.route.start()), "invalid stage")?;
        }
        w.course.restart();
        check(w.route.at_start(&w.course), "invalid departure")?;
        Ok(p)
    }

    fn tick(&mut self, p: &mut Player, input: Input) -> Result<()> {
        let mut cmd = self.cmd;
        input.apply(p, &mut cmd);
        // TrialWorld holds the Checker guard. Inputs use capture with bounded
        // directions and the unmodified map movement rules, just as in fly().
        unsafe { simulation::step(p, &cmd, Some(&mut self.world.course), None) };
        self.stats.steps += 1;
        check(
            p.pos.iter().chain(&p.vel).all(|x| x.is_finite()),
            "non-finite trial",
        )
    }

    // No native fork until departure. Include pre-strafe in the eventual
    // replay but never count it toward the elapsed ticks.
    fn launch(&mut self, yaw: f32, jump_at: usize) -> Result<Option<Node>> {
        let mut p = self.reset()?;
        let mut path = Vec::new();
        let mut vis = feed::Trail::default();
        let mut ground = 0;
        let mut jumped = false;
        for _ in 0..LAUNCH {
            ground += usize::from(p.grounded != 0);
            // A held button auto-hops on landing. Pulse once instead. Never
            // keep a candidate which lands again before leaving the pad.
            let jump = p.grounded != 0 && ground == jump_at;
            let input = steering(p, yaw, jump, false)?;
            self.tick(&mut p, input)?;
            self.feed.note(&mut vis, &p, self.stats.steps);
            jumped |= jump && p.grounded == 0;
            if jumped && p.grounded != 0 && !self.world.course.attempt().running() {
                break;
            }
            path.push(input);
            if p.teleports != 0
                || !matches!(
                    self.world.route.finished(false, &self.world.course),
                    Ok(false)
                )
            {
                break;
            }
            if self.world.course.attempt().running() {
                self.stats.launches += 1;
                return Ok(Some(Node {
                    vis,
                    state: Snapshot::capture(p, &self.world.course)?,
                    path,
                    elapsed: 0,
                    contact: Contact::default(),
                    exits: 0,
                    off: false,
                }));
            }
        }
        Ok(None)
    }

    fn branch(&mut self, node: &Node, action: Action) -> Result<Option<Node>> {
        let mut p = node.state.restore(&mut self.world.course)?;
        let mut path = Vec::with_capacity(node.path.len() + HOP);
        path.extend_from_slice(&node.path);
        let mut vis = if self.feed.enabled {
            node.vis.extend()
        } else {
            feed::Trail::default()
        };
        let mut contact = node.contact;
        for i in 0..HOP {
            let input = action.control(p, i)?;
            let before = p;
            self.tick(&mut p, input)?;
            let Ok(done) = self.world.route.finished(true, &self.world.course) else {
                return Ok(None);
            };
            // A valid handover is itself often a teleport. Accept that exact tick,
            // never a later arrival, before cutting other warp/reset branches.
            if !done && p.teleports != before.teleports {
                return Ok(None);
            }
            path.push(input);
            self.feed.note(&mut vis, &p, self.stats.steps);
            let elapsed = node.elapsed + i as u32 + 1;
            let off = contact.update(before, Sample::read(p));
            if done || off || i + 1 == HOP {
                check(
                    self.world.course.attempt().clock()
                        == Some(f64::from(elapsed) * f64::from(self.cmd.dt)),
                    "fork clock mismatch",
                )?;
                return Ok(Some(Node {
                    vis,
                    state: Snapshot::capture(p, &self.world.course)?,
                    path,
                    elapsed,
                    contact,
                    exits: node.exits + usize::from(off),
                    off,
                }));
            }
        }
        unreachable!()
    }

    fn run(&mut self, start: Player, width: usize) -> Result<Option<Node>> {
        let forecast = landing::Forecast::new(&self.world.chart.atlas);
        let mut headings = vec![heading(start.pos, self.target.0.map(f64::from)), start.yaw];
        for policy in [Policy::Approach, Policy::Nearby] {
            for goal in self.world.chart.goals(start, policy) {
                if !headings.iter().any(|h| angle(*h - goal.yaw).abs() < 0.5) {
                    headings.push(goal.yaw);
                }
            }
        }
        self.feed.width = width;
        self.feed.round = 0;
        let mut beam = Vec::new();
        for yaw in headings {
            for jump in [usize::MAX, 24, 40, 65] {
                if let Some(n) = self.launch(yaw, jump)? {
                    beam.push(n);
                }
            }
        }
        self.publish(&beam, vec![])?;
        let mut best = None;
        for round in 1..=ROUNDS {
            self.feed.round = round;
            let mut next = Vec::new();
            for node in &beam {
                self.stats.exit_forks += usize::from(node.off);
                for action in pilot::menu(node, self.world.chart, self.target) {
                    let Some(child) = self.branch(node, action)? else {
                        continue;
                    };
                    let now = self.world.course.attempt();
                    if now.over() || now.handed_over() {
                        return Ok(Some(child));
                    }
                    next.push(child);
                }
            }
            if next.is_empty() {
                break;
            }
            let candidates = self.feed.candidates(&next);
            beam = rank::keep(next, self.target, width, &forecast);
            self.publish(&beam, candidates)?;
            if let Some(index) = beam
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    self.target
                        .distance(a.state.p)
                        .total_cmp(&self.target.distance(b.state.p))
                })
                .map(|(i, _)| i)
                && best.as_ref().is_none_or(|n: &Node| {
                    self.target.distance(beam[index].state.p) < self.target.distance(n.state.p)
                })
            {
                let n = &beam[index];
                // Retain an independent snapshot; never consume a beam slot to
                // keep a partial diagnostic, nor use it as a future checkpoint.
                let p = n.state.restore(&mut self.world.course)?;
                best = Some(Node {
                    state: Snapshot::capture(p, &self.world.course)?,
                    path: n.path.clone(),
                    vis: n.vis.clone(),
                    ..*n
                });
            }
        }
        Ok(best)
    }

    fn report(&mut self, node: Node) -> Result<()> {
        let world = &mut self.world;
        let map = world.map;
        let route = world.route;
        let elapsed = node.elapsed;
        let done = node.state.attempt.over() || node.state.attempt.handed_over();
        let mut frames = Vec::new();
        let zero = node.path.len() - 1 - elapsed as usize;
        // With a timer step() reports only the FIRST jump. Replay just the
        // approach without one to count every native acceptance, including
        // the tick which crossed the start. Compare it against timed replay.
        let mut p = world.checker.start_pose(route)?;
        let mut prefix = Vec::with_capacity(zero + 1);
        let mut launch_jump = None;
        for (tick, input) in node.path[..=zero].iter().enumerate() {
            let mut cmd = self.cmd;
            input.apply(&mut p, &mut cmd);
            // Same player, guard and movement rules as tick(), no timer filter.
            if unsafe { simulation::step(&mut p, &cmd, None, None) } {
                check(launch_jump.replace(tick).is_none(), "extra launch jump")?;
            }
            check(
                launch_jump.is_none() || tick == zero || p.grounded == 0,
                "landed back on start pad",
            )?;
            prefix.push(p);
        }
        let mut audit = world.chart.attempt_audit();
        let mut observe = |p: Player| -> Result<()> {
            if !(done && frames.len() == zero + elapsed as usize)
                && let Some(tick) = frames.len().checked_sub(zero)
            {
                audit.push(tick, &p, Sample::read(p).normal)?;
            }
            frames.push(p);
            Ok(())
        };
        if done {
            // Re-decode, reset and replay every input, not just the last fork.
            let tape = Tape {
                map,
                route,
                from: None,
                inputs: node.path,
                elapsed_ticks: elapsed,
            };
            world
                .checker
                .verify_observed(&Tape::decode(&tape.encode()?)?, |_, _, p, _| observe(*p))?;
        } else {
            let mut p = self.reset()?;
            for input in node.path {
                let was = self.world.course.attempt().running();
                self.tick(&mut p, input)?;
                check(
                    !route.finished(was, &self.world.course)?,
                    "unexpected finish in prefix",
                )?;
                observe(p)?;
            }
            check(
                self.world.course.attempt().text() == node.state.attempt.text()
                    && self.world.course.attempt().running(),
                "prefix clock diverged",
            )?;
        }
        check(
            frames.last() == Some(&node.state.p),
            "final player diverged on replay",
        )?;
        check(frames[..=zero] == prefix, "launch diverged on replay")?;
        let flights = audit.finish()?;
        if self.feed.enabled {
            return self.feed.result(
                &node.vis,
                &frames,
                zero,
                launch_jump,
                done,
                self.stats.steps,
            );
        }
        println!(
            "Departure sample {zero}; {} accepted takeoff(s) through departure, no re-landing on pad.",
            usize::from(launch_jump.is_some())
        );
        let timed = &frames[zero..];
        let rides = adviser::rides(timed, 0, self.cmd.gravity);
        if done {
            println!(
                "VERIFIED FINISH: {elapsed} ticks ({:.3} s), replayed from rest; no recording written.",
                f64::from(elapsed) * f64::from(self.cmd.dt)
            );
        } else {
            println!(
                "PARTIAL: no verified finish. Replayed {elapsed} timed ticks; {:.0} units to aim point (estimate only).",
                self.target.distance(node.state.p)
            );
        }
        println!(
            "{} measured rides; {} sustained ramp exits in this line",
            rides.len(),
            node.exits
        );
        println!(
            "{} observed patch flights (not necessarily separate ramps)",
            flights.len()
        );
        for f in flights {
            let (a, b) = f.edge();
            println!(
                "  {a} -> {b}: board {} / launch {} / land {} ({} air ticks, chain {})",
                f.source_board,
                f.launch.tick,
                f.landing.tick,
                f.air(),
                f.depth
            );
        }
        let mut lines = String::from(
            "Ramp contacts: stage time, board -> exit positions, horizontal speeds.\n",
        );
        crate::landmarks::describe(&mut lines, timed, &rides);
        print!("{lines}");
        Ok(())
    }
}

impl Chart {
    pub fn solve(
        &self,
        maps: &Path,
        map: &'static Map,
        route: Route,
        width: Option<usize>,
        draw: bool,
    ) -> Result<()> {
        let mut world = TrialWorld {
            checker: Checker::open(maps, map)?,
            course: Course::load(maps, map.name)?,
            route,
            map,
            chart: self,
        };
        let start = world.checker.start_pose(route)?;
        let target = Target::from_map(self, &world, start)?;
        let mut cmd = Cmd::native_defaults();
        cmd.maxvelocity = world.course.max_velocity();
        let mut search = Search {
            world,
            target,
            cmd,
            stats: Stats::default(),
            feed: feed::Feed::new(draw),
        };
        if !draw {
            println!(
                "{} {route} from rest; no reference input; aim={:?}",
                map.name, target.0
            );
        }
        // Larger beams can lose useful branches to different cell winners.
        // Never replace a finish by trying a larger budget. On failure keep
        // the closest complete prefix, not a splice of both attempts.
        let mut result: Option<Node> = None;
        let widths = match &width {
            Some(w) => std::slice::from_ref(w),
            None => &[24, 56][..],
        };
        for &w in widths {
            if !draw {
                println!("Searching width {w}...");
            }
            if let Some(n) = search.run(start, w)? {
                if n.state.attempt.over() || n.state.attempt.handed_over() {
                    result = Some(n);
                    break;
                }
                if result
                    .as_ref()
                    .is_none_or(|old| target.distance(n.state.p) < target.distance(old.state.p))
                {
                    result = Some(n);
                }
            }
        }
        let Stats {
            steps,
            launches,
            exit_forks,
        } = search.stats;
        if !draw {
            println!("launches={launches} exit_forks={exit_forks} search_steps={steps}");
        }
        if let Some(node) = result {
            search.report(node)?;
        } else if draw {
            return Err("No usable timed line; no verified finish.".into());
        } else {
            println!("No usable timed line; no verified finish.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exit_requires_sustained_clean_contact_and_real_air() {
        let ride = Player {
            boarding: 1,
            ..Player::default()
        };
        let mut on_ramp = Contact::default();
        let sample = |p| Sample {
            p,
            ..Sample::default()
        };
        for _ in 0..HOLD - 1 {
            assert!(!on_ramp.update(ride, sample(ride)));
        }
        let mut short = on_ramp;
        assert!(!short.update(ride, sample(Player::default())));
        assert!(!on_ramp.update(ride, sample(ride)));
        for bad in [
            Player {
                teleports: 1,
                ..Player::default()
            },
            Player {
                grounded: 1,
                ..Player::default()
            },
        ] {
            let mut clone = on_ramp;
            assert!(!clone.update(ride, sample(bad)));
            assert!(!clone.update(bad, sample(Player::default())));
        }
        assert!(on_ramp.update(ride, sample(Player::default())));
        assert!(!on_ramp.update(Player::default(), sample(Player::default())));
    }
}

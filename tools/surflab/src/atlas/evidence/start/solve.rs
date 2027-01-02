// SPDX-License-Identifier: GPL-2.0-or-later
//! Bounded search from rest. Geometry suggests actions, never player states.
//! Every child extends one exact prefix, including its timer and native events.
mod adaptive;
mod aperture;
mod deep;
mod feed;
mod follow;
mod itinerary;
mod landing;
mod memory;
mod pilot;
mod rank;
mod refine;
use super::super::{Id, endpoint, stream::HOLD};
use super::{Chart, Policy, TrialWorld, angle, heading, steering};
use crate::{
    adviser,
    sim::{Sample, Snapshot},
};
use pilot::{Action, Target};
use std::{num::NonZeroUsize, path::Path};
use wosnext::{
    Result, check,
    checker::Checker,
    commands::{Input, Map, Route, Tape},
    course::Course,
    labfeed::LAST,
    labmemory::Session,
    simulation::{self, Cmd, Player},
};

const HOP: usize = 14;
const ROUNDS: usize = wosnext::labfeed::ROUNDS;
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

    fn remember(&self, chart: &Chart, via: &mut [Option<usize>; 2]) {
        if let Some(id) = self.exit_patch(chart)
            && via[1] != Some(id)
        {
            *via = [via[1], Some(id)];
        }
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
    via: [Option<usize>; 2],
    off: bool,
}

impl Node {
    // Carry the last two distinct ramp exits into the next generation. Only
    // confirmed contacts count, not graph predictions or visual breadcrumbs.
    fn remember_exit(&mut self, chart: &Chart) {
        if self.off {
            self.contact.remember(chart, &mut self.via);
        }
    }

    fn finished(&self) -> bool {
        self.state.attempt.over() || self.state.attempt.handed_over()
    }
}

#[derive(Default)]
struct Stats {
    steps: usize,
    launches: usize,
    exit_forks: usize,
    resumed: usize,
    repair_rounds: usize,
    recovery_steps: usize,
    recovered_ticks: u32,
    refine_steps: usize,
    peak: usize,
    routes: usize,
    refinements: usize,
    gained: u32,
}

struct Search<'a> {
    world: TrialWorld<'a>,
    bonus: Option<NonZeroUsize>,
    target: Target,
    cmd: Cmd,
    stats: Stats,
    feed: feed::Feed,
    frontier: Option<memory::Frontier>,
}

impl Search<'_> {
    fn reset(&mut self) -> Result<Player> {
        let w = &mut self.world;
        if let Some(track) = self.bonus {
            return itinerary::restart_bonus(w, track);
        }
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
        self.launch_from(yaw, jump_at, None)
    }

    fn launch_from(
        &mut self,
        yaw: f32,
        jump_at: usize,
        previous: Option<&Node>,
    ) -> Result<Option<Node>> {
        let (mut p, mut path, mut vis) = match previous {
            Some(n) => (
                n.state.restore(&mut self.world.course)?,
                n.path.clone(),
                n.vis.extend(),
            ),
            None => (self.reset()?, Vec::new(), feed::Trail::default()),
        };
        // Only the first pad is untimed. A later approach must retain every
        // tick, including the walk off the pad, and the native warp count.
        let initial_warps = previous.map_or(0, |n| n.state.p.teleports);
        let mut ground = 0;
        let mut jumped = false;
        for ticks in 1..=LAUNCH.min(LAST - path.len()) {
            ground += usize::from(p.grounded != 0);
            // A held button auto-hops on landing. Pulse once instead. Never
            // keep a candidate which lands again before leaving the pad.
            let jump = p.grounded != 0 && ground == jump_at;
            let input = steering(p, yaw, jump, false)?;
            self.tick(&mut p, input)?;
            self.feed.note(&mut vis, &p, self.stats.steps);
            jumped |= jump && p.grounded == 0;
            let a = self.world.course.attempt();
            let departed = if let Some(n) = previous {
                if a.leg() != n.state.attempt.leg() {
                    break;
                }
                !a.stage_waits() && !self.over_pad(p)
            } else {
                a.running()
            };
            if jumped && p.grounded != 0 && !departed {
                break;
            }
            path.push(input);
            if p.teleports != initial_warps
                || !matches!(self.finished(previous.is_some()), Ok(false))
            {
                break;
            }
            if departed {
                let elapsed = previous.map_or(0, |n| n.elapsed + ticks as u32);
                if previous.is_some() {
                    check(
                        a.clock() == Some(f64::from(elapsed) * f64::from(self.cmd.dt)),
                        "handover clock mismatch",
                    )?;
                }
                self.stats.launches += 1;
                return Ok(Some(Node {
                    vis,
                    state: Snapshot::capture(p, &self.world.course)?,
                    elapsed,
                    path,
                    contact: Contact::default(),
                    via: [None; 2],
                    off: false,
                }));
            }
        }
        Ok(None)
    }

    fn branch(&mut self, node: &Node, action: Action) -> Result<Option<Node>> {
        self.drive(node, |p, i| action.control(p, i))
    }

    fn drive(
        &mut self,
        node: &Node,
        mut control: impl FnMut(Player, usize) -> Result<Input>,
    ) -> Result<Option<Node>> {
        let ticks = HOP.min(LAST.saturating_sub(node.path.len()));
        if ticks == 0 {
            return Ok(None);
        }
        let mut p = node.state.restore(&mut self.world.course)?;
        let mut path = Vec::with_capacity(node.path.len() + ticks);
        path.extend_from_slice(&node.path);
        let mut vis = if self.feed.enabled {
            node.vis.extend()
        } else {
            feed::Trail::default()
        };
        let mut contact = node.contact;
        for i in 0..ticks {
            let input = control(p, i)?;
            let before = p;
            self.tick(&mut p, input)?;
            let Ok(done) = self.finished(true) else {
                return Ok(None);
            };
            // A valid handover is itself often a teleport. Accept that exact tick,
            // never a later arrival, before cutting other warp/reset branches.
            let advanced = self.world.course.attempt().leg() != node.state.attempt.leg();
            let warp = p.teleports != before.teleports;
            if !done && !advanced && warp {
                return Ok(None);
            }
            path.push(input);
            self.feed.note(&mut vis, &p, self.stats.steps);
            let elapsed = node.elapsed + i as u32 + 1;
            let off = contact.update(before, Sample::read(p));
            if done || advanced || off || i + 1 == ticks {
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
                    via: node.via,
                    off,
                }));
            }
        }
        unreachable!()
    }

    // Full-course and bonus itineraries maintain their own leg transitions;
    // never restore an earlier leg against a later leg's aim point.
    fn run(&mut self, start: Player, width: usize) -> Result<Option<Node>> {
        self.pass(start, width, false)
    }

    fn headings(&self, start: Player) -> Vec<f32> {
        let mut headings = vec![
            heading(start.pos, self.target.point.map(f64::from)),
            start.yaw,
        ];
        for policy in [Policy::Approach, Policy::Nearby] {
            for goal in self.world.chart.goals(start, policy) {
                if !headings.iter().any(|h| angle(*h - goal.yaw).abs() < 0.5) {
                    headings.push(goal.yaw);
                }
            }
        }
        headings
    }

    fn pass(&mut self, start: Player, width: usize, adaptive: bool) -> Result<Option<Node>> {
        let headings = self.headings(start);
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
        self.expand(beam, adaptive, None)
    }

    fn expand(
        &mut self,
        mut beam: Vec<Node>,
        adaptive: bool,
        resume: Option<memory::Resume>,
    ) -> Result<Option<Node>> {
        let mut reserve = adaptive::Reserve::default();
        let forecast = landing::Forecast::new(&self.world.chart.atlas);
        let width = self.feed.width;
        self.publish(&beam, vec![])?;
        let mut best = None;
        for round in 1..=ROUNDS {
            self.feed.round = round;
            let mut next = Vec::new();
            for node in &mut beam {
                if adaptive || resume.is_some() {
                    node.remember_exit(self.world.chart);
                }
                self.stats.exit_forks += usize::from(node.off);
                let mut actions = pilot::menu(node, self.world.chart, self.target);
                if let Some(pass) = resume {
                    pass.vary(&mut actions, round);
                }
                for action in actions {
                    let Some(child) = self.branch(node, action)? else {
                        continue;
                    };
                    if resume.is_some_and(|pass| child.elapsed >= pass.limit) {
                        continue;
                    }
                    if child.finished() {
                        self.remember(&beam, false);
                        return Ok(Some(child));
                    }
                    next.push(child);
                }
            }
            if next.is_empty() {
                break;
            }
            if self.advance(&beam, &mut next)? {
                reserve = adaptive::Reserve::default();
                best = None;
            }
            let candidates = self.feed.candidates(&next);
            let spare = if adaptive { reserve.capacity(round) } else { 0 };
            if spare == 0 && resume.is_none() {
                beam = rank::keep(next, self.target, width, &forecast);
            } else {
                let (kept, alternatives, _) =
                    rank::select(next, self.target, width, &forecast, resume.is_some(), spare);
                reserve.save(round, alternatives);
                beam = kept;
            }
            self.publish(&beam, candidates)?;
            self.retain_closest(&beam, &mut best)?;
            if round == ROUNDS || beam.iter().all(|n| n.path.len() == LAST) {
                self.remember(&beam, true);
                break;
            }
        }
        if adaptive {
            let before = self.stats.steps;
            self.recover(reserve, &mut best, &forecast)?;
            self.stats.recovery_steps = self.stats.steps - before;
        }
        Ok(best)
    }

    fn retain_closest(&mut self, beam: &[Node], best: &mut Option<Node>) -> Result<()> {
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
            self.remember(beam, false);
            *best = Some(self.copy_running(&beam[index])?);
        }
        Ok(())
    }

    fn copy_running(&mut self, n: &Node) -> Result<Node> {
        let p = n.state.restore(&mut self.world.course)?;
        Ok(Node {
            state: Snapshot::capture(p, &self.world.course)?,
            path: n.path.clone(),
            vis: n.vis.clone(),
            ..*n
        })
    }

    fn report(&mut self, node: Node, memory: &mut Session) -> Result<()> {
        let map = self.world.map;
        let route = self.world.route;
        let elapsed = node.elapsed;
        let done = node.finished();
        let mut frames = Vec::new();
        let zero = node.path.len() - 1 - elapsed as usize;
        // With a timer step() reports only the FIRST jump. Replay just the
        // approach without one to count every native acceptance, including
        // the tick which crossed the start. Compare it against timed replay.
        let mut p = self.reset()?;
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
        let mut audit = self.world.chart.attempt_audit();
        let mut observe = |p: Player| -> Result<()> {
            if !(done && frames.len() == zero + elapsed as usize)
                && let Some(tick) = frames.len().checked_sub(zero)
            {
                audit.push(tick, &p, Sample::read(p).normal)?;
            }
            frames.push(p);
            Ok(())
        };
        let (attempt, inputs) = if done && self.bonus.is_none() {
            // Re-decode, reset and replay every input, not just the last fork.
            let tape = Tape {
                map,
                route,
                from: None,
                inputs: node.path,
                elapsed_ticks: elapsed,
            };
            let mut last = None;
            self.world.checker.verify_observed(
                &Tape::decode(&tape.encode()?)?,
                |i, _, p, course| {
                    let now = course.attempt();
                    memory::check_clock(now, i, zero, self.cmd.dt)?;
                    last = Some(now);
                    observe(*p)
                },
            )?;
            (last.ok_or("empty replay")?, tape.inputs)
        } else {
            self.replay_local(&node, zero, done, observe)?;
            (self.world.course.attempt(), node.path)
        };
        check(
            attempt.text() == node.state.attempt.text(),
            "replay progress diverged",
        )?;
        let terminal = *frames.last().ok_or("empty replay")?;
        check(terminal == node.state.p, "final player diverged on replay")?;
        check(frames[..=zero] == prefix, "launch diverged on replay")?;
        let flights = audit.finish()?;
        if self.feed.enabled {
            self.feed.result(
                &node.vis,
                &frames,
                zero,
                launch_jump,
                done,
                self.stats.steps,
            )?;
        }
        memory::record(
            memory,
            self.frontier.take(),
            inputs,
            zero,
            attempt,
            terminal,
        );
        if self.feed.enabled {
            return Ok(());
        }
        println!(
            "Departure sample {zero}; {} accepted takeoff(s) through departure, no re-landing on pad.",
            usize::from(launch_jump.is_some())
        );
        let timed = &frames[zero..];
        let rides = adviser::rides(timed, 0, self.cmd.gravity);
        // A refined suffix may touch a different set of ramps than the
        // first finish. Count exits on the final observed trajectory only.
        let mut contact = Contact::default();
        let exits = timed
            .windows(2)
            .filter(|pair| {
                contact.update(
                    pair[0],
                    Sample {
                        p: pair[1],
                        ..Sample::default()
                    },
                )
            })
            .count();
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
            exits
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
        let (mut search, start) = Search::open(self, maps, map, route, draw, None)?;
        search.solve(start, width, &mut Session::default())
    }
}

impl Search<'_> {
    fn solve(&mut self, start: Player, width: Option<usize>, memory: &mut Session) -> Result<()> {
        if let Some(node) = self.find(start, width)? {
            return self.report(node, memory);
        }
        let none = "No usable timed line; no verified finish.";
        check(!self.feed.enabled, none)?;
        println!("{none}");
        Ok(())
    }

    /// The best line of one leg from rest, finished or not.
    fn find(&mut self, start: Player, width: Option<usize>) -> Result<Option<Node>> {
        let draw = self.feed.enabled;
        let map = self.world.map;
        let route = self.world.route;
        let target = self.target;
        if !draw {
            println!(
                "{} {route} from rest; no reference input; aim={:?}",
                map.name, target.point
            );
        }
        // Keep explicit widths as reproducible controls. In automatic mode
        // try unused branches before a full restart at the fallback width.
        let mut result: Option<Node> = None;
        let mut partial_target = target;
        let mut finish: Option<Node> = None;
        let widths = match &width {
            Some(w) => std::slice::from_ref(w),
            // Preserve competing approach angles through a series of rings
            // instead of paying for a narrow pass that prunes them early.
            None if target.passage.is_some() => &[56, 24][..],
            None => &[24, 56][..],
        };
        for &w in widths {
            if !draw {
                println!("Searching width {w}...");
            }
            self.target = target;
            self.feed.thin = w != widths[0];
            if let Some(n) = self.pass(start, w, width.is_none() && w == 24)? {
                if n.finished() {
                    if width.is_some() {
                        result = Some(n);
                        break;
                    }
                    // A rescue is extra work, not a substitute for the old
                    // fallback. A first-pass failure must still get its full
                    // width-56 attempt even when we recovered a valid finish.
                    if finish.as_ref().is_none_or(|old| n.elapsed < old.elapsed) {
                        self.checked(&n)?;
                        if w == 24 && self.stats.resumed != 0 {
                            self.stats.recovered_ticks = n.elapsed;
                        }
                        finish = Some(n);
                    }
                    if self.stats.resumed == 0 {
                        break;
                    }
                    continue;
                }
                if result.as_ref().is_none_or(|old| {
                    let key = |node: &Node| {
                        (
                            node.state.attempt.checkpoints(),
                            -self.target.distance(node.state.p),
                        )
                    };
                    key(&n) > key(old)
                }) {
                    partial_target = self.target;
                    result = Some(n);
                }
            }
        }
        if finish.is_none() && result.as_ref().is_some_and(|n| !n.finished()) {
            self.target = partial_target;
        }
        if let Some(winner) = finish {
            self.feed.width = winner.vis.width.max(1);
            self.feed.round = winner.vis.round;
            let before = self.stats.steps;
            result = Some(self.refine(winner)?);
            self.stats.refine_steps = self.stats.steps - before;
        }
        let Stats {
            steps,
            launches,
            exit_forks,
            ..
        } = self.stats;
        if !draw {
            println!("launches={launches} exit_forks={exit_forks} search_steps={steps}");
            if width.is_none() {
                let s = &self.stats;
                println!(
                    "recovered_forks={} recovery_rounds={} recovery_steps={} recovered_ticks={} peak_width={} peak_corridors={} refinement_trials={} refinement_steps={} ticks_saved={}",
                    s.resumed,
                    s.repair_rounds,
                    s.recovery_steps,
                    s.recovered_ticks,
                    s.peak,
                    s.routes,
                    s.refinements,
                    s.refine_steps,
                    s.gained
                );
            }
        }
        Ok(result)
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

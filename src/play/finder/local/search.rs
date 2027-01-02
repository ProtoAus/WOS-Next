// SPDX-License-Identifier: GPL-2.0-or-later
//! Keep distinct approaches to the next real clock boundary. Extra lanes for
//! energy and ramp time let a detour survive the straight-line distance test.
use super::{Game, Target};
use crate::play::surf::{Chart, Moment};
use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{Duration, Instant},
};
use wosnext::{
    Result, V, check,
    commands::Input,
    course::{Attempt, Course},
    labfeed::{
        BOARD, Batch, CUT, DEEP_STEPS, Dot, GROUND, JUMP, LAST, MAX_STEPS, PREVIEW_INTERVAL,
        PREVIEW_PATHS, Phase, ROUNDS,
    },
    labmemory::{MAX_LINES, Mode, Session, Stop},
    simulation::{Cmd, Player},
};

#[cfg(test)]
#[path = "audit_boundary.rs"]
mod audit_boundary;
#[path = "replay.rs"]
mod replay;
use replay::Replay;
#[path = "adapt.rs"]
mod adapt;
#[path = "archive.rs"]
mod archive;
#[path = "crew.rs"]
mod crew;
#[path = "deep.rs"]
mod deep;
#[path = "guided.rs"]
mod guided;
#[path = "learn.rs"]
mod learn;
#[path = "polish.rs"]
mod polish;
#[path = "route.rs"]
mod route;
#[path = "steering.rs"]
mod steering;
pub(super) use crew::Open;
pub(super) use learn::experiment;
pub(super) use route::{cost, describe, scan};

const WIDTH: usize = 48;
const STRIDE: usize = 16;
const RUNUP: usize = 200;
type Leg = (usize, usize);

fn distance(a: V, b: V) -> f32 {
    let [x, y, z] = std::array::from_fn(|i| a[i] - b[i]);
    (x * x + y * y + z * z).sqrt()
}
fn angle(a: f32) -> f32 {
    (a + 180.).rem_euclid(360.) - 180.
}
fn heading(p: Player, at: V) -> f32 {
    (at[1] - p.pos[1]).atan2(at[0] - p.pos[0]).to_degrees()
}

struct Plan {
    leg: Leg,
    start: V,
    launch: V,
    goals: Vec<Vec<V>>,
    timed: bool,
    settles: bool,
    /// For a native rider, whose audit allows one jump off the start and no
    /// landing after it.
    one_hop: bool,
}
impl Plan {
    fn new(game: &Game, leg: Leg) -> Self {
        let mut goals = vec![];
        let mut timed = false;
        let mut settles = false;
        if let Some(c) = &game.course {
            // An explicit bonus placement can be on a different track's start.
            // Even if the selected clock immediately runs, don't certify it.
            timed = !(0..leg.0).any(|track| c.start_contains(track, 1, game.player.pos));
            settles = !c.start_contains(leg.0, leg.1.max(1), game.player.pos);
            goals = c.guide_targets(leg.0);
            // A handover in a different room is often behind a teleport.
            // Prefer the entry face, but still require the clock on landing.
            let gates: Vec<_> = game
                .surf
                .as_ref()
                .unwrap()
                .guide_gates()
                .take(1024)
                .collect();
            for (i, group) in goals.iter_mut().enumerate().take(c.display(0.).stages - 1) {
                let doors: Vec<_> = gates
                    .iter()
                    .filter_map(|&(entry, exit)| {
                        c.start_contains(leg.0, i + 2, exit).then_some(entry)
                    })
                    .take(32)
                    .collect();
                if !doors.is_empty() {
                    *group = doors;
                }
            }
        }
        let (s, c) = game.player.yaw.to_radians().sin_cos();
        Self {
            leg,
            start: game.player.pos,
            launch: [c, s, 0.],
            goals,
            timed,
            settles,
            one_hop: std::env::var(super::super::job::SCOUT).as_deref() == Ok("1"),
        }
    }
    fn clock(&self, game: &Game, index: usize, zero: &mut Option<usize>) -> bool {
        if !self.timed {
            return true;
        }
        let c = game.course.as_ref().unwrap();
        let a = c.attempt();
        if a.leg().0 != self.leg.0
            || a.single() != (self.leg.1 != 0)
            || (self.leg.1 != 0 && a.leg().1 != self.leg.1)
        {
            return false;
        }
        // Some authored restarts drop into the start volume from above. The
        // timer runs for a few ticks, then re-arms on landing. Honor that
        // first re-arm, but never stitch a reset or a warp into a timed run.
        if self.settles
            && index < STRIDE
            && c.waiting()
            && game.player.teleports == 0
            && *zero == Some(0)
        {
            *zero = None;
        }
        if zero.is_none() && index >= RUNUP {
            return false;
        }
        if a.running() {
            zero.get_or_insert(index);
            true
        } else if zero.is_none() {
            c.waiting()
        } else {
            // The course treats both a handover and END as terminal. Only
            // the next stage boundary can complete an intermediate stage.
            let (track, stage) = self.leg;
            let intermediate = stage != 0 && c.restart_target(track, stage + 1).is_some();
            c.finished() && a.handed_over() == intermediate
        }
    }
    /// Whether the way off the start is one that the native audit accepts.
    fn departs(&self, block: &Block, zero: Option<usize>) -> bool {
        if !self.one_hop || block.offset >= zero.unwrap_or(RUNUP) {
            return true;
        }
        let mut hopped = false;
        let line = block.line();
        line.iter()
            .take(zero.unwrap_or(line.len()))
            .all(|(_, dot)| {
                let fine = !hopped || dot.flags & (GROUND | JUMP) == 0;
                hopped |= dot.flags & JUMP != 0;
                fine
            })
    }
    fn next(&self, index: usize, p: Player) -> Option<V> {
        self.goals
            .get(index)?
            .iter()
            .copied()
            .min_by(|a, b| distance(*a, p.pos).total_cmp(&distance(*b, p.pos)))
    }
    fn reset(&self, game: &mut Game) -> Result<()> {
        if self.goals.is_empty() {
            game.restart();
        } else {
            game.course.as_mut().unwrap().reset();
            game.place(self.leg.0, self.leg.1.max(1), self.leg != (0, 0))?;
        }
        Ok(())
    }
}

// A chain of small command blocks avoids duplicating every prefix per branch.
struct Block {
    offset: usize,
    previous: Option<Arc<Block>>,
    ticks: Vec<(Input, Dot)>,
}
impl Block {
    fn len(&self) -> usize {
        self.offset + self.ticks.len()
    }
    fn line(&self) -> Vec<(Input, Dot)> {
        let mut blocks = vec![self];
        while let Some(prev) = &blocks.last().unwrap().previous {
            blocks.push(prev);
        }
        blocks
            .into_iter()
            .rev()
            .flat_map(|block| block.ticks.iter().copied())
            .collect()
    }
    fn tail(&self) -> Vec<V> {
        let start = self
            .ticks
            .iter()
            .rposition(|(_, dot)| dot.flags & CUT != 0)
            .unwrap_or(0);
        self.ticks[start..].iter().map(|(_, dot)| dot.pos).collect()
    }
}

struct Node {
    // Zero for the cold search; otherwise the reconstructed seed's lane.
    origin: usize,
    p: Player,
    state: Arc<Moment>,
    attempt: Option<Attempt>,
    block: Arc<Block>,
    zero: Option<usize>,
    gate: usize,
    boards: usize,
    /// Way left along the plan, when there is one.
    way: f32,
    /// Energy and the landing ahead: what an archive keeps per place.
    worth: f32,
    /// Way left where the predicted flight comes nearest.
    reach: f32,
    /// Not about to fall out of reach of everything.
    alive: bool,
    score: [f32; 7],
    preference: f32,
}
impl Node {
    fn save(
        game: &Game,
        block: Block,
        zero: Option<usize>,
        boards: usize,
        plan: &Plan,
        retry: bool,
    ) -> Result<Self> {
        let p = game.player;
        let gate =
            game.course
                .as_ref()
                .filter(|_| plan.timed)
                .map_or(plan.leg.1.saturating_sub(1), |c| {
                    let d = c.display(0.);
                    d.stage - 1 + d.gates
                });
        let speed = p.speed();
        let projected = std::array::from_fn(|i| p.pos[i] + 0.25 * p.vel[i]);
        let goal = plan.next(gate, p);
        let progress = goal.map_or_else(
            || distance(plan.start, p.pos) - 0.85 * (plan.start[2] - p.pos[2]).max(0.),
            |at| -0.65 * distance(at, p.pos) - 0.35 * distance(at, projected),
        );
        let energy = speed + 0.25 * p.vel[2] + 0.35 * (p.pos[2] - plan.start[2]);
        // An opening drop can face directly away from the first split.
        // Reserve a lane for the direction the map author spawned us in.
        let setup = if boards == 0 && gate == 0 {
            let along = |i: usize| (projected[i] - plan.start[i]) * plan.launch[i];
            speed + 1.5 * (along(0) + along(1)).clamp(-600., 900.)
        } else {
            // Hold a high exit as well as the fastest line. A low board may
            // be fast but unable to clear the next wall or gap.
            p.pos[2] + 0.65 * p.vel[2] + 0.35 * speed + 0.12 * progress
        };
        let ride = (boards as f32) * 3. + 0.5 * speed + 140. * (p.boarding != 0) as u8 as f32;
        // Estimate how much distance a launch buys before dropping to the
        // next landing height. Clamp the drop so deep maps don't reward dives.
        let [range, carry] = goal.map_or([energy, progress], |at| {
            let [x, y, z] = std::array::from_fn(|i| at[i] - p.pos[i]);
            let [u, v, w] = p.vel;
            let closing = (x * u + y * v) / x.hypot(y).max(1.);
            let flight = (w + (w * w - 1600. * z.clamp(-500., 0.)).sqrt()) / 800.;
            [
                progress + 0.5 * closing + 0.4 * speed + 0.45 * speed * flight.min(1.6) + 0.3 * w,
                progress
                    + 0.55 * speed
                    + 0.65 * w
                    + 0.55 * (p.pos[2] - plan.start[2])
                    + 0.25 * closing,
            ]
        });
        Ok(Self {
            origin: 0,
            preference: 0.,
            p,
            state: Arc::new(game.surf.as_ref().unwrap().moment()?),
            attempt: game.course.as_ref().map(Course::attempt),
            block: Arc::new(block),
            zero,
            gate,
            boards,
            way: f32::INFINITY,
            worth: 0.,
            reach: f32::INFINITY,
            alive: true,
            score: [
                progress + 0.12 * energy + 0.08 * ride,
                energy,
                ride + 0.08 * progress,
                setup,
                range,
                carry,
                if retry {
                    landing(game, p, goal) + progress + 0.35 * speed
                } else {
                    0.
                },
            ],
        })
    }
    fn restore(&self, game: &mut Game) -> Result<()> {
        game.player = self.p;
        game.surf.as_mut().unwrap().resume(&self.state);
        if let Some(a) = self.attempt {
            check(game.course.as_mut().unwrap().restore(a), "bad guide branch")?;
        }
        Ok(())
    }
    fn cell(&self) -> (usize, [i32; 3], [i32; 3], bool) {
        (
            self.gate,
            self.p.pos.map(|v| (v / 48.).floor() as i32),
            self.p.vel.map(|v| (v / 96.).round() as i32),
            self.p.grounded != 0,
        )
    }
}

// A cheap ballistic probe for the recovery pass. Collisions, triggers and
// clock changes still come exclusively from movement and the final replay.
fn landing(game: &Game, p: Player, goal: Option<V>) -> f32 {
    let Some(hulls) = game.scenery() else {
        return 0.;
    };
    if p.grounded != 0 || p.boarding != 0 {
        return 0.;
    }
    let mut from = p.pos;
    from[2] += 12.;
    for i in 1..=8 {
        let t = i as f32 * 0.2;
        let mut to = std::array::from_fn(|j| p.pos[j] + t * p.vel[j]);
        to[2] += 12. - 400. * t * t;
        if let Some((pos, n)) = hulls.visual_contact(from, to) {
            if (0.1..0.7).contains(&n[2]) {
                return 1200. - t * 120.
                    + goal.map_or(0., |g| (distance(g, p.pos) - distance(g, pos)) * 0.45);
            }
            return -500. + t * 240.;
        }
        from = to;
    }
    0.
}

fn choose(
    candidates: Vec<Node>,
    retry: bool,
    preview: bool,
    ranked: bool,
    width: usize,
) -> (Vec<Node>, Vec<Vec<V>>) {
    let mut cells = BTreeSet::new();
    // Sort once per objective, rather than rescanning every candidate for
    // each slot in the wider beam. Timer progress always wins.
    let mut lanes: Vec<_> = (0..if ranked || retry { 7 } else { 5 })
        .chain(ranked.then_some(7))
        .map(|lane| {
            let mut ids: Vec<_> = (0..candidates.len()).collect();
            ids.sort_by(|&a, &b| {
                let a = &candidates[a];
                let b = &candidates[b];
                (b.gate, b.zero.is_some())
                    .cmp(&(a.gate, a.zero.is_some()))
                    .then_with(|| (lane == 3 && b.boards > 0).cmp(&(lane == 3 && a.boards > 0)))
                    .then_with(|| {
                        if lane == 7 {
                            b.preference.total_cmp(&a.preference)
                        } else {
                            b.score[lane].total_cmp(&a.score[lane])
                        }
                    })
            });
            ids.into_iter()
        })
        .collect();
    let mut nodes: Vec<_> = candidates.into_iter().map(Some).collect();
    let mut beam = vec![];
    // Progress, energy, ride, setup, range, carry, landing, respectively.
    let cycle: &[usize] = if ranked && retry {
        &[0, 3, 4, 6, 1, 2, 5, 7, 3, 5, 6]
    } else if ranked {
        &[0, 3, 4, 1, 2, 7, 4, 3]
    } else if retry {
        &[0, 3, 4, 6, 1, 2, 5, 4, 3, 5, 6]
    } else {
        &[0, 3, 4, 1, 2, 0, 4, 3]
    };
    // Different saved arrivals can be a whole transfer apart. Give each a
    // continuation before the progress objective fills the remaining slots.
    if nodes[0].as_ref().unwrap().origin != 0 {
        let mut origins = BTreeSet::new();
        for &i in lanes[0].as_slice() {
            let n = nodes[i].as_ref().unwrap();
            if !origins.contains(&n.origin) && cells.insert(n.cell()) {
                origins.insert(n.origin);
                beam.push(nodes[i].take().unwrap());
            }
        }
    }
    if retry {
        // Don't spend the entire second attempt in the same corridor.
        let mut sectors = BTreeSet::new();
        for &i in lanes[0].as_slice() {
            let Some(n) = &nodes[i] else { continue };
            let sign = (n.p.vel[1].atan2(n.p.vel[0]) / std::f32::consts::FRAC_PI_8).round() as i32;
            if sectors.insert((
                n.p.pos.map(|v| (v / 256.).floor() as i32),
                sign,
                n.p.boarding != 0,
            )) && cells.insert(n.cell())
            {
                beam.push(nodes[i].take().unwrap());
                if beam.len() >= width / 3 {
                    break;
                }
            }
        }
    }
    for lane in cycle.iter().copied().cycle().take(width - beam.len()) {
        let Some(id) =
            lanes[lane].find(|&i| nodes[i].as_ref().is_some_and(|n| cells.insert(n.cell())))
        else {
            break;
        };
        beam.push(nodes[id].take().unwrap());
    }
    let pruned = nodes
        .iter()
        .flatten()
        .take(if preview { PREVIEW_PATHS } else { 0 })
        .map(|n| n.block.tail())
        .filter(|v| v.len() >= 2)
        .collect();
    (beam, pruned)
}

#[derive(Clone, Copy)]
enum Move {
    Towards(V),
    Run(f32, usize),
    Side(f32, usize),
    Build(f32),
    Carve(f32, usize),
    Exit(f32, usize),
    /// Like Towards, but strafes on once aligned: every tick gains speed.
    Weave(V),
    /// A gentle turn at full gain: one tick in `n` strafes the other way.
    Arc(f32, usize),
    Coast,
}
impl Move {
    fn input(self, p: Player, i: usize) -> Result<Input> {
        let (wish, forward, jump) = self.wish(p, i);
        wosnext::labsteer::drive(
            p,
            wish,
            Cmd {
                forward,
                jump: i32::from(jump),
                ..Default::default()
            },
        )
    }
    fn wish(self, p: Player, i: usize) -> (f32, f32, bool) {
        let v = p.vel[1].atan2(p.vel[0]).to_degrees();
        let (yaw, forward, jump) = match self {
            Self::Towards(at) => {
                let yaw = heading(p, at);
                let d = angle(yaw - v);
                let wish = if p.grounded != 0 || p.speed() < 20. {
                    yaw
                } else if d.abs() < 1. {
                    v
                } else {
                    v + d.signum() * 90.
                };
                (wish, 450., false)
            }
            Self::Run(yaw, jump) => (yaw, 450., i >= jump),
            Self::Side(sign, until) if i < until => (v + sign * 90., 450., false),
            Self::Carve(sign, until) if i < until => (v + sign * 96., 450., false),
            Self::Build(sign) => (v + if i % 2 == 0 { sign } else { -sign } * 90., 450., false),
            Self::Exit(turn, delay) if i >= delay => (v + turn, 450., false),
            Self::Weave(at) => {
                let yaw = heading(p, at);
                let side = angle(yaw - v);
                let slow = p.grounded != 0 || p.speed() < 20.;
                let wish = if slow { yaw } else { v + 90f32.copysign(side) };
                (wish, 450., false)
            }
            Self::Arc(sign, n) => {
                let back = if i % n == n - 1 { -1. } else { 1. };
                (v + sign * back * 90., 450., false)
            }
            _ => (v, 0., false),
        };
        (angle(yaw), forward, jump)
    }
}
fn actions(n: &Node, plan: &Plan, launching: bool, retry: bool, generation: u32) -> Vec<Move> {
    let p = n.p;
    let mut moves = vec![Move::Coast];
    if let Some(at) = plan.next(n.gate, p) {
        moves.push(Move::Towards(at));
        if launching || p.grounded != 0 {
            moves.push(Move::Run(heading(p, at), 4));
        }
    }
    if launching || p.grounded != 0 || p.speed() < 30. {
        let spawn = plan.launch[1].atan2(plan.launch[0]).to_degrees();
        for offset in [0., -20., 20.] {
            moves.push(Move::Run(spawn + offset, STRIDE));
            moves.push(Move::Run(spawn + offset, 5));
        }
        let yaw = if p.speed() < 30. {
            p.yaw
        } else {
            p.vel[1].atan2(p.vel[0]).to_degrees()
        };
        for offset in [0., -40., 40., -90., 90., 180.] {
            moves.push(Move::Run(yaw + offset, STRIDE));
        }
        for delay in [0, 7, 13] {
            moves.push(Move::Run(yaw, delay));
        }
    }
    if n.origin != 0 {
        // Explore both sides of the launch with a different onset and yaw
        // each generation, including seeds just before a board contact.
        let phase = generation.wrapping_mul(7).wrapping_add(n.origin as u32);
        let delay = phase as usize % STRIDE;
        let turn = 87. + (phase % 13) as f32;
        for sign in [-1., 1.] {
            moves.push(Move::Exit(sign * turn, delay));
            if p.grounded != 0 {
                moves.push(Move::Run(p.yaw + sign * (turn - 82.), delay));
            }
        }
    }
    if !launching {
        for side in [-1., 1.] {
            moves.push(Move::Build(side));
            if p.boarding != 0 {
                if !retry {
                    for ticks in [2, 5, 10] {
                        moves.push(Move::Carve(side, ticks));
                    }
                    continue;
                }
                // Vary the onset as well as duration of a hard exit turn.
                for delay in [0, STRIDE / 3, STRIDE * 2 / 3] {
                    moves.push(Move::Exit(side * 92., delay));
                    moves.push(Move::Exit(side * 96., delay));
                }
            }
        }
        for ticks in [3, STRIDE / 2, STRIDE] {
            for side in [-1., 1.] {
                moves.push(Move::Side(side, ticks));
                if p.boarding != 0 || ticks == 3 {
                    moves.push(Move::Carve(side, ticks));
                }
            }
        }
    }
    moves
}

// Branching bypasses presentation state only. Final acceptance repeats every
// command via Game::step from a clean restart, never from a snapshot.
fn advance(game: &mut Game, input: Input) -> Dot {
    let mut cmd = game.cmd;
    input.apply(&mut game.player, &mut cmd);
    let before = game.player;
    let jumped = game
        .surf
        .as_mut()
        .unwrap()
        .step(&mut game.player, cmd, None);
    let takeoff = if let Some(c) = &mut game.course {
        let first = jumped && c.first_jump(before.pos);
        c.tick(&before, &game.player, cmd.dt);
        first
    } else {
        jumped
    };
    Dot::sample(
        &game.player,
        game.player.teleports != before.teleports,
        takeoff,
    )
}

struct Line {
    block: Arc<Block>,
    zero: Option<usize>,
    score: f32,
    gate: usize,
    finish: Option<usize>,
}
impl Line {
    fn partial(n: &Node) -> Self {
        Self {
            block: n.block.clone(),
            zero: n.zero,
            gate: n.gate,
            score: n.score[0] + (n.boards.min(96) as f32) * 0.6,
            finish: None,
        }
    }
    fn beats(&self, old: &Self) -> bool {
        match (self.finish, old.finish) {
            (Some(a), Some(b)) => a < b,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => {
                (self.gate, self.zero.is_some(), self.score)
                    > (old.gate, old.zero.is_some(), old.score)
            }
        }
    }
}

struct Budget {
    deadline: Instant,
    preview_at: Instant,
    limit: u32,
    steps: u32,
    round: u32,
}
impl Budget {
    fn available(&self, cost: u32) -> bool {
        self.steps + cost <= self.limit && Instant::now() < self.deadline
    }
}

struct Search<'a> {
    budget: Budget,
    memory: &'a mut Session,
    alternatives: Vec<Line>,
}
impl Search<'_> {
    fn rebuild(
        &mut self,
        game: &mut Game,
        plan: &Plan,
        replay: Replay,
    ) -> Result<(Line, Vec<Node>)> {
        let saved = &self.memory.saved;
        let extra = replay.backtracks();
        let finish = replay.finish;
        let node = replay.node(game, plan)?;
        let incumbent = Line {
            finish,
            ..Line::partial(&node)
        };
        let mut beam = vec![];
        if finish.is_none() && node.block.len() < LAST {
            beam.push(node);
        }
        // A result saved without alternates can still backtrack along its
        // verified approach. Never branch from the terminal state itself.
        let mut used = vec![saved[0].inputs.as_slice()];
        for prefix in saved.iter().take(MAX_LINES).skip(1).chain(&extra) {
            if beam.len() >= MAX_LINES || !self.budget.available(1) {
                break;
            }
            if prefix.finished
                || prefix.inputs.len() >= LAST
                || used.contains(&prefix.inputs.as_slice())
            {
                continue;
            }
            if let Ok(replay) = Replay::load(game, plan, prefix, &mut self.budget) {
                beam.push(replay.node(game, plan)?);
                used.push(prefix.inputs.as_slice());
            }
        }
        for (i, node) in beam.iter_mut().enumerate() {
            node.origin = i + 1;
        }
        Ok((incumbent, beam))
    }

    fn result(self, game: &mut Game, plan: &Plan, line: Line) -> Result<Batch> {
        let Self {
            mut budget,
            memory,
            alternatives,
        } = self;
        let remember = memory.mode != Mode::Off && line.zero.is_some();
        let mut variants = vec![];
        if remember {
            // Optional alternatives must reproduce from the pad within the
            // search budget, unlike the mandatory final acceptance replay.
            for other in alternatives {
                if variants.len() >= MAX_LINES / 2 || !budget.available(other.block.len() as u32) {
                    break;
                }
                if let Ok(replay) = Replay::verify(game, plan, &other, Some(&mut budget))
                    && let Some(saved) = replay.saved()
                {
                    variants.push(saved);
                }
            }
        }
        // The mandatory, independent replay remains last, including when the
        // incumbent survived both passes. The displayed samples and the saved
        // time, stage, gates and player all come from this same replay.
        let replay = Replay::verify(game, plan, &line, None)?;
        if remember && let Some(saved) = replay.saved() {
            variants.retain(|v| !saved.inputs.starts_with(&v.inputs));
            memory.output.push(saved);
            let mut cuts = replay.backtracks();
            let secondary = cuts.split_off(cuts.len().min(MAX_LINES / 2));
            for prefix in cuts.into_iter().chain(variants).chain(secondary) {
                if memory.output.len() == MAX_LINES {
                    break;
                }
                if !memory.output.iter().any(|p| p.inputs == prefix.inputs) {
                    memory.output.push(prefix);
                }
            }
        }
        if !plan.timed || line.zero.is_none() {
            memory.stop = Stop::Practice;
        } else if line.finish.is_some() {
            memory.stop = Stop::Finish;
        }
        Ok(replay.batch(&budget))
    }
}

pub(super) fn deep_requested(memory: &Session) -> bool {
    memory.mode == Mode::Fresh && std::env::var("WOS_LAB_DEEP").as_deref() == Ok("1")
}

pub(super) fn solve(
    game: &mut Game,
    target: Target,
    memory: &mut Session,
    deep_map: Option<(Chart, Arc<Open>)>,
    mut send: impl FnMut(Batch) -> Result<()>,
) -> Result<()> {
    memory.output.clear();
    memory.resumed = 0;
    memory.stop = Stop::Unknown;
    let leg = target.leg();
    if let Some(course) = &mut game.course {
        course.reset();
        game.place(leg.0, leg.1.max(1), leg != (0, 0))?;
    } else {
        game.restart();
    }
    let mut plan = Plan::new(game, leg);
    let now = Instant::now();
    let deep = deep_requested(memory);
    let deadline = now + Duration::from_secs(if deep { 640 } else { 55 });
    let mut search = Search {
        budget: Budget {
            deadline,
            preview_at: now,
            limit: MAX_STEPS,
            steps: 0,
            round: 0,
        },
        memory,
        alternatives: vec![],
    };
    let mut best = None;
    if matches!(search.memory.mode, Mode::Watch | Mode::Resume) {
        let saved = search.memory.saved.first().ok_or("no saved guide")?;
        let replay = Replay::load(game, &plan, saved, &mut search.budget)?;
        if search.memory.mode == Mode::Watch {
            search.memory.stop = Stop::Replay;
            search
                .memory
                .output
                .push(replay.saved().ok_or("missing departure")?);
            return send(replay.batch(&search.budget));
        }
        // Reserve a cold pass: even a full bank of prefixes in the wrong
        // corridor cannot take the entire wall or movement budget.
        search.budget.deadline = now + Duration::from_secs(32);
        search.budget.limit = MAX_STEPS * 3 / 5;
        let (mut incumbent, beam) = search.rebuild(game, &plan, replay)?;
        if !beam.is_empty()
            && let Some(other) = explore(game, &plan, &mut send, &mut search, true, beam)?
            && other.beats(&incumbent)
        {
            incumbent = other;
        }
        best = Some(incumbent);
        search.budget.deadline = deadline;
        search.budget.limit = MAX_STEPS;
        plan.reset(game)?;
    }
    if plan.timed
        && deep
        && let Some((chart, open)) = deep_map
        && let Some(course) = &game.course
    {
        let first = leg.1.saturating_sub(1);
        let planner = route::Planner::new(chart, course, leg.0, first, game.player.pos);
        // Leave the older passes enough of everything to do what they could
        // do before there was a plan.
        let time = if plan.one_hop { 390 } else { 570 };
        search.budget.deadline = now + Duration::from_secs(time);
        search.budget.limit = DEEP_STEPS - MAX_STEPS;
        let crew = crew::Crew::new(Some(open), leg);
        best = guided::explore(game, &plan, &planner, &crew, &mut send, &mut search)?;
        search.budget.deadline = deadline;
        search.budget.limit = DEEP_STEPS;
        // A scout's line is ridden again by the native worker, which has its
        // own search to fall back on.
        if let Some(line) = best.take_if(|l| l.finish.is_some() || plan.one_hop) {
            return send(search.result(game, &plan, line)?);
        }
        plan.reset(game)?;
    }
    if plan.timed
        && deep
        && let Some(line) = deep::explore(game, &plan, &mut send, &mut search)?
        && best
            .as_ref()
            .is_none_or(|old| line.finish.is_some() || line.gate > old.gate)
    {
        best = Some(line);
    }
    if deep && let Some(line) = best.take_if(|line| line.zero.is_some()) {
        return send(search.result(game, &plan, line)?);
    }
    // Off and Fresh use the original steering menus and pass order. Resume
    // spends the recovery pass on the reconstructed bank instead.
    for retry in [false, true] {
        if retry {
            if !plan.timed
                || search.memory.mode == Mode::Resume
                || best.as_ref().is_none_or(|line| line.finish.is_some())
                || !search.budget.available(STRIDE as u32)
            {
                break;
            }
            plan.reset(game)?;
        }
        if let Some(other) = explore(game, &plan, &mut send, &mut search, retry, vec![])?
            && best.as_ref().is_none_or(|line| other.beats(line))
        {
            best = Some(other);
        }
    }
    let line = if let Some(line) = best {
        line
    } else {
        // Overlapping pads can arm another clock. Practice from the selected
        // pad, never borrowing that clock's finish or saving its commands.
        check(plan.timed, "no guide launch")?;
        plan.reset(game)?;
        plan.timed = false;
        explore(game, &plan, &mut send, &mut search, false, vec![])?.ok_or("no practice launch")?
    };
    send(search.result(game, &plan, line)?)
}

fn explore(
    game: &mut Game,
    plan: &Plan,
    send: &mut impl FnMut(Batch) -> Result<()>,
    search: &mut Search,
    retry: bool,
    beam: Vec<Node>,
) -> Result<Option<Line>> {
    explore_with(game, plan, send, search, retry, beam, &mut None)
}
fn explore_with(
    game: &mut Game,
    plan: &Plan,
    send: &mut impl FnMut(Batch) -> Result<()>,
    search: &mut Search,
    retry: bool,
    mut beam: Vec<Node>,
    study: &mut Option<learn::Study>,
) -> Result<Option<Line>> {
    let warm = !beam.is_empty();
    let budget = &mut search.budget;
    let memory = &mut search.memory;
    let base = search.alternatives.len();
    if !warm {
        beam.push(Node::save(
            game,
            Block {
                offset: 0,
                previous: None,
                ticks: vec![],
            },
            None,
            0,
            plan,
            retry,
        )?);
    }
    let mut best: Option<Line> = None;
    let timed = plan.timed;
    let mut stale = 0;
    memory.stop = Stop::Horizon;
    for round in 0..ROUNDS {
        let mut next = vec![];
        let mut improved = false;
        let mut capped = false;
        'expand: for n in &beam {
            let offset = n.block.len();
            let span = STRIDE.min(LAST - offset);
            if span == 0 {
                capped = true;
                continue;
            }
            let mut siblings = learn::Siblings::new(study, n, plan);
            for (action_index, action) in actions(n, plan, offset == 0, retry, memory.generation)
                .into_iter()
                .enumerate()
            {
                if !budget.available(span as u32) {
                    memory.stop = if budget.steps + span as u32 > budget.limit {
                        Stop::Steps
                    } else {
                        Stop::Timeout
                    };
                    break 'expand;
                }
                let before_children = next.len();
                n.restore(game)?;
                if warm && round == 0 && action_index == 0 {
                    memory.resumed += 1;
                }
                let mut block = Block {
                    offset,
                    previous: Some(n.block.clone()),
                    ticks: Vec::with_capacity(STRIDE),
                };
                let mut zero = n.zero;
                let mut boards = n.boards;
                let mut finished = false;
                for i in 0..span {
                    let input = action.input(game.player, i)?;
                    let dot = advance(game, input);
                    budget.steps += 1;
                    let index = offset + i;
                    if !plan.clock(game, index, &mut zero) {
                        break;
                    }
                    block.ticks.push((input, dot));
                    boards += usize::from(game.player.boarding != 0);
                    if timed && game.course.as_ref().is_some_and(Course::finished) {
                        finished = true;
                        break;
                    }
                }
                if finished
                    && let Some(z) = zero
                    && !block.ticks.is_empty()
                {
                    let ticks = block.len() - 1 - z;
                    if best
                        .as_ref()
                        .and_then(|b| b.finish)
                        .is_none_or(|old| ticks < old)
                    {
                        improved = true;
                        best = Some(Line {
                            block: Arc::new(block),
                            zero,
                            gate: n.gate,
                            score: 0.,
                            finish: Some(ticks),
                        });
                    }
                } else if block.ticks.len() == span {
                    let mut node = Node::save(game, block, zero, boards, plan, retry)?;
                    node.origin = n.origin;
                    let line = Line::partial(&node);
                    if best.as_ref().is_none_or(|b| line.beats(b)) {
                        best = Some(line);
                        improved = true;
                    }
                    next.push(node);
                }
                if let Some(s) = &mut siblings {
                    s.observe(
                        action,
                        n,
                        &next,
                        before_children,
                        finished,
                        game.cmd.gravity,
                    )?;
                }
            }
            if let (Some(s), Some(state)) = (siblings, study.as_mut()) {
                s.finish(state, &mut next);
            }
        }
        budget.round = (round + 1) as u32;
        stale = if improved { 0 } else { stale + 1 };
        if let Some(finish) = best.as_ref().and_then(|b| b.finish) {
            // Cold peers share a depth. In a mixed-depth beam a seed near
            // END can finish on the first block; give earlier arrivals a
            // chance until their next tick cannot improve that time.
            if warm {
                next.retain(|n| n.zero.is_some_and(|z| n.block.len() - z < finish));
            }
            if !warm || next.is_empty() {
                memory.stop = Stop::Finish;
                break;
            }
        }
        if matches!(memory.stop, Stop::Steps | Stop::Timeout) {
            break;
        }
        if next.is_empty() {
            memory.stop = if capped {
                Stop::Horizon
            } else {
                Stop::Exhausted
            };
            break;
        }
        if stale >= 32 || (!timed && round >= 47) {
            memory.stop = Stop::Stalled;
            break;
        }
        let preview = Instant::now() >= budget.preview_at;
        let (kept, pruned) = choose(
            next,
            retry,
            preview,
            study.as_ref().is_some_and(|s| s.ranked()),
            WIDTH,
        );
        beam = kept;
        if timed && improved && memory.mode != Mode::Off {
            // The selected beam already removed near-duplicate position and
            // velocity cells. Keep some competing arrivals at the frontier.
            search.alternatives.truncate(base);
            search.alternatives.extend(
                beam.iter()
                    .skip(1)
                    .filter(|n| n.zero.is_some() && n.block.len() < LAST)
                    .take(3)
                    .map(Line::partial),
            );
        }
        if preview {
            let lead = &beam[0];
            send(Batch {
                phase: if !warm && round == 0 {
                    Phase::Launch
                } else {
                    Phase::Search
                },
                width: WIDTH as u32,
                round: budget.round,
                steps: budget.steps,
                kept: beam.len() as u32,
                zero: lead.zero.unwrap_or(0),
                lead: lead.block.line().into_iter().map(|(_, dot)| dot).collect(),
                paths: beam
                    .iter()
                    .skip(1)
                    .take(PREVIEW_PATHS)
                    .map(|n| n.block.tail())
                    .filter(|v| v.len() >= 2)
                    .collect(),
                pruned,
            })?;
            budget.preview_at = Instant::now() + PREVIEW_INTERVAL;
        }
    }
    Ok(best)
}

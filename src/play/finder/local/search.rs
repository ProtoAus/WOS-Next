// SPDX-License-Identifier: GPL-2.0-or-later
//! Keep distinct approaches to the next real clock boundary. Extra lanes for
//! energy and ramp time let a detour survive the straight-line distance test.
use super::{Game, Target};
use crate::play::surf::Moment;
use std::{
    collections::BTreeSet,
    rc::Rc,
    time::{Duration, Instant},
};
use wosnext::{
    Result, V, check,
    commands::Input,
    course::{Attempt, Course},
    labfeed::{Batch, CUT, Dot, Phase},
    simulation::{Cmd, Player},
};

const WIDTH: usize = 16;
const STRIDE: usize = 16;
const ROUNDS: usize = 96;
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
    goals: Vec<Vec<V>>,
    timed: bool,
    settles: bool,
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
        Self {
            leg,
            start: game.player.pos,
            goals,
            timed,
            settles,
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
            c.finished()
        }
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
    previous: Option<Rc<Block>>,
    ticks: Vec<(Input, Dot)>,
}
impl Block {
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
    p: Player,
    state: Moment,
    attempt: Option<Attempt>,
    block: Rc<Block>,
    zero: Option<usize>,
    gate: usize,
    boards: usize,
    score: [f32; 3],
}
impl Node {
    fn save(
        game: &Game,
        block: Block,
        zero: Option<usize>,
        boards: usize,
        plan: &Plan,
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
        let progress = plan.next(gate, p).map_or_else(
            || distance(plan.start, p.pos) - 0.85 * (plan.start[2] - p.pos[2]).max(0.),
            |at| -0.65 * distance(at, p.pos) - 0.35 * distance(at, projected),
        );
        let energy = speed + 0.25 * p.vel[2] + 0.35 * (p.pos[2] - plan.start[2]);
        let ride = (boards as f32) * 3. + 0.5 * speed + 140. * (p.boarding != 0) as u8 as f32;
        Ok(Self {
            p,
            state: game.surf.as_ref().unwrap().moment()?,
            attempt: game.course.as_ref().map(Course::attempt),
            block: Rc::new(block),
            zero,
            gate,
            boards,
            score: [
                progress + 0.12 * energy + 0.08 * ride,
                energy,
                ride + 0.08 * progress,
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
    fn beats(&self, other: &Self, lane: usize) -> bool {
        (self.gate, self.zero.is_some()) > (other.gate, other.zero.is_some())
            || ((self.gate, self.zero.is_some()) == (other.gate, other.zero.is_some())
                && self.score[lane] > other.score[lane])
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

fn choose(mut candidates: Vec<Node>) -> (Vec<Node>, Vec<Vec<V>>) {
    let mut cells = BTreeSet::new();
    let mut beam = vec![];
    for i in 0..WIDTH {
        let lane = [0, 0, 1, 2][i % 4];
        let Some(best) = (0..candidates.len())
            .filter(|&j| !cells.contains(&candidates[j].cell()))
            .reduce(|a, b| {
                if candidates[b].beats(&candidates[a], lane) {
                    b
                } else {
                    a
                }
            })
        else {
            break;
        };
        let node = candidates.swap_remove(best);
        cells.insert(node.cell());
        beam.push(node);
    }
    let pruned = candidates
        .iter()
        .take(8)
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
    Coast,
}
impl Move {
    fn input(self, p: Player, i: usize) -> Result<Input> {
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
            _ => (v, 0., false),
        };
        Input::capture(
            [0., angle(yaw)],
            &Cmd {
                forward,
                jump: i32::from(jump),
                ..Default::default()
            },
        )
    }
}
fn actions(n: &Node, plan: &Plan, launching: bool) -> Vec<Move> {
    let p = n.p;
    let mut moves = vec![Move::Coast];
    if let Some(at) = plan.next(n.gate, p) {
        moves.push(Move::Towards(at));
        if launching || p.grounded != 0 {
            moves.push(Move::Run(heading(p, at), 4));
        }
    }
    if launching || p.grounded != 0 || p.speed() < 30. {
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
    if !launching {
        for ticks in [3, 8, STRIDE] {
            for side in [-1., 1.] {
                moves.push(Move::Side(side, ticks));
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
    block: Rc<Block>,
    zero: Option<usize>,
    score: f32,
    gate: usize,
    finish: Option<usize>,
}
impl Line {
    fn replay(&self, game: &mut Game, plan: &Plan) -> Result<Vec<Dot>> {
        plan.reset(game)?;
        let mut cmd = game.cmd;
        let mut lead = vec![];
        let mut zero = None;
        let mut finish = None;
        for (input, dot) in self.block.line() {
            check(finish.is_none(), "input after guide finish")?;
            let before = game.player;
            input.apply(&mut game.player, &mut cmd);
            let first = game.step_observed(cmd, None, false);
            // Free-play HUD reports only the very first jump. The preview
            // marks every accepted takeoff, not every held jump command.
            let takeoff = if game.course.is_some() {
                first
            } else {
                dot.flags & wosnext::labfeed::JUMP != 0
            };
            let actual = Dot::sample(
                &game.player,
                game.player.teleports != before.teleports,
                takeoff,
            );
            check(actual == dot, "guide diverged on replay")?;
            if plan.timed {
                check(
                    plan.clock(game, lead.len(), &mut zero),
                    "guide left selected route",
                )?;
                let c = game.course.as_ref().unwrap();
                let ticks = zero.map(|z| lead.len() - z);
                check(
                    c.attempt().clock() == ticks.map(|n| n as f64 * f64::from(cmd.dt)),
                    "wrong guide time",
                )?;
                if c.finished() {
                    finish = Some(ticks.ok_or("missing departure")?);
                }
            }
            lead.push(dot);
        }
        check(
            zero == self.zero && finish == self.finish,
            "guide timer mismatch",
        )?;
        Ok(lead)
    }
}

pub(super) fn solve(
    game: &mut Game,
    target: Target,
    mut send: impl FnMut(Batch) -> Result<()>,
) -> Result<()> {
    let leg = target.leg();
    if let Some(course) = &mut game.course {
        course.reset();
        game.place(leg.0, leg.1.max(1), leg != (0, 0))?;
    } else {
        game.restart();
    }
    let mut plan = Plan::new(game, leg);
    if let Some(result) = pass(game, &plan, &mut send)? {
        return send(result);
    }
    // Overlapping pads can switch a bonus to Main, or a falling Stage 1
    // restart can arm the full track. If every launch immediately loses its
    // selected clock, replay an untimed practice line from that very same
    // pad, still aiming at its intended exit. Never borrow the other finish.
    check(plan.timed, "no guide launch")?;
    plan.reset(game)?;
    plan.timed = false;
    let practice = pass(game, &plan, &mut send)?.ok_or("no practice launch")?;
    send(practice)
}

fn pass(
    game: &mut Game,
    plan: &Plan,
    send: &mut impl FnMut(Batch) -> Result<()>,
) -> Result<Option<Batch>> {
    let mut beam = vec![Node::save(
        game,
        Block {
            previous: None,
            ticks: vec![],
        },
        None,
        0,
        plan,
    )?];
    let mut best: Option<Line> = None;
    let mut steps = 0;
    let mut last = 0;
    let deadline = Instant::now() + Duration::from_secs(55);
    let timed = plan.timed;
    let mut stale = 0;
    for round in 0..ROUNDS {
        if Instant::now() >= deadline && best.is_some() {
            break;
        }
        let mut next = vec![];
        let mut improved = false;
        'expand: for n in &beam {
            for action in actions(n, plan, round == 0) {
                if best.is_some() && Instant::now() >= deadline {
                    break 'expand;
                }
                n.restore(game)?;
                let mut block = Block {
                    previous: Some(n.block.clone()),
                    ticks: Vec::with_capacity(STRIDE),
                };
                let mut zero = n.zero;
                let mut boards = n.boards;
                let mut finished = false;
                for i in 0..STRIDE {
                    let input = action.input(game.player, i)?;
                    let dot = advance(game, input);
                    steps += 1;
                    let index = round * STRIDE + i;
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
                    let ticks = round * STRIDE + block.ticks.len() - 1 - z;
                    if best
                        .as_ref()
                        .and_then(|b| b.finish)
                        .is_none_or(|old| ticks < old)
                    {
                        best = Some(Line {
                            block: Rc::new(block),
                            zero,
                            gate: n.gate,
                            score: 0.,
                            finish: Some(ticks),
                        });
                    }
                } else if block.ticks.len() == STRIDE {
                    let node = Node::save(game, block, zero, boards, plan)?;
                    let score = node.score[0];
                    if best.as_ref().is_none_or(|b| {
                        b.finish.is_none()
                            && (node.gate, node.zero.is_some(), score)
                                > (b.gate, b.zero.is_some(), b.score)
                    }) {
                        best = Some(Line {
                            block: node.block.clone(),
                            zero,
                            gate: node.gate,
                            score,
                            finish: None,
                        });
                        improved = true;
                    }
                    next.push(node);
                }
            }
        }
        last = (round + 1) as u32;
        stale = if improved { 0 } else { stale + 1 };
        if next.is_empty()
            || best.as_ref().is_some_and(|b| b.finish.is_some())
            || stale >= 22
            || (!timed && round >= 47)
        {
            break;
        }
        let (kept, pruned) = choose(next);
        beam = kept;
        if round % 3 == 0 {
            let lead = &beam[0];
            send(Batch {
                phase: if round == 0 {
                    Phase::Launch
                } else {
                    Phase::Search
                },
                width: WIDTH as u32,
                round: last,
                steps,
                kept: beam.len() as u32,
                zero: lead.zero.unwrap_or(0),
                lead: lead.block.line().into_iter().map(|(_, dot)| dot).collect(),
                paths: beam
                    .iter()
                    .map(|n| n.block.tail())
                    .filter(|v| v.len() >= 2)
                    .collect(),
                pruned,
            })?;
        }
    }
    let Some(line) = best else { return Ok(None) };
    let lead = line.replay(game, plan)?;
    Ok(Some(Batch {
        phase: if line.finish.is_some() {
            Phase::Verified
        } else {
            Phase::Partial
        },
        width: WIDTH as u32,
        round: last,
        steps,
        kept: 1,
        zero: line.zero.unwrap_or(0),
        lead,
        paths: vec![],
        pruned: vec![],
    }))
}

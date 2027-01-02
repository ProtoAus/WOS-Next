// SPDX-License-Identifier: GPL-2.0-or-later
//! Re-plan on the tick the timer advances. Each leg inherits its actual
//! arrival (including input history, trigger state and clock), not a restart.
use super::steering::{Population, Sampler};
use super::*;

pub(super) fn moves(n: &Node, plan: &Plan, yaw: f32, retry: bool) -> Vec<Move> {
    let p = n.p;
    let mut out = vec![Move::Coast];
    if let Some(at) = plan.next(n.gate, p) {
        out.push(Move::Towards(at));
        if p.grounded != 0 {
            out.push(Move::Run(heading(p, at), 0));
        }
    }
    if p.speed() < 40. || p.grounded != 0 {
        for angle in [0., 20., -20., -50., 50.] {
            out.push(Move::Run(yaw + angle, STRIDE));
            out.push(Move::Run(yaw + angle, 0));
        }
        for delay in [4, 9, 14] {
            out.push(Move::Run(yaw, delay));
        }
    }
    for sign in [-1., 1.] {
        out.push(Move::Build(sign));
        for ticks in [3, 8, STRIDE] {
            out.push(Move::Side(sign, ticks));
        }
        for ticks in [1, 3, 6] {
            out.push(Move::Carve(sign, ticks));
        }
        if p.boarding != 0 || retry {
            for delay in [0, 7, 12] {
                out.push(Move::Exit(sign * 92., delay));
            }
        }
    }
    out
}

pub(super) fn rank(n: &mut Node, start: V, yaw: f32, plan: &Plan, retry: bool) {
    let p = n.p;
    let Some(goal) = plan.next(n.gate, p) else {
        return;
    };
    let (s, c) = yaw.to_radians().sin_cos();
    let ahead = (goal[0] - start[0]) * c + (goal[1] - start[1]) * s;
    let side = (goal[1] - start[1]) * c - (goal[0] - start[0]) * s;
    let remain = (goal[0] - p.pos[0]) * c + (goal[1] - p.pos[1]) * s;
    // A diagonal gate well off the launch bearing may lie around a corner.
    // Keep the outside of the turn available until close to the bend, rather
    // than cutting across empty space in pursuit of a straight-line score.
    let wide = 450.;
    let bend = side.abs() > 0.48 * ahead.abs() && ahead > 0. && remain > 350.;
    let goal = if bend {
        [
            start[0] + ahead * c + wide * side.signum() * s,
            start[1] + ahead * s - wide * side.signum() * c,
            goal[2],
        ]
    } else {
        goal
    };
    let [x, y, z] = std::array::from_fn(|i| goal[i] - p.pos[i]);
    let [u, v, w] = p.vel;
    let range = x.hypot(y).max(1.);
    let along = (x * u + y * v) / range;
    let speed = p.speed();
    let height = p.pos[2] - start[2];
    let progress = -distance(p.pos, goal) - if bend { side.abs() + 550. } else { 0. };
    // Keep separate lanes for projected airborne reach, ramp contact,
    // uphill exits and retained speed. These estimates never advance play.
    let air = w + (w * w - 1600. * z.clamp(-640., 0.)).sqrt();
    let reach = speed * air.min(1600.) / 800.;
    let board = f32::from(p.boarding != 0);
    n.score[0] = progress + 0.36 * along + 0.3 * speed + 0.22 * w + 0.25 * height;
    n.score[1] = 0.22 * progress + speed + 0.3 * along + 0.35 * height + 0.15 * w;
    n.score[2] = 0.35 * progress + speed + 0.3 * along + 0.25 * height + 400. * board;
    n.score[3] = 0.55 * progress + height + 0.68 * w + 0.55 * speed;
    n.score[4] = progress + 0.6 * reach + 0.28 * along + 0.3 * speed + 0.32 * height;
    n.score[5] = progress + 0.45 * speed + 0.52 * w + 0.6 * height + 0.2 * along;
    if retry {
        n.score[6] += 0.22 * height;
    }
    if bend {
        let outside = (s * (p.pos[0] - start[0]) - c * (p.pos[1] - start[1])) * side.signum();
        let bias = -0.5 * (outside - wide).abs();
        for i in [0, 2, 3, 4, 5, 6] {
            n.score[i] += bias;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pass {
    Narrow,
    Wide,
    Adaptive,
}

pub(super) fn rollout(
    game: &mut Game,
    plan: &Plan,
    n: &Node,
    span: usize,
    budget: &mut Budget,
    retry: bool,
    mut input: impl FnMut(Player, usize) -> Result<Input>,
) -> Result<Option<Node>> {
    n.restore(game)?;
    let offset = n.block.len();
    let mut zero = n.zero;
    let mut block = Block {
        offset,
        previous: Some(n.block.clone()),
        ticks: Vec::with_capacity(span),
    };
    let mut boards = n.boards;
    for i in 0..span {
        let command = input(game.player, i)?;
        let dot = advance(game, command);
        budget.steps += 1;
        if !plan.clock(game, offset + i, &mut zero) {
            return Ok(None);
        }
        block.ticks.push((command, dot));
        boards += usize::from(game.player.boarding != 0);
        let c = game.course.as_ref().unwrap();
        let a = c.attempt();
        if c.finished() || a.leg().1 - 1 + a.checkpoints() > n.gate {
            return Node::save(game, block, zero, 0, plan, false).map(Some);
        }
        // Do not keep applying a stale steering window after a teleport
        // back to this start. A window ending here can replan right away.
        if i + 1 < span
            && dot.flags & CUT != 0
            && c.start_contains(plan.leg.0, a.leg().1, game.player.pos)
        {
            return Ok(None);
        }
    }
    if !plan.departs(&block, zero) {
        return Ok(None);
    }
    Node::save(game, block, zero, boards, plan, retry).map(Some)
}

pub(super) fn explore(
    game: &mut Game,
    plan: &Plan,
    send: &mut impl FnMut(Batch) -> Result<()>,
    search: &mut Search,
) -> Result<Option<Line>> {
    let budget = &mut search.budget;
    let mut anchor = Node::save(
        game,
        Block {
            offset: 0,
            previous: None,
            ticks: vec![],
        },
        None,
        0,
        plan,
        false,
    )?;
    let mut best: Option<Line> = None;
    'leg: loop {
        let start = anchor.p.pos;
        let yaw = anchor.p.yaw;
        let mut sampler = Sampler::new(search.memory.generation);
        // Mid-course launches inherit velocity and airborne state. Spend the
        // full beam on them first; save the cheap pass for starts and finishes.
        let passes = if anchor.block.len() > 0 && anchor.gate + 1 < plan.goals.len() {
            [Pass::Wide, Pass::Adaptive, Pass::Narrow]
        } else {
            [Pass::Narrow, Pass::Wide, Pass::Adaptive]
        };
        for pass in passes {
            let retry = pass != Pass::Narrow;
            search.memory.stop = Stop::Horizon;
            let mut beam = vec![];
            let mut stale = 0;
            let mut peak = f32::NEG_INFINITY;
            for round in 0..ROUNDS {
                let mut next = vec![];
                budget.round = (round + 1) as u32;
                let mut improved = false;
                let current = if round == 0 {
                    std::slice::from_ref(&anchor)
                } else {
                    beam.as_slice()
                };
                'expand: for (idx, n) in current.iter().enumerate() {
                    let offset = n.block.len();
                    let span = STRIDE.min(LAST - offset);
                    if span == 0 {
                        continue;
                    }
                    let moves = moves(n, plan, yaw, retry);
                    let fit = pass == Pass::Adaptive
                        && idx % 4 == 0
                        && n.p.grounded == 0
                        && n.p.speed() > 300.;
                    let mut population = Population::default();
                    let count = moves.len() + if fit { Population::COUNT } else { 0 };
                    for k in 0..count {
                        if !budget.available(span as u32) {
                            search.memory.stop = if budget.steps + span as u32 > budget.limit {
                                Stop::Steps
                            } else {
                                Stop::Timeout
                            };
                            break 'expand;
                        }
                        let action = moves.get(k);
                        let window = action
                            .is_none()
                            .then(|| population.sample(&mut sampler, k - moves.len(), &next));
                        let Some(mut candidate) =
                            rollout(game, plan, n, span, budget, retry, |p, i| match window {
                                Some(w) => w.input(p, i),
                                None => action.unwrap().input(p, i),
                            })?
                        else {
                            continue;
                        };
                        if game.course.as_ref().unwrap().finished() {
                            let ticks = candidate.block.len()
                                - 1
                                - candidate.zero.ok_or("missing departure")?;
                            return Ok(Some(Line {
                                finish: Some(ticks),
                                ..Line::partial(&candidate)
                            }));
                        }
                        if candidate.gate > n.gate {
                            best = Some(Line::partial(&candidate));
                            anchor = candidate;
                            continue 'leg;
                        }
                        rank(&mut candidate, start, yaw, plan, retry);
                        if let Some(w) = window {
                            population.record(candidate.score[5], w, next.len());
                        }
                        if candidate.score[0] > peak {
                            peak = candidate.score[0];
                            improved = true;
                        }
                        let line = Line::partial(&candidate);
                        if best.as_ref().is_none_or(|old| line.beats(old)) {
                            best = Some(line);
                        }
                        next.push(candidate);
                    }
                }
                if matches!(search.memory.stop, Stop::Steps | Stop::Timeout) {
                    break 'leg;
                }
                if next.is_empty() {
                    search.memory.stop = Stop::Exhausted;
                    break;
                }
                stale = if improved { 0 } else { stale + 1 };
                if stale >= 16 {
                    search.memory.stop = Stop::Stalled;
                    break;
                }
                let preview = Instant::now() >= budget.preview_at;
                let (mut kept, pruned) = choose(next, retry, preview, false, WIDTH);
                kept.truncate(if retry { WIDTH } else { 24 });
                beam = kept;
                let lead = &beam[0];

                if preview {
                    send(Batch {
                        phase: Phase::Search,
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
        }
        break;
    }
    Ok(best)
}

#[test]
fn handovers_and_checkpoints_survive_one_unbroken_watch() -> Result<()> {
    use super::super::tests::timed_floor;
    for (leg, end_stage, gates) in [((0, 0), 3, 0), ((1, 0), 1, 2)] {
        let mut game = timed_floor()?;
        game.place(leg.0, 1, leg != (0, 0))?;
        let plan = Plan::new(&game, leg);
        let mut session = Session {
            mode: Mode::Fresh,
            ..Default::default()
        };
        let now = Instant::now();
        let mut search = Search {
            budget: Budget {
                deadline: now + Duration::from_secs(30),
                preview_at: now,
                limit: 1_000_000,
                steps: 0,
                round: 0,
            },
            memory: &mut session,
            alternatives: vec![],
        };
        let line = explore(&mut game, &plan, &mut |batch| batch.validate(), &mut search)?.unwrap();
        let found = search.result(&mut game, &plan, line)?;
        found.validate()?;
        assert_eq!(found.phase, Phase::Verified);
        let saved = &session.output[0];
        assert_eq!((saved.stage, saved.gates), (end_stage, gates));
        assert!(saved.inputs.iter().all(|i| !i.restarts()));
        let mut watch = timed_floor()?;
        session.mode = Mode::Watch;
        session.saved = std::mem::take(&mut session.output);
        let target = if leg.0 == 0 {
            Target::Main
        } else {
            Target::Bonus(leg.0)
        };
        let mut count = 0;
        super::solve(&mut watch, target, &mut session, None, |batch| {
            batch.validate()?;
            assert_eq!(
                (batch.phase, batch.round, batch.zero),
                (Phase::Verified, 0, found.zero)
            );
            assert_eq!(batch.lead, found.lead);
            count += 1;
            Ok(())
        })?;
        assert_eq!(count, 1);
    }
    Ok(())
}

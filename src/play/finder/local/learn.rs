// SPDX-License-Identifier: GPL-2.0-or-later
//! Compare decisions from the same snapshot. No search score, map identity,
//! time survived or future position is ever given to the preference model.
use super::super::study::Policy;
use super::*;
use wosnext::labrank::{Features, features};

pub(super) type Pair = (Features, Features);
const MAX_PAIRS: usize = 2048;
const STUDY_STEPS: u32 = 1_500_000;
pub(super) struct Study<'a> {
    pub policy: Policy<'a>,
    pub pairs: Option<&'a mut Vec<Pair>>,
}
impl Study<'_> {
    pub fn ranked(&self) -> bool {
        !matches!(self.policy, Policy::Base)
    }
}

/// A terminal outcome outranks all soft hints. A stable arrival after real
/// flight is useful evidence, but continuing on the same ramp isn't a transfer.
#[derive(PartialEq, Eq, PartialOrd, Ord, Copy, Clone)]
enum Outcome {
    Reset,
    Live,
    Landed,
    Split,
    Finish,
}

pub(super) struct Siblings {
    batch: Vec<(Features, Outcome, Option<usize>)>,
    goal: V,
    initial: Player,
    offset: usize,
}
impl Siblings {
    pub fn new(study: &Option<Study>, n: &Node, plan: &Plan) -> Option<Self> {
        let s = study.as_ref()?;
        if !s.ranked() && s.pairs.as_ref().is_none_or(|p| p.len() >= MAX_PAIRS) {
            return None;
        }
        Some(Self {
            batch: vec![],
            goal: plan.next(n.gate, n.p)?,
            initial: n.p,
            offset: n.block.len(),
        })
    }
    pub fn observe(
        &mut self,
        action: Move,
        n: &Node,
        children: &[Node],
        prev: usize,
        finished: bool,
        gravity: f32,
    ) -> Result<()> {
        let (wish, forward, jump) = action.wish(self.initial, 0);
        let f = features(self.initial, self.goal, wish, forward, jump, gravity);
        let outcome = if finished {
            Outcome::Finish
        } else if let Some(child) = children.get(prev) {
            if child.gate > n.gate {
                Outcome::Split
            } else if landing_label(&child.block.ticks) {
                Outcome::Landed
            } else {
                Outcome::Live
            }
        } else {
            Outcome::Reset
        };
        self.batch
            .push((f, outcome, (children.len() > prev).then_some(prev)));
        Ok(())
    }
    pub fn finish(self, s: &mut Study, nodes: &mut [Node]) {
        if let Some(pairs) = s.pairs.as_mut() {
            // Exclude inconclusive sibling ties and controls that begin with
            // the same command. One comparison per snapshot bounds correlation.
            if let (Some(hi), Some(lo)) = (
                self.batch.iter().max_by_key(|x| x.1),
                self.batch.iter().min_by_key(|x| x.1),
            ) && hi.1 != lo.1
                && hi.0 != lo.0
                && pairs.len() < MAX_PAIRS
            {
                pairs.push((hi.0, lo.0));
            }
        }
        if s.ranked() {
            let scores: Vec<_> = self
                .batch
                .iter()
                .enumerate()
                .filter_map(|(j, (f, _, index))| {
                    let id = (*index)?;
                    let rank = match s.policy {
                        Policy::Learned(m) => m.score(f),
                        // Fixed counter-based shuffle, same extra lane and influence.
                        Policy::Control => {
                            ((j as u32).wrapping_mul(2654435761)
                                ^ (self.offset as u32).wrapping_mul(2246822519))
                                as f32
                        }
                        Policy::Base => 0.,
                    };
                    Some((id, rank))
                })
                .collect();
            for &(i, rank) in &scores {
                let better = scores.iter().filter(|x| x.1 > rank).count();
                let worse = scores.iter().filter(|x| x.1 < rank).count();
                nodes[i].preference =
                    nodes[i].score[0] + 240. * (worse as f32 - better as f32) / scores.len() as f32;
            }
        }
    }
}
fn landing_label(ticks: &[(Input, Dot)]) -> bool {
    let mut air = 0;
    let mut ride = 0;
    for (_, d) in ticks {
        if d.flags & (CUT | wosnext::labfeed::GROUND) != 0 {
            return false;
        }
        if d.flags & BOARD == 0 {
            if ride > 0 {
                air = 0;
            }
            ride = 0;
            air += 1;
        } else if air >= 3 {
            ride += 1;
        }
    }
    ride >= 4
}

pub(in crate::play::finder::local) fn experiment<'a>(
    game: &mut Game,
    target: Target,
    policy: Policy<'a>,
    pairs: Option<&'a mut Vec<Pair>>,
    memory: &mut Session,
) -> Result<(Batch, usize, usize, Stop)> {
    let leg = target.leg();
    game.course
        .as_mut()
        .ok_or("timed local map required")?
        .reset();
    game.place(leg.0, leg.1.max(1), leg != (0, 0))?;
    let plan = Plan::new(game, leg);
    check(plan.timed, "no timing on this pad")?;
    let revisit = memory.mode == Mode::Resume;
    let deadline = Instant::now() + Duration::from_secs(55);
    let mut search = Search {
        budget: Budget {
            deadline,
            preview_at: deadline,
            steps: 0,
            round: 0,
            limit: STUDY_STEPS,
        },
        memory,
        alternatives: vec![],
    };
    let mut best: Option<Line> = None;
    let mut study = Some(Study { policy, pairs });
    // On revisits replay exactly the same cold bank in all arms. Count those
    // steps and reserve the same cold fraction as normal Resume.
    if revisit {
        search.budget.limit = STUDY_STEPS * 3 / 5;
        let saved = search.memory.saved.first().ok_or("missing revisit bank")?;
        let replay = Replay::load(game, &plan, saved, &mut search.budget)?;
        let (mut incumbent, beam) = search.rebuild(game, &plan, replay)?;
        if !beam.is_empty()
            && let Some(other) = explore_with(
                game,
                &plan,
                &mut |_| Ok(()),
                &mut search,
                true,
                beam,
                &mut study,
            )?
            && other.beats(&incumbent)
        {
            incumbent = other;
        }
        check(Instant::now() < deadline, "revisit wall timeout")?;
        best = Some(incumbent);
        search.budget.limit = STUDY_STEPS;
        plan.reset(game)?;
    }
    for retry in [false, true] {
        if retry {
            plan.reset(game)?;
        }
        if let Some(other) = explore_with(
            game,
            &plan,
            &mut |_| Ok(()),
            &mut search,
            retry,
            vec![],
            &mut study,
        )? && best.as_ref().is_none_or(|old| other.beats(old))
        {
            best = Some(other);
        }
        if revisit
            || best.as_ref().is_some_and(|n| n.finish.is_some())
            || !search.budget.available(STRIDE as u32)
        {
            break;
        }
    }
    let batch = search.result(game, &plan, best.ok_or("no valid study trajectories")?)?;
    batch.validate()?;
    let a = game.course.as_ref().unwrap().attempt();
    Ok((batch, a.leg().1, a.checkpoints(), memory.stop))
}

#[test]
fn revisit_replays_the_same_bank_and_preserves_a_verified_incumbent() -> Result<()> {
    use super::super::tests::timed_floor;
    let mut cold = Session {
        mode: Mode::Fresh,
        ..Session::default()
    };
    let (b, ..) = experiment(
        &mut timed_floor()?,
        Target::Main,
        Policy::Base,
        None,
        &mut cold,
    )?;
    assert_eq!(b.phase, Phase::Verified);
    for policy in [Policy::Base, Policy::Control] {
        let mut warm = Session {
            mode: Mode::Resume,
            saved: cold.output.clone(),
            generation: 1,
            ..Session::default()
        };
        let (result, ..) = experiment(&mut timed_floor()?, Target::Main, policy, None, &mut warm)?;
        assert_eq!(result.phase, Phase::Verified);
        assert!(result.steps <= STUDY_STEPS && warm.resumed > 0);
        assert!(result.lead.len() - result.zero <= b.lead.len() - b.zero);
    }
    Ok(())
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Deterministic, bounded comparisons. No finish outcome is available to shortlist().
use crate::{
    adviser::SPAN,
    sim::{Edit, End, Engine, Guide, Snapshot},
};
use std::cmp::Ordering;
use wosnext::{Result, commands::Tape, simulation::Player};
const ANGLES: [f32; 13] = [
    -8., -4., -2., -1., -0.5, -0.25, 0., 0.25, 0.5, 1., 2., 4., 8.,
];
pub const WIDTH: usize = 24;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Shuffle,
    Speed,
    Near,
    Mix,
    Recover,
}
pub const POLICIES: [Policy; 5] = [
    Policy::Shuffle,
    Policy::Speed,
    Policy::Near,
    Policy::Mix,
    Policy::Recover,
];
struct Branch {
    edit: Edit,
    at: Snapshot,
    scores: [f32; 8],
}
// Fixed pseudo-shuffle, not a tuned proxy for the grid or a probability estimate.
pub(crate) fn shuffle(id: usize, stop: usize) -> f32 {
    let mut x = (id as u32) ^ ((stop as u32) << 12) ^ 42;
    x = (x ^ (x >> 16)).wrapping_mul(0x7feb352d);
    x = (x ^ (x >> 15)).wrapping_mul(0x846ca68b);
    (x ^ (x >> 16)) as f32
}
fn metrics(p: Player, r: Player, random: f32, g: f32) -> [f32; 8] {
    let (mut miss, mut drift, mut dot, mut norm) = (0., 0., 0., 0.);
    for j in 0..3 {
        let d = p.pos[j] - r.pos[j];
        miss += d * d;
        drift += (p.vel[j] - r.vel[j]).powi(2);
        dot += d * r.vel[j];
        norm += r.vel[j] * r.vel[j];
    }
    let lead = dot / norm.sqrt().max(1.);
    let lateral = (miss - lead * lead).max(0.).sqrt();
    let gain = p.speed() - r.speed();
    let mode = if (p.boarding, p.grounded, p.teleports) == (r.boarding, r.grounded, r.teleports) {
        0.
    } else {
        64.
    };
    // Distinct queues preserve aggressive and conservative alternatives. Zero reference
    // speed is a valid event: do not invent an exit heading or divide by it.
    [
        -miss,
        -mode + lead - lateral - 0.1 * drift.sqrt(),
        p.speed(),
        p.mechanical_energy(g),
        gain - lateral - 0.25 * (p.vel[2] - r.vel[2]).abs() - mode,
        lead - 0.25 * lateral,
        -drift.sqrt() - 0.25 * miss.sqrt(),
        random,
    ]
}
fn order(scores: &[[f32; 8]], lane: usize, a: usize, b: usize) -> Ordering {
    scores[a][lane]
        .total_cmp(&scores[b][lane])
        .then_with(|| scores[a][7].total_cmp(&scores[b][7]))
        .then(a.cmp(&b))
}
fn shortlist(scores: &[[f32; 8]], policy: Policy) -> Vec<usize> {
    let lanes: &[usize] = match policy {
        Policy::Near => &[0],
        Policy::Speed => &[2],
        Policy::Shuffle => &[7],
        _ => &[0, 1, 2, 3, 4, 5, 6, 7],
    };
    // All arms purchase the same number of trials even when very few edits survive.
    let quota = WIDTH.min(scores.len());
    let width = if policy == Policy::Recover {
        quota.div_ceil(3)
    } else {
        quota
    };
    let mut left: Vec<_> = (0..scores.len()).collect();
    let mut ids = vec![];
    for i in 0..width.min(left.len()) {
        let lane = lanes[i % lanes.len()];
        let pos = (0..left.len())
            .max_by(|&a, &b| order(scores, lane, left[a], left[b]))
            .unwrap();
        ids.push(left.swap_remove(pos));
    }
    ids
}
pub(crate) fn corrections([x, y]: [f32; 2]) -> [[f32; 2]; 3] {
    let d = if y == 0. { x } else { y };
    [
        [0., 0.],
        [-d, 0.],
        if y == 0. { [0., -x] } else { [-x, -y] },
    ]
}
// Reuse Recover selection without seeing the result of any repair.
fn rank_inputs(e: Edit, at: &Snapshot, reference: Player, gravity: f32) -> [f32; 8] {
    let [i, j] = e
        .first
        .map(|x| ANGLES.iter().position(|&a| a == x).expect("steering grid"));
    metrics(
        at.p,
        reference,
        shuffle(i * ANGLES.len() + j, e.stop),
        gravity,
    )
}
pub(crate) fn choose(pool: &[(Edit, Snapshot)], reference: Player, gravity: f32) -> Vec<usize> {
    let scores = pool
        .iter()
        .map(|(e, at)| rank_inputs(*e, at, reference, gravity))
        .collect::<Vec<_>>();
    shortlist(&scores, Policy::Recover)
}
pub(crate) fn edits(stop: usize) -> impl Iterator<Item = Edit> {
    ANGLES.into_iter().flat_map(move |x| {
        ANGLES.into_iter().filter_map(move |y| {
            ([x, y] != [0., 0.]).then_some(Edit {
                first: [x, y],
                ..Edit::at(stop)
            })
        })
    })
}
#[derive(Default)]
struct Summary {
    attempted: usize,
    complete: usize,
    improved: usize,
    best: Option<(u32, Edit)>,
    rescued: usize,
    rescued_fast: usize,
    steps: u64,
    verification: u64,
    windows_fast: usize,
}
impl Summary {
    fn record(&mut self, time: Option<u32>, e: Edit, base: u32) {
        self.attempted += 1;
        if let Some(t) = time {
            self.complete += 1;
            self.improved += usize::from(t < base);
            if self.best.is_none_or(|(old, _)| t < old) {
                self.best = Some((t, e));
            }
        }
    }
}
fn runs(
    engine: &mut Engine,
    base: &Tape,
    g: &Guide,
    pool: &[Branch],
    policy: Policy,
    summary: &mut Summary,
    strict: bool,
) -> Result<()> {
    let start = engine.steps;
    let previous = summary.improved;
    let quota = WIDTH.min(pool.len());
    let mut remaining = quota;
    let scores = pool.iter().map(|b| b.scores).collect::<Vec<_>>();
    for i in shortlist(&scores, policy) {
        let b = &pool[i];
        let mut unchanged = None;
        let mut rescue = None;
        let count = if policy == Policy::Recover {
            remaining.min(3)
        } else {
            1
        };
        remaining -= count;
        for (index, repair) in corrections(b.edit.first)
            .into_iter()
            .take(count)
            .enumerate()
        {
            let edit = Edit { repair, ..b.edit };
            let time = engine.suffix(base, g, edit, &b.at, strict)?;
            if index == 0 {
                unchanged = time;
            } else if let Some(t) = time {
                rescue = Some(rescue.map_or(t, |old: u32| old.min(t)));
            }
            if let Some(t) = time.filter(|&t| t < base.elapsed_ticks) {
                let candidate = edit.apply(base, t, g.zero)?;
                engine.verify(&candidate)?;
                summary.verification += candidate.inputs.len() as u64;
            }
            summary.record(time, edit, base.elapsed_ticks);
        }
        if !strict
            && unchanged.is_none()
            && let Some(t) = rescue
        {
            summary.rescued += 1;
            summary.rescued_fast += usize::from(t < base.elapsed_ticks);
        }
    }
    summary.steps += engine.steps - start;
    summary.windows_fast += usize::from(summary.improved > previous);
    if remaining != 0 {
        return Err("unequal continuation quota".into());
    }
    Ok(())
}

// Optional extra effort, separate from the equal-quota ranking comparison.
fn timing(
    engine: &mut Engine,
    base: &Tape,
    g: &Guide,
    stop: usize,
    pool: &[Branch],
    summary: &mut Summary,
) -> Result<()> {
    if !g.rides.iter().any(|r| r.board == stop) {
        return Ok(());
    }
    let before = engine.steps;
    let original = Edit::at(stop);
    if engine.offset(base, g, original)? == Some(0) {
        for b in pool {
            let Some(shift) = engine.offset(base, g, b.edit)? else {
                continue;
            };
            if shift == 0 {
                continue;
            }
            let edit = Edit { shift, ..b.edit };
            let time = engine.suffix(base, g, edit, &b.at, true)?;
            if let Some(t) = time {
                let candidate = edit.apply(base, t, g.zero)?;
                engine.verify(&candidate)?;
                summary.verification += candidate.inputs.len() as u64;
            }
            summary.record(time, edit, base.elapsed_ticks);
        }
    }
    summary.steps += engine.steps - before;
    Ok(())
}
pub fn search(engine: &mut Engine, base: &Tape, g: &Guide, strict: bool) -> Result<Option<Tape>> {
    if g.starts.is_empty() {
        return Err(
            "no unambiguous timed contact windows with sufficient approach and follow-through"
                .into(),
        );
    }
    let methods = &POLICIES;
    let mut phase = Summary::default();
    let mut totals: Vec<_> = methods.iter().map(|_| Summary::default()).collect();
    let mut common = 0;
    let mut max_cost = 0;
    let mut checks = 0;
    let mut controls = 0;
    let mut early = 0;
    let mut early_win = None;
    for &stop in g.starts.keys() {
        let start = engine.steps;
        let mut pool = Vec::with_capacity(168);
        let reference = g.frames[stop - 1];
        for edit in edits(stop) {
            match engine.prefix(base, g, edit)? {
                End::Invalid => {}
                End::Finish(t) => {
                    let candidate = edit.apply(base, t, g.zero)?;
                    engine.verify(&candidate)?;
                    checks += candidate.inputs.len() as u64;
                    early += 1;
                    if early_win
                        .as_ref()
                        .is_none_or(|w: &Tape| t < w.elapsed_ticks)
                    {
                        early_win = Some(candidate);
                    }
                }
                End::Live(at) => {
                    let scores = rank_inputs(edit, &at, reference, engine.gravity());
                    pool.push(Branch { edit, at, scores });
                }
            }
        }
        common += engine.steps - start;
        max_cost += (168 * SPAN + WIDTH.min(pool.len()) * (base.inputs.len() + 30 - stop)) as u64;
        for (&policy, summary) in methods.iter().zip(&mut totals) {
            runs(engine, base, g, &pool, policy, summary, strict)?;
        }
        if strict {
            timing(engine, base, g, stop, &pool, &mut phase)?;
        }
        let before = engine.steps;
        engine.control(base, g, stop)?;
        controls += engine.steps - before;
    }
    println!(
        "windows={} first_edits={} shared_search_steps={common} search_ceiling_per_arm={max_cost} direct_early_finishes={early}",
        g.starts.len(),
        g.starts.len() * 168
    );
    let mut best = early_win;
    for (policy, s) in methods.iter().zip(totals) {
        let attempts = s.attempted;
        let result = s.best.map_or("--".to_string(), |(n, _)| n.to_string());
        let steps = common + s.steps;
        if steps > max_cost {
            return Err("search budget exceeded".into());
        }
        let verification = s.verification;
        if strict {
            println!(
                "{policy:?} attempts={attempts} improved={} best_ticks={result} search_steps={steps} verify_steps={verification}",
                s.improved
            );
        } else {
            println!(
                "{policy:?} attempts={attempts} finish={} improved={} winning_windows={} rescues={} faster_rescues={} best_ticks={result} search_steps={steps} verify_steps={verification}",
                s.complete, s.improved, s.windows_fast, s.rescued, s.rescued_fast
            );
        }
        if let Some((t, e)) = s.best
            && t < base.elapsed_ticks
            && best.as_ref().is_none_or(|w| t < w.elapsed_ticks)
        {
            best = Some(e.apply(base, t, g.zero)?);
        }
    }
    if strict {
        let times = phase.best.map_or("--".to_string(), |(n, _)| n.to_string());
        println!(
            "ExtraTiming attempts={} improved={} best_ticks={times} extra_steps={} verify_steps={}",
            phase.attempted, phase.improved, phase.steps, phase.verification
        );
        if let Some((t, e)) = phase.best
            && best.as_ref().is_none_or(|w| t < w.elapsed_ticks)
        {
            best = Some(e.apply(base, t, g.zero)?);
        }
    }
    if let Some(tape) = &best {
        engine.verify(tape)?;
        checks += tape.inputs.len() as u64;
    }
    println!(
        "outside search: guide_steps={} control_steps={controls} shared_verify_steps={checks}",
        base.inputs.len() * 2
    );
    Ok(best)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lanes_do_not_collapse() {
        let mut rows = vec![[0.; 8]; 80];
        for (i, v) in rows.iter_mut().take(8).enumerate() {
            v[i] = 3.;
        }
        let mixed = shortlist(&rows, Policy::Mix);
        let parents = shortlist(&rows, Policy::Recover);
        assert_eq!(parents, (0..8).collect::<Vec<_>>());
        assert_eq!(mixed[..8], parents);
        for p in POLICIES {
            let mut q = shortlist(&rows, p);
            let n = q.len();
            q.sort();
            q.dedup();
            assert_eq!(q.len(), n);
        }
        assert_eq!(mixed.len(), WIDTH);
        assert_eq!(parents.len() * 3, WIDTH);
        assert!(shortlist(&[], Policy::Speed).is_empty());
    }
    #[test]
    fn equal_budget_for_every_pool_size() {
        for n in 0..=168 {
            let rows = vec![[1.; 8]; n];
            for policy in POLICIES {
                let mut left = WIDTH.min(n);
                for _ in shortlist(&rows, policy) {
                    assert!(left > 0);
                    left -= if policy == Policy::Recover {
                        left.min(3)
                    } else {
                        1
                    };
                }
                assert_eq!(left, 0);
            }
        }
    }
    #[test]
    fn repairs_are_distinct() {
        for x in ANGLES {
            for y in ANGLES {
                if [x, y] != [0.; 2] {
                    let [a, b, c] = corrections([x, y]);
                    assert!(a != b && b != c && a != c);
                }
            }
        }
    }
    #[test]
    fn stopped_player_has_finite_scores() {
        assert!(
            metrics(Player::default(), Player::default(), 42., 800.)
                .iter()
                .all(|v| v.is_finite())
        );
    }
}

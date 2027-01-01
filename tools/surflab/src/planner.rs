// SPDX-License-Identifier: GPL-2.0-or-later
//! Compare choices on matched parent snapshots. Independent fixed budgets.
use crate::{
    adviser::SPAN,
    contact::{LEAD, Match, Target},
    search::{WIDTH, choose, corrections, edits, shuffle},
    sim::{Edit, End, Engine, Guide, Sample, Snapshot},
};
use std::collections::BTreeSet;
use wosnext::{Result, commands::Tape};
const SEEDS: [usize; 3] = [17, 73, 193];
const MENU: usize = 13;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    Single,
    Horizon,
    Replan,
}
impl Plan {
    fn arms(self) -> usize {
        match self {
            Self::Single => 6,
            Self::Horizon => 7,
            Self::Replan => 9,
        }
    }
}
const ARMS: [&str; 9] = [
    "Blind",
    "Shuffle17",
    "Shuffle73",
    "Shuffle193",
    "Position",
    "Geometry",
    "Horizon",
    "SecondShuffle",
    "Replan",
];
const _: () = assert!(LEAD == 12 && SPAN == 24);
// Every menu starts with the unchanged tail and the two blind corrections.
fn menu(first: [f32; 2]) -> Vec<[f32; 2]> {
    let mut moves = corrections(first).to_vec();
    for x in [-4., 4., -1., 1., -0.25, 0.25] {
        for repair in [[x, 0.], [x, -x], [x, x]] {
            if !moves.contains(&repair) {
                moves.push(repair);
            }
        }
    }
    moves.truncate(MENU);
    moves
}
#[derive(Clone, Copy)]
struct Estimate {
    hit: Option<Match>,
    distance: f32,
}
fn choose_repairs(previews: &[Estimate], seed: usize) -> [[usize; 3]; 6] {
    let two = |score: &dyn Fn(usize) -> f32| {
        let mut ids: Vec<_> = (1..previews.len()).collect();
        ids.sort_by(|&a, &b| score(a).total_cmp(&score(b)).then(a.cmp(&b)));
        [0, ids[0], ids[1]]
    };
    let shuffled = SEEDS.map(|s| two(&|i| shuffle(s * MENU + i, seed)));
    let position = two(&|i| previews[i].distance);
    let a = geometry_rank(previews, false, &[0]);
    let b = geometry_rank(previews, true, &[0, a]);
    [
        [0, 1, 2],
        shuffled[0],
        shuffled[1],
        shuffled[2],
        position,
        [0, a, b],
    ]
}
// Compare category first. Adding a large sentinel would round away small distances.
fn geometry_rank(previews: &[Estimate], attack: bool, skip: &[usize]) -> usize {
    let score = |i: usize| {
        previews[i].hit.map_or(previews[i].distance, |h| {
            if attack { h.attack } else { h.score }
        })
    };
    (0..previews.len())
        .filter(|i| !skip.contains(i))
        .min_by(|&x, &y| {
            previews[x]
                .hit
                .is_none()
                .cmp(&previews[y].hit.is_none())
                .then_with(|| score(x).total_cmp(&score(y)))
                .then(x.cmp(&y))
        })
        .expect("at least two steering choices")
}
// Reference-only costs at two landmarks. No finish or invalid-course feedback.
// A missing landmark is expensive, not a hard veto on a potentially good line.
fn horizon_rank(a: &[Estimate], b: &[Estimate]) -> [usize; 3] {
    let cost = |e: Estimate, fast: bool| {
        e.hit.map_or(512. + e.distance.min(512.), |c| {
            if fast { c.attack } else { c.score }
        })
    };
    let choose = |except: usize, fast: bool| {
        let score = |i: usize| 0.5 * cost(a[i], fast) + cost(b[i], fast);
        (1..a.len())
            .filter(|&i| i != except)
            .min_by(|&x, &y| score(x).total_cmp(&score(y)).then(x.cmp(&y)))
            .unwrap()
    };
    let first = choose(0, false);
    [0, first, choose(first, true)]
}
#[derive(Clone, Copy, Default)]
struct ResultRow {
    ticks: Option<u32>,
    next: bool,
    steps: u64,
    verify: usize,
}
#[derive(Default)]
struct Stats {
    trials: usize,
    matched: usize,
    later: usize,
    second: usize,
    finishes: usize,
    faster: usize,
    rescued: usize,
    fast_rescued: usize,
    miss_sum: f32,
    off_sum: usize,
    best: Option<(u32, Edit)>,
    suffix: u64,
    verify: usize,
    wins: usize,
    losses: usize,
}
impl Stats {
    fn record(&mut self, e: Edit, row: ResultRow, estimate: Estimate, has_next: bool, base: u32) {
        self.trials += 1;
        self.suffix += row.steps;
        self.verify += row.verify;
        if let Some(h) = estimate.hit {
            self.matched += 1;
            self.off_sum += h.offset.unsigned_abs();
            self.miss_sum += h.miss;
        }
        self.later += usize::from(has_next);
        self.second += usize::from(row.next);
        if let Some(t) = row.ticks {
            self.finishes += 1;
            self.faster += usize::from(t < base);
            if self.best.is_none_or(|(b, _)| t < b) {
                self.best = Some((t, e));
            }
        }
    }
}
struct Panel<'a> {
    base: &'a Tape,
    g: &'a Guide,
    target: Target,
    later: Option<(usize, Target)>,
    horizon: usize,
    plan: Plan,
}

struct Proposal {
    edit: Edit,
    forecast: Vec<Sample>,
    entry: Estimate,
}
fn estimate(window: &[Sample], target: Target, point: [f32; 3]) -> Estimate {
    let distance = (0..3)
        .map(|j| (window[LEAD].p.pos[j] - point[j]).powi(2))
        .sum::<f32>()
        .sqrt();
    Estimate {
        hit: target.find(window),
        distance,
    }
}
impl Panel<'_> {
    // Hold the choice at the first contact fixed. Re-evaluate steering from the
    // resulting second approach. The shuffled control has the same alternatives.
    fn replan(
        &self,
        engine: &mut Engine,
        at: &Snapshot,
        options: &mut Vec<Proposal>,
        first: [usize; 3],
        seed: usize,
        quota: usize,
    ) -> Result<[[usize; 3]; 2]> {
        let (board, target) = self.later.ok_or("missing second contact")?;
        let decision = board - LEAD;
        let mut arms = [first; 2];
        for j in 1..quota {
            let id = first[j];
            let p = &options[id];
            let edit = p.edit;
            let entry = p.entry;
            let turns = menu(edit.repair);
            let windows = engine.second_previews(self.base, at, edit, &p.forecast, &turns)?;
            let estimates: Vec<_> = windows
                .iter()
                .map(|w| estimate(w, target, self.g.frames[board].pos))
                .collect();
            let guided = geometry_rank(&estimates, j == 2, &[]);
            let control = (0..MENU)
                .min_by_key(|i| shuffle(seed + j, *i) as u32)
                .unwrap();
            for (arm, k) in [control, guided].into_iter().enumerate() {
                if k == 0 {
                    continue;
                }
                let mut forecast = options[id].forecast[..self.horizon - SPAN].to_vec();
                forecast.extend_from_slice(&windows[k]);
                arms[arm][j] = options.len();
                options.push(Proposal {
                    edit: Edit {
                        later: Some((decision, turns[k])),
                        ..edit
                    },
                    forecast,
                    entry,
                });
            }
        }
        Ok(arms)
    }
    fn parent(
        &self,
        engine: &mut Engine,
        edit: Edit,
        at: &Snapshot,
        seed: usize,
        quota: usize,
        stats: &mut [Stats],
    ) -> Result<()> {
        let base = self.base;
        let g = self.g;
        let mut options = vec![];
        let mut second = vec![];
        for repair in menu(edit.first) {
            let edit = Edit { repair, ..edit };
            let forecast = engine.probe(base, edit, at, self.horizon)?;
            if self.horizon > SPAN {
                let (k, target) = self.later.ok_or("missing paired landmark")?;
                second.push(estimate(
                    &forecast[self.horizon - SPAN..],
                    target,
                    g.frames[k].pos,
                ));
            }
            let entry = estimate(
                &forecast[..SPAN],
                self.target,
                g.frames[edit.stop + LEAD].pos,
            );
            options.push(Proposal {
                edit,
                forecast,
                entry,
            });
        }
        let estimates: Vec<_> = options.iter().map(|p| p.entry).collect();
        // Freeze all panels before the first measured suffix. Charge each arm the
        // entire logical continuation even when identical selections share work.
        let mut ids = choose_repairs(&estimates, seed).to_vec();
        if self.horizon > SPAN {
            let first = horizon_rank(&estimates, &second);
            ids.push(first);
            if self.plan == Plan::Replan {
                ids.extend(self.replan(engine, at, &mut options, first, seed, quota)?);
            }
        }
        if ids.len() != stats.len() {
            return Err("missing comparison arm".into());
        }
        let selected: BTreeSet<_> = ids
            .iter()
            .flat_map(|a| a[..quota].iter().copied())
            .collect();
        let mut results = vec![ResultRow::default(); options.len()];
        for i in selected {
            let start = engine.steps;
            let (ticks, later) = engine.evaluate(
                base,
                g,
                options[i].edit,
                at,
                &options[i].forecast,
                self.later.map(|p| p.0),
            )?;
            let mut verify = 0;
            if let Some(t) = ticks.filter(|&t| t < base.elapsed_ticks) {
                let candidate = options[i].edit.apply(base, t, g.zero)?;
                engine.verify(&candidate)?;
                verify = candidate.inputs.len();
            }
            let next = self
                .later
                .is_some_and(|(_, target)| target.find(&later).is_some());
            results[i] = ResultRow {
                ticks,
                next,
                steps: engine.steps - start,
                verify,
            };
        }
        let mut blind = None;
        for (st, arm) in stats.iter_mut().zip(ids) {
            let mut best = None;
            for &i in &arm[..quota] {
                let row = results[i];
                st.record(
                    options[i].edit,
                    row,
                    options[i].entry,
                    self.later.is_some(),
                    base.elapsed_ticks,
                );
                if let Some(t) = row.ticks {
                    best = Some(best.map_or(t, |b: u32| b.min(t)));
                }
            }
            if results[0].ticks.is_none()
                && let Some(t) = best
            {
                st.rescued += 1;
                st.fast_rescued += usize::from(t < base.elapsed_ticks);
            }
            // Pairwise time wins only; a missing finish never beats a finish.
            let value = best.unwrap_or(u32::MAX);
            let original = *blind.get_or_insert(value);
            st.wins += usize::from(value < original);
            st.losses += usize::from(value > original);
        }
        Ok(())
    }
}
fn reference(g: &Guide, k: usize, span: usize) -> Vec<Sample> {
    (k..k + span)
        .map(|i| Sample {
            p: g.frames[i],
            normal: g.normals[i],
        })
        .collect()
}
fn check_target(
    engine: &mut Engine,
    base: &Tape,
    g: &Guide,
    stop: usize,
    span: usize,
) -> Result<()> {
    let unchanged = Edit::at(stop);
    let End::Live(at) = engine.prefix(base, g, unchanged)? else {
        return Err("invalid forecast control".into());
    };
    let probe = engine.probe(base, unchanged, &at, span)?;
    if probe != reference(g, stop, span) {
        return Err("unchanged contact projection mismatch".into());
    }
    engine.control(base, g, stop)
}

pub fn run(engine: &mut Engine, base: &Tape, g: &Guide, plan: Plan) -> Result<Option<Tape>> {
    let mut stats: Vec<Stats> = (0..plan.arms()).map(|_| Stats::default()).collect();
    let (mut prefixes, mut parents, mut eligible, mut extra, mut controls) = (0, 0usize, 0, 0, 0);
    let mut cap = 0u64;
    let mut replan_steps = 0;
    let mut early = 0;
    let mut direct = None;
    for &stop in g.starts.keys() {
        let a = stop + LEAD;
        let Some(target) = Target::from_guide(g, a) else {
            println!(
                "reference tick={} abstain: ambiguous contact, posture, normal or teleport",
                a - g.zero
            );
            continue;
        };
        let later = g.rides.iter().find(|r| r.board > a).and_then(|r| {
            // Do not count another event whose observation overlaps the first.
            if r.board < a + SPAN || g.frames[r.board].teleports != g.frames[a].teleports {
                return None;
            }
            Target::from_guide(g, r.board).map(|t| (r.board, t))
        });
        let horizon = if plan != Plan::Single {
            let Some((b, _)) = later else {
                continue;
            };
            if !crate::window::paired(a as u32, b as u32, g.frames.len() as u32) {
                continue;
            }
            b - a + SPAN
        } else {
            SPAN
        };
        let panel = Panel {
            base,
            g,
            target,
            later,
            horizon,
            plan,
        };
        let start = engine.steps;
        let mut pool = vec![];
        for edit in edits(stop) {
            match engine.prefix(base, g, edit)? {
                End::Live(at) => pool.push((edit, at)),
                End::Finish(t) => {
                    let tape = edit.apply(base, t, g.zero)?;
                    engine.verify(&tape)?;
                    early += 1;
                    if direct
                        .as_ref()
                        .is_none_or(|other: &Tape| t < other.elapsed_ticks)
                    {
                        direct = Some(tape);
                    }
                }
                End::Invalid => {}
            }
        }
        prefixes += engine.steps - start;
        let ids = choose(&pool, g.frames[stop - 1], engine.gravity());
        let mut left = WIDTH.min(pool.len());
        cap += (left * (base.inputs.len() + 30 - stop)) as u64;
        let baseline = stats[0].trials;
        let guided = stats.len() - 1;
        let first_matches = stats[guided].matched;
        let first_b = stats[0].matched;
        let old = stats[guided].finishes;
        let old_b = stats[0].finishes;
        for (j, i) in ids.into_iter().enumerate() {
            let (edit, at) = &pool[i];
            let quota = left.min(3);
            panel.parent(engine, *edit, at, stop * 8 + j, quota, &mut stats)?;
            left -= quota;
            parents += 1;
            extra += MENU * horizon;
            if plan == Plan::Replan {
                replan_steps += (quota - 1) * (horizon - SPAN + MENU * SPAN);
            }
        }
        if left != 0
            || stats
                .iter()
                .any(|s| s.trials - baseline != WIDTH.min(pool.len()))
        {
            return Err("unequal arm lengths".into());
        }
        let before = engine.steps;
        check_target(engine, base, g, stop, horizon)?;
        controls += engine.steps - before;
        eligible += 1;
        println!(
            "reference tick={} slope={:.1} trials={} blind_hit={} guided_hit={} blind_finish={} guided_finish={} next_target={}",
            a - g.zero,
            target.slope(),
            stats[0].trials - baseline,
            stats[0].matched - first_b,
            stats[guided].matched - first_matches,
            stats[0].finishes - old_b,
            stats[guided].finishes - old,
            later.is_some()
        );
    }
    println!(
        "eligible={eligible} examined={} parents={parents} proposals={} early={early} shared_prefix_steps={prefixes} preview_steps={extra} replan_steps={replan_steps} suffix_ceiling={cap} control_steps={controls}",
        g.starts.len(),
        parents * MENU
    );
    if eligible == 0 {
        println!("No qualifying contacts for this comparison.");
        return Ok(None);
    }
    let mut best = direct;
    for (name, st) in ARMS.iter().zip(stats) {
        if st.suffix > cap {
            return Err("continuation ceiling exceeded".into());
        }
        let (time, saved) = st.best.map_or_else(
            || ("--".to_owned(), 0),
            |(t, _)| (t.to_string(), base.elapsed_ticks.saturating_sub(t)),
        );
        let avg = if st.matched > 0 {
            format!("{:.2}", st.miss_sum / st.matched as f32)
        } else {
            "--".to_string()
        };
        println!(
            "{name} trials={} hits={} mean_miss={avg} abs_offset_sum={} next_trials={} next_hits={} finishes={} faster={} rescued={} faster_rescued={} wins={} losses={} best_ticks={time} saved={saved} suffix_steps={} verify_steps={}",
            st.trials,
            st.matched,
            st.off_sum,
            st.later,
            st.second,
            st.finishes,
            st.faster,
            st.rescued,
            st.fast_rescued,
            st.wins,
            st.losses,
            st.suffix,
            st.verify
        );
        if let Some((t, e)) = st.best
            && t < base.elapsed_ticks
            && best.as_ref().is_none_or(|b| t < b.elapsed_ticks)
        {
            best = Some(e.apply(base, t, g.zero)?);
        }
    }
    if let Some(tape) = &best {
        engine.verify(tape)?;
    }
    Ok(best)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn next_landmark_can_override_current_preference() {
        let mut a = vec![
            Estimate {
                hit: None,
                distance: 5.
            };
            MENU
        ];
        let mut b = a.clone();
        a[1].hit = Some(Match {
            offset: 0,
            miss: 0.,
            score: 0.,
            attack: 0.,
        });
        b[3].hit = Some(Match {
            offset: 0,
            miss: 1.,
            score: 1.,
            attack: 1.,
        });
        assert_eq!(choose_repairs(&a, 0)[5][1], 1);
        assert_eq!(horizon_rank(&a, &b)[1], 3);
    }
    #[test]
    fn sub_unit_distances_do_not_tie_when_contact_is_missing() {
        let mut forecasts = vec![
            Estimate {
                hit: None,
                distance: 3.
            };
            MENU
        ];
        forecasts[4].distance = 1.25;
        forecasts[7].distance = 1.;
        assert_eq!(choose_repairs(&forecasts, 33)[5], [0, 7, 4]);
    }
    #[test]
    fn unique_menu_fixed_blind_and_ties() {
        let estimates = vec![
            Estimate {
                hit: None,
                distance: 5.
            };
            MENU
        ];
        for (n, e) in edits(50).enumerate() {
            let m = menu(e.first);
            assert_eq!(m.len(), MENU);
            assert_eq!(&m[..3], &corrections(e.first));
            for (i, v) in m.iter().enumerate() {
                assert!(!m[..i].contains(v));
            }
            let choices = choose_repairs(&estimates, n);
            assert_eq!(choices[0], [0, 1, 2]);
            assert_eq!(choices[5], [0, 1, 2]);
            for [x, y, z] in choices {
                assert!(x == 0 && y != 0 && z != 0 && y != z);
            }
        }
    }
    #[test]
    fn ranks_according_to_observed_contact_not_the_tail() {
        let mut a = vec![
            Estimate {
                hit: None,
                distance: 2.
            };
            MENU
        ];
        a[0].distance = 1.;
        a[4].hit = Some(Match {
            offset: 1,
            miss: 1.,
            score: 1.,
            attack: 2.,
        });
        a[7].hit = Some(Match {
            offset: 1,
            miss: 1.,
            score: 2.,
            attack: 1.,
        });
        let plans = choose_repairs(&a, 1337);
        assert_eq!(plans[5], [0, 4, 7]);
        assert_eq!(plans[4], [0, 1, 2]);
    }
}

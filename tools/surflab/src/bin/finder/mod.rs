// SPDX-License-Identifier: GPL-2.0-or-later
mod detail;
mod gain;
mod gap;
mod line;
#[cfg(test)]
mod oracle;

use std::{cmp::Reverse, fmt::Write};
use surflab::landmarks::seconds;
use wosnext::{
    Result,
    checker::Checker,
    commands::{Map, Route, Tape},
    simulation::Cmd,
};

#[derive(Clone, Copy, Debug)]
struct Split {
    end: u32,   // cumulative main tick
    timed: u32, // ticks on the stage clock
    gap: u32,   // holds, re-entry and other time outside that clock
}

#[derive(Debug)]
pub struct Run {
    id: usize,
    route: Route,
    context: bool,
    ticks: u32,
    splits: Vec<Split>,
    detail: Option<String>,
}

fn exact(seconds: f64, step: f64) -> Option<u32> {
    let ticks = (seconds / step).round() as u32;
    (ticks > 0 && f64::from(ticks) * step == seconds).then_some(ticks)
}

fn split(previous: u32, end: u32, timed: u32) -> Option<Split> {
    if timed == 0 || end.checked_sub(previous)? < timed {
        return None;
    }
    Some(Split {
        end,
        timed,
        gap: gap::gap(previous, end, timed),
    })
}

pub fn observe(checker: &mut Checker, tape: &Tape, id: usize, stage: Option<Route>) -> Result<Run> {
    let context = tape.from.is_some();
    let stages = tape.map.stages as usize;
    let mut splits: Vec<Split> = Vec::new();
    let mut last = None;
    let cmd = Cmd::native_defaults();
    let step = f64::from(cmd.dt);
    let mut frames = Vec::new();
    // Context tapes can contain other finishes and restarts. Rank only the
    // verified terminal route in its own pool, never mine the prefix for PBs.
    let mut eligible = !context && tape.route == Route::MAIN && stages > 1;
    let collect = stage.is_some() && (eligible || stage == Some(tape.route));
    let finish = checker.verify_observed(tape, |_, _, p, course| {
        if collect {
            frames.push(*p);
        }
        if eligible {
            let now = course.attempt();
            if let Some(before) = last
                && let Some((n, _)) = now.stage_done(&before)
            {
                let previous = splits.last().map_or(0, |s| s.end);
                let measured = Route::stage(n as u32)?.time(&before, course);
                let observed = measured.and_then(|time| {
                    split(previous, exact(now.clock()?, step)?, exact(time, step)?)
                });
                if let Some(s) = observed
                    && n == splits.len() + 1
                    && (n > 1 || s.gap == 0)
                {
                    splits.push(s);
                } else {
                    eligible = false;
                }
            }
            last = Some(now);
        }
        Ok(())
    })?;
    // The main finish outranks simultaneous zone hits. A verified finish
    // need not have a complete positive clock for every individual stage.
    let ticks = finish.elapsed_ticks;
    if !eligible || splits.len() != stages || splits.last().map(|s| s.end) != Some(ticks) {
        splits.clear();
    }
    let mut run = Run {
        id,
        route: finish.route,
        context,
        ticks,
        splits,
        detail: None,
    };
    if let Some(stage) = stage {
        run.detail = run.describe(stage, &frames, cmd.gravity);
    }
    Ok(run)
}

fn label(best: Option<(u32, &Run)>) -> String {
    best.map_or_else(
        || "-".to_owned(),
        |(ticks, r)| format!("#{} {}", r.id, seconds(ticks)),
    )
}

fn compare(out: &mut String, base: &Run, runs: &[Run]) {
    let ends = |r: &Run| r.splits.iter().map(|s| s.end).collect::<Vec<_>>();
    let reference = ends(base);
    let best = runs
        .iter()
        .filter(|r| !r.splits.is_empty() && r.id != base.id)
        .filter_map(|r| line::find(&reference, &ends(r)).map(|span| (span, r)))
        .max_by_key(|(span, r)| (span.rank(), Reverse(r.id)));
    if let Some((span, other)) = best {
        let line::Line { first, end, gain } = span;
        let window = |run: &Run| {
            let from = if first == 0 {
                0
            } else {
                run.splits[first - 1].end
            };
            format!(
                "#{} {}..{}",
                run.id,
                seconds(from),
                seconds(run.splits[end - 1].end)
            )
        };
        let stages = if first + 1 == end {
            format!("stage {end}")
        } else {
            format!("stages {}..{end}", first + 1)
        };
        writeln!(
            out,
            "Study {stages}: {} faster in {} vs {} (including gaps).",
            seconds(gain),
            window(other),
            window(base)
        )
        .unwrap();
        let gaps = |r: &Run| r.splits[first..end].iter().map(|s| s.gap).sum::<u32>();
        writeln!(
            out,
            "Time outside the stage clocks: {} vs {}.",
            seconds(gaps(other)),
            seconds(gaps(base))
        )
        .unwrap();
    } else if runs.iter().any(|r| !r.splits.is_empty() && r.id != base.id) {
        writeln!(
            out,
            "No faster stretch than #{} in the supplied mains.",
            base.id
        )
        .unwrap();
    }
}

pub fn report(map: &Map, runs: &[Run], stage: Option<Route>) -> String {
    let mut out = format!(
        "{} | {} replay-checked locally | input order: #1..#{}\n",
        map.name,
        runs.len(),
        runs.len()
    );
    let fastest = |route, context| {
        runs.iter()
            .filter(|r| r.route == route && r.context == context)
            .min_by_key(|r| (r.ticks, r.id))
            .map(|r| (r.ticks, r))
    };
    writeln!(
        out,
        "Main: {} | main with prior context: {}",
        label(fastest(Route::MAIN, false)),
        label(fastest(Route::MAIN, true))
    )
    .unwrap();
    if map.stages == 1 {
        return out;
    }
    for run in runs
        .iter()
        .filter(|r| r.route == Route::MAIN && !r.context && r.splits.is_empty())
    {
        writeln!(
            out,
            "#{}: complete split breakdown unavailable; main only.",
            run.id
        )
        .unwrap();
    }
    let reference = runs.iter().find(|r| !r.splits.is_empty());
    if let Some(r) = reference {
        let gaps = r.splits.iter().map(|s| s.gap).sum::<u32>();
        writeln!(
            out,
            "Reference #{}: {} timed + {} gaps = {}. Gaps include holds and retries.",
            r.id,
            seconds(r.ticks - gaps),
            seconds(gaps),
            seconds(r.ticks)
        )
        .unwrap();
        if let Some((i, s)) = r
            .splits
            .iter()
            .enumerate()
            .filter(|(_, s)| s.gap > 0)
            .max_by_key(|(i, s)| (s.gap, Reverse(*i)))
        {
            writeln!(
                out,
                "Largest gap: {} before stage {} (main clock {}..{}).",
                seconds(s.gap),
                i + 1,
                seconds(s.end - s.timed - s.gap),
                seconds(s.end - s.timed)
            )
            .unwrap();
        }
        compare(&mut out, r, runs);
    }
    let mut covered = 0;
    let mut details = String::new();
    out.push_str("Stage | reference: timed + gap = interval | best in main (timed) | from rest | prior context\n");
    for i in 0..map.stages as usize {
        let route = Route::stage(i as u32 + 1).unwrap();
        let interval = reference.map_or_else(
            || "-".to_owned(),
            |r| {
                let s = r.splits[i];
                format!(
                    "{} + {} = {}",
                    seconds(s.timed),
                    seconds(s.gap),
                    seconds(s.timed + s.gap)
                )
            },
        );
        let main = runs
            .iter()
            .filter_map(|r| r.splits.get(i).map(|s| (s.timed, r)))
            .min_by_key(|(ticks, r)| (*ticks, r.id));
        let rest = fastest(route, false);
        let prior = fastest(route, true);
        let choices = [
            ("In main", main),
            ("From rest", rest),
            ("Prior context", prior),
        ];
        if choices.iter().any(|(_, pick)| pick.is_some()) {
            covered += 1;
        }
        writeln!(
            out,
            "{:>5} | {interval} | {} | {} | {}",
            i + 1,
            label(main),
            label(rest),
            label(prior)
        )
        .unwrap();
        if stage == Some(route) {
            for (name, pick) in choices {
                if let Some((_, r)) = pick
                    && let Some(text) = &r.detail
                {
                    write!(details, "{name}: {text}").unwrap();
                }
            }
        }
    }
    writeln!(
        out,
        "Coverage: {covered}/{} stages. Separate starts and best splits do not add up to a verified run.",
        map.stages
    ).unwrap();
    if let Some(stage) = stage {
        if details.is_empty() {
            writeln!(out, "No measured line for {stage}.").unwrap();
        } else {
            out.push_str("Ramp contacts: stage time, board -> exit positions, horizontal speeds. Samples are zero-based.\n");
            out.push_str(&details);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use wosnext::commands::MAPS;

    fn main_run(id: usize, times: [(u32, u32); 3]) -> Run {
        let mut prev = 0;
        let splits = times
            .into_iter()
            .map(|(end, duration)| {
                let part = split(prev, end, duration).unwrap();
                prev = end;
                part
            })
            .collect();
        Run {
            id,
            route: Route::MAIN,
            context: false,
            ticks: prev,
            splits,
            detail: None,
        }
    }

    #[test]
    fn held_starts_not_counted_as_timed_and_no_stitched_pb() {
        let base = main_run(1, [(2, 2), (10, 2), (13, 2)]);
        assert_eq!(
            base.splits.iter().map(|s| s.gap).collect::<Vec<_>>(),
            [0, 6, 1]
        );
        let other = main_run(2, [(8, 8), (11, 3), (16, 5)]);
        let tie = main_run(3, [(8, 8), (11, 3), (16, 5)]);
        let text = report(&MAPS[0], &[base, other, tie], None);
        assert!(text.contains("0.090s timed + 0.105s gaps = 0.195s"));
        assert!(
            text.contains("Study stage 2: 0.075s faster in #2 0.120s..0.165s vs #1 0.030s..0.150s")
        );
        assert!(text.contains("Main: #1 0.195s"));
        assert!(text.contains("0.030s + 0.090s = 0.120s | #1 0.030s"));
    }

    #[test]
    fn a_context_finish_only_counts_for_the_terminal_route() {
        let second = Route::stage(2).unwrap();
        let from_rest = Run {
            id: 1,
            route: second,
            context: false,
            ticks: 5,
            splits: Vec::new(),
            detail: None,
        };
        let prior = Run {
            id: 2,
            route: second,
            context: true,
            ticks: 3,
            splits: Vec::new(),
            detail: None,
        };
        let main = Run {
            id: 3,
            route: Route::MAIN,
            context: true,
            ticks: 42,
            splits: Vec::new(),
            detail: None,
        };
        let text = report(
            &MAPS[0],
            &[from_rest, prior, main],
            Some(Route::stage(3).unwrap()),
        );
        assert!(text.contains("Main: - | main with prior context: #3"));
        assert!(text.contains("2 | - | - | #1 0.075s | #2 0.045s"));
        assert!(text.contains("Coverage: 1/3 stages"));
        assert!(text.contains("No measured line for stage 3."));
        assert!(!text.contains("Reference"));
    }

    #[test]
    fn invalid_intervals_and_roundoff() {
        assert!(split(10, 9, 1).is_none());
        assert!(split(10, 11, 2).is_none());
        assert!(split(10, 11, 0).is_none());
        let dt = f64::from(0.015f32);
        assert_eq!(exact(123. * dt, dt), Some(123));
        assert_eq!(exact(123.5 * dt, dt), None);
    }
}

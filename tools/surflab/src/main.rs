// SPDX-License-Identifier: GPL-2.0-or-later
//! Headless single-stage analysis. The only output is a local text report.
mod atlas;
mod contact;
mod cutoff;
mod planner;
mod search;
mod sim;
mod window;

use std::{env, ffi::OsString, path::Path};
use surflab::{adviser, landmarks, recording};
use wosnext::{
    Result,
    commands::{Map, Route, Tape},
    simulation::Cmd,
};

const USAGE: &str = "Usage: surflab COMMAND MAPS STAGE.wosc [PASSES]
  atlas MAPS MAP_NAME [PATCH]   Find static ramp candidates without a tape
  path MAPS MAP_NAME FROM TO    Suggest a chain of patches (not a verified run)
  discover MAPS MAP_NAME STAGE  Try short from-rest lines with no recording
  solve MAPS MAP_NAME STAGE [WIDTH]  Search from rest (24 then 56, or one width 1..96)
  trace MAPS STAGE.wosc         Compare verified contacts to map-only predictions
  explore MAPS STAGE.wosc       Test new controls after observed launch states
  inspect   Show measured ramp entries, exits, speed and energy
  compare   Compare five ways to choose alternative lines
  geometry  Forecast steering at the next contact
  horizon   Compare one and two contact forecasts
  replan    Try a new steering decision on the second approach
  optimise  Repeat the line search (PASSES: 1 to 8, default 3)
  refine    Run two optimisation passes, then compare contact strategies

Tape commands require a single stage captured from rest. Reports only; no recording written.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Inspect,
    Compare,
    Geometry,
    Horizon,
    Replan,
    Optimise(usize),
    Refine,
}
impl Mode {
    fn parse(args: &[OsString]) -> Result<Self> {
        let mode = match args.first().and_then(|s| s.to_str()) {
            Some("inspect") => Self::Inspect,
            Some("compare") => Self::Compare,
            Some("geometry") => Self::Geometry,
            Some("horizon") => Self::Horizon,
            Some("replan") => Self::Replan,
            Some("refine") => Self::Refine,
            Some("optimise") if args.len() == 4 => {
                let passes = args[3]
                    .to_str()
                    .and_then(|s| s.parse().ok())
                    .filter(|n| (1..=8).contains(n))
                    .ok_or("PASSES must be an integer from 1 to 8")?;
                return Ok(Self::Optimise(passes));
            }
            Some("optimise") => Self::Optimise(3),
            _ => return Err(USAGE.into()),
        };
        if args.len() != 3 {
            return Err(USAGE.into());
        }
        Ok(mode)
    }
}

fn execute() -> Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if args.as_slice() == ["--help"] {
        println!("{USAGE}");
        return Ok(());
    }
    if let [command, maps, name, rest @ ..] = args.as_slice() {
        let maps = Path::new(maps);
        let map = || {
            name.to_str()
                .and_then(Map::named)
                .ok_or("expected pinned map name")
        };
        let index = |s: &OsString| {
            s.to_str()
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or("expected patch number")
        };
        match (command.to_str(), rest) {
            (Some("atlas"), [] | [_]) => {
                let node = rest.first().map(index).transpose()?;
                return atlas::Chart::build(maps, map()?)?.describe(node);
            }
            (Some("path"), [from, to]) => {
                let (a, b) = (index(from)?, index(to)?);
                return atlas::Chart::build(maps, map()?)?.suggest(a, b);
            }
            (Some("discover"), [_]) | (Some("solve" | "show"), [_] | [_, _]) => {
                let map = map()?;
                let n = rest[0]
                    .to_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or("expected stage number")?;
                let route = if map.stages == 1 && n == 1 {
                    Route::MAIN
                } else {
                    Route::stage(n)?
                };
                map.has(route)?;
                let width = rest
                    .get(1)
                    .map(|s| {
                        s.to_str()
                            .and_then(|s| s.parse().ok())
                            .filter(|w| (1..=96).contains(w))
                            .ok_or("expected width 1..96")
                    })
                    .transpose()?;
                let draw = command == "show";
                let chart = atlas::Chart::prepare(maps, map, !draw)?;
                return if command == "discover" {
                    chart.discover(maps, map, route)
                } else {
                    chart.solve(maps, map, route, width, draw)
                };
            }
            (Some("trace" | "explore"), []) => {
                let tape = recording::load(Path::new(name))?;
                let chart = atlas::Chart::build(maps, tape.map)?;
                let mut engine = sim::Engine::open(maps, &tape)?;
                if command == "explore" {
                    let guide = engine.launches(&tape)?;
                    return chart.explore(&mut engine, &guide);
                }
                return chart.audit(&engine.guide(&tape, 0)?);
            }
            _ => {}
        }
    }
    let mode = Mode::parse(&args)?;
    let mut tape = recording::load(Path::new(&args[2]))?;
    let mut engine = sim::Engine::open(Path::new(&args[1]), &tape)?;
    let baseline = tape.elapsed_ticks;
    let dt = f64::from(Cmd::native_defaults().dt);
    let count = match mode {
        Mode::Optimise(n) => n,
        Mode::Refine => 2,
        _ => 1,
    };
    for pass in 1..=count {
        let guide = match mode {
            Mode::Inspect => engine.guide(&tape, 0)?,
            Mode::Geometry | Mode::Horizon | Mode::Replan => engine.approaches(&tape)?,
            _ => engine.guide(&tape, sim::MAX_WINDOWS)?,
        };
        println!(
            "offline {} {}: {} ticks ({:.3} s), {} measured rides",
            tape.map.name,
            tape.route,
            tape.elapsed_ticks,
            f64::from(tape.elapsed_ticks) * dt,
            guide.rides.len()
        );
        if mode == Mode::Inspect {
            adviser::show(&guide.rides, guide.zero);
            return Ok(());
        }
        if guide.starts.is_empty() {
            println!("No eligible observed approaches; no search.");
            break;
        }
        println!("pass={pass} mode={mode:?}");
        let result = match mode {
            Mode::Geometry => planner::run(&mut engine, &tape, &guide, planner::Plan::Single)?,
            Mode::Horizon => planner::run(&mut engine, &tape, &guide, planner::Plan::Horizon)?,
            Mode::Replan => planner::run(&mut engine, &tape, &guide, planner::Plan::Replan)?,
            _ => search::search(&mut engine, &tape, &guide, mode != Mode::Compare)?,
        };
        let Some(improved) = result else {
            println!("No improvement within budget.");
            break;
        };
        println!(
            "verified pass improvement: {} ticks -> {} ticks",
            tape.elapsed_ticks, improved.elapsed_ticks
        );
        tape = improved;
    }
    if mode == Mode::Refine {
        // Compare like with like. Do not feed a control's winner into another panel.
        let guide = engine.approaches(&tape)?;
        let mut winner = None;
        println!("incumbent after line search: {} ticks", tape.elapsed_ticks);
        for plan in [
            planner::Plan::Single,
            planner::Plan::Horizon,
            planner::Plan::Replan,
        ] {
            println!("refine panel={plan:?}");
            if let Some(improved) = planner::run(&mut engine, &tape, &guide, plan)? {
                println!("{plan:?} panel best: {} ticks", improved.elapsed_ticks);
                if winner
                    .as_ref()
                    .is_none_or(|t: &Tape| improved.elapsed_ticks < t.elapsed_ticks)
                {
                    winner = Some(improved);
                }
            }
        }
        if let Some(improved) = winner {
            tape = improved;
        }
    }
    engine.verify(&tape)?;
    println!(
        "verified result: {baseline} -> {} ticks ({:.3} s), saved {:.0} ms; local only, no replay written",
        tape.elapsed_ticks,
        f64::from(tape.elapsed_ticks) * dt,
        f64::from(baseline - tape.elapsed_ticks) * dt * 1000.
    );
    Ok(())
}
fn main() {
    if let Err(e) = execute() {
        eprintln!("surflab: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_command_before_opening_files() {
        for (command, ok) in [
            ("", false),
            ("unknown maps a", false),
            ("inspect maps", false),
            ("refine maps t 3", false),
            ("optimise maps t 0", false),
            ("optimise maps t 9", false),
            ("optimise maps t 8", true),
            ("optimise maps t", true),
            ("replan maps t", true),
        ] {
            let args: Vec<_> = command.split_whitespace().map(OsString::from).collect();
            assert_eq!(Mode::parse(&args).is_ok(), ok, "{command}");
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Compare only recorded, replay-checked lines. Never synthesize a finish.
mod finder;

use std::{env, path::Path};
use surflab::recording;
use wosnext::{Result, checker::Checker, commands::Route};

const USAGE: &str = "Usage: surf-find [--stage N] MAPS RUN.wosc [RUN.wosc ...]
Compare 1..32 recordings of one map. First main with full splits is the reference.
--stage N  Show observed ramp contacts for that stage's best lines (one-based).
Numbers #1, #2, ... identify recordings in argument order. No recordings written.";

fn execute() -> Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if args.as_slice() == ["--help"] {
        println!("{USAGE}");
        return Ok(());
    }
    let (stage, args) = match args.as_slice() {
        [flag, n, rest @ ..] if flag == "--stage" => {
            let n = n.to_str().and_then(|s| s.parse().ok()).ok_or(USAGE)?;
            (Some(Route::stage(n)?), rest)
        }
        _ => (None, args.as_slice()),
    };
    if !(2..=33).contains(&args.len()) {
        return Err(USAGE.into());
    }
    let load = |id: usize| {
        recording::load(Path::new(&args[id])).map_err(|e| format!("recording #{id}: {e}"))
    };
    let first = load(1)?;
    let map = first.map;
    if let Some(stage) = stage {
        map.has(stage)?;
    }
    let mut checker = Checker::open(Path::new(&args[0]), map)?;
    let mut runs = Vec::new();
    let tapes = std::iter::once(Ok(first)).chain((2..args.len()).map(load));
    for (index, tape) in tapes.enumerate() {
        let id = index + 1;
        let tape = tape?;
        if tape.map != map {
            return Err(format!("recording #{id}: expected {}", map.name).into());
        }
        runs.push(
            finder::observe(&mut checker, &tape, id, stage)
                .map_err(|e| format!("recording #{id}: {e}"))?,
        );
    }
    // Do not leak partial rankings if a later recording fails admission.
    print!("{}", finder::report(map, &runs, stage));
    Ok(())
}

fn main() {
    if let Err(error) = execute() {
        eprintln!("surf-find: {error}");
        std::process::exit(1);
    }
}

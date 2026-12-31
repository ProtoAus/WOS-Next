// SPDX-License-Identifier: GPL-2.0-or-later
//! Local physics checker. No account, network connection or ranking authority.
use std::{
    env,
    io::{self, Write},
    path::Path,
    time::Instant,
};
use wosnext::{
    Result, bounded, check,
    checker::Checker,
    commands::{Input, MAPS, MAX_BYTES, MAX_TICKS, Map, Recording, Tape, byte_limit},
    course::Course,
    simulation::{Cmd, Player},
};

fn benchmark(maps: &Path, dump: bool) -> Result<()> {
    let mut cmd = Cmd::native_defaults();
    let mut inputs = Vec::with_capacity(8_000);
    for i in 0..8_000 {
        let yaw = ((i * 3) % 720) as f32 * 0.5;
        cmd.forward = if i % 160 < 80 { 450. } else { -450. };
        cmd.side = if i % 80 < 40 { 150.5 } else { -150.5 };
        cmd.jump = i32::from(i % 40 == 0);
        cmd.duck = i32::from(i % 97 < 6);
        inputs.push(Input::capture([0., yaw], &cmd)?);
    }
    let start = Instant::now();
    let mut checker = Checker::open(maps, &MAPS[0])?;
    let cold = start.elapsed();
    if dump {
        let mut out = io::BufWriter::new(io::stdout().lock());
        checker.probe_observed(&inputs, |i, before, after, course| {
            trace_tick(&mut out, i, before, after, course)
        })?;
        out.flush()?;
        return Ok(());
    }
    measure(
        &MAPS[0],
        cold,
        "probe only, no verdict",
        inputs.len(),
        || checker.probe(&inputs),
    )
}

fn measure<T: PartialEq>(
    map: &Map,
    cold: std::time::Duration,
    label: &str,
    count: usize,
    mut replay: impl FnMut() -> Result<T>,
) -> Result<()> {
    let first = replay()?;
    let mut samples = [0.; 9];
    for seconds in &mut samples {
        let start = Instant::now();
        let result = replay()?;
        *seconds = start.elapsed().as_secs_f64();
        check(first == result, "inconsistent warm reset")?;
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{label}: {} {} | load {:.1} ms | {count} ticks median {:.2} ms, worst {:.2} ms | {:.2} us/tick | {:.1}x realtime",
        map.name,
        env!("COURSE_ID"),
        cold.as_secs_f64() * 1e3,
        samples[4] * 1e3,
        samples[8] * 1e3,
        samples[4] * 1e6 / count as f64,
        count as f64 * 0.015 / samples[4]
    );
    Ok(())
}

fn trace(out: &mut impl Write, p: &Player) -> io::Result<()> {
    for v in p
        .pos
        .into_iter()
        .chain(p.vel)
        .chain([p.pitch, p.yaw, p.eye])
        .chain(p.normal)
        .chain(p.incoming)
    {
        write!(out, " {:08x}", v.to_bits())?;
    }
    write!(
        out,
        " {} {} {} {}",
        p.grounded, p.ducked, p.boarding, p.teleports
    )
}

fn trace_tick(
    out: &mut impl Write,
    tick: usize,
    before: &Player,
    after: &Player,
    course: &Course,
) -> Result<()> {
    write!(out, "{tick}")?;
    trace(out, before)?;
    trace(out, after)?;
    writeln!(out, " {}", course.attempt().text())?;
    Ok(())
}

// One fixed word for each way a recording can fail, for whoever has to tell
// the player. The sentences are the library's, the words are part of --job.
const WHY: [(&str, &str); 9] = [
    ("wrong simulation revision", "version"),
    ("invalid recording length", "length"),
    ("invalid command count", "length"),
    ("wrong command count", "length"),
    ("damaged recording", "damaged"),
    ("unfinished route", "unfinished"),
    ("attempt restarted", "restarted"),
    ("commands after first finish", "continued"),
    ("claimed time differs from simulation", "time"),
];

fn why(message: &str) -> &'static str {
    let known = WHY.iter().find(|(sentence, _)| *sentence == message);
    known.map_or("other", |(_, word)| word)
}

// For a disposable worker with an immutable input file. Exit 1 means a
// service error. Only explicit format or simulation rejections exit 2.
fn job(maps: &Path, path: &Path, max_ticks: usize) -> Result<()> {
    byte_limit(max_ticks)?;
    let reject = |err: Box<dyn std::error::Error>, stage: &str| -> ! {
        if err.is::<io::Error>() {
            std::process::exit(1)
        }
        println!("WOS1 rejected {stage} {}", why(&err.to_string()));
        std::process::exit(2)
    };
    let tape = Recording::open(std::fs::File::open(path)?, max_ticks)
        .unwrap_or_else(|e| reject(e, "format"));
    let map = tape.map();
    let mut checker = Checker::open(maps, map)?;
    let finish = checker
        .verify_recording(tape)
        .unwrap_or_else(|e| reject(e, "replay"));
    println!(
        "WOS1 checked {} {} {} {} {}",
        env!("COURSE_ID"),
        map.name,
        finish.route,
        finish.elapsed_ticks,
        finish.teleports
    );
    Ok(())
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    enum Mode {
        Verify,
        Trace,
        Benchmark,
    }
    let (maps, file, mode) = match args.as_slice() {
        [flag] if flag == "--job-info" => {
            let maps = MAPS.each_ref().map(|m| m.name).join(",");
            println!("WOS1 {} {maps} {MAX_BYTES}", env!("COURSE_ID"));
            return Ok(());
        }
        [flag, maps, file] if flag == "--job" => {
            return job(Path::new(maps), Path::new(file), MAX_TICKS);
        }
        [flag, maps, file, limit] if flag == "--job" => {
            return job(
                Path::new(maps),
                Path::new(file),
                limit.to_str().ok_or("invalid limit")?.parse()?,
            );
        }
        [flag, maps] if flag == "--bench" => return benchmark(Path::new(maps), false),
        [flag, maps] if flag == "--probe-trace" => return benchmark(Path::new(maps), true),
        [flag, maps, file] if flag == "--trace" => (maps, file, Mode::Trace),
        [flag, maps, file] if flag == "--bench" => (maps, file, Mode::Benchmark),
        [maps, file] => (maps, file, Mode::Verify),
        _ => {
            return Err(
                "usage: wos-check [--trace|--bench] MAPS INPUT | wos-check --bench|--probe-trace MAPS | wos-check --job-info | wos-check --job MAPS INPUT [MAX_TICKS]"
                    .into(),
            );
        }
    };
    // Refuse malformed requests before loading the map or invoking native code.
    let tape = Tape::decode(&bounded(file, MAX_BYTES)?)?;
    let start = Instant::now();
    let mut checker = Checker::open(Path::new(maps), tape.map)?;
    if matches!(mode, Mode::Benchmark) {
        return measure(
            tape.map,
            start.elapsed(),
            &format!("local replay only, {}", tape.route),
            tape.inputs.len(),
            || checker.verify(&tape),
        );
    }
    let finish = if matches!(mode, Mode::Trace) {
        let mut out = io::BufWriter::new(io::stdout().lock());
        let result = checker.verify_observed(&tape, |tick, before, after, course| {
            trace_tick(&mut out, tick, before, after, course)
        });
        out.flush()?;
        result?
    } else {
        checker.verify(&tape)?
    };
    println!(
        "local replay only: {} {}: {} ticks ({} ms), {} teleports",
        tape.map.name,
        finish.route,
        finish.elapsed_ticks,
        finish.elapsed_ticks * 15,
        finish.teleports
    );
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("wos-check: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_belongs_to_a_sentence_the_library_still_says() {
        let library = [
            include_str!("../commands.rs"),
            include_str!("../checker.rs"),
        ]
        .concat();
        for (sentence, word) in WHY {
            assert!(library.contains(&format!("\"{sentence}\"")), "{sentence}");
            assert_eq!(why(sentence), word);
        }
        assert_eq!(why("invalid axis"), "other");
    }
}

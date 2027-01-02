// SPDX-License-Identifier: GPL-2.0-or-later
//! Offline diagnostic for a single uninterrupted segment. No trace reader in
//! the game binary. Match by tick; never resynchronise after a divergence.
use super::*;
use crate::pack::{Result, check as ensure};
use std::io::Read;

pub(super) fn compare(game: &mut Game, stem: &Path, map: &Map) -> Result<()> {
    let read = |ext| -> Result<String> {
        let mut text = String::new();
        const LIMIT: u64 = 16 << 20;
        fs::File::open(stem.with_extension(ext))?
            .take(LIMIT + 1)
            .read_to_string(&mut text)?;
        ensure(text.len() <= LIMIT as usize, "trace too large")?;
        Ok(text)
    };
    check(game, &read("cmd.tsv")?, &read("state.tsv")?, map)
}

fn row(line: &str, tick: usize) -> Result<[&str; 8]> {
    let mut fields = line.split('\t');
    let id: usize = fields.next().ok_or("missing tick")?.parse()?;
    ensure(id == tick, "missing or repeated tick")?;
    fields
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "expected eight values per tick".into())
}

fn state(line: &str, tick: usize) -> Result<Player> {
    let [x, y, z, vx, vy, vz, grounded, ducked] = row(line, tick)?;
    let ducked = ducked.parse()?;
    let p = Player {
        pos: [x.parse()?, y.parse()?, z.parse()?],
        vel: [vx.parse()?, vy.parse()?, vz.parse()?],
        grounded: grounded.parse()?,
        ducked,
        eye: if ducked == 1 { 47. } else { 64. },
        ..Player::default()
    };
    ensure(
        matches!(p.grounded, 0 | 1)
            && matches!(p.ducked, 0 | 1)
            && p.pos.into_iter().all(|x| x.abs() <= 32768.)
            && p.vel.into_iter().all(|x| x.abs() <= 3500.),
        "invalid state",
    )?;
    Ok(p)
}

fn commands(text: &str, map: &Map) -> Result<Vec<Command>> {
    let mut lines = text.lines();
    let header = lines.next().ok_or("missing command header")?;
    let mut fields = header.split('\t');
    ensure(
        fields.next() == Some("surf-cmd-v1")
            && fields.next() == Some(map.name)
            && fields.next() == Some(map.hash),
        "command map or format mismatch",
    )?;
    let rules = Cmd::native_defaults();
    for value in [
        rules.dt,
        rules.gravity,
        rules.airaccelerate,
        rules.accelerate,
        rules.friction,
        rules.stopspeed,
        rules.maxspeed,
        rules.maxvelocity,
    ] {
        let actual: f32 = fields.next().ok_or("missing profile value")?.parse()?;
        ensure(actual == value, "different movement profile")?;
    }
    ensure(fields.next().is_none(), "extra profile fields")?;
    let mut tape = Vec::new();
    for (i, line) in lines.enumerate() {
        ensure(i < wosnext::commands::MAX_TICKS, "trace too long")?;
        let [pitch, yaw, f, s, u, j, d, w] = row(line, i + 1)?;
        let cmd = Cmd {
            forward: f.parse()?,
            side: s.parse()?,
            up: u.parse()?,
            jump: j.parse()?,
            duck: d.parse()?,
            walk: w.parse()?,
            ..rules
        };
        tape.push(Command::capture([pitch.parse()?, yaw.parse()?], &cmd)?);
    }
    ensure(!tape.is_empty(), "empty segment")?;
    Ok(tape)
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.into_iter()
        .zip(b)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f32>()
        .sqrt()
}

pub(super) fn check(game: &mut Game, input: &str, reference: &str, map: &Map) -> Result<()> {
    let tape = commands(input, map)?;
    let mut lines = reference.lines();
    let header = format!("surf-state-v1\t{}\t{}", map.name, map.hash);
    ensure(
        lines.next() == Some(&header),
        "state map or format mismatch",
    )?;
    reset(game, state(lines.next().ok_or("no initial state")?, 0)?);
    // Finish simulation before parsing any subsequent reference positions.
    let rules = Cmd {
        version: 25,
        ..Cmd::native_defaults()
    };
    let predicted: Vec<_> = tape
        .into_iter()
        .map(|step| {
            let mut c = rules;
            step.apply(&mut game.player, &mut c);
            game.step(c);
            game.player
        })
        .collect();
    let (mut peak_pos, mut peak_vel) = (0f32, 0f32);
    let mut first = None;
    for (i, p) in predicted.iter().enumerate() {
        let tick = i + 1;
        let q = state(lines.next().ok_or("missing state")?, tick)?;
        let pos = distance(p.pos, q.pos);
        let vel = distance(p.vel, q.vel);
        ensure(pos.is_finite() && vel.is_finite(), "nonfinite output")?;
        peak_pos = peak_pos.max(pos);
        peak_vel = peak_vel.max(vel);
        if pos > 0.03 || vel > 0.02 || p.grounded != q.grounded || p.ducked != q.ducked {
            first.get_or_insert(tick);
        }
    }
    ensure(lines.next().is_none(), "extra states")?;
    eprintln!(
        "{} ticks: peak position {peak_pos:.7} u, velocity {peak_vel:.7} u/s, first mismatch {first:?}",
        predicted.len()
    );
    ensure(first.is_none(), "outside paired tolerances")
}

#[test]
fn trial_trace_rejects_bad_profile_or_input() {
    let map = Map::named(LEVEL).unwrap();
    let good = format!(
        "surf-cmd-v1\t{LEVEL}\t{}\t0.015\t800\t150\t5\t4\t75\t260\t3500\n1\t5\t90\t0\t-225\t0\t1\t0\t0\n",
        map.hash
    );
    assert!(commands(&good, map).is_ok());
    for (from, to) in [
        (map.hash, "unknown"),
        ("800", "700"),
        ("\n1", "\n2"),
        ("90", "NaN"),
        ("-225", "inf"),
        ("1\t0\t0\n", "2\t0\t0\n"),
    ] {
        assert!(commands(&good.replace(from, to), map).is_err());
    }
    assert!(state("0\t2\t0\t-3\t-1\t0\tNaN\t0\t0", 0).is_err());
}

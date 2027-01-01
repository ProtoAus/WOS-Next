// SPDX-License-Identifier: GPL-2.0-or-later
//! WOS sampled .rec interchange. Neither commands nor local player state
//! are imported from a public recording. Playback only consumes bounded poses.
use super::Leg;
use std::fmt::Write;
use wosnext::{
    Result, check,
    labfeed::{self, Batch, Dot, Phase},
};

fn valid((track, stage): Leg) -> bool {
    track <= 99 && stage <= 63 && (track == 0 || stage == 0)
}

pub(super) fn encode(name: &str, (track, stage): Leg, b: &Batch) -> Result<Vec<u8>> {
    check(valid((track, stage)), "Unsupported WOS route.")?;
    b.validate()?;
    check(
        b.phase == Phase::Verified
            && b.zero + 1 < b.lead.len()
            && b.lead.len() >= 3
            && b.paths.is_empty()
            && b.pruned.is_empty(),
        "Not a finished TAS.",
    )?;
    // Both Main and Stage 1 start at segment 0; leg distinguishes them.
    let segment = stage.saturating_sub(1);
    let mut out = format!(
        "FTESURF-REC 5\nmap {name}\ntrack {track}\nstartseg {segment}\nleg {stage}\ntickrate 0.015\nmovetickrate 0.015\nclock sampled\nflags 0\nbegin\n"
    );
    for (i, p) in b.lead.iter().enumerate() {
        let time = (i as i64 - b.zero as i64) as f64 * 0.015;
        let [x, y, z] = p.pos;
        let [u, v, w] = p.vel;
        let flags = u8::from(p.flags & labfeed::GROUND != 0)
            | (u8::from(p.flags & labfeed::DUCK != 0) << 1)
            | (u8::from(p.flags & labfeed::JUMP != 0) << 2);
        // Visual samples don't carry input axes. Don't invent commands.
        writeln!(
            out,
            "{time:.3} {x} {y} {z} {u} {v} {w} {} {} {flags} 0 0 0 0",
            p.pitch, p.yaw
        )?;
    }
    writeln!(
        out,
        "end {} {} {} 0",
        b.lead.len() - 1 - b.zero,
        b.lead.len(),
        b.zero
    )?;
    Ok(out.into_bytes())
}

pub(super) fn decode(data: &[u8], name: &str, (track, stage): Leg, ticks: usize) -> Result<Batch> {
    const BAD: &str = "Invalid WOS TAS recording.";
    check(data.len() <= 8 << 20 && (1..=100_000).contains(&ticks), BAD)?;
    check(valid((track, stage)), BAD)?;
    let (mut leg, mut start) = (None, None);
    let mut rows = std::str::from_utf8(data)?.lines();
    check(
        rows.next().is_some_and(|s| s.starts_with("FTESURF-REC ")),
        BAD,
    )?;
    let (mut map, mut course, mut rate, mut started) = (None, None, false, false);
    for line in &mut rows {
        let mut f = line.split_ascii_whitespace();
        let key = f.next();
        let value = f.next();
        match key {
            Some("begin") => {
                started = true;
                break;
            }
            Some("map") => {
                check(map.is_none(), BAD)?;
                map = value;
            }
            Some("track") => {
                check(course.is_none(), BAD)?;
                course = Some(value.ok_or(BAD)?.parse::<usize>()?);
            }
            Some(field @ ("leg" | "startseg")) => {
                let slot = if field == "leg" { &mut leg } else { &mut start };
                check(slot.is_none(), BAD)?;
                *slot = Some(value.ok_or(BAD)?.parse::<usize>()?);
            }
            Some("movetickrate" | "tickrate") => {
                let dt = value.ok_or(BAD)?.parse::<f64>()?;
                if dt != 0. {
                    check((dt - 0.015).abs() <= 0.000001, BAD)?;
                    rate = true;
                }
            }
            _ => {}
        }
    }
    check(
        started
            && rate
            && map.is_some_and(|s| s.eq_ignore_ascii_case(name))
            && course.unwrap_or(0) == track
            && leg.unwrap_or(0) == stage
            && start.unwrap_or(0) == stage.saturating_sub(1),
        BAD,
    )?;
    let mut lead: Vec<Dot> = vec![];
    let mut end = None;
    let mut last_time = f64::NEG_INFINITY;
    // Public files may have variable packet spacing. Sample the visual at
    // 15 ms, never interpolating through a stage teleport.
    let mut prev: Option<Dot> = None;
    for line in rows {
        let mut f = line.split_ascii_whitespace();
        let Some(tag) = f.next() else { continue };
        if tag == "end" {
            end = Some(f.next().ok_or(BAD)?.parse::<usize>()?);
            break;
        }
        let Ok(t) = tag.parse::<f64>() else { continue };
        check(t.is_finite() && t > last_time && t.abs() < 100000., BAD)?;
        let mut num = || -> Result<f32> {
            let n = f.next().ok_or(BAD)?.parse::<f32>()?;
            check(n.abs() <= 1e6, BAD)?;
            Ok(n)
        };
        let pos = [num()?, num()?, num()?];
        let vel = [num()?, num()?, num()?];
        let (pitch, yaw) = (num()?, num()?);
        let bits = f.next().ok_or(BAD)?.parse::<u32>()?;
        check(
            pitch.abs() <= 180. && vel.iter().all(|n| n.abs() <= 100_000.) && f.nth(3).is_some(),
            BAD,
        )?;
        let flags = if bits & 1 != 0 { labfeed::GROUND } else { 0 }
            | if bits & 2 != 0 { labfeed::DUCK } else { 0 }
            | if bits & 4 != 0 { labfeed::JUMP } else { 0 };
        let p = Dot {
            pos,
            vel,
            pitch,
            yaw,
            flags,
            eye: if bits & 2 != 0 { 46. } else { 64. },
            speed: vel[0].hypot(vel[1]),
        };
        let a = prev.unwrap_or(p);
        let jump = (0..3)
            .any(|j| (p.pos[j] - a.pos[j]).abs() > 128. + (t - last_time) as f32 * a.vel[j].abs());
        check(prev.is_some() || t <= 0., BAD)?;
        while lead.len() <= ticks && lead.len() as f64 * 0.015 <= t + 0.000001 {
            let at = lead.len() as f64 * 0.015;
            let mut dot = p;
            if jump && at + 0.000001 < t {
                dot = a;
            } else if !jump && prev.is_some() {
                let u = ((at - last_time) / (t - last_time)).clamp(0., 1.) as f32;
                for j in 0..3 {
                    dot.pos[j] = a.pos[j] + (p.pos[j] - a.pos[j]) * u;
                }
            }
            if lead
                .last()
                .is_some_and(|d| (0..3).any(|j| (dot.pos[j] - d.pos[j]).abs() > 160.))
            {
                dot.flags |= labfeed::CUT;
            }
            lead.push(dot);
        }
        last_time = t;
        prev = Some(p);
    }
    check(
        end == Some(ticks) && !lead.is_empty() && ticks < lead.len() + 2,
        BAD,
    )?;
    lead.resize(ticks + 1, *lead.last().ok_or(BAD)?);
    Ok(Batch {
        phase: Phase::Verified,
        zero: 0,
        lead,
        paths: vec![],
        pruned: vec![],
        steps: 0,
        width: 1,
        kept: 1,
        round: 0,
    })
}

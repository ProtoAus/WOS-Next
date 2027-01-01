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
            | (u8::from(p.flags & labfeed::JUMP != 0) << 2)
            | (u8::from(p.flags & labfeed::BOARD != 0) << 4);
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

pub(in crate::play) fn decode(
    data: &[u8],
    name: &str,
    (track, stage): Leg,
    ticks: usize,
) -> Result<Batch> {
    const BAD: &str = "Invalid WOS TAS recording.";
    check(data.len() <= 8 << 20 && (1..=100_000).contains(&ticks), BAD)?;
    check(valid((track, stage)), BAD)?;
    read(data, name, (track, stage), ticks, None)
}

#[derive(Clone, Copy)]
pub(in crate::play) struct Ranked {
    pub parent: bool,
    pub ms: u64,
}

// A ranked stage can refer to a full recording. Match a successful
// stagepost to the following stage boundary (or trailer for the last).
// On earlier files use the box exit / last restart within that window.
fn stage_start(rows: std::str::Lines<'_>, stage: usize, ticks: usize) -> Result<usize> {
    const BAD: &str = "No matching stage in this recording.";
    let seg = stage.checked_sub(1).ok_or(BAD)?;
    let mut start = (seg == 0).then_some(0);
    let mut posted = None;
    for line in rows {
        let mut fields = line.split_ascii_whitespace();
        let tag = fields.next().unwrap_or("");
        if !matches!(
            tag,
            "stage" | "stagestart" | "restart" | "stagepost" | "end"
        ) {
            continue;
        }
        let mut next = || {
            fields
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or(BAD)
        };
        let (index, at) = if tag == "end" {
            (stage, next()?)
        } else {
            (next()?, next()?)
        };
        if index == seg {
            if tag == "stagepost" {
                posted = Some(at);
            } else {
                start = Some(at);
            }
        } else if index == stage && matches!(tag, "stage" | "end") {
            if let Some(duration) = posted {
                check(duration == ticks, BAD)?;
                return Ok(at.checked_sub(duration).ok_or(BAD)?);
            }
            let start = start.ok_or(BAD)?;
            check(at.checked_sub(start) == Some(ticks), BAD)?;
            return Ok(start);
        }
    }
    Err(BAD.into())
}

pub(in crate::play) fn read(
    data: &[u8],
    name: &str,
    (track, stage): Leg,
    ticks: usize,
    ranked: Option<Ranked>,
) -> Result<Batch> {
    const BAD: &str = "Recording does not match this map, course or time.";
    check(
        (1..=600_000).contains(&ticks) && data.len() <= 32 << 20,
        BAD,
    )?;
    let (mut leg, mut start) = (None, None);
    let mut rows = std::str::from_utf8(data)?.lines();
    check(
        rows.next().is_some_and(|s| s.starts_with("FTESURF-REC ")),
        BAD,
    )?;
    let (mut map, mut course, mut rate, mut started) = (None, None, None, false);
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
            Some("tickrate") => {
                let dt = value.ok_or(BAD)?.parse::<f64>()?;
                check(rate.is_none() && (0.001..=0.1).contains(&dt), BAD)?;
                rate = Some(dt);
            }
            Some("movetickrate") if ranked.is_none() => {
                let dt = value.ok_or(BAD)?.parse::<f64>()?;
                check(dt == 0. || (dt - 0.015).abs() <= 0.000001, BAD)?;
            }
            _ => {}
        }
    }
    let dt = rate.ok_or(BAD)?;
    let parent = ranked.is_some_and(|r| r.parent);
    let file_stage = if parent { 0 } else { stage };
    check(
        started
            && map.is_some_and(|s| s.eq_ignore_ascii_case(name))
            && course.unwrap_or(0) == track
            && leg.unwrap_or(0) == file_stage
            && start.unwrap_or(0) == file_stage.saturating_sub(1),
        BAD,
    )?;
    let first = if parent {
        stage_start(rows.clone(), stage, ticks)?
    } else {
        0
    };
    let finish = first.checked_add(ticks).ok_or(BAD)?;
    let count = if let Some(r) = ranked {
        check((ticks as f64 * dt * 1000. - r.ms as f64).abs() <= 1., BAD)?;
        ((ticks as f64 * dt / 0.015).round() as usize).max(1)
    } else {
        check((dt - 0.015).abs() <= 0.000001, BAD)?;
        ticks
    };
    check(count <= 300_000, BAD)?;
    let mut lead: Vec<Dot> = vec![];
    let mut end = None;
    let mut last_time = f64::NEG_INFINITY;
    // Public files may have variable packet spacing. Sample the visual at
    // 15 ms, never interpolating through a stage teleport.
    let mut prev: Option<Dot> = None;
    let mut cut = false;
    let mut after_warp = false;
    for line in rows {
        let mut f = line.split_ascii_whitespace();
        let Some(tag) = f.next() else { continue };
        if tag == "end" {
            end = Some(f.next().ok_or(BAD)?.parse::<usize>()?);
            break;
        }
        if tag == "warp" {
            after_warp = true;
            continue;
        }
        let Ok(t) = tag.parse::<f64>() else { continue };
        let t = t - first as f64 * dt;
        check(
            t.is_finite() && t > last_time && t.abs() < 100000.,
            "Invalid recording timestamps.",
        )?;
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
            "Incomplete or invalid recorded pose.",
        )?;
        let flags = if bits & 1 != 0 { labfeed::GROUND } else { 0 }
            | if bits & 2 != 0 { labfeed::DUCK } else { 0 }
            | if bits & 4 != 0 { labfeed::JUMP } else { 0 }
            | if bits & 16 != 0 { labfeed::BOARD } else { 0 };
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
        let jump = after_warp
            || (0..3).any(|j| {
                (p.pos[j] - a.pos[j]).abs() > 128. + (t - last_time) as f32 * a.vel[j].abs()
            });
        check(
            prev.is_some() || t <= if ranked.is_some() { dt } else { 0. },
            BAD,
        )?;
        let mut pending = jump;
        while lead.len() <= count && lead.len() as f64 * 0.015 <= t + 0.000001 {
            let at = lead.len() as f64 * 0.015;
            let mut dot = p;
            if jump && at + 0.000001 < t {
                dot = a;
            } else if !jump && prev.is_some() {
                let u = ((at - last_time) / (t - last_time)).clamp(0., 1.) as f32;
                for j in 0..3 {
                    dot.pos[j] = a.pos[j] + (p.pos[j] - a.pos[j]) * u;
                    dot.vel[j] = a.vel[j] + (p.vel[j] - a.vel[j]) * u;
                }
            }
            dot.speed = dot.vel[0].hypot(dot.vel[1]);
            if pending && at + 0.000001 >= t {
                cut = true;
                pending = false;
            }
            if cut
                || lead
                    .last()
                    .is_some_and(|d| (0..3).any(|j| (dot.pos[j] - d.pos[j]).abs() > 160.))
            {
                dot.flags |= labfeed::CUT;
            }
            cut = false;
            lead.push(dot);
        }
        // The first post-warp sample may fall between two output ticks.
        cut |= pending;
        after_warp = false;
        last_time = t;
        prev = Some(p);
    }
    // A stage PB can survive an abandoned main run. The selected window
    // must still have its own finish boundary (checked by stage_start) and
    // samples through that boundary. A standalone replay needs its trailer.
    let complete = if parent {
        end.is_none_or(|t| t >= finish)
    } else {
        end == Some(ticks)
    };
    check(
        complete && !lead.is_empty() && count < lead.len() + 2,
        "Incomplete recording or wrong finish tick.",
    )?;
    lead.resize(count + 1, *lead.last().ok_or(BAD)?);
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

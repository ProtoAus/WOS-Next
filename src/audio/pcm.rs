// SPDX-License-Identifier: GPL-2.0-or-later
//! Fixed-rate mono bank. Decode only the uncompressed PCM used by the selected
//! Source effects. No codec, sample conversion or loop stitching in the mixer.
use crate::{
    mounts::sounds::{AIR, SCRAPE, STEPS, WHOOSH},
    pack::{Bytes, Result, check},
};

const RATE: usize = 48_000;

fn pcm(bytes: &[u8], seconds: usize, limit: usize) -> Result<Vec<f32>> {
    check(
        bytes.starts_with(b"RIFF") && bytes.span(8, 4)? == b"WAVE",
        "WAV header",
    )?;
    let mut chunks = bytes.span(8, bytes.u(4)?)?.get(4..).ok_or("short WAV")?;
    let (mut fmt, mut data) = (None, None);
    while !chunks.is_empty() {
        let n = chunks.u(4)?;
        let body = chunks.span(8, n)?;
        match &chunks[..4] {
            b"fmt " => check(fmt.replace(body).is_none(), "duplicate WAV format")?,
            b"data" => check(data.replace(body).is_none(), "duplicate WAV data")?,
            _ => (), // cue, LIST, smpl ...
        }
        chunks = chunks.get(8 + n + (n & 1)..).ok_or("WAV padding")?;
    }
    let fmt = fmt.ok_or("missing WAV format")?;
    let data = data.ok_or("missing WAV samples")?;
    let (channels, rate, bits) = (fmt.h(2)?, fmt.u(4)?, fmt.h(14)?);
    check(
        fmt.h(0)? == 1
            && matches!(bits, 8 | 16)
            && matches!(channels, 1 | 2)
            && (8000..=RATE).contains(&rate),
        "unsupported WAV format",
    )?;
    let stride = channels * bits / 8;
    check(
        fmt.h(12)? == stride && fmt.u(8)? == stride * rate && data.len().is_multiple_of(stride),
        "WAV frame alignment",
    )?;
    let frames = data.len() / stride;
    check(
        (rate / 100..=rate * seconds).contains(&frames),
        "WAV duration",
    )?;
    let sample = |frame: usize| {
        let at = frame * stride;
        let value = |i: usize| {
            if bits == 8 {
                (data[i] as f32 - 128.) / 128.
            } else {
                i16::from_le_bytes([data[i], data[i + 1]]) as f32 / 32768.
            }
        };
        if channels == 1 {
            value(at)
        } else {
            (value(at) + value(at + bits / 8)) * 0.5
        }
    };
    let len = (frames as u64 * RATE as u64 / rate as u64) as usize;
    let len = len.min(limit);
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let phase = i as u64 * rate as u64;
        let frame = (phase / RATE as u64) as usize;
        let t = (phase % RATE as u64) as f32 / RATE as f32;
        let a = sample(frame);
        out.push(a + t * (sample((frame + 1).min(frames - 1)) - a));
    }
    Ok(out)
}

// At most 300 ms per step, 500 ms per impact, 200 ms for the whoosh,
// 2 s per scrape and 6 s for wind: under 6.5 MiB for all 76 effects.
pub(super) fn decode(slot: usize, bytes: &[u8]) -> Option<Vec<f32>> {
    let limit = match slot {
        0..STEPS => RATE * 3 / 10,
        STEPS..WHOOSH => RATE / 2,
        WHOOSH => RATE * 2, // crop after skipping the run-in
        SCRAPE..AIR => RATE * 2,
        AIR => RATE * 6,
        _ => return None,
    };
    let looping = slot >= SCRAPE;
    let mut out = pcm(bytes, if looping { 6 } else { 2 }, limit).ok()?;
    if looping {
        // Blend the tail into the first 20 ms, then start after that overlap.
        let n = (RATE / 50).min(out.len() / 4);
        let tail = out.len() - n;
        for i in 0..n {
            let t = i as f32 / n as f32;
            out[tail + i] += t * (out[i] - out[tail + i]);
        }
        out.drain(..n);
    } else {
        if slot == WHOOSH {
            // A direction change needs just the close pass, not the long run-in.
            out.drain(..(RATE * 3 / 10).min(out.len() / 4));
            out.truncate(RATE / 5);
            out.shrink_to_fit();
        }
        let attack = (if slot == WHOOSH {
            RATE / 20
        } else {
            RATE / 500
        })
        .min(out.len() / 2);
        // Keep the transient, but fade any clipped-off footstep/impact tail.
        let tail = if out.len() == limit {
            RATE / 50
        } else {
            attack
        };
        for (i, sample) in out.iter_mut().take(attack).enumerate() {
            *sample *= i as f32 / attack as f32;
        }
        for (i, sample) in out.iter_mut().rev().take(tail).enumerate() {
            *sample *= i as f32 / tail as f32;
        }
    }
    Some(out)
}

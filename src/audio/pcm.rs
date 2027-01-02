// SPDX-License-Identifier: GPL-2.0-or-later
//! Fixed-rate mono bank. Decode only the uncompressed PCM used by the selected
//! Source effects. No codec, sample conversion or loop stitching in the mixer.
use crate::{
    mounts::sounds::{AIR, SCRAPE, STEPS, STRAFE},
    pack::{Bytes, Result, check},
};

const RATE: usize = 48_000;

/// The samples as recorded, mixed down to one channel, and their rate.
pub(super) fn read(bytes: &[u8], seconds: usize) -> Result<(Vec<f32>, f32)> {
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
    Ok(((0..frames).map(sample).collect(), rate as f32))
}

fn pcm(bytes: &[u8], seconds: usize, limit: usize) -> Result<Vec<f32>> {
    let (samples, rate) = read(bytes, seconds)?;
    let (frames, rate) = (samples.len(), rate as u64);
    let len = (frames as u64 * RATE as u64 / rate) as usize;
    let len = len.min(limit);
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let phase = i as u64 * rate;
        let frame = (phase / RATE as u64) as usize;
        let t = (phase % RATE as u64) as f32 / RATE as f32;
        let a = samples[frame];
        out.push(a + t * (samples[(frame + 1).min(frames - 1)] - a));
    }
    Ok(out)
}

// At most 300 ms per step, 500 ms per impact,
// 5 s per scrape and strafe, 11 s for air: under 10 MiB for all 76 effects.
pub(super) fn decode(slot: usize, bytes: &[u8]) -> Option<Vec<f32>> {
    let limit = match slot {
        0..STEPS => RATE * 3 / 10,
        STEPS..SCRAPE => RATE / 2,
        SCRAPE..=STRAFE => RATE * 5,
        AIR => RATE * 11,
        _ => return None,
    };
    let looping = slot >= SCRAPE;
    let mut out = pcm(bytes, if looping { limit / RATE } else { 2 }, limit).ok()?;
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
        let attack = (RATE / 500).min(out.len() / 2);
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

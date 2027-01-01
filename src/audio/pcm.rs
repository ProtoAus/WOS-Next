// SPDX-License-Identifier: GPL-2.0-or-later
//! Fixed-rate mono bank. Decode only the uncompressed PCM used by the selected
//! Source effects. No codec, sample conversion or loop stitching in the mixer.
use crate::pack::{Bytes, Result, check};

const RATE: usize = 48_000;
const SWISH: usize = 5;
const FIRST_LOOP: usize = 6;

fn pcm(bytes: &[u8], seconds: usize) -> Result<Vec<f32>> {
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

// Six one-shots <= 2 s, two loops <= 6 s: < 5 MiB of decoded samples.
pub(super) fn decode(slot: usize, bytes: &[u8]) -> Option<Vec<f32>> {
    let looping = slot >= FIRST_LOOP;
    let mut out = pcm(bytes, if looping { 6 } else { 2 }).ok()?;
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
        if slot == SWISH {
            // A direction change needs just the close pass, not the long run-in.
            out.drain(..(RATE * 3 / 10).min(out.len() / 4));
            out.truncate(RATE / 5);
        }
        let n = (if slot == SWISH { RATE / 20 } else { RATE / 500 }).min(out.len() / 2);
        let last = out.len() - 1;
        for i in 0..n {
            let t = i as f32 / n as f32;
            out[i] *= t;
            out[last - i] *= t;
        }
    }
    Some(out)
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Convert validated RGBExp32 blocks into the colour and directional atlas planes.
use super::{
    ATLAS, Bake, Result, V, from_fn, legacy_channel, loading, rgbexp, scale, source_sample,
};
use std::sync::OnceLock;

pub(super) mod layers;
#[cfg(test)]
mod tests;

type Pixel = [u8; 4];
type Encoded = (Pixel, Pixel);

// A channel's transfer functions depend on just two bytes: its value and
// the exponent shared by RGB. There are no map- or worker-specific inputs.
struct Curve {
    hdr: [u8; 256],
    gamma: [f32; 256],
    fixed: [u32; 256],
}

#[inline]
fn curve(exponent: u8) -> &'static Curve {
    static ROWS: [OnceLock<Curve>; 256] = [const { OnceLock::new() }; 256];
    ROWS[exponent as usize].get_or_init(|| {
        let s = rgbexp(&[1, 0, 0, exponent])[0];
        let gamma = from_fn(|i| (i as f32 * s).powf(1. / 2.2));
        Curve {
            hdr: gamma.map(|x| (255. * (0.5 * x)).round() as u8),
            gamma,
            fixed: from_fn(|i| (legacy_channel(i as f32 * s) * 2048.) as u32),
        }
    })
}

#[inline]
fn colour<const HDR: bool>([r, g, b, e]: Pixel) -> Pixel {
    let row = curve(e);
    if HDR {
        return [
            row.hdr[r as usize],
            row.hdr[g as usize],
            row.hdr[b as usize],
            128,
        ];
    }
    // The RGB9E5 reader and writer each round to a shared power-of-two
    // unit, minimum 1/1024. floor(x * 2048) keeps every half-unit boundary.
    // A saturated u32 already exceeds the largest representable mantissa.
    let fixed = [r, g, b].map(|v| row.fixed[v as usize]);
    let peak = |v: [u32; 3]| v[0].max(v[1]).max(v[2]);
    // Relative to the minimum unit, the reader shift advances at 0.5,
    // 1, 2, ... (1024, 2048, 4096, ... fixed). The exponent caps at 16.
    let shift = peak(fixed).max(512).ilog2() - 9;
    let shift = shift.min(16);
    // Style 'm' with overbright: 128 * 264 / 1024 = 33. The intermediate
    // page numerator is exact in units of 1/65536, so even the smallest
    // writer unit is 64. Preserve both rounds, including ties and white.
    let page = fixed.map(|x| {
        let mantissa = (((x >> shift) + 1) >> 1).min(511);
        (mantissa * 33) << shift
    });
    let shift = peak(page).max(16384).ilog2() - 14;
    let [r, g, b] = page.map(|x| {
        let m = (x + (32 << shift)) >> (6 + shift);
        (m.min(511) << shift).min(1023)
    });
    (r | g << 10 | b << 20 | 3 << 30).to_le_bytes()
}

// Directional channels repeat even when the full samples differ. Cache
// their linear contributions *before* applying the RGB luminance weights.
#[derive(Clone, Copy, Default)]
struct Channel {
    key: u64,
    linear: V,
    mean: f32,
}

const SLOT_BITS: u32 = 9;
const SLOTS: usize = 1 << SLOT_BITS;
struct Directional<const HDR: bool> {
    pixels: [([Pixel; 4], Encoded); SLOTS],
    channels: [Channel; SLOTS],
}

impl<const HDR: bool> Directional<HDR> {
    fn new() -> Self {
        // Zero keys are genuine black samples, not empty markers.
        let dark = if HDR { [0, 0, 0, 128] } else { [0, 0, 0, 192] };
        Self {
            pixels: [([[0; 4]; 4], (dark, [85; 4])); SLOTS],
            channels: [Channel::default(); SLOTS],
        }
    }

    #[inline]
    fn lookup(&mut self, samples: [Pixel; 4], scales: &[f32; 256]) -> Encoded {
        let [f, a, b, c] = samples.map(u32::from_le_bytes);
        let hash = f ^ a.rotate_left(7) ^ b.rotate_left(13) ^ c.rotate_left(21);
        let index = hash.wrapping_mul(0x9e37_79b9) >> (u32::BITS - SLOT_BITS);
        let slot = &mut self.pixels[index as usize];
        if slot.0 != samples {
            *slot = (samples, Self::encode(&mut self.channels, samples, scales));
        }
        slot.1
    }

    fn encode(
        channels: &mut [Channel; SLOTS],
        samples: [Pixel; 4],
        scales: &[f32; 256],
    ) -> Encoded {
        let exps = u32::from_le_bytes(samples.map(|p| p[3]));
        let mut weights = [0.; 3];
        let mut mean = [0.; 3];
        for c in 0..3 {
            let bytes = samples.map(|p| p[c]);
            // Match all four exponent/value pairs. A collision evicts one
            // entry but cannot substitute another channel's lighting.
            let key = (exps as u64) << 32 | u32::from_le_bytes(bytes) as u64;
            let index = key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (u64::BITS - SLOT_BITS);
            let slot = &mut channels[index as usize];
            if slot.key != key {
                *slot = Channel {
                    key,
                    ..Channel::default()
                };
                let pages: V =
                    from_fn(|i| bytes[i + 1] as f32 * scales[samples[i + 1][3] as usize]);
                let total = pages[0] + pages[1] + pages[2];
                if total > 0. {
                    // Normalize against the flat page before crossing the sRGB curve.
                    let k = curve(samples[0][3]).gamma[bytes[0] as usize] * 1.5 / total;
                    slot.linear = pages.map(|x| {
                        let a = (k * x).min(1.);
                        if a <= 0.04045 {
                            a / 12.92
                        } else {
                            ((a + 0.055) / 1.055).powf(2.4)
                        }
                    });
                    if !HDR {
                        let m = slot.linear.iter().fold(0., |m, x| m + x / 3.);
                        slot.mean = (2. * legacy_channel(m)).powf(2.2);
                    }
                }
            }
            mean[c] = slot.mean;
            for (w, x) in weights.iter_mut().zip(slot.linear) {
                *w += x * [0.2126, 0.7152, 0.0722][c];
            }
        }
        let sum = weights.iter().sum::<f32>();
        let direction = if sum > 0. {
            let [r, g, b] = scale(weights, 1. / sum).map(|x| (255. * x).round() as u8);
            [r, g, b, 85]
        } else {
            [85; 4]
        };
        let flat = if HDR {
            samples[0]
        } else {
            // RNM writes the mean through RGBExp32 before page conversion.
            // Dark channels share the exponent of the brightest channel.
            let peak = mean.into_iter().fold(0., f32::max);
            let biased = ((peak.to_bits() >> 23) + 1).clamp(1, 247);
            let step = f32::from_bits(biased << 23) / 255.;
            let [r, g, b] = mean.map(|x| (x / step).round() as u8);
            [r, g, b, (biased as i32 - 127) as u8]
        };
        (colour::<HDR>(flat), direction)
    }
}

pub(super) fn fill<const HDR: bool>(
    work: &[Bake<'_>],
    row_starts: &[(usize, usize)],
    workers: usize,
    rgba: &mut [u8],
    direction: &mut [u8],
) -> Result<()> {
    let height = rgba.len() / (ATLAS * 4);
    let stripe = if workers == 1 {
        height
    } else {
        height.div_ceil(workers * 4)
    };
    let scales: [f32; 256] = from_fn(|e| rgbexp(&[1, 0, 0, e as u8])[0]);
    let stripes = rgba
        .as_chunks_mut::<4>()
        .0
        .chunks_mut(stripe * ATLAS)
        .zip(direction.as_chunks_mut::<4>().0.chunks_mut(stripe * ATLAS))
        .enumerate();
    loading::batches(workers, stripes, |(id, (rgba, direction))| {
        let top = id * stripe;
        // A stripe can bisect a packed row. Start at that row's first face.
        let row = row_starts.partition_point(|&(y, _)| y <= top) - 1;
        let mut src_x = [0u16; ATLAS];
        let mut cache = Directional::<HDR>::new();
        for bake in &work[row_starts[row].1..] {
            let &Bake {
                x,
                y,
                w,
                h,
                sw,
                sh,
                bump,
                ref block,
            } = bake;
            if y >= top + stripe {
                break;
            }
            let start = y.max(top);
            let end = (y + h + 2).min(top + stripe);
            if start >= end {
                continue;
            }
            if w != sw {
                // Validated source extents are at most 16384 samples.
                for (i, src) in src_x[..w].iter_mut().enumerate() {
                    *src = source_sample(i + 1, sw, w) as u16;
                }
            }
            let samples = block.as_chunks::<4>().0;
            let page = sw * sh;
            let mut previous = None;
            for line in start..end {
                let sy = if h == sh {
                    (line - y).clamp(1, h) - 1
                } else {
                    source_sample(line - y, sh, h)
                };
                let left = (line - top) * ATLAS + x;
                if previous == Some(sy) {
                    // Duplicate a guard only from this stripe, never from
                    // a row another worker might still be writing.
                    let src = left - ATLAS;
                    rgba.copy_within(src..src + w + 2, left);
                    if bump {
                        direction.copy_within(src..src + w + 2, left);
                    }
                    continue;
                }
                previous = Some(sy);
                let base = sy * sw;
                let row = &mut rgba[left..left + w + 2];
                let dst = &mut row[1..=w];
                if bump {
                    let dir = &mut direction[left..left + w + 2];
                    let input: [&[Pixel]; 4] = from_fn(|k| {
                        let off = base + k * page;
                        &samples[off..off + sw]
                    });
                    for (i, (pixel, weight)) in dst.iter_mut().zip(&mut dir[1..=w]).enumerate() {
                        let u = if w == sw { i } else { src_x[i] as usize };
                        (*pixel, *weight) = cache.lookup(input.map(|row| row[u]), &scales);
                    }
                    dir[0] = dir[1];
                    dir[w + 1] = dir[w];
                } else {
                    // The direction plane was initialized to neutral [85; 4].
                    let input = &samples[base..base + sw];
                    for (i, pixel) in dst.iter_mut().enumerate() {
                        let u = if w == sw { i } else { src_x[i] as usize };
                        *pixel = colour::<HDR>(input[u]);
                    }
                }
                row[0] = row[1];
                row[w + 1] = row[w];
            }
        }
        Ok(())
    })?;
    Ok(())
}

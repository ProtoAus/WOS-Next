// SPDX-License-Identifier: GPL-2.0-or-later
//! Keep the scalar conversions as an independent oracle, not as a second loader.
use super::*;

fn shared_exponent(v: V) -> V {
    let peak = v.into_iter().fold(0., f32::max);
    let biased = ((peak.to_bits() >> 23) + 1).clamp(126, 142);
    let unit = f32::from_bits((biased - 9) << 23);
    v.map(|x| (x / unit).round().clamp(0., 511.) * unit)
}

fn pack_ldr(sample: V) -> Pixel {
    let page =
        shared_exponent(sample.map(legacy_channel)).map(|x| (x * (128. * 264.)).floor() / 65536.);
    let [r, g, b] = shared_exponent(page).map(|x| (x * 1024.).min(1023.) as u32);
    (r | g << 10 | b << 20 | 3 << 30).to_le_bytes()
}

fn pack_hdr(flat: V) -> Pixel {
    let [r, g, b] = flat.map(|x| (255. * (0.5 * x.powf(1. / 2.2))).round() as u8);
    [r, g, b, 128]
}

fn reference([f, a, b, c]: [Pixel; 4], hdr: bool) -> Encoded {
    let flat = rgbexp(&f);
    let pages = [a, b, c].map(|sample| rgbexp(&sample));
    let mut weights = [0.; 3];
    let mut mean = [0.; 3];
    for c in 0..3 {
        let total = pages[0][c] + pages[1][c] + pages[2][c];
        if total <= 0. {
            continue;
        }
        let k = flat[c].powf(1. / 2.2) * 1.5 / total;
        for i in 0..3 {
            let a = (k * pages[i][c]).min(1.);
            let lin = if a <= 0.04045 {
                a / 12.92
            } else {
                ((a + 0.055) / 1.055).powf(2.4)
            };
            weights[i] += lin * [0.2126, 0.7152, 0.0722][c];
            mean[c] += lin / 3.;
        }
    }
    let sum = weights.iter().sum::<f32>();
    let weights = if sum > 0. {
        scale(weights, 1. / sum)
    } else {
        [1. / 3.; 3]
    };
    let [r, g, b] = weights.map(|x| (255. * x).round() as u8);
    let colour = if hdr {
        pack_hdr(flat)
    } else {
        let linear = mean.map(|x| (2. * legacy_channel(x)).powf(2.2));
        let peak = linear.into_iter().fold(0., f32::max);
        let step = f32::from_bits(((peak.to_bits() >> 23) + 1).clamp(1, 247) << 23) / 255.;
        pack_ldr(linear.map(|x| (x / step).round().min(255.) * step))
    };
    (colour, [r, g, b, 85])
}

#[test]
fn flat_transfer_matches_scalar_rounding_and_saturation() {
    for e in 0..=255 {
        for v in 0..=255u8 {
            let p = [v, 255 - v, v.wrapping_mul(47), e];
            assert_eq!(colour::<true>(p), pack_hdr(rgbexp(&p)), "HDR {p:?}");
            assert_eq!(colour::<false>(p), pack_ldr(rgbexp(&p)), "LDR {p:?}");
        }
    }
    // Exercise each possible smaller channel under peaks near the shared
    // exponent boundaries, including exact white and half-unit ties.
    for e in [-5i8, -1, 0, 1, 4, 9] {
        for hi in 0..=255u8 {
            for lo in 0..=hi {
                let p = [hi, lo, hi - lo, e as u8];
                assert_eq!(colour::<false>(p), pack_ldr(rgbexp(&p)), "{p:?}");
            }
        }
    }
}

fn check_directional<const HDR: bool>() {
    let scales = from_fn(|e| rgbexp(&[1, 0, 0, e as u8])[0]);
    let mut cache = Directional::<HDR>::new();
    let mut check = |p| {
        let expected = reference(p, HDR);
        assert_eq!(cache.lookup(p, &scales), expected, "{p:?}");
        assert_eq!(cache.lookup(p, &scales), expected, "repeat {p:?}");
    };
    // The first two keys hash to slot zero. Revisiting the all-zero
    // sample after eviction must give the same neutral direction.
    check([[0; 4]; 4]);
    check([[128, 0, 0, 0], [1, 0, 0, 0], [0; 4], [0; 4]]);
    check([[0; 4]; 4]);
    check([[255, 255, 255, 127]; 4]);
    check([[255, 255, 255, 128]; 4]);
    let mut seed = 12345u32;
    let mut byte = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 24) as u8
    };
    for i in 0..8192 {
        let mut p: [Pixel; 4] = from_fn(|_| from_fn(|_| byte()));
        if i % 2 == 0 {
            for sample in &mut p {
                sample[3] = (sample[3] % 20).wrapping_sub(12);
            }
        }
        check(p);
        // Reuse channels while changing an adjacent channel or just an exponent.
        p[1][0] ^= 127;
        check(p);
        p[2][3] ^= 1;
        check(p);
    }
}

#[test]
fn directional_cache_matches_scalar_across_evictions() {
    check_directional::<false>();
    check_directional::<true>();
}

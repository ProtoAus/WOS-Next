// SPDX-License-Identifier: GPL-2.0-or-later
//! A face can hold up to four layers of light: what always shines, then one
//! for each lamp (or sun) that a map can switch or that flickers. Add up those
//! that are lit when a map starts; a flickering one counts with its average.
use super::*;
use crate::pack::{Entity, Files, entities, field};
use std::borrow::Cow;

/// 'a' is dark, 'm' is the brightness that was baked.
const PATTERNS: [&str; 13] = [
    "m",
    "mmnmmommommnonmmonqnmmo",
    "abcdefghijklmnopqrstuvwxyzyxwvutsrqponmlkjihgfedcba",
    "mmmmmaaaaammmmmaaaaaabcdefgabcdefg",
    "mamamamamama",
    "jklmnopqrstuvwxyzyxwvutsrqponmlkj",
    "nmonqnmomnmomomno",
    "mmmaaaabcdefgmmmmaaaammmaamm",
    "mmmaaammmaaammmabcdefaaaammmmabcdefmmmaaaa",
    "aaaaaaaazzzzzzzz",
    "mmamammmmammamamaaamammma",
    "abcdefghijklmnopqrrqponmlkjihgfedcba",
    "mmnnmmnnnmmnn",
];
fn average(pattern: &str) -> f32 {
    let sum: f32 = pattern
        .bytes()
        .map(|c| f32::from(c.to_ascii_lowercase().saturating_sub(b'a').min(25)) / 12.)
        .sum();
    sum / pattern.len().max(1) as f32
}

/// Newer compilers put a page with a mask of the sun after each layer, and
/// say so in the flags of the map (59).
const MASKED: u32 = 8;

/// How bright each style is at the start of the map.
pub(in crate::scene) struct Styles {
    level: [f32; 256],
    masked: bool,
}
impl Styles {
    pub fn read(f: &Files) -> Self {
        let ents = if f.contains_key("0") {
            entities(f).unwrap_or_default()
        } else {
            vec![]
        };
        let flags = f.get("59").and_then(|b| b.first_chunk::<4>());
        let masked = flags.is_some_and(|b| u32::from_le_bytes(*b) & MASKED != 0);
        Self::new(&ents, masked)
    }
    fn new(ents: &[Entity], masked: bool) -> Self {
        let mut level = [0f32; 256];
        for (at, pattern) in level.iter_mut().zip(PATTERNS) {
            *at = average(pattern);
        }
        for e in ents {
            if !field(e, "classname").starts_with("light") {
                continue;
            }
            let Ok(style @ 32..=254) = field(e, "style").parse::<u8>() else {
                continue;
            };
            // "Initially dark".
            if field(e, "spawnflags").parse().unwrap_or(0u32) & 1 != 0 {
                continue;
            }
            let pattern = field(e, "pattern");
            let lit = if pattern.is_empty() {
                1.
            } else {
                average(pattern)
            };
            let at = &mut level[usize::from(style)];
            *at = at.max(lit);
        }
        Self { level, masked }
    }
    /// The light of one face. `styles` are its four style numbers, `size` the
    /// bytes of one layer and `page` those of one picture of it; `light` is
    /// all of them from the first one on.
    pub fn sum<'a>(
        &self,
        styles: [u8; 4],
        size: usize,
        page: usize,
        light: &'a [u8],
    ) -> Option<Cow<'a, [u8]>> {
        let step = size + if self.masked { page } else { 0 };
        let base = light.get(..size)?;
        let mut more = vec![];
        for (i, &style) in styles.iter().enumerate().skip(1) {
            // Old compilers leave zeros where there is no further layer.
            if style == 255 || style == 0 {
                break;
            }
            let level = self.level[usize::from(style)];
            if level > 0.
                && let Some(layer) = light.get(i * step..i * step + size)
            {
                more.push((level, layer.as_chunks::<4>().0));
            }
        }
        if more.is_empty() {
            return Some(Cow::Borrowed(base));
        }
        let scales: [f32; 256] = from_fn(|e| 2f32.powi(i32::from(e as u8 as i8)));
        let value = |[r, g, b, e]: Pixel| [r, g, b].map(|c| f32::from(c) * scales[usize::from(e)]);
        let mut out = base.to_vec();
        for (i, pixel) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let mut total = value(*pixel);
            let mut changed = false;
            for &(level, layer) in &more {
                let add = value(layer[i]);
                changed |= add != [0.; 3];
                for (t, a) in total.iter_mut().zip(add) {
                    *t += a * level;
                }
            }
            if changed {
                *pixel = pack(total);
            }
        }
        Some(Cow::Owned(out))
    }
}

/// Back to eight bits a channel and one shared exponent.
fn pack(v: V) -> Pixel {
    let peak = v[0].max(v[1]).max(v[2]);
    if !(peak > 0. && peak.is_finite()) {
        return [0; 4];
    }
    let e = ((peak / 255.).to_bits() >> 23) as i32 - 126;
    let e = e.clamp(-126, 127);
    let unit = 2f32.powi(-e);
    let [r, g, b] = v.map(|c| (c * unit).round().clamp(0., 255.) as u8);
    [r, g, b, e as i8 as u8]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lamp<'a>(style: &'a str, flags: &'a str) -> Entity<'a> {
        vec![
            ("classname", "light_environment"),
            ("style", style),
            ("spawnflags", flags),
        ]
    }
    fn bright([r, g, b, e]: Pixel) -> V {
        [r, g, b].map(|c| f32::from(c) * 2f32.powi(i32::from(e as i8)))
    }
    #[test]
    fn a_switchable_sun_is_added_unless_it_starts_dark() {
        // Two pixels: shade and sunlight, then the layer of the sun.
        let light = [
            90, 100, 120, 0, 90, 100, 120, 0, 0, 0, 0, 0, 200, 190, 160, 0,
        ];
        let styles = [0, 32, 255, 255];
        let on = Styles::new(&[lamp("32", "")], false);
        let out = on.sum(styles, 8, 8, &light).unwrap();
        let px = out.as_chunks::<4>().0;
        assert_eq!(px[0], [90, 100, 120, 0]);
        for (got, want) in bright(px[1]).into_iter().zip([290., 290., 280.]) {
            assert!((got - want).abs() <= 1., "{got} {want}");
        }
        for off in [
            Styles::new(&[lamp("32", "1")], false),
            Styles::new(&[], false),
        ] {
            assert!(
                matches!(off.sum(styles, 8, 8, &light), Some(Cow::Borrowed(b)) if *b == light[..8])
            );
        }
    }
    #[test]
    fn flicker_counts_with_its_average_and_damaged_layers_are_left_out() {
        let s = Styles::new(&[], false);
        assert_eq!(s.level[0], 1.);
        assert!((s.level[4] - 0.5).abs() < 1e-6 && s.level[1] > 1. && s.level[1] < 1.2);
        let light = [10, 10, 10, 0, 40, 40, 40, 0];
        let out = s.sum([0, 4, 255, 255], 4, 4, &light).unwrap();
        assert_eq!(bright(out.as_chunks::<4>().0[0]), [30.; 3]);
        // No such layer in the file; and zeros instead of "none".
        for styles in [[0, 255, 255, 255], [0, 0, 0, 0], [0, 4, 4, 255]] {
            assert!(s.sum(styles, 8, 4, &light).is_some());
        }
        assert!(s.sum([0, 255, 255, 255], 12, 4, &light).is_none());
    }
    #[test]
    fn a_mask_between_the_layers_is_not_light() {
        // One pixel with four directions, its mask, then the same of the sun.
        let mut light = vec![];
        for v in [10u8, 10, 10, 10, 200, 50, 60, 70, 80, 201] {
            light.extend([v, v, v, if v >= 200 { 100 } else { 0 }]);
        }
        let mut files = Files::new();
        files.insert("59".into(), 0x7cu32.to_le_bytes().to_vec());
        files.insert(
            "0".into(),
            b"{\n\"classname\" \"light_environment\"\n\"style\" \"32\"\n}\n\0".to_vec(),
        );
        let out = Styles::read(&files)
            .sum([0, 32, 255, 255], 16, 4, &light)
            .unwrap()
            .into_owned();
        let got = out.as_chunks::<4>().0.iter().map(|&p| bright(p)[0]);
        assert_eq!(got.collect::<Vec<_>>(), [60., 70., 80., 90.]);
    }
    #[test]
    fn packing_keeps_every_channel_within_a_step() {
        for v in [
            [300., 2., 0.],
            [0.02, 0.01, 0.005],
            [255., 255., 255.],
            [70000., 1., 9000.],
        ] {
            let got = bright(pack(v));
            let step = v[0].max(v[1]).max(v[2]) / 127.;
            for (g, w) in got.into_iter().zip(v) {
                assert!((g - w).abs() <= step, "{g} {w}");
            }
        }
        assert_eq!(pack([0.; 3]), [0; 4]);
    }
}

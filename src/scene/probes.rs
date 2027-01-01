// SPDX-License-Identifier: GPL-2.0-or-later
//! Resolve *literal* env_cubemap after instances have been placed. An explicit
//! named cube in a patched world VMT always wins. No per-frame probe search.
use super::*;
const LOCAL: u32 = 1 << 16;
const SKY_APPROX: u32 = 1 << 17;

impl Scene {
    pub(super) fn reflections(&mut self, f: &Files) -> Result<()> {
        let Some(level @ ("surf_boreas" | "surf_demise" | "surf_tensor2")) =
            f.get("@level").and_then(|v| std::str::from_utf8(v).ok())
        else {
            return Ok(());
        };
        let mut probes = Vec::new();
        for row in f["42"].as_chunks::<16>().0.iter().take(1024) {
            let (x, y, z) = (row.i(0)?, row.i(4)?, row.i(8)?);
            let path = format!("materials/maps/{level}/c{x}_{y}_{z}.vtf");
            if f.contains_key(&path) {
                probes.push(([x as f32, y as f32, z as f32], path));
            }
        }
        let sky = if probes.is_empty() && level == "surf_tensor2" && self.lib.textures.len() < 4095
        {
            self.sky_approx().map(|tex| {
                let id = self.lib.textures.len() as u32;
                self.lib.textures.push(tex);
                id
            })
        } else {
            None
        };
        let mut variants = BTreeMap::new();
        let mut changed = 0;
        for g in &mut self.groups {
            let mut mat = self.lib.materials[g.material];
            let bits = mat.surface.params[0] as u32;
            if g.start == g.end
                || g.sky_layer
                || bits & LOCAL == 0
                || bits & (1 << 20) != 0
                || !matches!(mat.mode, 0..=4 | 7)
            {
                continue;
            }
            let id = if let Some(sky) = sky {
                sky
            } else {
                let idx = &self.indices[g.start..g.end];
                let mut centre = [0.; 3];
                for &i in idx {
                    centre = add(centre, self.vertices[i as usize].pos);
                }
                let centre = scale(centre, 1. / idx.len() as f32);
                let dist = |(p, _): &(V, String)| {
                    let d = add(*p, scale(centre, -1.));
                    dot(d, d)
                };
                let Some((_, path)) = probes.iter().min_by(|a, b| dist(a).total_cmp(&dist(b)))
                else {
                    continue;
                };
                let Ok(id) = self.lib.probe(f, path) else {
                    continue;
                };
                id
            };
            g.material = *variants.entry((g.material, id)).or_insert_with(|| {
                mat.surface.probe = id;
                mat.surface.params[0] =
                    (bits | 4 | if sky.is_some() { SKY_APPROX } else { 0 }) as f32;
                let new = self.lib.materials.len();
                self.lib.materials.push(mat);
                new
            });
            changed += 1;
        }
        eprintln!(
            "reflections: {} named samples, {changed} local groups, {} variants, sky fallback={}",
            probes.len(),
            variants.len(),
            sky.is_some()
        );
        Ok(())
    }
    // Tensor2 contains only unbuilt black cubes. Resample a low mip of the
    // six real sky faces once. This is an intentionally dim distant reflection,
    // not a substitute for a baked room or an extra reflection camera.
    fn sky_approx(&self) -> Option<Texture> {
        const N: usize = 64;
        let mut levels = Vec::with_capacity(6);
        // Draw order +X,-X,+Y,-Y,+Z,-Z. UV orientation is that of world::skybox.
        let sky = self
            .groups
            .iter()
            .filter(|g| g.sky_layer && self.lib.materials[g.material].mode == 6)
            .take(6)
            .collect::<Vec<_>>();
        if sky.len() != 6 {
            return None;
        }
        for face in 0..6 {
            let t = &self.lib.textures[self.lib.materials[sky[face].material].diffuse as usize];
            let level = (t.w / N as u32).max(1).ilog2() as usize;
            let mip = level.min(t.levels.len().checked_sub(1)?);
            let (w, h) = ((t.w as usize >> mip).max(1), (t.h as usize >> mip).max(1));
            let mut bytes = Vec::with_capacity(N * N * 4);
            for j in 0..N {
                for i in 0..N {
                    // +X and -X use -Z for the vertical axis in the source sky,
                    // while a samplerCube expects -Y. Rotate into sampler space.
                    let (s, v) = match face {
                        1 => (N - 1 - j, N - 1 - i),
                        2 => (i, N - 1 - j),
                        3 => (N - 1 - i, j),
                        _ => (j, i),
                    };
                    let y = if face < 4 && w == 2 * h {
                        (v * w / N).min(h - 1)
                    } else {
                        v * h / N
                    };
                    let rgb = texel(&t.levels[mip], t.fmt, w, s * w / N, y)?;
                    bytes.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
                }
            }
            levels.push(bytes);
        }
        Some(Texture {
            w: N as u32,
            h: N as u32,
            fmt: CUBE,
            levels,
        })
    }
}

// Read one RGB sample without decompressing the full sky into CPU memory.
pub(super) fn texel(data: &[u8], fmt: u32, w: usize, x: usize, y: usize) -> Option<[u8; 3]> {
    if fmt == 0 {
        let p = 4 * (w * y + x);
        return data.get(p..p + 3)?.try_into().ok();
    }
    let stride = match fmt {
        13 => 8,
        14 | 15 => 16,
        _ => return None,
    };
    let p = (w.div_ceil(4) * (y / 4) + x / 4) * stride + stride - 8;
    let b = data.get(p..p + 8)?;
    let expand = |p: u16| {
        [
            (p >> 11) * 255 / 31,
            ((p >> 5) & 63) * 255 / 63,
            (p & 31) * 255 / 31,
        ]
    };
    let (lo, hi) = (b.h(0).ok()? as u16, b.h(2).ok()? as u16);
    let (a, bcol) = (expand(lo), expand(hi));
    let code = b[4 + y % 4] >> (2 * (x % 4)) & 3;
    Some(from_fn(|k| match code {
        0 => a[k],
        1 => bcol[k],
        2 if fmt == 13 && lo <= hi => (a[k] + bcol[k]) / 2,
        3 if fmt == 13 && lo <= hi => 0,
        2 => (2 * a[k] + bcol[k]) / 3,
        _ => (a[k] + 2 * bcol[k]) / 3,
    } as u8))
}
#[cfg(test)]
#[test]
fn compressed_sky_samples() {
    let data = [0, 248, 31, 0, 0b11100100, 0, 0, 0];
    assert_eq!(texel(&data, 13, 4, 0, 0), Some([255, 0, 0]));
    assert_eq!(texel(&data, 13, 4, 1, 0), Some([0, 0, 255]));
    assert_eq!(texel(&data, 13, 4, 2, 0), Some([170, 0, 85]));
    assert_eq!(texel(&data, 15, 4, 0, 0), None);
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! A miniature can project many texels of an unmipped diffuse into a single
//! pixel. MSAA filters polygon edges, not this signal inside the triangle.
use super::*;

// Only plain opaque brush colour: no base alpha masks, cutouts, animation or
// special shader channels. Keep both authored mip chains and point art intact.
fn plain(m: &Material) -> bool {
    m.mode == 0
        && !m.point
        && !m.alpha
        && m.cutoff == 0.
        && m.surface.sequence <= 1
        && m.surface.params[0] == 0.
}

impl Scene {
    // Run once, after ordinary map texture allocation. Give only the miniature
    // a variant; the same VMT can be used full-size in the playable world.
    pub(super) fn filter_sky_materials(&mut self) {
        let mut images = BTreeMap::new();
        let mut variants = BTreeMap::new();
        let lib = &mut self.lib;
        let used: usize = lib
            .textures
            .iter()
            .flat_map(|t| &t.levels)
            .map(Vec::len)
            .sum();
        let mut spare = (16 << 20).min((1024usize << 20).saturating_sub(used));
        for g in &mut self.groups {
            if !g.sky_layer || g.prop || g.start == g.end {
                continue;
            }
            let mut m = lib.materials[g.material];
            if !plain(&m) {
                continue;
            }
            let image = images.entry(m.diffuse).or_insert_with(|| {
                if lib.textures.len() >= 8192 - 4 {
                    return None;
                }
                let tex = filtered(&lib.textures[m.diffuse as usize], spare)?;
                spare -= tex.levels.iter().map(Vec::len).sum::<usize>();
                let id = lib.textures.len() as u32;
                lib.textures.push(tex);
                Some(id)
            });
            if let Some(id) = *image {
                g.material = *variants.entry(g.material).or_insert_with(|| {
                    m.diffuse = id;
                    lib.materials.push(m);
                    lib.materials.len() - 1
                });
            }
        }
    }
}

// Average in the same UNORM space as the world's trilinear sampler. Only
// two-way splits, so there are no dropped edge texels on the last row/column.
fn filtered(src: &Texture, budget: usize) -> Option<Texture> {
    let [data] = src.levels.as_slice() else {
        return None;
    };
    let (mut w, mut h) = (src.w as usize, src.h as usize);
    // Four bytes per texel, and even a 1xN pyramid costs less than twice
    // the base level. Decline optional filtering before allocating anything.
    if !matches!(src.fmt, 0 | 13..=15)
        || !w.is_power_of_two()
        || !h.is_power_of_two()
        || w.max(h) == 1
        || w.max(h) > 2048
        || w * h * 8 > budget
    {
        return None;
    }
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&probes::texel(data, src.fmt, w, x, y)?);
            rgba.push(255);
        }
    }
    let mut out = Texture::rgba(src.w, src.h, rgba);
    while w > 1 || h > 1 {
        let prev = out.levels.last()?;
        let (nx, ny) = ((w / 2).max(1), (h / 2).max(1));
        let mut mip = Vec::with_capacity(nx * ny * 4);
        for y in 0..ny {
            for x in 0..nx {
                let a = (2 * y * w + 2 * x) * 4;
                let b = a + if w > 1 { 4 } else { 0 };
                let row = if h > 1 { w * 4 } else { 0 };
                for k in 0..3 {
                    let sum: u16 = [a, b, a + row, b + row]
                        .into_iter()
                        .map(|i| u16::from(prev[i + k]))
                        .sum();
                    mip.push(((sum + 2) / 4) as u8);
                }
                mip.push(255);
            }
        }
        out.levels.push(mip);
        (w, h) = (nx, ny);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_only_variant_reuses_one_bc3_chain() {
        let mut s = Scene::menu();
        let src = s.lib.textures.len() as u32;
        // BC3: ignored alpha, then red/blue endpoints, alternating columns.
        let mut block = vec![0; 8];
        block.extend([0, 248, 31, 0, 68, 68, 68, 68]);
        s.lib.textures.push(Texture {
            fmt: 15,
            w: 4,
            h: 4,
            levels: vec![block],
        });
        let mat = Material {
            diffuse: src,
            ..Default::default()
        };
        s.lib.materials.extend([mat, mat]);
        for (material, sky_layer) in [(0, false), (0, true), (0, true), (1, true)] {
            s.groups.push(Group {
                material,
                sky_layer,
                prop: false,
                clusters: vec![],
                start: 0,
                end: 3,
            });
        }
        s.filter_sky_materials();
        assert_eq!(s.lib.materials[s.groups[0].material].diffuse, src);
        assert_eq!(s.lib.textures[src as usize].levels.len(), 1);
        assert_eq!(s.groups[1].material, s.groups[2].material);
        assert_eq!(s.lib.textures.len(), src as usize + 2);
        for g in &s.groups[1..] {
            let tex = &s.lib.textures[s.lib.materials[g.material].diffuse as usize];
            assert_eq!(tex.fmt, 0);
            assert_eq!(tex.levels.len(), 3);
            assert_eq!(&tex.levels[0][..4], &[255, 0, 0, 255]);
            assert_eq!(tex.levels[1], [128, 0, 128, 255].repeat(4));
            assert_eq!(tex.levels[2], [128, 0, 128, 255]);
        }
    }

    #[test]
    fn rectangular_tails_and_exclusions() {
        for (w, h) in [(4, 1), (1, 4)] {
            let pixels = [0, 2, 4, 6].map(|c| [c; 4]).concat();
            let mut t = Texture::rgba(w, h, pixels);
            assert!(filtered(&t, 8).is_none());
            let result = filtered(&t, 32).unwrap();
            assert_eq!(result.levels[2], [3, 3, 3, 255]);
            t.levels.push(vec![0; 8]);
            assert!(filtered(&t, 32).is_none());
        }
        let mut m = Material::default();
        m.cutoff = 0.5;
        assert!(!plain(&m));
        m.cutoff = 0.;
        m.surface.sequence = 2;
        assert!(!plain(&m));
        m.surface.sequence = 1;
        m.surface.params[0] = 64.; // self-illumination reads base alpha
        assert!(!plain(&m));
    }
}

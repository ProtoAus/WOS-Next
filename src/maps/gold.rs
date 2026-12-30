// SPDX-License-Identifier: GPL-2.0-or-later
//! Local v30 import. Convert its indexed mip textures and RGB light pages
//! into the same in-memory inputs used for the Source world mesh path.
use super::*;
use crate::scene::dot;
fn material(
    f: &mut Files,
    name: &str,
    w: usize,
    h: usize,
    rgba: Vec<u8>,
    cutout: bool,
) -> Result<()> {
    check(
        w > 0 && h > 0 && w <= 4096 && h <= 4096 && rgba.len() == w * h * 4,
        "GoldSrc texture",
    )?;
    let mut v = vec![0u8; 80];
    v[..4].copy_from_slice(b"VTF\0");
    v[4] = 7;
    v[8] = 2;
    v[12] = 80;
    v[16..18].copy_from_slice(&(w as u16).to_le_bytes());
    v[18..20].copy_from_slice(&(h as u16).to_le_bytes());
    v[24] = 1;
    v[56] = 1;
    v[57..61].fill(255);
    v[63] = 1;
    v.extend(rgba);
    f.insert(format!("materials/{name}.vtf"), v);
    let mask = if cutout { " $alphatest 1" } else { "" };
    f.insert(
        format!("materials/{name}.vmt"),
        format!("LightmappedGeneric {{ $basetexture \"{name}\" {mask} }}").into_bytes(),
    );
    Ok(())
}
fn textures(f: &mut Files, tex: &[u8]) -> Result<()> {
    let mut data = vec![];
    let mut names = vec![];
    let mut offsets = vec![];
    for i in 0..tex.u(0)? {
        let p = tex.u(4 + 4 * i)?;
        let d = tex.get(p..).ok_or("miptex offset")?;
        let n = d.span(0, 16)?.z(0)?.to_ascii_lowercase();
        let (w, h) = (d.u(16)?, d.u(20)?);
        check(w <= 4096 && h <= 4096, "miptex size")?;
        let name = match n.as_str() {
            "sky" => "tools/toolsskybox".into(),
            "clip" | "aaatrigger" | "null" => "tools/toolsnodraw".into(),
            _ => format!("gold/{i}"),
        };
        if !name.starts_with("tools/") {
            let pixels = d.span(d.u(24)?, w * h)?;
            let palette = d.span(d.u(36)? + w * h / 64 + 2, 768)?;
            let mask = n.starts_with('{');
            let rgba = pixels
                .iter()
                .flat_map(|&x| {
                    let p = x as usize * 3;
                    [
                        palette[p],
                        palette[p + 1],
                        palette[p + 2],
                        if mask && x == 255 { 0 } else { 255 },
                    ]
                })
                .collect();
            material(f, &name, w, h, rgba, mask)?;
        }
        offsets.extend((names.len() as u32).to_le_bytes());
        names.extend(name.as_bytes());
        names.push(0);
        for x in [0, 0, 0, i, w, h, w, h] {
            data.extend((x as u32).to_le_bytes());
        }
    }
    f.insert("2".into(), data);
    f.insert("43".into(), names);
    f.insert("44".into(), offsets);
    // Only the pinned v30 map's six installed sky images, never a WAD path
    // taken from the map's entity text.
    if let Some(home) = std::env::var_os("HOME") {
        let root = PathBuf::from(home)
            .join(".local/share/Steam/steamapps/common/Half-Life/cstrike/gfx/env");
        for face in SKY {
            let Ok(img) = bounded(root.join(format!("morningdew{face}.tga")), 8 << 20) else {
                continue;
            };
            if img.span(0, 3)? != [0, 0, 2] || img.span(16, 2)? != [24, 0] {
                continue;
            }
            let (w, h) = (img.h(12)?, img.h(14)?);
            check(w != 0 && h != 0, "empty TGA")?;
            let bytes = img
                .span(18, 3 * w * h)?
                .chunks_exact(3 * w)
                .rev()
                .flat_map(|row| {
                    row.as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|c| [c[2], c[1], c[0], 255])
                })
                .collect();
            material(f, &format!("skybox/morningdew{face}"), w, h, bytes, false)?;
        }
    }
    Ok(())
}
pub(super) fn load(b: &[u8], local: bool) -> Result<Files> {
    let l = |i: usize| -> Result<&[u8]> { b.span(b.u(4 + 8 * i)?, b.u(8 + 8 * i)?) };
    let mut f = Files::new();
    f.insert("@version".into(), vec![30]);
    for i in [0, 1, 3, 12, 13] {
        f.insert(i.to_string(), l(i)?.to_vec());
    }
    for i in [4, 5, 6, 7, 8, 10, 14, 15, 16, 18, 26, 33, 52, 56] {
        f.insert(i.to_string(), vec![]);
    }
    f.insert("props".into(), vec![0; 12]);
    // GoldSrc's standing and crouching hulls have already been expanded
    // by its compiler. Keep only their clipnodes and model roots for play.
    if local {
        check(l(14)?.len().is_multiple_of(64), "bad GoldSrc model lump")?;
        let mut roots = Vec::new();
        for m in l(14)?.as_chunks::<64>().0 {
            roots.extend_from_slice(&m[40..44]);
            roots.extend_from_slice(&m[48..52]);
        }
        f.insert("@cliproots".into(), roots);
        f.insert("@clipnodes".into(), l(9)?.to_vec());
    }
    // GoldSrc negative node children are 16-bit ones-complement leaf IDs.
    for node in l(5)?.as_chunks::<24>().0 {
        let dst = f.get_mut("5").unwrap();
        dst.extend(&node[..4]);
        for k in [4, 6] {
            dst.extend((node.h(k)? as i16 as i32).to_le_bytes())
        }
        dst.extend([0; 20]);
    }
    for _ in l(10)?.as_chunks::<28>().0 {
        let mut d = [0; 32];
        d[4..6].fill(255);
        f.get_mut("10").unwrap().extend(d);
    }
    for m in l(14)?.as_chunks::<64>().0 {
        let dst = f.get_mut("14").unwrap();
        dst.extend(&m[..40]);
        dst.extend(&m[56..64]);
    }
    textures(&mut f, l(2)?)?;
    for info in l(6)?.as_chunks::<40>().0 {
        let dst = f.get_mut("6").unwrap();
        dst.extend(&info[..32]);
        for i in 0..8 {
            dst.extend((info.f(i * 4)? / 16.).to_le_bytes());
        }
        dst.extend(0u32.to_le_bytes());
        dst.extend(&info[32..36]);
    }
    for rgb in l(8)?.as_chunks::<3>().0 {
        let dst = f.get_mut("8").unwrap();
        dst.extend(rgb);
        dst.push(1);
    }
    for face in l(7)?.as_chunks::<20>().0 {
        let mut out = [0u8; 56];
        out[4..12].copy_from_slice(&face[4..12]);
        out[12..14].fill(255);
        out[16..20].copy_from_slice(&face[12..16]);
        let addr = face.i(16)?;
        out[20..24].copy_from_slice(&(if addr < 0 { -1 } else { addr / 3 * 4 }).to_le_bytes());
        let tex = l(6)?.span(face.h(10)? * 40, 40)?;
        for c in 0..2 {
            let mut lo = f32::MAX;
            let mut hi = f32::MIN;
            for j in 0..face.h(8)? {
                let e = l(13)?.i(4 * (face.u(4)? + j))?;
                let vi = l(12)?.h(e.unsigned_abs() as usize * 4 + 2 * usize::from(e < 0))?;
                let a = (dot(l(3)?.vec3(12 * vi)?, tex.vec3(16 * c)?) + tex.f(16 * c + 12)?) / 16.;
                lo = lo.min(a);
                hi = hi.max(a);
            }
            let base = lo.floor() as i32;
            let n = hi.ceil() as i32 - base;
            out[28 + 4 * c..32 + 4 * c].copy_from_slice(&base.to_le_bytes());
            out[36 + 4 * c..40 + 4 * c].copy_from_slice(&n.to_le_bytes());
        }
        f.get_mut("7").unwrap().extend(out);
    }
    Ok(f)
}

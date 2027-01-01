// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic VBSP20 only, gated on the exact same file pins as the timed mover.
mod gates;
use super::{Face, Plane, dot, mul, unit};
pub(super) use gates::Gate;
use std::{fs::File, io::Read, path::Path};
use wosnext::{Result, check, commands::Map, hash};
const MAX: usize = 16 << 20;
const BLOCK: u32 = 0x1000b; // motion/vbsp.c: solid, window, grate→player clip, player clip
unsafe extern "C" {
    fn expand_lump(src: *const u8, len: usize, dst: *mut u8, capacity: usize) -> i32;
}
fn u32at(data: &[u8], pos: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        data.get(pos..pos + 4)
            .ok_or("short lump field")?
            .try_into()?,
    ))
}
fn short(data: &[u8], pos: usize) -> usize {
    u16::from_le_bytes([data[pos], data[pos + 1]]) as usize
}
fn field(data: &[u8], i: usize) -> Result<f64> {
    Ok(f32::from_bits(u32at(data, i)?) as f64)
}
fn lump(b: &[u8], id: usize, version: u32, stride: usize) -> Result<Vec<u8>> {
    let h = 8 + 16 * id;
    let start = u32at(b, h)? as usize;
    let n = u32at(b, h + 4)? as usize;
    let size = u32at(b, h + 12)? as usize;
    check(
        u32at(b, h + 8)? == version && start >= 1036 && n > 0 && n <= MAX && size <= MAX,
        "unsupported geometry lump",
    )?;
    let src = b
        .get(start..start.checked_add(n).ok_or("lump offset overflow")?)
        .ok_or("geometry lump beyond file")?;
    let bytes = if size == 0 {
        src.to_vec()
    } else {
        check(
            n >= 17
                && &src[..4] == b"LZMA"
                && u32at(src, 4)? as usize == size
                && u32at(src, 8)? as usize == n - 17,
            "bad geometry compression header",
        )?;
        let mut dst = vec![0; size];
        // Both buffers are bounded and nonoverlapping; properties are the first 5 bytes.
        check(
            unsafe { expand_lump(src[12..].as_ptr(), n - 12, dst.as_mut_ptr(), size) } == 1,
            "invalid geometry stream",
        )?;
        dst
    };
    check(
        bytes.len().is_multiple_of(stride),
        "partial geometry record",
    )?;
    Ok(bytes)
}
fn row(data: &[u8], i: usize, n: usize) -> Result<&[u8]> {
    let start = i.checked_mul(n).ok_or("record index overflow")?;
    Ok(data
        .get(start..)
        .and_then(|s| s.get(..n))
        .ok_or("bad geometry index")?)
}
fn world(head: i32, nodes: &[u8], leaves: &[u8], refs: &[u8], count: usize) -> Result<Vec<bool>> {
    let mut visit = vec![false; nodes.len() / 32];
    let mut leaf = vec![false; leaves.len() / 32];
    let mut member = vec![false; count];
    let mut work = 0;
    let mut stack = vec![head];
    while let Some(id) = stack.pop() {
        if id >= 0 {
            let i = id as usize;
            let n = row(nodes, i, 32)?;
            check(!visit[i], "cycle or repeated world node")?;
            visit[i] = true;
            stack.extend([u32at(n, 4)? as i32, u32at(n, 8)? as i32]);
        } else {
            let i = (!id) as usize;
            let l = row(leaves, i, 32)?;
            if leaf[i] {
                continue;
            }
            leaf[i] = true;
            let start = short(l, 24);
            let len = short(l, 26);
            work += len;
            check(work <= 16 << 20, "excessive brush references")?;
            for r in refs
                .get(2 * start..2 * (start + len))
                .ok_or("bad leaf range")?
                .as_chunks::<2>()
                .0
            {
                *member.get_mut(short(r, 0)).ok_or("unknown world brush")? = true;
            }
        }
    }
    Ok(member)
}

pub(super) fn load(maps: &Path, map: &'static Map) -> Result<(Vec<Face>, Vec<Gate>)> {
    let path = maps.join(format!("{}.bsp", map.name));
    let mut options = File::options();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, 0o4000);
    let file = options.read(true).open(path)?;
    check(file.metadata()?.is_file(), "expected regular BSP")?;
    let mut b = Vec::new();
    file.take((128 << 20) + 1).read_to_end(&mut b)?;
    check(
        b.len() <= 128 << 20 && hash(&b) == map.hash,
        "BSP does not match the timed map",
    )?;
    check(
        b.starts_with(b"VBSP") && u32at(&b, 4)? == 20,
        "expected VBSP 20",
    )?;
    let brushes = lump(&b, 18, 0, 12)?;
    let model = lump(&b, 14, 0, 48)?;
    let gates = gates::extract(&lump(&b, 0, 0, 1)?, &model);
    let member = world(
        u32at(&model, 36)? as i32,
        &lump(&b, 5, 0, 32)?,
        &lump(&b, 10, 1, 32)?,
        &lump(&b, 17, 0, 2)?,
        brushes.len() / 12,
    )?;
    let planes = lump(&b, 1, 0, 20)?;
    let sides = lump(&b, 19, 0, 8)?;
    drop(b);
    let mut faces = vec![];
    let mut work = 0usize;
    for (id, brush) in brushes.as_chunks::<12>().0.iter().enumerate() {
        if !member[id] || u32at(brush, 8)? & BLOCK == 0 {
            continue;
        }
        let start = u32at(brush, 0)? as usize;
        let n = u32at(brush, 4)? as usize;
        check((4..=256).contains(&n), "unsupported brush complexity")?;
        let mut bounds = vec![];
        for j in 0..n {
            let side = row(&sides, start + j, 8)?;
            let raw = row(&planes, short(side, 0), 20)?;
            let norm = [field(raw, 0)?, field(raw, 4)?, field(raw, 8)?];
            let len = dot(norm, norm).sqrt();
            let dist = field(raw, 12)? / len;
            check(
                (0.99..=1.01).contains(&len) && dist.abs() < 65536.,
                "bad collision plane",
            )?;
            let bevel = side[6] != 0;
            let norm = mul(norm, 1. / len);
            if j >= 6 && bevel && norm.iter().any(|x| x.abs() == 1.) {
                continue;
            }
            bounds.push((
                Plane {
                    n: unit(norm),
                    d: dist,
                },
                bevel,
                start + j,
            ));
        }
        for &(plane, bevel, index) in &bounds {
            if bevel || !plane.slope() {
                continue;
            }
            work += bounds.len() * bounds.len();
            check(
                work <= 64 << 20 && faces.len() < 4096,
                "static surface budget",
            )?;
            // Bevels constrain a swept hull, not the polygon of the original face.
            // A nearly parallel bevel can numerically erase the entire real side.
            if let Some(face) =
                Face::clip(plane, bounds.iter().filter(|p| !p.1).map(|p| p.0), index)
            {
                faces.push(face);
            }
        }
    }
    faces.sort_by_key(|f| f.side);
    Ok((faces, gates))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn membership_deduplicates_and_rejects_cycles() {
        let mut nodes = [0; 32];
        nodes[4..12].fill(255);
        let mut leaf = [0; 32];
        leaf[26] = 2;
        assert_eq!(
            world(0, &nodes, &leaf, &[1, 0, 1, 0], 3).unwrap(),
            [false, true, false]
        );
        nodes[4..8].fill(0);
        assert!(world(0, &nodes, &leaf, &[], 1).is_err());
        assert!(world(-1, &nodes, &leaf, &[0, 0], 1).is_err());
        assert!(world(-1, &nodes, &leaf, &[0, 0, 1, 0], 1).is_err());
    }
    #[test]
    fn reject_out_of_bounds_header_without_decompression() {
        assert!(lump(&[], 1, 0, 20).is_err());
        let mut b = vec![0; 1036];
        b[24..28].copy_from_slice(&1036u32.to_le_bytes());
        b[28] = 20;
        assert!(lump(&b, 1, 0, 20).is_err());
        b.extend([0; 20]);
        assert_eq!(lump(&b, 1, 0, 20).unwrap().len(), 20);
        b[36] = 20;
        assert!(lump(&b, 1, 0, 20).is_err());
    }
}

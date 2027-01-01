// SPDX-License-Identifier: GPL-2.0-or-later
//! Use exactly the rendered grid, start corner and alternating diagonal for
//! free-play ground contacts. Never treat the base quad as a flat floor.
use super::*;

pub(in crate::scene) fn corner(f: &Files, face: &[u8], k: usize, wide: bool) -> Result<V> {
    let edge = f["13"].i(4 * (face.u(4)? + k))?;
    let i = 2 * edge.unsigned_abs() as usize + usize::from(edge < 0);
    let vi = if wide {
        f["12"].u(i * 4)?
    } else {
        f["12"].h(i * 2)?
    };
    f["3"].vec3(vi * 12)
}

pub(super) fn displacement(f: &Files, id: usize, wide: bool) -> Result<&[u8]> {
    let size = if wide { 232 } else { 176 };
    f["26"].span(id * size, size)
}

pub(super) struct Grid<'a> {
    vertices: &'a [u8],
    corners: [V; 4],
    pub n: usize,
}
impl<'a> Grid<'a> {
    pub fn new(f: &'a Files, d: &[u8], mut corners: [V; 4]) -> Result<Self> {
        let anchor = d.vec3(0)?;
        let dist = |p: V| {
            let v = add(p, scale(anchor, -1.));
            dot(v, v)
        };
        let primary = (0..4)
            .min_by(|&a, &b| dist(corners[a]).total_cmp(&dist(corners[b])))
            .unwrap();
        corners.rotate_left(primary);
        let power = d.u(20)?;
        check((1..=5).contains(&power), "displacement power")?;
        let n = 1usize << power;
        let vertices = f["33"].span(20 * d.u(12)?, 20 * (n + 1) * (n + 1))?;
        Ok(Self {
            vertices,
            corners,
            n,
        })
    }
    pub fn sample(&self, x: usize, y: usize) -> Result<(V, V, f32, [f32; 2])> {
        let src = &self.vertices[20 * (y * (self.n + 1) + x)..];
        let (u, v) = (x as f32 / self.n as f32, y as f32 / self.n as f32);
        let lerp = |a, b, t| add(scale(a, 1. - t), scale(b, t));
        let [a, b, c, d] = self.corners;
        let base = lerp(lerp(a, d, u), lerp(b, c, u), v);
        Ok((
            base,
            scale(src.vec3(0)?, src.f(12)?),
            (src.f(16)? / 255.).clamp(0., 1.),
            [u, v],
        ))
    }
    pub fn cell(&self, x: usize, y: usize) -> [u32; 6] {
        let a = (y * (self.n + 1) + x) as u32;
        let b = a + self.n as u32 + 1;
        if (x + y).is_multiple_of(2) {
            [a, b, b + 1, a, b + 1, a + 1]
        } else {
            [b, b + 1, a + 1, b, a + 1, a]
        }
    }
}

pub(crate) fn terrain(
    f: &Files,
    block: usize,
    mut emit: impl FnMut([V; 3], usize, bool),
) -> Result<()> {
    if f.get("26").is_none_or(Vec::is_empty) {
        return Ok(());
    }
    let wide = wide(f);
    let mut points = Vec::new();
    let mut remaining = 512_000;
    let world = &f["14"];
    let faces = f["7"].span(56 * world.u(40)?, 56 * world.u(44)?)?;
    for face in faces.as_chunks::<56>().0 {
        let id = face.h(12)?;
        if id == 65535 || face.h(8)? != 4 {
            continue;
        }
        let d = displacement(f, id, wide)?;
        // minTess encodes flags only when FLAGSVALID (high bit) is set.
        if d.u(24)? & 0x8000_0004 == 0x8000_0004 || d.u(32)? & block == 0 {
            continue;
        }
        let mut corners = [[0.; 3]; 4];
        for (i, p) in corners.iter_mut().enumerate() {
            *p = corner(f, face, i, wide)?;
        }
        let grid = Grid::new(f, d, corners)?;
        let n = grid.n;
        if 2 * n * n > remaining {
            break;
        }
        remaining -= 2 * n * n;
        let texinfo = face.h(10)?;
        points.clear();
        for y in 0..=n {
            for x in 0..=n {
                let (base, delta, blend, _) = grid.sample(x, y)?;
                points.push((add(base, delta), blend));
            }
        }
        for y in 0..n {
            for x in 0..n {
                for tri in grid.cell(x, y).as_chunks::<3>().0 {
                    let samples = tri.map(|v| points[v as usize]);
                    // Pick the dominant layer at this collision triangle's centre.
                    let secondary = samples.iter().map(|p| p.1).sum::<f32>() > 1.5;
                    emit(samples.map(|p| p.0), texinfo, secondary);
                }
            }
        }
    }
    Ok(())
}

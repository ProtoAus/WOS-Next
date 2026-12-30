// SPDX-License-Identifier: GPL-2.0-or-later
//! The room around each baked cubemap. A cubemap is right only at the point
//! where it was taken. With the box of its room, the shader can work out which
//! wall a reflected ray meets, and look there instead. Maps do not store these
//! boxes, so measure them once with lines through the level.
use super::*;
use tree::Tree;
#[cfg(test)]
mod tests;

/// Low corner (w: 1 if in use), high corner, and where the cubemap was taken.
pub(crate) type Room = [[f32; 4]; 3];

const LINES: usize = 384;
// Further than any wall. A side that is open to the sky is put here, where it
// no longer changes the direction of a reflection.
const FAR: f32 = 65536.;
// A box must beat the plain cubemap by this much, or it stays unused.
const GAIN: f32 = 0.8;

/// Even directions over the whole sphere.
fn spread(i: usize, n: usize) -> V {
    let z = 1. - (2 * i + 1) as f32 / n as f32;
    let (s, c) = (i as f32 * 2.399_963_2).sin_cos();
    let r = (1. - z * z).sqrt();
    [r * c, r * s, z]
}
fn unit(v: V) -> V {
    scale(v, dot(v, v).sqrt().max(1e-9).recip())
}
/// Where the line leaves the box, as the shader computes it.
fn leave(room: &Room, p: V, d: V) -> V {
    let mut t = f32::INFINITY;
    for k in 0..3 {
        if d[k].abs() > 1e-6 {
            let wall = if d[k] > 0. { room[1][k] } else { room[0][k] };
            t = t.min((wall - p[k]) / d[k]);
        }
    }
    add(p, scale(d, t.max(0.)))
}
struct Level<'a> {
    tree: &'a Tree,
    // Faces of the sky, by leaf.
    sky: Vec<Vec<Pane>>,
}
struct Pane {
    normal: V,
    dist: f32,
    corners: Vec<V>,
}
impl Pane {
    fn holds(&self, p: V) -> bool {
        if (dot(self.normal, p) - self.dist).abs() > 1. {
            return false;
        }
        let mut sides = [false; 2];
        for (i, a) in self.corners.iter().enumerate() {
            let b = self.corners[(i + 1) % self.corners.len()];
            let s = dot(
                cross(add(b, scale(*a, -1.)), add(p, scale(*a, -1.))),
                self.normal,
            );
            sides[usize::from(s > 0.)] |= s.abs() > 1.;
        }
        sides != [true; 2]
    }
}
impl<'a> Level<'a> {
    fn read(f: &Files, tree: &'a Tree) -> Result<Self> {
        let wide = wide(f);
        let mut sky = vec![];
        for l in f["10"].chunks_exact(if wide { 56 } else { 32 }) {
            let (first, n) = if wide {
                (l.u(36)?, l.u(40)?)
            } else {
                (l.h(20)?, l.h(22)?)
            };
            let mut panes = vec![];
            for i in first..first + n {
                let face = if wide {
                    f["16"].u(i * 4)?
                } else {
                    f["16"].h(i * 2)?
                };
                let q = f["7"].span(face * 56, 56)?;
                if let Some(p) = Self::pane(f, q, wide)? {
                    panes.push(p);
                }
            }
            sky.push(panes);
        }
        Ok(Self { tree, sky })
    }
    // A face of the sky, or None.
    fn pane(f: &Files, q: &[u8], wide: bool) -> Result<Option<Pane>> {
        // SURF_SKY2D and SURF_SKY.
        if f["6"].u(q.h(10)? * 72 + 64)? & 6 == 0 {
            return Ok(None);
        }
        let mut corners = vec![];
        for k in 0..q.h(8)? {
            corners.push(world::corner(f, q, k, wide)?);
        }
        // From the corners: the plane number is 16 bits even in large maps.
        let mut normal = [0.; 3];
        for (i, a) in corners.iter().enumerate() {
            normal = add(normal, cross(*a, corners[(i + 1) % corners.len()]));
        }
        let normal = unit(normal);
        Ok(corners.first().map(|&c| Pane {
            normal,
            dist: dot(normal, c),
            corners: corners.clone(),
        }))
    }
    /// The first wall that way, which way it faces, and whether it is the sky.
    fn look(&self, p: V, d: V) -> Option<(V, V, bool)> {
        let ray = scale(d, FAR);
        let hit = self.tree.stop(p, add(p, ray))?;
        let at = add(p, scale(ray, hit.at));
        let open = self
            .sky
            .get(hit.leaf)
            .is_some_and(|s| s.iter().any(|p| p.holds(at)));
        Some((at, hit.normal, open))
    }
    fn room(&self, origin: V) -> Option<Room> {
        let mut sides: [[Vec<f32>; 3]; 2] = Default::default();
        let mut walls = vec![];
        for i in 0..LINES {
            let d = spread(i, LINES);
            let (at, n, open) = self.look(origin, d)?;
            // By the wall, not the ray: in a long room most rays towards the
            // far end meet the walls beside it.
            let k = (0..3).max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()))?;
            let side = &mut sides[usize::from(d[k] > 0.)][k];
            side.push(if open { FAR * d[k].signum() } else { at[k] });
            if !open {
                walls.push(at);
            }
        }
        let mut room = [[0.; 4]; 3];
        for (end, axes) in sides.iter_mut().enumerate() {
            for (k, side) in axes.iter_mut().enumerate() {
                // No wall seen: too far away to matter.
                let mid = side.len() / 2;
                room[end][k] = if side.is_empty() {
                    FAR * (end as f32 * 2. - 1.)
                } else {
                    *side.select_nth_unstable_by(mid, f32::total_cmp).1
                };
            }
        }
        room[0][3] = 1.;
        room[2] = [origin[0], origin[1], origin[2], 0.];
        self.better(&room, &walls).then_some(room)
    }
    /// Try the box on real reflections: from walls in sight of the cubemap,
    /// does it point nearer to what is really there than the cubemap alone?
    fn better(&self, room: &Room, walls: &[V]) -> bool {
        let origin = [room[2][0], room[2][1], room[2][2]];
        let (mut plain, mut boxed, mut n) = (0., 0., 0);
        for (i, w) in walls.iter().enumerate() {
            let back = unit(add(origin, scale(*w, -1.)));
            let p = add(*w, scale(back, 1.));
            if (0..3).any(|k| p[k] < room[0][k] - 1. || p[k] > room[1][k] + 1.) {
                continue;
            }
            let mut d = spread((i * 89) % LINES, LINES);
            if dot(d, back) < 0. {
                d = scale(d, -1.);
            }
            let Some((at, _, open)) = self.look(p, d) else {
                continue;
            };
            let real = if open {
                d
            } else {
                unit(add(at, scale(origin, -1.)))
            };
            let guess = unit(add(leave(room, p, d), scale(origin, -1.)));
            plain += dot(d, real).clamp(-1., 1.).acos();
            boxed += dot(guess, real).clamp(-1., 1.).acos();
            n += 1;
        }
        n >= LINES / 8 && boxed < plain * GAIN
    }
}
impl Scene {
    /// One entry for each texture, all zero without a box.
    pub(super) fn find_rooms(&mut self, f: &Files, workers: usize) -> Result<()> {
        let mut jobs: Vec<(u32, V, Option<Room>)> = vec![];
        for (path, &id) in &self.lib.probes {
            // maps/<level>/c<x>_<y>_<z>.vtf is where vbsp took the cubemap.
            let place: Option<Vec<f32>> = path
                .strip_suffix(".vtf")
                .and_then(|p| p.rsplit('/').next())
                .and_then(|p| p.strip_prefix('c'))
                .map(|p| p.split('_').map_while(|x| x.parse().ok()).collect());
            if let Some([x, y, z]) = place.as_deref() {
                jobs.push((id, [*x, *y, *z], None));
            }
        }
        if jobs.is_empty() {
            return Ok(());
        }
        let start = Instant::now();
        let level = Level::read(f, &self.tree)?;
        loading::batches(workers.min(jobs.len()), jobs.iter_mut(), |job| {
            job.2 = level.room(job.1);
            Ok(())
        })?;
        let last = jobs.iter().map(|j| j.0).max().unwrap_or(0) as usize;
        self.rooms = vec![Default::default(); last + 1];
        let mut found = 0;
        for (id, _, room) in &jobs {
            if let Some(room) = room {
                self.rooms[*id as usize] = *room;
                found += 1;
            }
        }
        eprintln!(
            "cubemaps: {found} of {} fitted to their room in {:.1} ms",
            jobs.len(),
            start.elapsed().as_secs_f64() * 1000.
        );
        Ok(())
    }
}

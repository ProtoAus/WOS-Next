// SPDX-License-Identifier: GPL-2.0-or-later
//! Real-time lamps: light_rt and light_rt_spot of Strata Source maps.
//!
//! A map can hold a thousand of them, but only a few reach any one place. The
//! space of the map is cut into cells, and each cell lists its lamps, so a
//! pixel looks at those only. The cells are worked out once, while the map
//! loads. The moving tail instead gets a new screen-space grid each frame.
use super::*;
use std::array::from_fn;
#[cfg(test)]
mod tests;

/// Edge of a block, in units, and the cells along it. See shaders/lights.glsl.
const BLOCK: f32 = 4096.;
const CELLS: usize = 16;
const CELL: f32 = BLOCK / CELLS as f32;
/// Lamps that reach further than this are listed for whole blocks.
const WIDE: f32 = 2048.;
/// Further than a map can be from its middle. A lamp that is said to reach
/// beyond stays dark in Momentum Mod: bhop_naissancee_act1ab has one, high above
/// the start, and the walls there show no trace of it.
const FAR: f32 = 65536.;
/// Longest list, and most lamps that may move.
const LISTED: usize = 255;
const LOOSE: usize = 32;

/// A fragment sees only moving lamps that reach its column, row and depth.
/// One bit per lamp; the 16 × 12 × 32 grid takes 60 words instead of 6144.
/// Matches the second fragment uniform in lights.glsl; all zero means test all.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Tiles {
    scale: [f32; 2],
    excluded: u32,
    spare: u32,
    columns: [u32; 16],
    rows: [u32; 12],
    depths: [u32; 32],
}
const _: () = assert!(size_of::<Tiles>() == 256);

/// As in lights.glsl: gl_FragCoord.w is reciprocal forward depth. Its
/// exponent and two leading mantissa bits give four slices per doubling.
/// Clamp the tails into the outer slices rather than imposing a far plane.
fn slice(depth: f32) -> usize {
    // 2^-14 is the reciprocal of 16384 map units (IEEE exponent bias 127).
    let bits = depth.max(1.).recip().to_bits() >> 21;
    bits.saturating_sub((127 - 14) * 4).min(31) as usize
}

/// An edge at slope s cuts the scene with the plane x - s*z = 0.
/// Test both sides of each strip against the sphere, without dividing by
/// depth: a lamp may cross the eye plane or even contain the camera.
fn strips<const N: usize>(
    masks: &mut [u32; N],
    view: &Frustum,
    across: V,
    tan: f32,
    lamps: &[Lamp],
    excluded: u32,
) {
    let (eye, forward, ..) = view.axes();
    let grain = view.grain();
    let edges: [(f32, f32); N] = from_fn(|i| {
        let slope = (2. * (i + 1) as f32 / N as f32 - 1.) * tan;
        (slope, (1. + slope * slope).sqrt())
    });
    for (i, lamp) in lamps.iter().enumerate() {
        let bit = 1 << i;
        if excluded & bit != 0 {
            continue;
        }
        let p = add(lamp.pos, scale(eye, -1.));
        let x = dot(p, across);
        let z = dot(p, forward);
        let radius = lamp.range + 1.;
        // One pixel of slack at the farthest point, including MSAA edges.
        let pad = (z.abs() + radius) * grain;
        let mut past_left = true; // the whole-view test covered the first edge
        for (mask, (slope, length)) in masks.iter_mut().zip(edges) {
            let side = x - slope * z;
            let reach = radius * length + pad;
            if past_left && side <= reach {
                *mask |= bit;
            }
            past_left = side >= -reach;
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Lamp {
    pub pos: V,
    pub range: f32,
    pub colour: V,
    /// 1 lights matt surfaces, 2 shines on them.
    pub kind: f32,
    pub axis: V,
    /// Cosine of the outer edge of the cone, -2 without one.
    pub edge: f32,
    /// Strength at distance d is 1 / (c + l d + q d²).
    pub fall: V,
    pub soft: f32,
}
const _: () = assert!(size_of::<Lamp>() == 64);

/// What the shader reads first, see lights.glsl.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Head {
    low: V,
    scale: f32,
    size: [u32; 3],
    /// First lamp that is not in the cells, and how many there are.
    loose: u32,
    count: u32,
    spare: [u32; 3],
}
#[derive(Default)]
pub struct Lights {
    pub lamps: Vec<Lamp>,
    /// Which entity each lamp is, by its place in the map's list.
    pub entities: Vec<usize>,
    /// The head, then two words for each block, then its cells.
    pub grid: Vec<u32>,
    pub lists: Vec<u32>,
    /// Lamps to send again, by their place in the list.
    pub changed: std::ops::Range<usize>,
    /// First loose lamp; retain this after the GPU upload consumes the grid.
    loose: usize,
    /// Colours before anything switched them, and their strength at full white.
    built: Vec<(V, f32)>,
    ranges: Vec<f32>,
    /// Lamps that hang on whoever starts the map, a little below the eyes.
    carried: Vec<usize>,
}
fn put(lists: &mut Vec<u32>, lamps: &[u32]) -> u32 {
    if lamps.is_empty() {
        return 0;
    }
    let n = lamps.len().min(LISTED);
    let first = lists.len() as u32;
    lists.extend(&lamps[..n]);
    first << 8 | n as u32
}
fn reaches(lamp: &Lamp, low: V, size: f32) -> bool {
    let gap: V = from_fn(|i| {
        (low[i] - lamp.pos[i])
            .max(lamp.pos[i] - low[i] - size)
            .max(0.)
    });
    dot(gap, gap) < lamp.range * lamp.range
}
impl Lights {
    pub fn read(f: &Files, ents: &[Entity]) -> Result<Self> {
        // The compiler already solved each lamp's distances for a curve.
        let mut solved = BTreeMap::new();
        if f.get("@lightver").is_some_and(|v| v[0] >= 2) {
            for l in f["15"].as_chunks::<100>().0 {
                let place = l.vec3(0)?.map(|x| x.round() as i32);
                solved.insert(place, l.as_slice());
            }
        }
        let mut found = vec![];
        for (id, e) in ents.iter().enumerate() {
            let class = field(e, "classname");
            if class != "light_rt" && class != "light_rt_spot" {
                continue;
            }
            let Ok(pos) = vec(field(e, "origin")) else {
                continue;
            };
            let Some(l) = solved.get(&pos.map(|x| x.round() as i32)) else {
                continue;
            };
            let mode = l.u(52)?;
            let kind = u32::from(mode >> 16 & 255 == 2) | u32::from(mode >> 8 & 255 == 2) << 1;
            let fall = l.vec3(76)?;
            let colour = l.vec3(12)?;
            let far = atmosphere::number(e, "_zero_percent_distance", 0.);
            let range = if far > 0. {
                far
            } else {
                vanishes(colour, fall)
            };
            if kind == 0
                || range <= 0.
                || range > FAR
                || fall.iter().any(|x| *x < 0.)
                || fall == [0.; 3]
            {
                continue;
            }
            let cone = mode & 255 == 2;
            let dark = atmosphere::number(e, "spawnflags", 0.) as u32 & 1 != 0;
            // The fourth number of _light, as the compiler scales it.
            let power = field(e, "_light").split_whitespace().nth(3);
            let power = power.and_then(|p| p.parse::<f32>().ok()).unwrap_or(255.) / 255.;
            let (inner, outer) = (l.f(60)?, l.f(64)?);
            found.push((
                moves(e, ents),
                id,
                dark,
                power,
                Lamp {
                    pos,
                    range,
                    colour,
                    kind: kind as f32,
                    axis: l.vec3(24)?,
                    edge: if cone { outer } else { -2. },
                    fall,
                    soft: 1. / (inner - outer).max(1e-3),
                },
            ));
        }
        // Lamps that move are last. The sort keeps the map's order otherwise.
        found.sort_by_key(|x| x.0);
        let still = found.iter().filter(|x| !x.0).count();
        found.truncate(still + LOOSE);
        let mut out = Self {
            entities: found.iter().map(|x| x.1).collect(),
            lamps: found.iter().map(|x| x.4).collect(),
            built: found.iter().map(|x| (x.4.colour, x.3)).collect(),
            ranges: found.iter().map(|x| x.4.range).collect(),
            carried: (still..found.len())
                .filter(|&i| !found[i].2 && field(&ents[found[i].1], "parentname").is_empty())
                .collect(),
            ..Default::default()
        };
        if !out.lamps.is_empty() {
            out.sort_into_cells(still)?;
            for (l, x) in out.lamps.iter_mut().zip(&found) {
                if x.2 {
                    l.range = 0.;
                }
            }
        }
        Ok(out)
    }
    fn set(&mut self, i: usize, next: Lamp) {
        if self.lamps[i] != next {
            self.lamps[i] = next;
            self.changed = if self.changed.is_empty() {
                i..i + 1
            } else {
                self.changed.start.min(i)..self.changed.end.max(i + 1)
            };
        }
    }
    /// Without any map logic running, for a view from this place.
    pub fn carry(&mut self, eye: V) {
        for k in 0..self.carried.len() {
            let i = self.carried[k];
            let next = Lamp {
                pos: add(eye, [0., 0., -16.]),
                ..self.lamps[i]
            };
            self.set(i, next);
        }
    }
    pub fn follow(&mut self, now: impl Iterator<Item = crate::play::surf::logic::Lit>) {
        // Both lists have the map's order, but for the lamps that move.
        let mut at = 0;
        for l in now {
            let n = self.entities.len();
            let Some(i) = (0..n)
                .map(|k| (at + k) % n)
                .find(|&i| self.entities[i] == l.entity)
            else {
                continue;
            };
            at = i + 1;
            let (colour, power) = self.built[i];
            let next = Lamp {
                pos: l.pos,
                range: if l.on { self.ranges[i] } else { 0. },
                colour: l.colour.map_or(colour, |c| c.map(|x| x.powf(2.2) * power)),
                ..self.lamps[i]
            };
            self.set(i, next);
        }
    }
    /// Reject only lights whose whole sphere misses the camera, not just
    /// those with an offscreen centre. Evaluate the current positions even
    /// on frames reusing geometry, without changing lamp IDs or upload ranges.
    fn excluded(&self, view: &Frustum) -> u32 {
        let mut skip = 0;
        for (i, lamp) in self.lamps[self.loose..].iter().enumerate() {
            if lamp.range == 0.
                || !view.shows(&frustum::Bound {
                    centre: lamp.pos,
                    radius: lamp.range,
                })
            {
                skip |= 1 << i;
            }
        }
        skip
    }

    pub(crate) fn tiles(&self, view: &Frustum, size: [u32; 2]) -> Tiles {
        let lamps = &self.lamps[self.loose..];
        let excluded = self.excluded(view);
        let mut tiles = Tiles {
            excluded,
            ..Default::default()
        };
        // Keep the simple shader loop for short lists.
        let visible = lamps.len() as u32 - excluded.count_ones();
        if visible < 4 {
            return tiles;
        }
        // gl_FragCoord starts at the top left. Work in render pixels, not
        // window points or the (possibly letterboxed) swapchain image.
        let (eye, forward, right, up, tx) = view.axes();
        let ty = tx / view.aspect();
        strips(&mut tiles.columns, view, right, tx, lamps, excluded);
        strips(&mut tiles.rows, view, scale(up, -1.), ty, lamps, excluded);
        // If every lamp spans the screen, a tile lookup saves no work.
        let everywhere = tiles
            .columns
            .iter()
            .chain(&tiles.rows)
            .fold(u32::MAX, |a, b| a & b);
        if everywhere.count_ones() == visible {
            return tiles;
        }
        for (i, lamp) in lamps.iter().enumerate() {
            let bit = 1 << i;
            if excluded & bit != 0 {
                continue;
            }
            let z = dot(add(lamp.pos, scale(eye, -1.)), forward);
            let r = lamp.range + 1.;
            // Reciprocal depth runs back to front. Include both end slices.
            for mask in &mut tiles.depths[slice(z + r)..=slice(z - r)] {
                *mask |= bit;
            }
        }
        tiles.scale = [
            tiles.columns.len() as f32 / size[0] as f32,
            tiles.rows.len() as f32 / size[1] as f32,
        ];
        tiles
    }

    fn sort_into_cells(&mut self, still: usize) -> Result<()> {
        self.loose = still;
        let lamps = &self.lamps[..still];
        let mut low = [f32::INFINITY; 3];
        let mut high = [f32::NEG_INFINITY; 3];
        for l in lamps {
            for i in 0..3 {
                low[i] = low[i].min(l.pos[i] - l.range);
                high[i] = high[i].max(l.pos[i] + l.range);
            }
        }
        let low = low.map(|x| (x / BLOCK).floor() * BLOCK);
        let size: [usize; 3] =
            from_fn(|i| ((high[i] - low[i]) / BLOCK).ceil().clamp(0., 4096.) as usize);
        let blocks = size.iter().product::<usize>();
        check(blocks <= 1 << 20, "lamps too far apart")?;
        // Blocks around each lamp, without looking at all of them.
        let mut near = vec![vec![]; blocks];
        for (id, l) in lamps.iter().enumerate() {
            let from: [usize; 3] =
                from_fn(|i| ((l.pos[i] - l.range - low[i]) / BLOCK).max(0.) as usize);
            let to: [usize; 3] = from_fn(|i| {
                (((l.pos[i] + l.range - low[i]) / BLOCK) as usize).min(size[i].saturating_sub(1))
            });
            for z in from[2]..=to[2] {
                for y in from[1]..=to[1] {
                    for x in from[0]..=to[0] {
                        let corner = [x, y, z];
                        if reaches(l, from_fn(|i| low[i] + corner[i] as f32 * BLOCK), BLOCK) {
                            near[(z * size[1] + y) * size[0] + x].push(id as u32);
                        }
                    }
                }
            }
        }
        let head = Head {
            low,
            scale: 1. / BLOCK,
            size: size.map(|x| x as u32),
            loose: still as u32,
            count: (self.lamps.len() - still) as u32,
            spare: [0; 3],
        };
        let words = size_of::<Head>() / 4;
        self.grid = vec![0; words + 2 * blocks];
        // SAFETY: plain 32-bit fields without padding, and room for them all.
        unsafe {
            (self.grid.as_mut_ptr().cast::<Head>()).write_unaligned(head);
        }
        let mut wide = vec![];
        let mut narrow = vec![];
        let mut cells = vec![vec![]; CELLS.pow(3)];
        for (id, near) in near.iter().enumerate() {
            (wide, narrow) = near.iter().partition(|&&i| lamps[i as usize].range > WIDE);
            self.grid[words + 2 * id] = put(&mut self.lists, &wide);
            if narrow.is_empty() {
                continue;
            }
            let at = [id % size[0], id / size[0] % size[1], id / size[0] / size[1]];
            let corner: V = from_fn(|i| low[i] + at[i] as f32 * BLOCK);
            for &n in &narrow {
                let l = &lamps[n as usize];
                let from: [usize; 3] =
                    from_fn(|i| ((l.pos[i] - l.range - corner[i]) / CELL).max(0.) as usize);
                let to: [usize; 3] = from_fn(|i| {
                    (((l.pos[i] + l.range - corner[i]) / CELL).max(0.) as usize).min(CELLS - 1)
                });
                for z in from[2]..=to[2] {
                    for y in from[1]..=to[1] {
                        for x in from[0]..=to[0] {
                            let c = [x, y, z];
                            if reaches(l, from_fn(|i| corner[i] + c[i] as f32 * CELL), CELL) {
                                cells[(z * CELLS + y) * CELLS + x].push(n);
                            }
                        }
                    }
                }
            }
            self.grid[words + 2 * id + 1] = self.grid.len() as u32;
            for cell in &mut cells {
                self.grid.push(put(&mut self.lists, cell));
                cell.clear();
            }
        }
        check(
            self.lists.len() < 1 << 24 && self.grid.len() < 64 << 20,
            "too many lamps in the cells",
        )?;
        // The card wants something in each buffer.
        self.lists.push(0);
        Ok(())
    }
}
/// Where a lamp without a given distance is too faint to see.
fn vanishes(colour: V, [c, l, q]: V) -> f32 {
    let bright = colour.into_iter().fold(0., f32::max) * 256.;
    if q > 0. {
        ((l * l + 4. * q * (bright - c)).max(0.).sqrt() - l) / (2. * q)
    } else if l > 0. {
        (bright - c) / l
    } else {
        0.
    }
    .clamp(0., FAR)
}
/// Whether something in the map can carry this lamp around.
fn moves(e: &Entity, ents: &[Entity]) -> bool {
    if !field(e, "parentname").is_empty() {
        return true;
    }
    let name = field(e, "targetname");
    !name.is_empty()
        && ents.iter().any(|other| {
            other.iter().any(|(key, value)| {
                key.starts_with("On") && {
                    let mut part = value.split(['\u{1b}', ',']);
                    part.next().is_some_and(|to| to.eq_ignore_ascii_case(name))
                        && part.next().is_some_and(|what| {
                            ["SetParent", "SetLocalOrigin", "SetAbsOrigin"]
                                .iter()
                                .any(|w| w.eq_ignore_ascii_case(what))
                        })
                }
            })
        })
}

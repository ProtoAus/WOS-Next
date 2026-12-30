// SPDX-License-Identifier: GPL-2.0-or-later
//! Copies of one model. In maps with real-time lamps nothing about a prop is
//! baked, so all copies of a model are the same but for where they stand. The
//! model goes to the graphics card once, with a list of places. Looking around
//! then sends the numbers of the copies in view, not their triangles.
use super::*;
pub(super) mod levels;
#[cfg(test)]
mod tests;

/// Rows of the matrix from the model to the world.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place(pub [[f32; 4]; 3]);
impl Place {
    pub fn new(pos: V, angles: V, size: V) -> Self {
        let turn = world::rotation(angles);
        let axes: [V; 3] = from_fn(|i| turn(from_fn(|k| if i == k { size[i] } else { 0. })));
        Self(from_fn(|r| [axes[0][r], axes[1][r], axes[2][r], pos[r]]))
    }
    pub fn apply(&self, p: V) -> V {
        self.0
            .map(|[x, y, z, w]| x * p[0] + y * p[1] + z * p[2] + w)
    }
    /// The middle of a box and half of each of its edges, in the world.
    pub fn span(&self, (lo, hi): (V, V)) -> (V, [V; 3]) {
        let half: V = from_fn(|i| (hi[i] - lo[i]) / 2.);
        let edge = |c: usize| self.0.map(|row| row[c] * half[c]);
        (
            self.apply(scale(add(lo, hi), 0.5)),
            [edge(0), edge(1), edge(2)],
        )
    }
    fn stretch(&self) -> f32 {
        (0..3)
            .map(|c| self.0.iter().map(|r| r[c] * r[c]).sum::<f32>())
            .fold(0., f32::max)
            .sqrt()
    }
}
/// The train that carries this around, by its place in the map's list.
pub(super) fn train(ents: &[Entity], e: &Entity) -> Option<usize> {
    let name = field(e, "parentname");
    (!name.is_empty()).then_some(())?;
    ents.iter().position(|t| {
        field(t, "classname") == "func_tracktrain"
            && field(t, "targetname").eq_ignore_ascii_case(name)
    })
}
/// How far the surface of a copy may be from the whole model on the screen.
const PIXELS: f32 = 0.5;
/// See the flags in material/surface.rs.
const NO_FOG: u32 = 1 << 7;
/// One mesh of a model and which copies have it.
struct Shape {
    material: usize,
    levels: [std::ops::Range<u32>; levels::ERRORS.len()],
    vertex: i32,
    copies: std::ops::Range<usize>,
}
/// What the card draws at once: some copies of one mesh.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Herd {
    pub draw: Draw,
    pub vertex: i32,
    pub from: u32,
    pub copies: u32,
    /// Distance to the nearest copy, in whole units. The list is in this order.
    near: u32,
}
const _: () = assert!(size_of::<Herd>() == 208);
#[derive(Default)]
pub struct Crowd {
    pub places: Vec<Place>,
    pub indices: Vec<u32>,
    shapes: Vec<Shape>,
    balls: Vec<frustum::Bound>,
    /// Copies in view, and how to draw them.
    pub picks: Vec<u32>,
    pub herds: Vec<Herd>,
    pub fresh: bool,
    order: Vec<(usize, f32, u32)>,
    stretch: Vec<f32>,
    /// Copies to send again.
    pub changed: std::ops::Range<usize>,
    /// Copies that a train carries: which train, which copy, where it was built.
    riders: Vec<(usize, usize, Place)>,
    waiting: Vec<(usize, Meshes, Place)>,
}
pub(super) type Meshes = Vec<(usize, Vec<u32>, i32)>;
impl Crowd {
    /// Several meshes of one model share its list of copies.
    pub(super) fn add(&mut self, meshes: &Meshes, ball: (V, f32), copies: Vec<Place>) {
        let first = self.places.len();
        for place in copies {
            self.balls.push(frustum::Bound {
                centre: place.apply(ball.0),
                radius: ball.1 * place.stretch(),
            });
            self.stretch.push(place.stretch());
            self.places.push(place);
        }
        for (material, indices, vertex) in meshes {
            let start = self.indices.len() as u32;
            self.indices.extend(indices);
            let whole = start..self.indices.len() as u32;
            self.shapes.push(Shape {
                material: *material,
                levels: from_fn(|_| whole.clone()),
                vertex: *vertex,
                copies: first..self.places.len(),
            });
        }
    }
    /// These come after all that stand still, and nothing hides them.
    pub(super) fn add_rider(&mut self, train: usize, meshes: Meshes, place: Place) {
        self.waiting.push((train, meshes, place));
    }
    pub(super) fn finish(&mut self, vertices: &[Vertex]) -> Result<()> {
        self.simplify(vertices)?;
        for (train, meshes, place) in std::mem::take(&mut self.waiting) {
            self.riders.push((train, self.places.len(), place));
            self.add(&meshes, ([0.; 3], f32::INFINITY), vec![place]);
        }
        Ok(())
    }
    /// Lists with fewer triangles for every mesh, see levels.rs. This is pure
    /// arithmetic on little memory, so it may have every core.
    fn simplify(&mut self, vertices: &[Vertex]) -> Result<()> {
        let workers = std::thread::available_parallelism().map_or(1, usize::from);
        let mut parts: Vec<_> = self.shapes.iter().map(|_| vec![]).collect();
        let indices = &self.indices;
        let jobs = parts.iter_mut().zip(&self.shapes);
        loading::batches(workers, jobs, |(parts, shape)| {
            let whole = &shape.levels[0];
            let indices = &indices[whole.start as usize..whole.end as usize];
            let first = shape.vertex as usize;
            let count = indices.iter().max().map_or(0, |&i| i as usize + 1);
            *parts = levels::parts(&vertices[first..first + count], indices);
            Ok(())
        })?;
        // Every part goes its own way. The largest first, so that none is
        // left to one core at the end.
        let mut jobs = vec![];
        for (shape, parts) in parts.into_iter().enumerate() {
            jobs.extend(
                parts
                    .into_iter()
                    .map(|p| (shape, Some(p), Default::default())),
            );
        }
        let weight = |job: &(usize, Option<levels::Net>, levels::Levels)| {
            job.1.as_ref().map_or(0, levels::Net::weight)
        };
        jobs.sort_by_key(|job| std::cmp::Reverse(weight(job)));
        loading::batches(workers, jobs.iter_mut(), |(_, part, lists)| {
            *lists = part.take().map(levels::Net::levels).unwrap_or_default();
            Ok(())
        })?;
        jobs.sort_by_key(|job| job.0);
        self.indices.clear();
        let mut jobs = jobs.as_slice();
        for (id, shape) in self.shapes.iter_mut().enumerate() {
            let own;
            (own, jobs) = jobs.split_at(jobs.partition_point(|job| job.0 == id));
            for k in 0..levels::ERRORS.len() {
                let start = self.indices.len();
                for (_, _, lists) in own {
                    self.indices.extend(&lists[k]);
                }
                let size = self.indices.len() - start;
                // Hardly any fewer than the last: not worth a draw of its own.
                if k > 0 && size * 10 > shape.levels[k - 1].len() * 9 {
                    self.indices.truncate(start);
                    shape.levels[k] = shape.levels[k - 1].clone();
                } else {
                    shape.levels[k] = start as u32..self.indices.len() as u32;
                }
            }
        }
        Ok(())
    }
    pub fn follow(&mut self, trains: impl Iterator<Item = (usize, V)>) {
        if self.riders.is_empty() {
            return;
        }
        for (train, shift) in trains {
            for &(_, id, mut place) in self.riders.iter().filter(|r| r.0 == train) {
                for (row, by) in place.0.iter_mut().zip(shift) {
                    row[3] += by;
                }
                if self.places[id] != place {
                    self.places[id] = place;
                    self.changed = if self.changed.is_empty() {
                        id..id + 1
                    } else {
                        self.changed.start.min(id)..self.changed.end.max(id + 1)
                    };
                }
            }
        }
    }
    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty()
    }
    /// Most copies that can be in view, over all meshes.
    pub fn capacity(&self) -> usize {
        self.shapes.iter().map(|s| s.copies.len()).sum()
    }
    pub fn triangles(&self) -> usize {
        self.herds
            .iter()
            .map(|h| (h.draw.count / 3 * h.copies) as usize)
            .sum()
    }
}
impl Scene {
    pub(super) fn gather(&mut self, eye: V, show: bool) {
        let mut crowd = std::mem::take(&mut self.crowd);
        crowd.picks.clear();
        crowd.herds.clear();
        crowd.fresh = true;
        // Units that a pixel covers, for each unit of distance.
        let grain = self.frustum.as_ref().map_or(0., frustum::Frustum::grain);
        // Behind complete fog there is one colour, and the sky has it too.
        let [start, slope, ..] = self.atmosphere.world_range;
        let end = if self.cluster >= 0 && self.atmosphere.world_fog[3] >= 1. {
            start + 1. / slope + frustum::CELL
        } else {
            f32::INFINITY
        };
        let mut from = 0;
        let shapes = if show { &crowd.shapes[..] } else { &[] };
        // Meshes of one model follow each other and show the same copies.
        for model in shapes.chunk_by(|a, b| a.copies == b.copies) {
            crowd.order.clear();
            let clear = |shape: &Shape| {
                self.lib.materials[shape.material].surface.params[0] as u32 & NO_FOG != 0
            };
            let end = if model.iter().any(clear) {
                f32::INFINITY
            } else {
                end
            };
            for id in model[0].copies.clone() {
                let ball = &crowd.balls[id];
                if self
                    .frustum
                    .as_ref()
                    .is_some_and(|view| !view.visible(ball, 0.))
                {
                    continue;
                }
                let d = add(ball.centre, scale(eye, -1.));
                let near = dot(d, d).sqrt() - ball.radius;
                if near > end {
                    continue;
                }
                let error = (near - frustum::CELL) * grain * PIXELS / crowd.stretch[id];
                let mut level = 0;
                for k in 1..levels::ERRORS.len() {
                    if levels::ERRORS[k] > error {
                        break;
                    }
                    if model.iter().any(|m| m.levels[k] != m.levels[level]) {
                        level = k;
                    }
                }
                crowd.order.push((level, near, id as u32));
            }
            // Near ones first: they hide what is behind them.
            crowd
                .order
                .sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            crowd.picks.extend(crowd.order.iter().map(|o| o.2));
            for run in crowd.order.chunk_by(|a, b| a.0 == b.0) {
                for shape in model {
                    let indices = &shape.levels[run[0].0];
                    if indices.is_empty() {
                        continue;
                    }
                    let mut draw = self.describe(shape.material, false, false);
                    draw.first = indices.start;
                    draw.count = indices.len() as u32;
                    crowd.herds.push(Herd {
                        draw,
                        vertex: shape.vertex,
                        from: from as u32,
                        copies: run.len() as u32,
                        near: run[0].1.max(0.) as u32,
                    });
                }
                from += run.len();
            }
        }
        // A pixel that is covered later was lit for nothing, and that costs more
        // than taking up another material.
        crowd.herds.sort_by_key(|h| h.near);
        self.crowd = crowd;
    }
}

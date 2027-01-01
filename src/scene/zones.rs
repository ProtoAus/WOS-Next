// SPDX-License-Identifier: GPL-2.0-or-later
//! Depth-tested world outlines. Immutable edges are built once from the
//! timer's own rings. Visible lines join the existing translucent FX batch.
use super::{Files, Frustum, Scene, V, Vertex, add, cluster, dot, frustum::Bound, scale, seen};
use crate::{
    console::Console,
    course::{Course, Zone},
};

struct Volume {
    kind: Zone,
    bonus: bool,
    bounds: Bound,
    lo: V,
    hi: V,
    clusters: Vec<i32>,
    edges: Vec<[V; 2]>,
}

#[derive(Default)]
pub(super) struct Overlay {
    volumes: Vec<Volume>,
    enabled: bool,
    bonus: bool,
    types: [bool; 4],
    range: f32,
    thickness: f32,
    opacity: f32,
}

impl Scene {
    pub fn prepare_zones(&mut self, files: &Files, course: &Course) {
        let mut vertices = 0;
        course.outlines(|kind, bonus, ring, [bottom, top]| {
            let mut lo = [ring[0][0], ring[0][1], bottom];
            let mut hi = [lo[0], lo[1], top];
            let mut edges = Vec::with_capacity(3 * ring.len());
            let mut clusters = Vec::new();
            let mut sample = |p| {
                if let Ok(c) = cluster(files, p)
                    && c >= 0
                    && !clusters.contains(&c)
                {
                    clusters.push(c);
                }
            };
            for (&[x, y], &[u, v]) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                lo[0] = lo[0].min(x);
                lo[1] = lo[1].min(y);
                hi[0] = hi[0].max(x);
                hi[1] = hi[1].max(y);
                for z in [bottom, top] {
                    edges.push([[x, y, z], [u, v, z]]);
                }
                edges.push([[x, y, bottom], [x, y, top]]);
                sample([x, y, (bottom + top) * 0.5]);
            }
            sample(scale(add(lo, hi), 0.5));
            vertices += edges.len() * 6;
            self.zones.volumes.push(Volume {
                kind,
                bonus,
                bounds: Bound::from_box(lo, hi),
                lo,
                hi,
                clusters,
                edges,
            });
        });
        self.effects.reserve(vertices.min(FULL));
    }

    pub fn configure_zones(&mut self, c: &Console, hud: bool) {
        let z = &mut self.zones;
        z.enabled = hud && !z.volumes.is_empty() && c.on("zone_draw") && c.on("cl_drawhud");
        if z.enabled {
            z.bonus = c.on("zone_bonus");
            z.types = [
                c.on("zonetype_start_draw"),
                c.on("zonetype_stage_draw"),
                c.on("zonetype_checkpoint_draw"),
                c.on("zonetype_end_draw"),
            ];
            z.range = c.num("zone_draw_dist");
            z.thickness = c.num("zone_thickness");
            z.opacity = c.num("zone_alpha");
        }
    }

    pub(crate) fn draw_zones(&mut self, camera: Frustum) {
        let z = &self.zones;
        if !z.enabled || z.opacity == 0. {
            return;
        }
        let lines = Lines::new(camera, z.thickness);
        let eye = lines.eye;
        for volume in &z.volumes {
            if (volume.bonus && !z.bonus)
                || !z.types[volume.kind as usize]
                || !camera.visible(&volume.bounds, 0.)
            {
                continue;
            }
            let offset = std::array::from_fn(|i| eye[i] - eye[i].clamp(volume.lo[i], volume.hi[i]));
            let dist2 = dot(offset, offset);
            if z.range > 0. && dist2 > z.range * z.range {
                continue;
            }
            // Near or unclustered boxes must remain visible, even when their
            // corners are embedded in walls. Depth still clips hidden edges.
            if dist2 > 256. * 256.
                && !volume.clusters.is_empty()
                && !volume
                    .clusters
                    .iter()
                    .any(|&c| seen(&self.vis, self.cluster, c))
            {
                continue;
            }
            let colour = match volume.kind {
                Zone::Start => [0., 1., 0.],
                Zone::Stage => [120. / 255., 120. / 255., 1.],
                Zone::Checkpoint => [1., 150. / 255., 0.],
                Zone::End => [1., 0., 0.],
            };
            // UV zero selects the solid centre of the FX falloff; its alpha
            // multiplier at light.y=1 is .95. No new shader, texture or pass.
            let vertex = Vertex {
                light: [z.opacity / 0.95, 1.],
                colour,
                ..Vertex::default()
            };
            for &edge in &volume.edges {
                if !lines.emit(edge, vertex, &mut self.effects) {
                    return;
                }
            }
        }
    }
}

/// The batch's fixed upload size.
pub(super) const FULL: usize = (3 << 20) / size_of::<Vertex>();

pub(super) struct Lines {
    eye: V,
    forward: V,
    right: V,
    up: V,
    half_width: f32,
}

impl Lines {
    pub fn new(camera: Frustum, pixels: f32) -> Self {
        let (eye, forward, right, up, tangent) = camera.axes();
        Self {
            eye,
            forward,
            right,
            up,
            half_width: pixels * tangent / camera.width,
        }
    }

    /// False once the batch is full.
    pub fn emit(&self, [mut a, mut b]: [V; 2], template: Vertex, out: &mut Vec<Vertex>) -> bool {
        if out.len() + 6 > FULL {
            return false;
        }
        let delta = |p| add(p, scale(self.eye, -1.));
        let mut da = dot(delta(a), self.forward);
        let mut db = dot(delta(b), self.forward);
        // Clip to the actual world near plane before projecting either end.
        // Otherwise crossing a zone edge can invert or explode the ribbon.
        const NEAR: f32 = 1.01;
        if da < NEAR && db < NEAR {
            return true;
        }
        if da < NEAR || db < NEAR {
            let p = add(a, scale(add(b, scale(a, -1.)), (NEAR - da) / (db - da)));
            if da < NEAR {
                a = p;
                da = NEAR;
            } else {
                b = p;
                db = NEAR;
            }
        }
        let projected = add(scale(delta(b), da), scale(delta(a), -db));
        let dx = dot(projected, self.right);
        let dy = dot(projected, self.up);
        let len2 = dx * dx + dy * dy;
        if len2 < 1e-10 {
            return true;
        }
        let perpendicular = scale(
            add(scale(self.right, -dy), scale(self.up, dx)),
            self.half_width / len2.sqrt(),
        );
        let vertex = |p, d| Vertex {
            pos: add(p, scale(perpendicular, d)),
            ..template
        };
        let (a1, a2) = (vertex(a, da), vertex(a, -da));
        let (b1, b2) = (vertex(b, db), vertex(b, -db));
        out.extend_from_slice(&[a1, a2, b2, a1, b2, b1]);
        true
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! What the see-through things in this very view need from the solid scene. The
//! list of what is drawn has some slack around the view, and storing distances
//! for water that nobody sees costs as much as for a lake.
use super::*;
#[cfg(test)]
mod tests;

/// One frame's answer for gpu.c.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Behind {
    /// Where water needs to know how far away the ground is: the least and the
    /// greatest corner, 0 to 1 from the top left. Nowhere if they are the same.
    part: [f32; 4],
    /// Water or glass bends the picture of the solid scene.
    picture: i32,
    /// A glow looks for its lamp, anywhere on the screen.
    glow: i32,
}
const ALL: [f32; 4] = [-1., -1., 1., 1.];
// Pixels around what is asked for, for smooth reading and rounding.
const RIM: f32 = 3.;
// How far away ripples begin to bend less, see world.frag.
const CALM: f32 = 512.;

impl Scene {
    /// `mirror` is what this frame asked for, `flat` if it was not allowed to.
    pub(crate) fn behind(&self, view: &Frustum, mirror: &Mirror, flat: bool) -> Behind {
        let mut found = Behind::default();
        let mut part: Option<[f32; 4]> = None;
        for &(id, _) in &self.transparent {
            let g = &self.groups[id];
            let m = &self.lib.materials[g.material];
            if g.sky_layer || !matches!(m.mode, 3 | 4 | 10 | 11) || !view.shows(&self.bounds[id]) {
                continue;
            }
            match m.mode {
                3 => {
                    if let Some(r) = self.water_needs(id, view, &mirror.look, flat) {
                        found.picture = 1;
                        part = Some(part.map_or(r, |p| both(p, r)));
                    }
                }
                4 => found.picture = 1,
                _ => found.glow = 1,
            }
        }
        if let Some([left, low, right, high]) = part {
            found.part = [left, -high, right, -low].map(|x| x.clamp(-1., 1.) * 0.5 + 0.5);
        }
        found
    }
    /// The part of the screen, -1 to 1, or None if this water is not on it.
    fn water_needs(&self, id: usize, view: &Frustum, look: &Look, flat: bool) -> Option<[f32; 4]> {
        let m = &self.mirrors;
        let Some(face) = m.owner.get(id).and_then(|&i| m.faces.get(i as usize)) else {
            return Some(ALL);
        };
        let (eye, forward, ..) = view.axes();
        let mat = &self.lib.materials[self.groups[id].material];
        if let Some((n, dist)) = face.plane
            && one_sided(mat)
            && dot(n, eye) < dist - 1.
        {
            return None;
        }
        let r = on_screen(&face.corners, view)?;
        // Without a picture from below, reflections are looked for on screen.
        // Where no line of sight finds the water, nobody sees them either.
        let sought = face.real
            && face.pool.is_some_and(|i| {
                let p = &m.pools[i];
                !look.serves(p.normal, p.dist) && (flat || p.in_sight())
            });
        if sought {
            return Some(ALL);
        }
        // Ripples read this far beside themselves.
        let near = face
            .corners
            .iter()
            .map(|&c| dot(add(c, scale(eye, -1.)), forward))
            .fold(f32::INFINITY, f32::min)
            .max(1.);
        let bend = 2. * mat.surface.reflection[3] * (CALM / near).min(1.);
        // `width` is the screen's, in pixels, and 2 of these units.
        let rim = 2. * RIM / view.width;
        let (x, y) = (bend + rim, bend + rim * view.aspect());
        Some([r[0] - x, r[1] - y, r[2] + x, r[3] + y])
    }
}
fn both(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

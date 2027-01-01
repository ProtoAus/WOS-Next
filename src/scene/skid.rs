// SPDX-License-Identifier: GPL-2.0-or-later
//! Reuse the depth-tested, unlit world effects stream. No new GPU resource,
//! texture, light, blend pass or per-rider draw. The stream's byte cap includes
//! zones, crash debris and other overlays, so always leave a full quad intact.
use super::{
    Frustum, Vertex, add, dot, scale,
    zones::{FULL, Lines},
};
use crate::rider::Skid;

#[cfg(feature = "rooms")]
#[derive(Default)]
pub(super) struct Nearby([Option<(f32, Skid)>; 8]);

#[cfg(feature = "rooms")]
impl Nearby {
    // Keep the eight largest visible riders, irrespective of room slot order.
    pub fn offer(&mut self, size: f32, skid: Skid) {
        let mut next = (size, skid);
        for slot in &mut self.0 {
            let Some(current) = slot else {
                *slot = Some(next);
                break;
            };
            if current.0 < next.0 {
                std::mem::swap(current, &mut next);
            }
        }
    }
    pub fn draw(&self, out: &mut Vec<Vertex>, camera: Frustum, now: f32) {
        for &(_, s) in self.0.iter().rev().flatten() {
            draw(out, camera, now, s);
        }
    }
}

pub(super) fn draw(out: &mut Vec<Vertex>, camera: Frustum, now: f32, skid: Skid) {
    let (eye, forward, right, up, _) = camera.axes();
    skid.emit(now, |f| {
        if out.len() + 6 > FULL || f.alpha < 0.01 {
            return;
        }
        let depth = dot(add(f.a, scale(eye, -1.)), forward);
        if depth <= 2. {
            return;
        }
        let pixel = camera.grain() * depth;
        let v = Vertex {
            light: [f.alpha, 1.],
            colour: f.rgb,
            ..Default::default()
        };
        if f.a != f.b {
            let pen = Lines::new(camera, (2. * f.radius / pixel).clamp(1.25, 4.));
            pen.emit([f.a, f.b], v, out);
        } else {
            // Soft, camera-facing discs; keep them small even when the
            // observer passes through a contact. World.frag kind 5 fades UVs.
            let r = f.radius.min(pixel * 42.);
            let corner = |x, y| Vertex {
                pos: add(f.a, add(scale(right, r * x), scale(up, r * y))),
                uv: [x, y],
                ..v
            };
            let (a, b, c, d) = (
                corner(-1., -1.),
                corner(1., -1.),
                corner(1., 1.),
                corner(-1., 1.),
            );
            out.extend_from_slice(&[a, b, c, a, c, d]);
        }
    });
}

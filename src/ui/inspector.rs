// SPDX-License-Identifier: GPL-2.0-or-later
//! Draw only these quads after the preview, leaving the browser cache intact.
use super::{GOLD, ICE, INK, Ui, WELL, window::MINT};
use crate::{
    console::browser::layout::inside,
    rider::{PARTS, Preview, gear, hit},
    scene::{add, scale},
};
impl Ui {
    pub fn inspect(&mut self, p: &mut Preview, mouse: [f32; 2]) {
        if !p.lab {
            return;
        }
        let begin = self.verts.len();
        let [x, y, w, h] = p.rect;
        let center = x + w * 0.5;
        let size = (h / 40.).clamp(12., 17.);
        let mut note = p.crash.unwrap_or(if p.sample.label.is_empty() {
            "Animated model"
        } else {
            p.sample.label
        });
        // Small guide ticks along the two preview support planes; they are not
        // part of the robot and cannot intercept the surface picking ray.
        for (i, sample) in p.sample.feet.into_iter().enumerate() {
            let Some(plane) = sample else { continue };
            let [x, y, _] = p.palette.body[[3, 6][i]].pos();
            let [_, ny, nz] = plane.normal;
            let at = [x, y, plane.point[2] - y * ny / nz];
            for tangent in [[7., 0., 0.], [0., 4. * nz, -4. * ny]] {
                let a = p.project(add(at, tangent));
                let b = p.project(add(at, scale(tangent, -1.)));
                self.stroke([a, b], 1.5, [0.37, 0.95, 0.84, 0.75]);
            }
        }
        if p.mode == 1 {
            note = "Hover a mount";
            let mut nearest = 18. * 18.;
            let mut label = |ui: &mut Self, name: &'static str, at: [f32; 3], important: bool| {
                let [u, v] = p.project(at);
                let d = (mouse[0] - u).powi(2) + (mouse[1] - v).powi(2);
                if d < nearest {
                    nearest = d;
                    note = name;
                }
                ui.rect(u - 5., v - 5., 10., 10., 5., WELL);
                ui.rect(
                    u - 3.,
                    v - 3.,
                    6.,
                    6.,
                    3.,
                    if d < 144. {
                        INK
                    } else if important {
                        GOLD
                    } else {
                        MINT
                    },
                );
            };
            for s in gear::SOCKETS {
                let frame = s.on(&p.palette.body);
                for (v, c) in [
                    ([3., 0., 0.], GOLD),
                    ([0., 3., 0.], MINT),
                    ([0., 0., 3.], ICE),
                ] {
                    self.stroke(
                        [p.project(frame.pos()), p.project(frame.transform(v))],
                        1.4,
                        c,
                    );
                }
                label(self, s.name, frame.pos(), false);
            }
            if p.gear & 1 != 0 {
                for (name, v) in [
                    ("Emitter", gear::TIP),
                    ("Support grip", [12., 0., 0.]),
                    ("Tool grip", [0.; 3]),
                ] {
                    label(self, name, p.palette.grip.transform(v), true);
                }
            }
        } else if p.mode >= 2 {
            let (o, d) = p.ray(mouse);
            let contact = if inside(p.rect, mouse) {
                hit::trace(&p.palette.body, o, d, 172., p.mode == 3)
            } else {
                None
            };
            note = if p.mode == 2 {
                "11 capsules   /   5 boxes"
            } else {
                "Hover the body to test a ray"
            };
            if p.mode == 2 {
                hit::lines(&p.palette.body, |bone, a, b| {
                    let hot = contact.as_ref().is_some_and(|v| bone == v.bone);
                    self.stroke(
                        [p.project(a), p.project(b)],
                        if hot { 2. } else { 1. },
                        if hot { GOLD } else { [0.33, 1., 0.82, 0.54] },
                    );
                });
            }
            if let Some(hit) = contact {
                note = PARTS[hit.bone];
                let start = add(o, scale(d, hit.distance / crate::scene::dot(d, d).sqrt()));
                self.stroke(
                    [mouse, p.project(add(start, scale(hit.normal, 7.)))],
                    2.,
                    GOLD,
                );
                self.rect(mouse[0] - 5., mouse[1] - 5., 10., 10., 5., GOLD);
            }
        }
        let y = y + h * 0.95;
        let width = self.width(size, note) + 24.;
        self.rect(center - width * 0.5, y - size, width, 2. * size, size, WELL);
        self.text(center, y, size, ICE, note, false, true);
        p.marks = (self.verts.len() - begin) as u32;
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Lines of practice saves: the way to the selected save, and the last try
//! flown from it. And the green line of a watched run. Depth-tested, in the
//! zone outlines' batch.
use super::{Frustum, Scene, V, Vertex, add, zones::Lines};
use crate::{console::Console, play::Game};

/// Above the feet: between the crouched and the standing eye. A player on the
/// same path looks along the line instead of at a ramp hiding it.
const LIFT: f32 = 55.;
const WIDTH: f32 = 2.;
const WAY: (V, f32) = ([0.45, 0.72, 1.], 0.7);
const TRY: (V, f32) = ([1., 0.78, 0.42], 0.38);
const RUN: (V, f32) = ([0.2, 1., 0.36], 0.9);
/// The shown player, seen from the free camera: half as wide as tall.
const BODY: f32 = 16.;
const TALL: f32 = 72.;
const AIM: f32 = 48.;

#[derive(Default)]
pub(super) struct Trails {
    key: Option<u64>,
    shown: bool,
    // The fainter one first, so the way there stays on top.
    lines: [Vec<[V; 2]>; 2],
    run: Vec<[V; 2]>,
    run_key: u64,
    run_shown: bool,
    body: Vec<[V; 2]>,
}

/// A box around the player and where they look.
fn body(p: &crate::play::Player) -> Vec<[V; 2]> {
    let corner = |i: usize| {
        let side = |on: bool| if on { BODY } else { -BODY };
        let up = if i & 4 == 0 { 0. } else { p.eye * TALL / 64. };
        add(p.pos, [side(i & 1 != 0), side(i & 2 != 0), up])
    };
    let mut out = vec![];
    for i in 0..8 {
        for bit in [1, 2, 4] {
            if i & bit == 0 {
                out.push([corner(i), corner(i | bit)]);
            }
        }
    }
    let eye = add(p.pos, [0., 0., p.eye]);
    let (sp, cp) = p.pitch.to_radians().sin_cos();
    let (sy, cy) = p.yaw.to_radians().sin_cos();
    out.push([eye, add(eye, [cp * cy * AIM, cp * sy * AIM, -sp * AIM])]);
    out
}

impl Scene {
    pub fn configure_trails(&mut self, c: &Console, g: &mut Game, hud: bool) {
        self.configure_run(c, g, hud);
        let t = &mut self.trails;
        t.shown = hud
            && !g.watching()
            && c.on("cl_drawhud")
            && match c.num("save_line") {
                0. => false,
                1. => c.saves || g.saves.practising(),
                _ => true,
            };
        if !t.shown || t.key == Some(g.saves.revision) {
            return;
        }
        t.key = Some(g.saves.revision);
        t.lines = [
            g.saves
                .current()
                .map_or_else(Vec::new, |s| s.last_try.segments()),
            g.saves.line().segments(),
        ];
        for p in t.lines.iter_mut().flatten().flatten() {
            p[2] += LIFT;
        }
    }

    fn configure_run(&mut self, c: &Console, g: &Game, hud: bool) {
        let t = &mut self.trails;
        let watched = g.watch.as_ref().is_some_and(|w| w.loading().is_none());
        t.run_shown = hud
            && match c.num("run_line") {
                0. => false,
                1. => watched,
                _ => !g.watching() || watched,
            };
        t.body.clear();
        if watched && g.watch.as_ref().is_some_and(|w| w.camera.is_some()) {
            // Between two ticks, like the first person view.
            let mut p = g.player;
            let back = add(g.prev.pos, super::scale(p.pos, -1.));
            p.pos = add(p.pos, super::scale(back, 1. - g.render_alpha));
            t.body = body(&p);
        }
        if let Some((key, line)) = &g.run_line
            && t.run_key != *key
        {
            t.run_key = *key;
            t.run = line.segments();
            for p in t.run.iter_mut().flatten() {
                p[2] += LIFT;
            }
        }
    }

    pub(crate) fn draw_trails(&mut self, camera: Frustum) {
        let t = &self.trails;
        if t.run_shown || !t.body.is_empty() {
            let pen = Lines::new(camera, 3.);
            let vertex = |opacity: f32| Vertex {
                light: [opacity / 0.95, 1.],
                colour: RUN.0,
                ..Vertex::default()
            };
            let line = t.run.iter().filter(|_| t.run_shown);
            let body = t.body.iter().map(|e| (e, 0.95));
            for (&edge, opacity) in body.chain(line.map(|e| (e, RUN.1))) {
                if !pen.emit(edge, vertex(opacity), &mut self.effects) {
                    return;
                }
            }
        }
        if !self.trails.shown {
            return;
        }
        let pen = Lines::new(camera, WIDTH);
        for (line, (colour, opacity)) in self.trails.lines.iter().zip([TRY, WAY]) {
            let vertex = Vertex {
                light: [opacity / 0.95, 1.],
                colour,
                ..Vertex::default()
            };
            for &edge in line {
                if !pen.emit(edge, vertex, &mut self.effects) {
                    return;
                }
            }
        }
    }
}

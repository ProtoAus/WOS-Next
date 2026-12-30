// SPDX-License-Identifier: GPL-2.0-or-later
//! Lines of practice saves: the way to the selected save, and the last try
//! flown from it. Depth-tested, in the zone outlines' batch.
use super::{Frustum, Scene, V, Vertex, zones::Lines};
use crate::{console::Console, play::Game};

/// Above the feet: between the crouched and the standing eye. A player on the
/// same path looks along the line instead of at a ramp hiding it.
const LIFT: f32 = 55.;
const WIDTH: f32 = 2.;
const WAY: (V, f32) = ([0.45, 0.72, 1.], 0.7);
const TRY: (V, f32) = ([1., 0.78, 0.42], 0.38);

#[derive(Default)]
pub(super) struct Trails {
    key: Option<u64>,
    shown: bool,
    // The fainter one first, so the way there stays on top.
    lines: [Vec<[V; 2]>; 2],
}

impl Scene {
    pub fn configure_trails(&mut self, c: &Console, g: &mut Game, hud: bool) {
        let t = &mut self.trails;
        t.shown = hud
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

    pub(crate) fn draw_trails(&mut self, camera: Frustum) {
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

// SPDX-License-Identifier: GPL-2.0-or-later
//! WOS HUD_KeysGeom / MPad. Inputs are read at display rate, independently
//! of the command tick. A mouse turn never lights either bound turn bar.
use super::*;
use std::collections::VecDeque;

const DOWN: Colour = [1., 1., 1., 0.85];
const TURN: Colour = [0.45, 0.70, 1., 0.85];
const FORCED: Colour = [1., 0.82, 0.20, 0.85];
const STRAFE: Colour = [1., 0.55, 0.15, 0.85];

struct Stroke {
    end: [f32; 2],
    delta: [f32; 2],
    time: f32,
    strafe: bool,
}
pub(super) struct Pad {
    dot: [f32; 2],
    pending: [f32; 2],
    strokes: VecDeque<Stroke>,
}
impl Default for Pad {
    fn default() -> Self {
        Self {
            dot: [0.5; 2],
            pending: [0.; 2],
            strokes: VecDeque::with_capacity(128),
        }
    }
}
impl Ui {
    /// `motion`: degrees of yaw and pitch the hand turned, right and down.
    pub fn mouse_input(&mut self, c: &Console, g: &Game, t: f32, motion: [f32; 2]) {
        let pad = &mut self.pad;
        let life = c.num("hud_mouse_trail");
        while pad.strokes.front().is_some_and(|s| t - s.time >= life) {
            pad.strokes.pop_front();
        }
        let taken = c.captured() && !g.watching();
        if taken || !c.on("hud_mouse") {
            pad.pending = [0.; 2];
            return;
        }
        let span = c.num("hud_mouse_span");
        let d = [motion[0] / span, motion[1] / span * 1.6];
        for (i, v) in d.into_iter().enumerate() {
            pad.dot[i] = (pad.dot[i] + v).rem_euclid(1.);
            pad.pending[i] += v;
        }
        if life == 0. {
            pad.pending = [0.; 2];
            return;
        }
        if pad.pending == [0.; 2] {
            return;
        }
        let strafe = g.down(c, "+moveright") && !g.down(c, "+moveleft");
        if pad
            .strokes
            .back()
            .is_none_or(|s| s.strafe != strafe || t - s.time >= (life / 126.).max(0.004))
        {
            if pad.strokes.len() == 128 {
                pad.strokes.pop_front();
            }
            pad.strokes.push_back(Stroke {
                end: pad.dot,
                delta: std::mem::take(&mut pad.pending),
                time: t,
                strafe,
            });
        }
    }
    pub(super) fn keys(&mut self, c: &Console, g: &Game, t: f32) {
        let [sw, sh] = self.screen;
        let m = c.num("hud_keys_size");
        let unit = (2. * c.num("hud_scale"))
            .min(sw / (90. * m))
            .min(sh / (52. * m));
        let k = 16. * unit * m;
        let gap = 2. * unit * m;
        let bar = 4. * unit * m;
        let step = k + gap;
        let height = 2. * step + k;
        let mut y = c.num("hud_keys_y") * sh;
        let pad = (sh - y - height / m).max(0.);
        let mut x = c.num("hud_keys_x") * sw;
        if x == 0. {
            x = sw - pad - 3. * step - bar;
            y = sh - pad - height;
        }
        x = x.clamp(bar + gap, sw - 3. * step - bar);
        y = y.min(sh - height);
        // Only the idle wells are backgrounds; highlights remain visible at zero.
        let idle = [0., 0., 0., 0.39 * self.hud_bg_alpha];
        if c.on("hud_keys") {
            let left = x - bar - gap;
            self.pads[0] = [left, y, x + 3. * step + bar - left, height];
            let state = |key| if g.down(c, key) { DOWN } else { idle };
            let r = (k * 0.14).ceil();
            self.rect(x + step, y, k, k, r, state("+forward"));
            for (i, key) in ["+moveleft", "+back", "+moveright"].into_iter().enumerate() {
                self.rect(x + i as f32 * step, y + step, k, k, r, state(key));
            }
            for (a, key) in [(x - bar - gap, "+left"), (x + 3. * step, "+right")] {
                self.rect(
                    a,
                    y + step,
                    bar,
                    k,
                    bar * 0.5,
                    if g.down(c, key) { TURN } else { idle },
                );
            }
            let crouch = if !g.noclip && !g.down(c, "+duck") && g.player.ducked != 0 {
                FORCED
            } else {
                state("+duck")
            };
            self.rect(x, y + 2. * step, k, k, r, crouch);
            self.rect(
                x + step,
                y + 2. * step,
                step + k,
                k,
                r,
                if c.wheel || g.cmd.jump != 0 && (g.watching() || !c.captured()) {
                    DOWN
                } else {
                    state("+jump")
                },
            );
        }
        if !c.on("hud_mouse") {
            return;
        }
        let w = (1.6 * height).round();
        let h = height.round();
        let (mut px, mut py) = (sw * c.num("hud_mouse_x"), sh * c.num("hud_mouse_y"));
        if px < 0.
            || py < 0.
            || px < x + 3. * step + bar && px + w > x - bar - gap && py < y + height && py + h > y
        {
            px = x - bar - 2. * gap - w;
            if px < 0. {
                px = x + 3. * step + bar + gap;
            }
            py = y;
        }
        px = px.round().clamp(0., sw - w);
        py = py.round().clamp(0., sh - h);
        self.pads[1] = [px, py, w, h];
        let edge = [0.75, 0.75, 0.75, 0.5];
        self.rect(px + 1., py + 1., w - 2., h - 2., 0., idle);
        for j in [0., h - 1.] {
            self.rect(px, py + j, w, 1., 0., edge);
        }
        for j in [0., w - 1.] {
            self.rect(px + j, py + 1., 1., h - 2., 0., edge);
        }
        let life = c.num("hud_mouse_trail");
        let clip = [px + 1., py + 1., w - 2., h - 2.];
        for s in &self.pad.strokes {
            let col = alpha(
                if s.strafe { STRAFE } else { TURN },
                (1. - (t - s.time) / life).clamp(0., 1.),
            );
            trail(&mut self.verts, clip, s.end, s.delta, unit * m, col);
        }
        if self.pad.pending != [0.; 2] {
            trail(
                &mut self.verts,
                clip,
                self.pad.dot,
                self.pad.pending,
                unit * m,
                if g.down(c, "+moveright") {
                    STRAFE
                } else {
                    TURN
                },
            );
        }
        let r = (3. * unit * m).round().max(2.) * 0.5;
        for i in [-1., 0., 1.] {
            for j in [-1., 0., 1.] {
                let a = (self.pad.dot[0] + i) * w;
                let b = (self.pad.dot[1] + j) * h;
                let left = (a - r).max(1.);
                let top = (b - r).max(1.);
                let width = (a + r).min(w - 1.) - left;
                let height = (b + r).min(h - 1.) - top;
                if width > 0. && height > 0. {
                    self.rect(px + left, py + top, width, height, 0., [1., 1., 1., 0.95]);
                }
            }
        }
    }
}
// One narrow strip per sample, duplicated at a wrap. The fragment shader
// clips to the pad interior and softens the two long edges by a pixel.
fn trail(
    out: &mut Vec<Quad>,
    clip: [f32; 4],
    end: [f32; 2],
    delta: [f32; 2],
    width: f32,
    col: Colour,
) {
    if delta.iter().any(|v| v.abs() >= 1.) {
        return;
    }
    let [x, y, w, h] = clip;
    let (w, h) = (w + 2., h + 2.);
    let (dx, dy) = (delta[0] * w, delta[1] * h);
    let len = dx.hypot(dy);
    if len < 0.001 {
        return;
    }
    let copies = |i: usize| {
        let a = end[i] - delta[i];
        if a < 0. {
            0..=1
        } else if a >= 1. {
            -1..=0
        } else {
            0..=0
        }
    };
    for i in copies(0) {
        for j in copies(1) {
            let u = x - 1. + (end[0] + i as f32) * w;
            let v = y - 1. + (end[1] + j as f32) * h;
            let r = width * 0.5 + 0.5;
            let mut q = [0.; 16];
            q[..4].copy_from_slice(&[u, v, dx, dy]);
            q[4..8].copy_from_slice(&col);
            q[8..12].copy_from_slice(&clip);
            q[12..].copy_from_slice(&[3., r, len.recip(), 0.]);
            out.push(q);
        }
    }
}

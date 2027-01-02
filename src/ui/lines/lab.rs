// SPDX-License-Identifier: GPL-2.0-or-later
//! Project only visual samples, with the same clipping as demoline. All
//! geometry is advisory and visible through the map. Never draw over a warp.
use super::{Eye, Ui, V, View, add, with};
use wosnext::labfeed::{BOARD, Batch, CUT, JUMP, PREVIEW_PATHS, Phase};

const MINT: V = [0.24, 1., 0.64];
const SKY: V = [0.14, 0.83, 1.];
const SUN: V = [1., 0.74, 0.22];
const RUST: V = [1., 0.39, 0.24];
const DARK: V = [0.022, 0.042, 0.081];

fn lift(p: V) -> V {
    add(p, [0., 0., 34.])
}
fn ink(p: Phase) -> V {
    match p {
        Phase::Verified => MINT,
        Phase::Partial => SUN,
        _ => SKY,
    }
}
fn visible(eye: &Eye, p: V) -> Option<[f32; 2]> {
    let xy = eye.seen(p)?;
    (xy.into_iter()
        .zip(eye.mid)
        .all(|(x, m)| x >= 0. && x < m * 2.))
    .then_some(xy)
}
fn arrow(a: [f32; 2], b: [f32; 2], size: f32) -> [[f32; 2]; 3] {
    let [x, y] = b;
    let dx = x - a[0];
    let dy = y - a[1];
    let scale = size / dx.hypot(dy).max(0.1);
    let (u, v) = (scale * dx, scale * dy);
    [
        [x - u - v * 0.58, y - v + u * 0.58],
        b,
        [x - u + v * 0.58, y - v - u * 0.58],
    ]
}
impl Ui {
    fn lab_dot(&mut self, [x, y]: [f32; 2], r: f32, col: V) {
        self.rect(
            x - r - 2.,
            y - r - 2.,
            2. * r + 4.,
            2. * r + 4.,
            r + 2.,
            with(DARK, 0.92),
        );
        self.rect(x - r, y - r, 2. * r, 2. * r, r, with(col, 1.));
    }
    /// Call after the overlay clear in over_world, before it saves the vertices.
    /// `cursor` is a fractional command index, including the approach to zero.
    pub(crate) fn lab_paths(&mut self, view: &View, b: &Batch, cursor: f32) {
        let samples = &b.lead;
        if samples.is_empty() || !cursor.is_finite() {
            return;
        }
        let eye = Eye::new(view, self.screen);
        let px = self.line_scale();
        let cursor = cursor.clamp(0., (samples.len() - 1) as f32);
        let head = cursor as usize;
        let main = ink(b.phase);
        // Non-winning paths are tails only. Limit overdraw along shared trunks.
        for (group, col, alpha) in [(&b.pruned, RUST, 0.47), (&b.paths, SKY, 0.54)] {
            for path in group.iter().take(PREVIEW_PATHS) {
                let stride = path.len().div_ceil(8).max(1);
                for i in (1..path.len()).step_by(stride) {
                    let end = (i + stride - 1).min(path.len() - 1);
                    if let Some(seg) = eye.way(lift(path[i - 1]), lift(path[end])) {
                        let t = (end + 1) as f32 / path.len() as f32;
                        self.stroke(seg, 2.0 * px, with(col, alpha * (0.2 + 0.8 * t)));
                    }
                }
                if let Some(&end) = path.last()
                    && let Some([x, y]) = visible(&eye, lift(end))
                {
                    if col == RUST {
                        let r = 3.2 * px;
                        for d in [-r, r] {
                            self.stroke(
                                [[x - r, y - d], [x + r, y + d]],
                                2.1 * px,
                                with(col, 0.92),
                            );
                        }
                    } else {
                        self.rect(
                            x - 2.6 * px,
                            y - 2.6 * px,
                            5.2 * px,
                            5.2 * px,
                            2.6 * px,
                            with(col, 0.95),
                        );
                    }
                }
            }
        }
        let mut signs = vec![];
        let mut walk = 0.;
        let mut arrows = vec![];
        // Only simplify the overlay. The camera, rider, foot contacts and
        // export all use the original 1:1 command samples. Keep full detail
        // around the playhead and start a fresh strip on each teleport.
        let stride = samples
            .len()
            .div_ceil(if b.final_line() { 512 } else { 192 });
        let mut prev = 0;
        for (i, d) in samples.iter().enumerate() {
            if d.flags & CUT != 0 {
                prev = i;
                walk = 0.;
                continue;
            }
            let enter = d.flags & BOARD != 0 && (i == 0 || samples[i - 1].flags & BOARD == 0);
            let jump = d.flags & JUMP != 0;
            let mark = jump || i == b.zero || enter;
            if !mark && i - prev < stride && i.abs_diff(head) > 12 && i + 1 != samples.len() {
                continue;
            }
            let p = lift(d.pos);
            if mark && let Some(xy) = visible(&eye, p) {
                signs.push((
                    xy,
                    if jump {
                        "JUMP"
                    } else if i == b.zero {
                        "START"
                    } else {
                        ""
                    },
                ));
            }
            if i == 0 {
                continue;
            }
            let from = std::mem::replace(&mut prev, i);
            let Some(seg) = eye.way(lift(samples[from].pos), p) else {
                continue;
            };
            let col = if i <= b.zero { SUN } else { main };
            let active = head >= i && head - i < 12;
            let size = if active { 4. } else { 2.4 };
            let alpha = if active {
                1.
            } else if i > head {
                0.57
            } else {
                0.88
            };
            self.stroke(seg, (size + 2.4) * px, with(DARK, alpha * 0.74));
            self.stroke(seg, size * px, with(col, alpha));
            let [a, z] = seg;
            let distance = (z[0] - a[0]).hypot(z[1] - a[1]);
            walk += distance;
            if walk > 104. * px && distance > 0.5 && arrows.len() < 42 {
                arrows.push((arrow(a, z, 9. * px), col));
                walk = 0.;
            }
        }
        for ([a, m, z], col) in arrows {
            for seg in [[a, m], [m, z]] {
                self.stroke(seg, 5. * px, with(DARK, 0.8));
                self.stroke(seg, 2.5 * px, with(col, 1.));
            }
        }
        let mut label: Option<[f32; 2]> = None;
        for (xy, text) in signs {
            if text.is_empty() {
                self.lab_dot(xy, 4. * px, [1.; 3]);
                continue;
            }
            self.lab_dot(xy, 5. * px, SUN);
            let [x, y] = xy;
            let y = y - 16. * px;
            // From spawn, the jump and timer crossing can project onto the
            // same few pixels. Stack the labels, not the world-space dots.
            let y = match label {
                Some([a, b]) if (x - a).abs() < 80. * px && (y - b).abs() < 28. * px => {
                    b + if y >= b { 28. * px } else { -28. * px }
                }
                _ => y,
            };
            self.rect(
                x - 34. * px,
                y - 17. * px,
                68. * px,
                22. * px,
                5. * px,
                with(DARK, 0.94),
            );
            self.text(x, y, 14. * px, with(SUN, 1.), text, false, true);
            label = Some([x, y]);
        }
        // Don't interpolate between a completed leg and the next spawn.
        let mut p = samples[head].pos;
        if let Some(next) = samples.get(head + 1)
            && next.flags & CUT == 0
        {
            p = std::array::from_fn(|i| p[i] + (next.pos[i] - p[i]) * cursor.fract());
        }
        if samples[head].flags & CUT == 0
            && let Some(xy) = visible(&eye, lift(p))
        {
            self.lab_dot(xy, 7. * px, main);
            self.lab_dot(xy, 3. * px, [1.; 3]);
        }
    }
}

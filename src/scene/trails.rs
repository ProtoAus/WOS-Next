// SPDX-License-Identifier: GPL-2.0-or-later
//! Lines of practice saves: the way to the selected save, and the last try
//! flown from it. And the green line of a watched run. Depth-tested, in the
//! zone outlines' batch.
use super::{Frustum, Scene, V, Vertex, add, frustum::Bound, zones::Lines};
use crate::{
    console::Console,
    play::{
        Game,
        saves::{Line, joined},
    },
};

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

/// How far a drawn line may be from the true one, near and further away. Each
/// step needs far fewer segments than the one before.
const DETAIL: [f32; 5] = [0.2, 0.75, 3., 12., 48.];
/// And how many segments of the step before one may replace.
const JOIN: usize = 16;
/// Off by no more than this many pixels, of a line three wide.
const OFF: f32 = 1.;
/// Segments of one line in one picture: a tenth of a millisecond, and a third
/// of what the batch holds for everything in it.
const MOST: usize = 4000;

/// In ticks: a run longer than this comes by the same places again and again.
/// So much around the shown moment is bright, then it fades.
const LONG: u32 = 20_000;
const BRIGHT: f32 = 2000.;
const FADE: f32 = 4000.;
const FAINT: f32 = 0.3;

/// A stretch of a line, a second or two long.
struct Stretch {
    detail: [Vec<[V; 2]>; DETAIL.len()],
    bound: Bound,
    /// Of the whole line, at its end.
    ticks: u32,
}
impl Stretch {
    fn new(part: &Line) -> Self {
        let mut pairs = part.pairs();
        for p in pairs.iter_mut().flatten() {
            p[2] += LIFT;
        }
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for p in pairs.iter().flatten() {
            for i in 0..3 {
                (lo[i], hi[i]) = (lo[i].min(p[i]), hi[i].max(p[i]));
            }
        }
        if pairs.is_empty() {
            (lo, hi) = ([0.; 3], [0.; 3]);
        }
        let mut from = pairs;
        let detail = DETAIL.map(|loose| {
            from = joined(&from, loose, JOIN);
            from.clone()
        });
        Self {
            detail,
            bound: Bound::from_box(lo, hi),
            ticks: part.ticks,
        }
    }
    /// The coarsest that looks the same.
    fn seen(&self, camera: &Frustum) -> &[[V; 2]] {
        let fits = |&i: &usize| camera.size(&self.bound, DETAIL[i]) <= OFF;
        let i = (1..DETAIL.len()).rev().find(fits).unwrap_or(0);
        &self.detail[i]
    }
}
/// How bright a stretch of the watched run is.
fn light(line: &[Stretch], s: &Stretch, now: u32) -> f32 {
    if line.last().is_none_or(|s| s.ticks < LONG) {
        return 1.;
    }
    let far = s.ticks.abs_diff(now) as f32 - BRIGHT;
    1. - (1. - FAINT) * (far / FADE).clamp(0., 1.)
}
fn stretches(line: &Line) -> Vec<Stretch> {
    line.parts().iter().map(Stretch::new).collect()
}

/// What to draw, in pieces. `now`: the stretch being looked at. An hour of tries
/// at the same ramps can be more than fits: then the parts nearest to that one
/// in time are there, and all of them have their true shape.
fn chosen<'a>(
    line: &'a [Stretch],
    camera: &Frustum,
    now: usize,
) -> Vec<(&'a Stretch, &'a [[V; 2]])> {
    let now = now.min(line.len());
    let mut out = vec![];
    let mut left = MOST;
    for far in 0..now.max(line.len() - now) {
        for s in [now.checked_sub(far + 1), Some(now + far)] {
            let Some(s) = s.and_then(|i| line.get(i)) else {
                continue;
            };
            if camera.visible(&s.bound, 0.) {
                let seen = s.seen(camera);
                let n = seen.len().min(left);
                out.push((s, &seen[..n]));
                left -= n;
                if left == 0 {
                    return out;
                }
            }
        }
    }
    out
}

#[derive(Default)]
pub(super) struct Trails {
    key: Option<u64>,
    shown: bool,
    // The fainter one first, so the way there stays on top.
    lines: [Vec<Stretch>; 2],
    run: Vec<Stretch>,
    run_key: u64,
    run_shown: bool,
    /// Ticks since the clock of the watched run started.
    run_now: u32,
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
                .map_or_else(Vec::new, |s| stretches(&s.last_try)),
            stretches(g.saves.line()),
        ];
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
        if let Some(w) = &g.watch {
            t.run_now = (w.at - w.from).max(0.) as u32;
        }
        if let Some((key, line)) = &g.run_line {
            if t.run_key != *key || t.run.len() > line.parts.len() {
                t.run_key = *key;
                t.run.clear();
            }
            // It grows while the run is prepared.
            let new = &line.parts[t.run.len()..];
            t.run.extend(new.iter().map(Stretch::new));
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
            let now = t.run.partition_point(|s| s.ticks < t.run_now);
            let run = if t.run_shown { &t.run[..] } else { &[] };
            // The nearest in time last: over the others.
            let line = chosen(run, &camera, now).into_iter().rev();
            let line = line.flat_map(|(s, seen)| {
                let opacity = RUN.1 * light(run, s, t.run_now);
                seen.iter().map(move |&e| (e, opacity))
            });
            let body = t.body.iter().map(|&e| (e, 0.95));
            for (edge, opacity) in line.chain(body) {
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
            let line = chosen(line, &camera, line.len());
            for &edge in line.into_iter().flat_map(|(_, seen)| seen) {
                if !pen.emit(edge, vertex, &mut self.effects) {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        play::saves::Track,
        scene::{dot, scale},
    };

    fn camera(eye: V, yaw: f32) -> Frustum {
        let (s, c) = yaw.to_radians().sin_cos();
        Frustum::new(eye, [c, s, 0.], [s, -c, 0.], [0., 0., 1.], 1.09, 1.6, 1920.)
    }
    /// Down a map of ramps, over and over; each try ends back at the start.
    fn tries(n: u32) -> Vec<Stretch> {
        let mut line = Track::default();
        for i in 0..n * 6000 {
            let (lap, t) = (i / 6000, (i % 6000) as f32 * 0.015);
            let off = (lap % 13) as f32 * 9.;
            let x = t * 220. - 9000.;
            let pos = [x, 900. * (t * 1.7).sin() + off, 4000. - t * 60. + off];
            line.fly(pos, i > 0 && i % 6000 == 0);
        }
        line.end(None);
        line.parts.iter().map(Stretch::new).collect()
    }
    const VIEWS: [(V, f32); 4] = [
        ([-9100., 0., 4060.], 0.),
        ([0., 0., 1500.], 0.),
        ([0., 0., 1500.], 180.),
        ([-30_000., 0., 4000.], 0.),
    ];

    #[test]
    fn a_line_far_away_needs_less_and_looks_the_same() {
        let line = tries(1);
        assert!(line.iter().all(|s| s.detail.iter().all(|d| !d.is_empty())));
        let whole = line.iter().map(|s| s.detail[0].len()).sum::<usize>();
        for (eye, yaw) in VIEWS {
            let camera = camera(eye, yaw);
            let drawn = chosen(&line, &camera, 0);
            let n = drawn.iter().map(|d| d.1.len()).sum::<usize>();
            assert!(n < whole && n < MOST, "{n} of {whole}");
            for s in line.iter().filter(|s| camera.visible(&s.bound, 0.)) {
                // Never cut short, and nowhere more than a pixel or so off.
                let (seen, all) = (s.seen(&camera), &s.detail[0]);
                assert!(drawn.iter().any(|d| std::ptr::eq(d.1, seen)));
                assert_eq!(seen[0][0], all[0][0]);
                assert_eq!(seen.last().unwrap()[1], all.last().unwrap()[1]);
                for p in all.iter().flatten() {
                    let off = seen.iter().map(|e| {
                        let [v, w] = [e[1], *p].map(|q| add(q, scale(e[0], -1.)));
                        let t = (dot(v, w) / dot(v, v).max(1e-6)).clamp(0., 1.);
                        let d = add(w, scale(v, -t));
                        dot(d, d).sqrt()
                    });
                    let off = off.fold(f32::INFINITY, f32::min);
                    assert!(off < 0.25 || camera.size(&s.bound, off) < 1.5, "{off}");
                }
            }
        }
        let far = camera(VIEWS[3].0, 0.);
        let n = chosen(&line, &far, 0)
            .iter()
            .map(|d| d.1.len())
            .sum::<usize>();
        assert!(n * 3 < whole, "{n} of {whole}");
    }

    #[test]
    fn a_long_run_is_bright_where_it_is_shown() {
        let (short, long) = (tries(3), tries(4));
        assert!(short.iter().all(|s| light(&short, s, 0) == 1.));
        let bright = |now: u32, at: usize| light(&long, &long[at], now);
        assert_eq!([bright(0, 0), bright(24_000, long.len() - 1)], [1., 1.]);
        assert!((bright(0, long.len() - 1) - FAINT).abs() < 1e-6);
        let middle = long.iter().find(|s| s.ticks > 4000).unwrap();
        assert!((0.5..0.8).contains(&light(&long, middle, 0)));
    }

    #[test]
    fn hours_of_tries_cost_no_more_and_keep_what_is_near_in_time() {
        let line = tries(120);
        for (eye, yaw) in VIEWS {
            let camera = camera(eye, yaw);
            for now in [0, line.len() / 3, line.len()] {
                let drawn = chosen(&line, &camera, now);
                let n = drawn.iter().map(|d| d.1.len()).sum::<usize>();
                assert_eq!(n, MOST);
                let seen = line.iter().enumerate();
                let seen = seen.filter(|(_, s)| camera.visible(&s.bound, 0.));
                let mut seen = seen.collect::<Vec<_>>();
                seen.sort_by_key(|(i, _)| {
                    let i = *i as isize - now as isize;
                    if i < 0 { -2 * i - 2 } else { 2 * i + 1 }
                });
                for ((_, s), d) in seen.iter().zip(&drawn[..drawn.len() - 1]) {
                    assert!(std::ptr::eq(*s, d.0) && std::ptr::eq(s.seen(&camera), d.1));
                }
            }
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! `hitboxes`: what the match measures with, drawn over what you see.
//! Every size comes from the rules themselves (rooms/src/arena/sim).
use super::{crew::Sweep, *};
use surf_rooms::arena::sim::{self, BALL, NEAR};

/// `Stage::boxes`, as in console.rs.
const HITS: u8 = 1;
const HURT: u8 = 2;
const COLLISION: u8 = 4;
const PICK: u8 = 8;
/// A swing and how far it reaches, a hit ball, the bomb.
const RED: u32 = 0xff3b2e;
/// The reach of a bat at rest.
const CALM: u32 = 0xa8605a;
/// Riders; a ball and the bomb for a bat.
const GREEN: u32 = 0x46f07c;
/// What walls stop.
const PALE: u32 = 0xdfe6f5;
/// What you have to touch with your own box to have it.
const YELLOW: u32 = 0xffc83a;
/// Where a bat met somebody.
const SPOT: u32 = 0xff5cf0;
/// A swing stays to be looked at, ms.
const STAYS: u32 = 1400;
/// ms into a swing that it can hit in.
const LIVE: std::ops::RangeInclusive<u32> = 100..=250;

impl Art<'_> {
    /// As thin far away as close by.
    fn edge(&mut self, a: V, b: V, color: u32) {
        let d = sub(scale(add(a, b), 0.5), self.camera.eye);
        let thick = (dot(d, d).sqrt() * 0.0016 * self.camera.tan).clamp(0.06, 3.);
        self.glow(a, b, thick, color)
    }
    fn cage(&mut self, lo: V, hi: V, color: u32) {
        let at = |i: usize| std::array::from_fn(|n| if i >> n & 1 == 0 { lo[n] } else { hi[n] });
        for i in 0..8 {
            for n in (0..3).filter(|n| i >> n & 1 == 0) {
                self.edge(at(i), at(i | 1 << n), color);
            }
        }
    }
    fn around(&mut self, p: V, r: f32, color: u32) {
        self.cage(add(p, [-r; 3]), add(p, [r; 3]), color)
    }
    /// A level arc; all the way round, or to both sides of `yaw` with its
    /// two straight edges.
    fn arc(&mut self, p: V, r: f32, half: f32, yaw: f32, color: u32) {
        let n = if half >= 180. { 32 } else { 12 };
        let at = |i: i32| {
            let turn = (yaw + half * (2. * i as f32 / n as f32 - 1.)).to_radians();
            add(p, [r * turn.cos(), r * turn.sin(), 0.])
        };
        for i in 0..n {
            self.edge(at(i), at(i + 1), color);
        }
        if half < 180. {
            self.edge(p, at(0), color);
            self.edge(p, at(n), color);
        }
    }
    /// `grow`: two boxes of one size are seen side by side.
    fn body_box(&mut self, feet: V, tall: f32, grow: f32, color: u32) {
        let w = 16. + grow;
        let (lo, hi) = ([-w, -w, -grow], [w, w, tall + grow]);
        self.cage(add(feet, lo), add(feet, hi), color)
    }

    pub(super) fn boxes(&mut self, stage: &Stage) {
        let s = &stage.snapshot;
        let now = s.now_ms;
        let on = |kind: u8| stage.boxes & kind != 0;
        self.local = false;
        self.girth = 1.;
        self.alpha = 1.;
        // Your own, when you are not looking out of it.
        let inside = match stage.own {
            Some(own) if own.id == stage.me => 0,
            _ => stage.me,
        };
        for r in &s.riders {
            let tall = sim::height(*r);
            if !r.alive {
                let body = stage.bodies.iter().find(|b| b.id == r.id && b.fade > 0.);
                if let Some(b) = body.filter(|b| (0. ..1.5).contains(&b.struck)) {
                    if on(HURT) {
                        self.body_box(b.feet, tall, 0.7, flare::lit(GREEN, 0.5));
                    }
                    if on(HITS) {
                        self.around(add(b.feet, r.blow.spot), 2., SPOT);
                    }
                }
                continue;
            }
            if r.id != inside {
                if on(COLLISION) {
                    self.body_box(r.pos, tall, 0., PALE);
                }
                if on(HURT) {
                    self.body_box(r.pos, tall, 0.7, GREEN);
                }
            }
            let since = age(now, r.swing_ms);
            let live = LIVE.contains(&since);
            if !on(HITS) {
                continue;
            }
            if live {
                let line = sim::shaft(*r, r.weapon, r.swing_side, since.clamp(110, 250));
                let sweeps = &mut self.crew.sweeps;
                if sweeps.len() < 240 && sweeps.iter().all(|w| (w.id, w.at) != (r.id, now)) {
                    sweeps.push(Sweep {
                        at: now,
                        id: r.id,
                        line,
                    });
                }
            }
            if live || r.id == stage.me {
                let color = if live { RED } else { CALM };
                let low = along(sim::chest(*r), Z, -12.);
                self.arc(low, sim::reach(r.weapon) + 8., 60., r.yaw, color);
                if s.mode == Mode::Bomb {
                    self.arc(low, 115., 180., 0., color);
                }
            }
        }
        let sweeps = &mut self.crew.sweeps;
        sweeps.retain(|w| on(HITS) && w.at <= now && now - w.at < STAYS);
        for i in 0..self.crew.sweeps.len() {
            let w = self.crew.sweeps[i];
            let old = (now - w.at) as f32 / STAYS as f32;
            let color = flare::lit(RED, 1. - 0.7 * old);
            self.edge(w.line[0], w.line[1], color);
        }
        for o in &s.objects {
            let Some(d) = self.camera.distance(o.pos, 100.) else {
                continue;
            };
            // The one you throw up starts in your chest.
            if o.state == Flight::Toss && inside != 0 && o.owner == inside {
                continue;
            }
            let bomb = o.kind == Kind::Bomb;
            let round = matches!(o.kind, Kind::Ball | Kind::Fire);
            let lies = o.state == Flight::Rest && !bomb;
            // There are many of these: only what you could walk up to.
            if lies && d > 900. {
                continue;
            }
            if lies && on(PICK) {
                let [lo, hi] = sim::pickup(o.kind);
                self.cage(add(o.pos, lo), add(o.pos, hi), YELLOW);
            }
            let half = if bomb { 7. } else { BALL };
            if (round || bomb) && on(COLLISION) {
                self.around(o.pos, half, PALE);
            }
            if round && on(HURT) && d < 500. {
                self.around(o.pos, NEAR, GREEN);
            }
            if (round && o.hot || bomb && o.state == Flight::Flying) && on(HITS) {
                self.around(o.pos, half + 0.7, RED);
            }
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! The viewer's bar: what is shown, the buttons and the timeline.
use super::{
    CARD, DIM, GOLD, ICE, INK, Ui, WELL, alpha,
    window::{HOVER, SMALL},
};
use crate::{
    console::{
        Console,
        board::{date, leg_name},
        watch::Hit,
    },
    course::Kind,
    play::{Game, saves::clock},
};

pub(super) const GREEN: super::Colour = [0.36, 0.94, 0.5, 1.];
const TEXT: f32 = 16.;

/// "0.5x", "2x".
fn speed(v: f32) -> String {
    format!("{v}x")
}

impl Ui {
    pub(super) fn watch(&mut self, c: &Console, g: &Game) {
        let Some(w) = &g.watch else { return };
        let l = c.watch_layout();
        let [x, y, width, h] = l.panel;
        self.rect(x, y, width, h, CARD, alpha(WELL, 0.94));
        let base = l.close[1] + 20.;
        let mut left = x + 14.;
        let room = l.slower[0] - 12. - left;
        let [on, _] = date(w.time.at);
        let kind = match w.time.kind {
            Kind::Clean => String::new(),
            _ => format!("   {} parts", w.time.segments),
        };
        let rest = format!("{}{kind}   {on}", leg_name(w.time.leg));
        let time = clock(w.time.seconds);
        // The time and the stage always show; a long name makes room, then the
        // date.
        let must = self.width(TEXT, &time) + 14.;
        let all = must + self.width(SMALL, &rest) + 14.;
        let name = self.width(TEXT, &w.player);
        let name = name.min((room - all).max((room - must) * 0.45));
        self.clipped([left, base], TEXT, INK, &w.player, name + 0.5);
        left += name + 14.;
        self.label(left, base, TEXT, GREEN, &time);
        left += must;
        let room = (l.slower[0] - 12. - left).max(0.);
        self.clipped([left, base], SMALL, DIM, &rest, room);
        let close = if c.watch.hover == Hit::Close {
            [0.75, 0.24, 0.31, 1.]
        } else {
            HOVER
        };
        self.button(l.close, "X", close, INK);
        let bg = |hit| if c.watch.hover == hit { ICE } else { HOVER };
        let fg = |hit| if c.watch.hover == hit { WELL } else { INK };
        if let Some(done) = w.loading() {
            let [a, b, w, h] = l.line;
            self.rect(a, b, w, h, 4., HOVER);
            self.rect(a, b, w * done, h, 4., GREEN);
            let text = format!("Preparing {:.0}%", done * 100.);
            self.align_right(x + width - 14., b + 11., SMALL, DIM, &text);
            return;
        }
        for (r, hit, text) in [
            (l.slower, Hit::Slower, "-"),
            (l.faster, Hit::Faster, "+"),
            (
                l.camera,
                Hit::Camera,
                if w.camera.is_some() {
                    "First person"
                } else {
                    "Free camera"
                },
            ),
        ] {
            self.button(r, text, bg(hit), fg(hit));
        }
        let [a, _, b, _] = l.speed;
        self.text(a + b * 0.5, base, SMALL, INK, &speed(w.speed), false, true);
        // Play and pause as shapes: the font has no such signs.
        let [a, b, bw, bh] = l.play;
        self.rect(a, b, bw, bh, 6., bg(Hit::Play));
        let (mx, my) = (a + bw * 0.5, b + bh * 0.5);
        if w.playing {
            for dx in [-5., 2.] {
                self.rect(mx + dx, my - 6., 3., 12., 0., fg(Hit::Play));
            }
        } else {
            for i in 0..11 {
                let half = 6. * (1. - i as f32 / 11.);
                self.rect(
                    mx - 4. + i as f32,
                    my - half,
                    1.,
                    half * 2.,
                    0.,
                    fg(Hit::Play),
                );
            }
        }
        let [lx, ly, lw, lh] = l.line;
        let mid = ly + lh * 0.5;
        let at = |t: f64| lx + lw * w.along(t);
        let now = at(w.at);
        self.rect(lx, mid - 3., lw, 6., 3., HOVER);
        // What of the run is prepared, as long as it is not all of it.
        for [from, to] in w.prepared() {
            let (from, to) = (at(from), at(to));
            if to - from < lw {
                self.rect(from, mid - 3., to - from, 6., 3., alpha(INK, 0.3));
            }
        }
        self.rect(lx, mid - 3., now - lx, 6., 3., GREEN);
        // The start of the clock, then each stage; the loads in gold.
        for &from in std::iter::once(&w.from).chain(w.stages.iter().map(|(_, t)| t)) {
            self.rect(at(from).round(), mid - 6., 2., 12., 0., alpha(INK, 0.75));
        }
        for &cut in &w.cuts {
            self.rect(at(cut).round(), mid - 6., 2., 12., 0., GOLD);
        }
        self.rect(now - 6., mid - 6., 12., 12., 6., INK);
        let [time, all] = w.clock();
        let text = format!("{} / {}", clock(time), clock(all));
        self.align_right(x + width - 14., mid + 5., SMALL, INK, &text);
        let hint = y + h - 11.;
        if let Some(p) = c.watch.pointed {
            let t = w.begin + (w.end - w.begin) * f64::from(p);
            let seconds = (t - w.from) * crate::telemetry::STEP.as_secs_f64();
            let mut text = clock(seconds.clamp(0., w.time.seconds));
            let stage = w.stages.iter().rev().find(|(_, from)| *from <= t);
            if let Some((stage, _)) = stage {
                text.push_str(&format!("   Stage {stage}"));
            }
            self.label(lx, hint, SMALL, INK, &text);
        } else {
            const DRAWN: [&str; 1] =
                ["Drawn from its path: the movement has changed since this run"];
            const KEYS: [&str; 6] = [
                "Space play/pause",
                "Esc close",
                "Left/Right 5 s",
                "Up/Down speed",
                "Right mouse look around",
                "< > one tick",
            ];
            let (parts, colour) = if w.drawn {
                (&DRAWN[..], GOLD)
            } else {
                (&KEYS[..], DIM)
            };
            let mut left = lx;
            for part in parts {
                let end = left + self.width(13., part);
                if end > x + width - 14. {
                    break;
                }
                self.label(left, hint, 13., colour, part);
                left = end + 16.;
            }
        }
    }
}

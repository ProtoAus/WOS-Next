// SPDX-License-Identifier: GPL-2.0-or-later
//! The viewer's bar: what is shown, the buttons and the timeline.
mod tas;
use super::{
    CARD, DIM, GOLD, ICE, INK, Ui, WELL, alpha,
    bindings::legend,
    window::{HOVER, SMALL},
};
use crate::{
    console::{
        Console,
        board::{date, leg_name},
        watch::{Hit, Layout},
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
        // Hide the transport under menus or during uninterrupted guide playback.
        if c.windowed() || c.watch.hidden || (g.watch.is_none() && !c.watch.tas) {
            return;
        }
        let l = c.watch_layout();
        let [x, y, width, h] = l.panel;
        // What was saved, or why not.
        if !c.watch.tas
            && let Some((text, bad)) = g.saves.note()
        {
            let w = self.width(SMALL, text) + 28.;
            let left = (x + (width - w) * 0.5).round();
            self.rect(left, y - 40., w, 30., CARD, alpha(WELL, 0.94));
            let colour = if bad { super::panels::RED } else { INK };
            self.label(left + 14., y - 20., SMALL, colour, text);
        }
        self.rect(x, y, width, h, CARD, alpha(WELL, 0.94));
        let close = if c.watch.hover == Hit::Close {
            [0.75, 0.24, 0.31, 1.]
        } else {
            HOVER
        };
        self.button(l.close, "X", close, INK);
        let Some(w) = &g.watch else {
            return self.tas_viewer(c, g, &l);
        };
        let base = l.close[1] + 20.;
        let mut left = x + 14.;
        if !w.own() {
            self.player_icon([left, base - 17., 22., 22.], &w.player, None, 1.);
            left += 29.;
        }
        let room = l.slower[0] - 12. - left;
        let kind = match w.time.kind {
            Kind::Clean => String::new(),
            Kind::Practice => "   practice".into(),
            _ => format!("   {} parts", w.time.segments),
        };
        let on = match &w.tries[..] {
            [] => date(w.time.at)[0].clone(),
            [t, ..] if t.now => "this try".into(),
            _ => "the try before".into(),
        };
        let rest = format!("{}{kind}   {on}", leg_name(w.time.leg));
        let player = if w.own() { "Rewind" } else { &w.player };
        let time = clock(w.time.seconds);
        // The time and the stage always show; a long name makes room, then the
        // date.
        let must = self.width(TEXT, &time) + 14.;
        let all = must + self.width(SMALL, &rest) + 14.;
        let name = self.width(TEXT, player);
        let name = name.min((room - all).max((room - must) * 0.45));
        self.clipped([left, base], TEXT, INK, player, name + 0.5);
        left += name + 14.;
        self.label(left, base, TEXT, GREEN, &time);
        left += must;
        let room = (l.slower[0] - 12. - left).max(0.);
        self.clipped([left, base], SMALL, DIM, &rest, room);
        if let Some(done) = w.loading() {
            let [a, b, w, h] = l.line;
            self.rect(a, b, w, h, 4., HOVER);
            self.rect(a, b, w * done, h, 4., GREEN);
            let text = format!("Preparing {:.0}%", done * 100.);
            self.align_right(x + width - 14., b + 11., SMALL, DIM, &text);
            return;
        }
        self.transport(
            c,
            &l,
            w.playing,
            w.speed,
            if w.camera.is_some() {
                "First person"
            } else {
                "Free camera"
            },
        );
        self.demo_timeline(c, &l, w);
    }
    fn transport(&mut self, c: &Console, l: &Layout, playing: bool, rate: f32, camera: &str) {
        let bg = |hit| if c.watch.hover == hit { ICE } else { HOVER };
        let fg = |hit| if c.watch.hover == hit { WELL } else { INK };
        let base = l.close[1] + 20.;
        for (r, hit, text) in [
            (l.slower, Hit::Slower, "-"),
            (l.faster, Hit::Faster, "+"),
            (l.camera, Hit::Camera, camera),
        ] {
            self.button(r, text, bg(hit), fg(hit));
        }
        let [a, _, b, _] = l.speed;
        self.text(a + b * 0.5, base, SMALL, INK, &speed(rate), false, true);
        // Play and pause as shapes: the font has no such signs.
        let [a, b, bw, bh] = l.play;
        self.rect(a, b, bw, bh, 6., bg(Hit::Play));
        let (mx, my) = (a + bw * 0.5, b + bh * 0.5);
        if playing {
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
        self.rect(lx, ly + lh * 0.5 - 3., lw, 6., 3., HOVER);
    }
    fn viewer_cursor(&mut self, l: &Layout, now: f32, [time, all]: [f64; 2]) {
        let [x, _, width, _] = l.panel;
        let mid = l.line[1] + 0.5 * l.line[3];
        self.rect(now - 6., mid - 6., 12., 12., 6., INK);
        let text = format!("{} / {}", clock(time), clock(all));
        self.align_right(x + width - 14., mid + 5., SMALL, INK, &text);
    }
    fn demo_timeline(&mut self, c: &Console, l: &Layout, w: &crate::play::watch::Watch) {
        let [_, y, _, h] = l.panel;
        let [lx, ly, lw, lh] = l.line;
        let mid = ly + lh * 0.5;
        let at = |t: f64| lx + lw * w.along(t);
        let now = at(w.at);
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
        self.viewer_cursor(l, now, w.clock());
        let bg = |hit| if c.watch.hover == hit { ICE } else { HOVER };
        let fg = |hit| if c.watch.hover == hit { WELL } else { INK };
        for (r, hit, text) in [
            (l.go, Hit::Go, "Play from here"),
            (l.save, Hit::Save, "Save here"),
        ] {
            self.button(r, text, bg(hit), fg(hit));
        }
        let hint = y + h - 13.;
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
            let key = |command: &str| {
                let bound = c.binds.iter().find(|(_, does)| *does == command);
                bound.map_or("?".into(), |(key, _)| legend(key))
            };
            let strafe = format!("{}/{}", key("+moveleft"), key("+moveright"));
            let keys = if w.own() {
                let other = match w.tries.len() {
                    1 => String::new(),
                    _ => format!("{} other try", key("rewind")),
                };
                [
                    format!("{strafe} back/forth"),
                    "Enter play from here".into(),
                    "Esc back".into(),
                    other,
                    "Space play".into(),
                    "Wheel fine".into(),
                ]
            } else {
                [
                    "Space play/pause".into(),
                    format!("{strafe} back/forth"),
                    "Enter play from here".into(),
                    "Up/Down speed".into(),
                    "Right mouse look around".into(),
                    "< > one tick".into(),
                ]
            };
            let (parts, colour) = if w.drawn {
                (&DRAWN.map(String::from)[..], GOLD)
            } else {
                (&keys[..], DIM)
            };
            let mut left = lx;
            for part in parts.iter().filter(|p| !p.is_empty()) {
                let end = left + self.width(13., part);
                if end > l.save[0] - 12. {
                    break;
                }
                self.label(left, hint, 13., colour, part);
                left = end + 16.;
            }
        }
    }
}

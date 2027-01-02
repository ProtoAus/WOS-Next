// SPDX-License-Identifier: GPL-2.0-or-later
//! Tournament overlay. Only phase deadlines tick locally; scores, attempts and
//! milestone positions are observations from the room, never frame estimates.
use super::{
    CARD, Colour, DIM, GOLD, HUD_MARGIN, ICE, INK, PANEL, Ui, WELL, alpha, browser::medal_ink,
    marks::Mark, window::MINT,
};
use crate::console::{
    browser::{
        Browser,
        tournament::ranks::{change, ordinal},
    },
    picker::Rect,
};
use std::time::Duration;
use surf_rooms::cup::{Match, Phase, Presence, Rider, Snapshot, ladder::medal};

const GREEN: Colour = [0.47, 1., 0.62, 1.];
// Below the stock timer, stage and split cards.
const TOP: f32 = 158.;
const STALE: Duration = Duration::from_secs(2);

fn active(r: &Rider) -> bool {
    r.racing()
}

fn time(us: u64) -> String {
    let ms = us.saturating_add(500) / 1000;
    format!("{}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}

fn remaining(ms: u32, since: Duration) -> u32 {
    Duration::from_millis(ms.into())
        .saturating_sub(since)
        .as_nanos()
        .div_ceil(1_000_000_000) as u32
}

fn state(r: &Rider, phase: Phase) -> (&'static str, Colour) {
    if r.out {
        return ("Out", GOLD);
    }
    if !r.seated {
        return ("Watching", DIM);
    }
    match r.presence {
        Presence::Here => {}
        Presence::Away => return ("Returning", GOLD),
        Presence::Left => return ("Left", DIM),
    }
    match phase {
        Phase::Loading if r.loaded => ("Loaded", MINT),
        Phase::Loading => ("Loading", DIM),
        Phase::Warmup if !r.ready => ("Warmup", ICE),
        Phase::Warmup => ("Ready", MINT),
        Phase::Countdown => ("Set", ICE),
        Phase::LastRun if r.chasing => ("Last run", GOLD),
        Phase::LastRun => ("Locked", DIM),
        Phase::Results => ("Through", MINT),
        Phase::Winner => ("Winner", GOLD),
        _ => ("Racing", ICE),
    }
}

// Keep the dot at the actual milestone. Pack portraits away from each other
// without altering their order, even if all eight are at the same checkpoint.
fn rail(pins: &[&Rider], width: f32) -> Vec<(usize, f32, f32)> {
    let cell = (width / pins.len().max(1) as f32).min(76.);
    let mut placed = pins
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let x =
                cell * 0.5 + (width - cell) * f32::from(r.progress.unwrap_or(0).min(1000)) / 1000.;
            (i, x, x)
        })
        .collect::<Vec<_>>();
    placed.sort_by_key(|&(i, _, _)| (pins[i].progress.unwrap_or(0), i));
    let mut lo = cell * 0.5;
    for (_, _, center) in &mut placed {
        *center = center.max(lo);
        lo = *center + cell;
    }
    let mut hi = width - cell * 0.5;
    for (_, _, center) in placed.iter_mut().rev() {
        *center = center.min(hi);
        hi = *center - cell;
    }
    placed
}

impl Ui {
    pub fn cup_hud(
        &mut self,
        b: &Browser,
        snapshot: &Snapshot,
        since: Duration,
        spec: &str,
        t: f32,
    ) {
        let [w, h] = self.screen;
        if !spec.is_empty() {
            self.cup_line(h - 52., 16., ICE, spec);
        }
        let Some(m) = &snapshot.room else { return };
        if matches!(m.phase, Phase::Lobby | Phase::Veto | Phase::Locked) {
            return;
        }
        let left = remaining(m.remaining_ms, since);
        let me = snapshot.me;
        let racers: Vec<_> = m.riders.iter().filter(|r| active(r)).collect();
        self.cup_roster(b, m, me);
        let clock = match m.phase {
            Phase::Loading => "LOADING",
            Phase::Warmup => "WARMUP",
            Phase::Countdown => "START IN",
            Phase::Race => "ROUND LEFT",
            Phase::LastRun => "LAST RUN",
            Phase::Results => "RESULTS",
            Phase::Winner => "FINAL",
            _ => return,
        };
        let colour = if left <= 10 || m.phase == Phase::LastRun {
            GOLD
        } else {
            ICE
        };
        let right = w - HUD_MARGIN - 65.;
        self.card(right - 65., HUD_MARGIN, 130., 74.);
        self.title([right, 38.], 15., colour, clock, true);
        if m.phase == Phase::Winner {
            self.mark(Mark::Cup, [right, 64.], 38., GOLD);
        } else {
            let readout = if m.phase == Phase::LastRun {
                format!("{} LEFT", racers.iter().filter(|r| r.chasing).count())
            } else {
                format!("{}:{:02}", left / 60, left % 60)
            };
            // The display atlas only includes punctuation and letters at 16/32/48 px.
            self.text(right, 81., 48., INK, &readout, true, true);
        }

        match m.phase {
            Phase::Warmup => {
                let count = racers.iter().filter(|r| r.ready).count();
                let ready = format!("{count}/{} ready", racers.len());
                if let Some(rect) = self.cup_ready_rect(snapshot) {
                    self.cup_ready(rect, &ready, t);
                } else {
                    let status = if m.rider(me).is_some_and(active) {
                        "Ready"
                    } else {
                        "Warmup"
                    };
                    self.cup_line(TOP, 20., MINT, &format!("{status}  /  {ready}"));
                }
            }
            Phase::Countdown => {
                let (x, width) = self.cup_space(116.);
                let cx = x + width * 0.5;
                self.card(x, TOP, width, 76.);
                if left == 0 {
                    self.text(cx, TOP + 55., 48., GOLD, "SET", true, true);
                } else {
                    self.text(cx, TOP + 62., 68., GOLD, &left.to_string(), true, true);
                }
            }
            Phase::Race | Phase::LastRun => {
                let last = m.phase == Phase::LastRun;
                let mut pins = racers;
                if last {
                    pins.retain(|r| r.chasing);
                }
                let bottom = self.cup_runs(b, &pins, me, since);
                if last {
                    let message = match pins.iter().find(|r| r.id == me) {
                        Some(r) if r.target != 0 && since < STALE => format!(
                            "LAST RUN - KEEP GOING   /   Target {}   /   {} left",
                            time(r.target),
                            time(r.target.saturating_sub(r.elapsed))
                        ),
                        Some(r) if r.target != 0 => {
                            format!("LAST RUN - KEEP GOING   /   Target {}", time(r.target))
                        }
                        Some(_) => "LAST RUN - KEEP GOING   /   Set a time".into(),
                        None => "Waiting for last runs".into(),
                    };
                    self.cup_line(bottom + 8., 16., GOLD, &message);
                } else if left > 0 && left == u32::from(m.seconds) {
                    self.cup_line(bottom + 8., 23., MINT, "GO");
                }
            }
            Phase::Results | Phase::Winner => {
                let headline = if m.phase == Phase::Winner {
                    match racers.as_slice() {
                        [r] => format!("Champion  /  {}", b.cup_name(r)),
                        [] => "Final standings".into(),
                        _ => "Shared champions".into(),
                    }
                } else if let Some(r) = racers.iter().filter(|r| r.best != 0).min_by_key(|r| r.best)
                {
                    if racers.iter().filter(|p| p.best == r.best).count() > 1 {
                        format!("Tied round best  /  {}", time(r.best))
                    } else {
                        format!("Round best  /  {}  /  {}", b.cup_name(r), time(r.best))
                    }
                } else {
                    "Round results".into()
                };
                self.cup_line(TOP, 22., GOLD, &headline);
                if m.phase == Phase::Results {
                    let next = m
                        .schedule
                        .get(usize::from(m.round) + 1)
                        .and_then(|&i| m.pool.get(usize::from(i)))
                        .filter(|_| racers.len() > 1);
                    let line = match next {
                        Some(map) => format!("Next in {left}s  /  {}", map.id),
                        None => format!("Final standings in {left}s"),
                    };
                    self.cup_line(TOP + 46., 17., MINT, &line);
                }
            }
            _ => {}
        }
        if !snapshot.error.is_empty() {
            self.cup_line(h - 94., 15., GOLD, &snapshot.error);
        } else if !m.note.is_empty() {
            self.cup_line(h - 94., 15., INK, &m.note);
        }
    }

    fn cup_roster_width(&self) -> f32 {
        (self.screen[0] * 0.29).clamp(236., 308.)
    }

    // Keep prompts and portraits clear of the roster even in a small window.
    fn cup_space(&self, wanted: f32) -> (f32, f32) {
        let w = self.screen[0];
        let start = HUD_MARGIN + self.cup_roster_width() + 10.;
        let width = (w - start - HUD_MARGIN).max(1.).min(wanted);
        (start.max((w - width) * 0.5), width)
    }

    fn cup_roster(&mut self, b: &Browser, m: &Match, me: u32) {
        let results = matches!(m.phase, Phase::Results | Phase::Winner);
        let mut rows: Vec<_> = m.riders.iter().filter(|r| r.seated || r.out).collect();
        if results {
            rows.sort_by_key(|r| (r.best == 0, r.best));
        }
        // At the very end the places matter, not the times of the last map.
        let place = |r: &Rider| {
            b.cup_racer(r.id)
                .filter(|p| m.phase == Phase::Winner && p.place > 0)
        };
        let over = rows.iter().any(|r| place(r).is_some());
        if over {
            rows.sort_by_key(|r| place(r).map_or(u8::MAX, |p| p.place));
        }
        let field = rows.len();
        let viewers = m.riders.len() - rows.len();
        rows.extend(m.riders.iter().filter(|r| !r.seated && !r.out).take(2));
        let extra = viewers.saturating_sub(2);
        let x = HUD_MARGIN;
        let w = self.cup_roster_width();
        let y = if self.screen[0] < 850. {
            self.next_panel_y.max(TOP)
        } else {
            self.next_panel_y
        };
        let row = (self.screen[1] * 0.03).clamp(21., 30.);
        let px = if w < 275. { 12. } else { 14. };
        let height = 38. + (rows.len() + usize::from(extra > 0)) as f32 * row;
        self.card(x, y, w, height);
        self.mark(Mark::Cup, [x + 18., y + 17.], 19., GOLD);
        let header = if results { "RESULTS" } else { "ROUND" };
        self.title(
            [x + 35., y + 22.],
            15.,
            GOLD,
            &format!("{header} {}", u16::from(m.round) + 1),
            false,
        );
        let right = x + w - 10.;
        let column = if over { "RATING" } else { "BEST" };
        self.align_right(right, y + 22., 13., DIM, column);
        let status_x = right - self.width(px, "00:00.000") - self.width(px, "Watching") - 10.;
        let mut top = y + 32.;
        for r in rows {
            let cy = top + row * 0.5;
            let base = cy + px * 0.35;
            let local = r.id == me;
            if local {
                self.rect(x + 4., top, w - 8., row, 5., alpha(ICE, 0.15));
            }
            let d = row - 5.;
            self.portrait(
                b,
                [x + 9., cy - d * 0.5, d, d],
                &r.name,
                b.room_avatar(&r.name),
            );
            let name = if local { "You" } else { b.cup_name(r) };
            let start = x + d + 15.;
            self.clipped(
                [start, base],
                px,
                if local { ICE } else { INK },
                name,
                status_x - start - 5.,
            );
            if let Some(p) = place(r) {
                let won = medal(p.place, field);
                let ink = won.map_or(DIM, medal_ink);
                self.label(status_x, base, px, ink, ordinal(p.place));
                if won.is_some() {
                    self.mark(Mark::Medal, [status_x + px * 2.9, cy], px + 4., ink);
                }
                let colour = match p.change {
                    Some(1..) => MINT,
                    None | Some(0) => DIM,
                    Some(_) => GOLD,
                };
                self.align_right(right, base, px, colour, &change(p));
                top += row;
                continue;
            }
            let (status, colour) = state(r, m.phase);
            self.label(status_x, base, px, colour, status);
            if r.seated || r.out {
                if r.best == 0 {
                    self.align_right(right, base, px, DIM, if results { "DNF" } else { "-" });
                } else {
                    self.align_right(right, base, px, INK, &time(r.best));
                }
            }
            top += row;
        }
        if extra > 0 {
            self.label(
                x + 12.,
                top + row * 0.7,
                px,
                DIM,
                &format!("+{extra} watching"),
            );
        }
    }

    // Use one common course rail whenever any racer has genuine milestones.
    // An ungated linear course shows clocks only, never a fabricated distance.
    fn cup_runs(&mut self, b: &Browser, pins: &[&Rider], me: u32, since: Duration) -> f32 {
        if pins.is_empty() {
            return TOP;
        }
        let course = since < STALE && pins.iter().any(|p| p.attempt != 0 && p.progress.is_some());
        let (left, w) = self.cup_space(if course {
            740.
        } else {
            pins.len() as f32 * 90.
        });
        let cell = (w / pins.len() as f32).min(76.);
        self.card(left, TOP, w, 86.);
        let positions = if course {
            let start = left + cell * 0.5;
            self.rect(start, TOP + 75., w - cell, 3., 1., alpha(ICE, 0.48));
            for n in 0..=4 {
                self.rect(
                    start + (w - cell) * n as f32 / 4. - 1.,
                    TOP + 72.,
                    2.,
                    9.,
                    1.,
                    DIM,
                );
            }
            rail(pins, w)
        } else {
            (0..pins.len())
                .map(|i| (i, 0., (i as f32 + 0.5) * w / pins.len() as f32))
                .collect()
        };
        for (i, anchor, center) in positions {
            let r = pins[i];
            let cx = left + center;
            let local = r.id == me;
            let colour = if local { MINT } else { ICE };
            if local {
                self.rect(cx - 15., TOP + 5., 30., 30., 15., MINT);
            }
            self.portrait(
                b,
                [cx - 13., TOP + 7., 26., 26.],
                &r.name,
                b.room_avatar(&r.name),
            );
            let name = if local { "YOU" } else { b.cup_name(r) };
            let half = (cell - 6.).min(self.width(12., name)) * 0.5;
            self.clipped([cx - half, TOP + 48.], 12., colour, name, cell - 6.);
            if r.attempt != 0 && since < STALE {
                let elapsed = r.elapsed / 100_000;
                let value = format!(
                    "{}:{:02}.{}",
                    elapsed / 600,
                    elapsed / 10 % 60,
                    elapsed % 10
                );
                self.text(
                    cx,
                    TOP + 65.,
                    if cell < 68. { 12. } else { 15. },
                    INK,
                    &value,
                    false,
                    true,
                );
                if r.progress.is_some() {
                    self.rect(
                        left + anchor.min(center),
                        TOP + 70.,
                        (anchor - center).abs() + 1.,
                        1.,
                        0.,
                        alpha(colour, 0.65),
                    );
                    self.rect(left + anchor - 3., TOP + 73., 7., 7., 3., colour);
                }
            } else {
                self.text(cx, TOP + 65., 14., DIM, "-", false, true);
            }
        }
        TOP + 86.
    }

    fn cup_line(&mut self, y: f32, mut px: f32, colour: Colour, text: &str) {
        let (_, max) = self.cup_space(840.);
        while px > 12. && self.width(px, text) + 28. > max {
            px -= 1.;
        }
        let (left, width) = self.cup_space((self.width(px, text) + 28.).min(max));
        self.rect(left, y, width, px + 16., CARD, WELL);
        self.clipped(
            [left + 14., y + 8. + px * 0.84],
            px,
            colour,
            text,
            width - 28.,
        );
    }

    /// Framebuffer pixels. Input and drawing must agree on both eligibility and placement.
    pub fn cup_ready_rect(&self, snapshot: &Snapshot) -> Option<Rect> {
        let m = snapshot.room.as_ref()?;
        let r = m.rider(snapshot.me)?;
        if m.phase != Phase::Warmup || !active(r) || r.ready {
            return None;
        }
        let (x, w) = self.cup_space(256.);
        Some([x, TOP + 36., w, 54.])
    }

    fn cup_ready(&mut self, [x, y, w, h]: Rect, ready: &str, t: f32) {
        self.rect(x, TOP, w, h + 36., CARD, WELL);
        self.text(x + w * 0.5, TOP + 24., 16., INK, ready, false, true);
        self.rect(x, y, w, h, CARD, alpha(GREEN, 0.6));
        self.rect(x + 2., y + 2., w - 4., h - 4., CARD - 2., PANEL);
        self.title([x + w * 0.5, y + 24.], 22., GREEN, "Ready", true);
        let how = self
            .pad_style
            .map_or("F4  /  !ready", |style| style.label(crate::console::pad::Y));
        self.text(x + w * 0.5, y + 43., 14., INK, how, false, true);
        let lap = 2. * (w + h);
        for i in 0..26 {
            let p = (t * 0.5 * lap - 2. * i as f32).rem_euclid(lap);
            let (dx, dy) = if p < w {
                (p, 0.)
            } else if p < w + h {
                (w, p - w)
            } else if p < w * 2. + h {
                (w * 2. + h - p, h)
            } else {
                (0., lap - p)
            };
            self.rect(
                x + dx - 2.,
                y + dy - 2.,
                4.,
                4.,
                2.,
                alpha(GREEN, 1. - i as f32 / 26.),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tick_tests::blank;

    #[test]
    fn deadlines_round_up_but_run_times_round_to_nearest_ms() {
        assert_eq!(remaining(120_000, Duration::ZERO), 120);
        assert_eq!(remaining(5_000, Duration::from_millis(999)), 5);
        assert_eq!(remaining(12_000, Duration::from_secs(9)), 3);
        assert_eq!(remaining(5_000, Duration::from_secs(6)), 0);
        assert_eq!(time(46_110_000), "0:46.110");
        assert_eq!(time(59_999_500), "1:00.000");
    }

    #[test]
    fn only_unready_local_racer_has_an_animated_ready_target() {
        let mut ui = blank();
        ui.resize([720., 480.]);
        let b = Browser::new(false);
        let mut snapshot = Snapshot {
            me: 1,
            room: Some(Match {
                phase: Phase::Warmup,
                remaining_ms: 120_000,
                riders: vec![Rider {
                    id: 1,
                    seated: true,
                    ..Default::default()
                }],
                ..Default::default()
            }),
            ..Default::default()
        };
        let rect = ui.cup_ready_rect(&snapshot).unwrap();
        ui.cup_hud(&b, &snapshot, Duration::ZERO, "", 0.);
        assert!(ui.verts.iter().any(|q| q[..4] == rect));
        let first = std::mem::take(&mut ui.verts);
        ui.cup_hud(&b, &snapshot, Duration::ZERO, "", 0.5);
        assert_ne!(first, ui.verts);
        snapshot.me = 2;
        assert!(ui.cup_ready_rect(&snapshot).is_none());
        snapshot.me = 1;
        for (seated, out, ready, phase) in [
            (false, false, false, Phase::Warmup),
            (true, true, false, Phase::Warmup),
            (true, false, true, Phase::Warmup),
            (true, false, false, Phase::Countdown),
        ] {
            let m = snapshot.room.as_mut().unwrap();
            m.phase = phase;
            m.riders[0].seated = seated;
            m.riders[0].out = out;
            m.riders[0].ready = ready;
            assert!(ui.cup_ready_rect(&snapshot).is_none());
        }
    }

    #[test]
    fn shared_rail_fans_out_ties_without_moving_the_milestone() {
        let mut r = Rider {
            progress: Some(500),
            ..Default::default()
        };
        let points = rail(&[&r; 8], 400.);
        assert!(
            points
                .iter()
                .all(|&(_, x, c)| x == 200. && (25.0..=375.0).contains(&c))
        );
        assert!(points.windows(2).all(|p| p[1].2 - p[0].2 >= 50.));
        r.progress = Some(1000);
        assert_eq!(rail(&[&r], 400.)[0].2, 362.);
    }
    #[test]
    fn only_fresh_reported_milestones_add_a_progress_bar() {
        let mut ui = blank();
        let b = Browser::new(false);
        let mut r = Rider {
            id: 1,
            attempt: 1,
            elapsed: 43_200_000,
            ..Default::default()
        };
        let mut draw = |r: &Rider, age| {
            ui.verts.clear();
            ui.cup_runs(&b, &[r], 1, age);
            ui.verts.clone()
        };
        let ungated = draw(&r, Duration::ZERO);
        assert_eq!(ungated, draw(&r, Duration::from_secs(1)));
        let stale = draw(&r, STALE);
        r.progress = Some(500);
        let gated = draw(&r, Duration::ZERO);
        assert!(gated.len() > ungated.len());
        assert_eq!(stale, draw(&r, STALE));
    }
}

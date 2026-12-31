// SPDX-License-Identifier: GPL-2.0-or-later
//! The save window at the left edge. A HUD card with number keys, not a menu:
//! it takes neither the mouse nor the movement keys.
use super::{
    Console, DIM, HUD_GAP, HUD_MARGIN, HUD_PAD, ICE, INK, Ui, WELL, alpha, panels, place,
    window::{HOVER, ITEM, SMALL},
};
use crate::play::{
    Game,
    saves::{Saves, clock},
};
use crate::telemetry::Mode;

const W: f32 = 280.;
const HEAD: f32 = 38.;
const ROW: f32 = 22.;
const INFO: f32 = 20.;
const NOTE: f32 = 32.;
const KEY: f32 = 24.;
const KEYS: [(&str, &str); 9] = [
    ("1", "Save"),
    ("2", "Load (hold)"),
    ("3", "Next"),
    ("4", "Previous"),
    ("0", "Close"),
    ("5", "First"),
    ("6", "Last"),
    ("7", "Remove"),
    ("8", "Delete all"),
];
const LEFT: usize = 5;
/// Half the timer's width at its usual place.
const TIMER: f32 = 154.;
// Text columns, from the card's padding: value and stage.
const VALUE: f32 = 50.;
const LEG: f32 = 134.;

pub(super) type Key = (u64, bool, [f32; 4]);

/// List rows, whether the details fit, and the height. The list gives way
/// first, then the details; the keys never do.
fn layout(saves: usize, room: f32) -> (usize, bool, f32) {
    let height = |rows: usize, info: bool| {
        let info = if info { 2. * INFO + 4. } else { 0. };
        HEAD + rows as f32 * ROW + info + 11. + LEFT as f32 * KEY + 8.
    };
    let most = saves.clamp(1, 5);
    [(5, true), (3, true), (1, true)]
        .into_iter()
        .map(|(rows, info)| (rows.min(most), info && saves > 0))
        .find(|&(rows, info)| height(rows, info) <= room)
        .map_or((1, false, height(1, false)), |(rows, info)| {
            (rows, info, height(rows, info))
        })
}

impl Ui {
    pub(super) fn saves(&mut self, c: &Console, g: &Game) {
        if !c.saves && g.saves.note().is_none() {
            return;
        }
        let sh = self.screen[1];
        // The diagnostic panels own the edge when they are on.
        let mut place = self.place(c);
        place.mode = Mode::read(c);
        let left = |on: &str, v: &str| c.on(on) && c.num(v) < 0.;
        let taken = left("r_budget", "hud_budget_x") || left("r_pipelinehud", "hud_pipeline_x");
        let x = HUD_MARGIN + if taken { panels::W + HUD_GAP } else { 0. };
        let [gx, gy, _, _] = place.spot(place::Part::Net).rect;
        let bottom = if c.on("net_graph") && gx < HUD_MARGIN + panels::W && gy > sh * 0.5 {
            gy - HUD_GAP
        } else {
            sh - HUD_MARGIN
        };
        let top = self.next_panel_y;
        let s = &g.saves;
        // The open window shows for itself what worked with a save, nothing else.
        if let Some((text, bad)) = s.note().filter(|_| s.apart() || !c.saves) {
            let w = self.width(SMALL, text) + 2. * HUD_PAD;
            let y = if c.saves {
                let h = layout(s.list.len(), bottom - top).2;
                self.save_top(h, x, top, bottom) - NOTE - HUD_GAP
            } else {
                ((sh - NOTE) * 0.5).round()
            };
            self.card(x, y.max(HUD_MARGIN), w, NOTE);
            let colour = if bad { panels::RED } else { INK };
            self.label(x + HUD_PAD, y.max(HUD_MARGIN) + 21., SMALL, colour, text);
        }
        if !c.saves {
            return;
        }
        let key = (s.revision, s.sure(), [x, top, bottom, self.hud_bg_alpha]);
        let staged = g.course.as_ref().is_some_and(|c| c.staged());
        self.cached(
            |ui| &mut ui.save_window,
            key,
            |ui| {
                let (rows, info, h) = layout(s.list.len(), bottom - top);
                let y = ui.save_top(h, x, top, bottom);
                ui.save_card(s, [x, y, W, h], (rows, info), staged);
            },
        );
    }

    /// Beside the timer, or in a narrow window below it.
    fn save_top(&self, h: f32, x: f32, top: f32, bottom: f32) -> f32 {
        let [sw, sh] = self.screen;
        let beside = x + W + HUD_GAP <= sw * 0.5 - TIMER;
        let middle = if beside { (sh - h) * 0.5 } else { bottom - h };
        middle.min(bottom - h).max(top).round()
    }

    fn save_card(
        &mut self,
        s: &Saves,
        [x, y, w, h]: [f32; 4],
        (rows, info): (usize, bool),
        staged: bool,
    ) {
        let n = s.list.len();
        let count = if n == 0 {
            String::new()
        } else {
            format!("{} / {n}", s.cursor + 1)
        };
        self.panel([x, y, w, h], "Saves", &count);
        let left = x + HUD_PAD;
        let right = x + w - HUD_PAD;
        let mut y = y + HEAD;
        if n == 0 {
            let text = "None on this map yet";
            self.label(left, y + 16., SMALL, DIM, text);
        }
        let first = s
            .cursor
            .saturating_sub(rows / 2)
            .min(n.saturating_sub(rows));
        for (i, save) in s.list.iter().enumerate().skip(first).take(rows) {
            let selected = i == s.cursor;
            let top = y + (i - first) as f32 * ROW;
            self.row([x + 6., top, w - 12., ROW], selected, false);
            let base = top + 16.;
            let strong = if selected { INK } else { DIM };
            self.label(left, base, SMALL, DIM, &format!("#{}", i + 1));
            self.label(left + VALUE, base, SMALL, strong, &clock(save.time()));
            if let Some((track, stage)) = save.head.attempt.map(|a| a.leg()) {
                let leg = match (track, staged) {
                    (0, true) => format!("S{stage}"),
                    (0, false) => String::new(),
                    _ => format!("B{track}"),
                };
                self.label(left + LEG, base, SMALL, DIM, &leg);
            }
            let speed = format!("{:.0} u/s", save.head.player.speed());
            self.align_right(right, base, SMALL, if selected { ICE } else { DIM }, &speed);
        }
        y += rows as f32 * ROW;
        if info && let Some(save) = s.current() {
            let p = &save.head.player;
            let tilt = p.pitch.round();
            let tilt = match tilt {
                0. => "level".into(),
                t if t < 0. => format!("{:.0} up", -t),
                t => format!("{t:.0} down"),
            };
            let aim = format!(
                "{tilt}, yaw {:.0}{}",
                p.yaw,
                if p.ducked != 0 { ", ducked" } else { "" }
            );
            let step = crate::telemetry::STEP.as_secs_f32();
            let mut way = format!("{:.1} s", save.head.ticks as f32 * step);
            if save.last_try.ticks > 0 {
                let t = save.last_try.ticks as f32 * step;
                way.push_str(&format!("   last try {t:.1} s"));
            }
            for (i, (name, value)) in [("Angle", aim), ("Line", way)].iter().enumerate() {
                let base = y + 4. + i as f32 * INFO + 15.;
                self.label(left, base, SMALL, DIM, name);
                self.label(left + VALUE, base, SMALL, INK, value);
            }
            y += 4. + 2. * INFO;
        }
        self.rect(left, y + 5., w - 2. * HUD_PAD, 1., 0., alpha(ICE, 0.18));
        y += 11.;
        let sure = s.sure();
        for (i, &(key, label)) in KEYS.iter().enumerate() {
            let column = i / LEFT;
            let kx = left + column as f32 * (w * 0.5 - 4.);
            let ky = y + (i - column * LEFT) as f32 * KEY;
            let idle = n == 0 && !matches!(key, "1" | "0");
            let (cap, ink, text, label) = match key {
                "8" if sure => (panels::RED, WELL, panels::RED, "Press again"),
                "2" if !idle => (ICE, WELL, INK, label),
                _ if idle => (alpha(HOVER, 0.5), alpha(DIM, 0.5), alpha(DIM, 0.5), label),
                _ => (HOVER, INK, INK, label),
            };
            self.rect(kx, ky + 1., 22., 20., ITEM, cap);
            self.text(kx + 11., ky + 16., SMALL, ink, key, false, true);
            self.label(kx + 30., ky + 16., SMALL, text, label);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_gives_up_rows_before_details_and_never_its_keys() {
        assert_eq!(layout(0, 1000.), (1, false, HEAD + ROW + 11. + 120. + 8.));
        assert_eq!(layout(2, 1000.).0, 2);
        let mut last = f32::MAX;
        for (room, rows, info) in [
            (1000., 5, true),
            (300., 3, true),
            (250., 1, true),
            (100., 1, false),
        ] {
            let (r, i, h) = layout(40, room);
            assert_eq!((r, i), (rows, info), "room {room}");
            assert!(h < last && (h <= room || room == 100.));
            last = h;
        }
        // The smallest window, with the FPS card: the whole card fits.
        let room = 480. - HUD_MARGIN - (HUD_MARGIN + super::super::FPS_HEIGHT + HUD_GAP);
        assert_eq!(layout(40, room).0, 5);
    }

    #[test]
    fn card_stays_on_screen_and_off_the_tick_graph() {
        let mut ui = super::super::tick_tests::blank();
        for size in [[720., 480.], [1280., 720.], [1920., 1200.], [3840., 2160.]] {
            for graph in ["0", "3"] {
                ui.resize(size);
                let mut c = Console::new("", false);
                c.run(&format!("net_graph {graph}"));
                c.saves = true;
                let mut g = Game::spawn(crate::play::Spawn::local(Default::default()));
                g.saves.sample(40, 7);
                ui.verts.clear();
                ui.next_panel_y = HUD_MARGIN + super::super::FPS_HEIGHT + HUD_GAP;
                ui.saves(&c, &g);
                let [x, y, w, h] = [
                    ui.verts[0][0],
                    ui.verts[0][1],
                    ui.verts[0][2],
                    ui.verts[0][3],
                ];
                assert!(x == HUD_MARGIN && y >= ui.next_panel_y, "{size:?}");
                if graph == "0" || size[1] >= 720. {
                    let graph = panels::graph_height(c.num("net_graph") as u8);
                    assert!(y + h <= size[1] - HUD_MARGIN - graph, "{size:?} {graph}");
                }
                // Nothing leaves the card.
                for q in &ui.verts[1..] {
                    assert!(q[0] >= x && q[0] + q[2] <= x + w + 1., "{size:?} {q:?}");
                    assert!(q[1] >= y && q[1] + q[3] <= y + h + 1., "{size:?} {q:?}");
                }
            }
        }
    }
}

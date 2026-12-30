// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Console, DIM, GOLD, HUD_GAP, HUD_MARGIN, HUD_PAD, ICE, INK, Part, Ui, cell};
use crate::course::{Course, Display};
use std::fmt::Write;

#[derive(Default, PartialEq)]
pub(super) struct Key(Display, [f32; 4]);

/// The card without its split, which comes and goes below it.
pub(super) struct Size {
    px: f32,
    main: f32,
    row: f32,
    pub w: f32,
    pub h: f32,
}
impl Size {
    pub fn new(scale: f32, screen: f32, stage: bool) -> Self {
        let px = (16. * scale).round().clamp(12., 32.);
        let main = (34. * scale).round().clamp(22., 38.);
        let row = px + 8.;
        Self {
            px,
            main,
            row,
            w: (cell(px) * 28. + 2. * HUD_PAD).min(screen - 2. * HUD_MARGIN),
            h: main + 18. + row * (1. + f32::from(stage)),
        }
    }
}

fn clock(text: &mut String, ms: u64) {
    if ms >= 3_600_000 {
        write!(text, "{}:{:02}", ms / 3_600_000, ms / 60_000 % 60).unwrap();
    } else {
        write!(text, "{}", ms / 60_000).unwrap();
    }
    write!(text, ":{:02}.{:03}", ms / 1000 % 60, ms % 1000).unwrap();
}

impl Ui {
    pub(super) fn timer(&mut self, c: &Console, course: &Course) {
        let d = course.display(c.num("hud_timer_split"));
        let scale = c.num("hud_scale");
        let [sw, sh] = self.screen;
        c.hud.stage_row.set(d.stage_ms.is_some());
        let [x, y] = self.place(c).spot(Part::Timer).at.map(f32::round);
        self.cached(
            |u| &mut u.timer,
            Key(d, [x, y, scale, self.hud_bg_alpha]),
            |ui| {
                let mut text = std::mem::take(&mut ui.timer_text);
                let Size {
                    px,
                    main,
                    row,
                    w,
                    h,
                } = Size::new(scale, sw, d.stage_ms.is_some());
                let left = x - w * 0.5;
                let accent = match d.status {
                    "FINISHED" => [0.51, 1., 0.71, 1.],
                    "ARMED" => GOLD,
                    "RUNNING" => ICE,
                    _ => DIM,
                };
                ui.card(left, y, w, h);
                text.clear();
                if d.track != 0 {
                    write!(text, "BONUS {}", d.track).unwrap();
                } else if d.single {
                    write!(text, "STAGE {}/{}", d.stage, d.stages).unwrap();
                } else {
                    text.push_str("MAIN");
                }
                if d.gates_total > 0 {
                    write!(text, "  CP {}/{}", d.gates, d.gates_total).unwrap();
                }
                let header = y + 8. + px * 0.8;
                ui.label(left + HUD_PAD, header, px, DIM, &text);
                ui.align_right(left + w - HUD_PAD, header, px, accent, d.status);
                text.clear();
                clock(&mut text, d.elapsed_ms);
                ui.text(x, y + row + 6. + main * 0.82, main, INK, &text, false, true);
                if let Some(stage) = d.stage_ms {
                    text.clear();
                    write!(text, "Stage {}/{}  ", d.stage, d.stages).unwrap();
                    clock(&mut text, stage);
                    ui.text(x, y + h - 12., px, ICE, &text, false, true);
                }
                if let Some(split) = d.split_ms {
                    text.clear();
                    if let Some(previous) = d.previous_ms {
                        write!(text, "S{} ", d.stage - 1).unwrap();
                        clock(&mut text, previous);
                        text.push_str("  ");
                    } else {
                        write!(text, "CP {}  ", d.gates).unwrap();
                    }
                    text.push_str("Split ");
                    clock(&mut text, split);
                    // Keep even the longest split on the same centreline as the clock.
                    let mut size = px;
                    while size > 12. && ui.width(size, &text) > w - 24. {
                        size -= 1.;
                    }
                    // Below the clock, or above it at the bottom of the screen.
                    let below = y + h + HUD_GAP;
                    let top = if below + row + 2. > sh - HUD_MARGIN {
                        y - HUD_GAP - row - 2.
                    } else {
                        below
                    };
                    ui.card(left, top, w, row + 2.);
                    ui.text(
                        x,
                        top + 1. + row * 0.5 + size * 0.35,
                        size,
                        GOLD,
                        &text,
                        false,
                        true,
                    );
                }
                ui.timer_text = text;
            },
        );
    }
}

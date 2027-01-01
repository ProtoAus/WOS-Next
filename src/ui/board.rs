// SPDX-License-Identifier: GPL-2.0-or-later
//! The leaderboard: stages at the left with their best times, the runs of the
//! chosen one at the right.
use super::{
    CARD, Colour, DIM, GOLD, ICE, INK, Ui, WELL, alpha,
    window::{BODY, HOVER, Look, SELECTED, SMALL},
};
use crate::console::board::{Board, Hit, KINDS, List, Menu, PAD};

const RANK: f32 = 34.;
/// From the right edge: date, parts and difference.
const DATE: f32 = 106.;
const CLOCK: f32 = 46.;
const PARTS: f32 = 44.;
const BEHIND: f32 = 78.;
const TIME: f32 = 96.;

fn base([_, y, _, h]: [f32; 4]) -> f32 {
    (y + h * 0.5).round() + 6.
}

impl Ui {
    pub(super) fn board(&mut self, b: &Board, hover: u8, look: Look) {
        let title = b.legs.get(b.leg).map_or("", |l| &l.name);
        self.window(b.panel, "Leaderboard", (title, DIM), hover, look);
        let [_, _, width, _] = b.list.rect;
        if b.legs.is_empty() {
            let [x, y, w, h] = b.panel;
            let mid = y + h * 0.5;
            self.text(x + w * 0.5, mid, BODY, DIM, b.empty, false, true);
            return;
        }
        let [x, y, w, h] = b.side.rect;
        self.rect(x, y, w + 14., h, CARD, alpha(WELL, 0.7));
        for i in b.side.shown() {
            let l = &b.legs[i];
            let r = b.side.slot(i);
            let chosen = i == b.leg;
            self.row(r, chosen, b.hover == Hit::Leg(i));
            let colour = if chosen { ICE } else { INK };
            self.label(r[0] + PAD, base(r), BODY, colour, &l.name);
            let (text, colour) = match &l.best {
                Some(best) => (best.as_str(), DIM),
                None => ("--", alpha(DIM, 0.45)),
            };
            self.align_right(r[0] + r[2] - 8., base(r), SMALL, colour, text);
        }
        self.bar(&b.side, b.hover == Hit::Legs);
        for (i, name) in KINDS.iter().enumerate() {
            let active = if b.tas { 2 } else { usize::from(b.segmented) };
            let (bg, fg) = if active == i {
                (SELECTED, ICE)
            } else if b.hover == Hit::Kind(i) {
                (HOVER, INK)
            } else {
                (WELL, DIM)
            };
            self.button(b.kinds[i], name, bg, fg);
        }
        if let Some(r) = b.submit
            && (b.tas || b.submission != crate::play::tas::Submission::Unavailable)
        {
            self.submit_button(r, b.submission, b.hover == Hit::Submit);
        }
        let [left, top, ..] = b.list.rect;
        let right = left + width;
        // The hour only where the name keeps enough room.
        let hour = if width > 560. { CLOCK } else { 0. };
        let ends = {
            let date = right - PAD - hour;
            let parts = date - DATE;
            let behind = if b.segmented { parts - PARTS } else { parts };
            [behind - BEHIND, behind, parts, date]
        };
        let names = [
            (ends[0], "Time"),
            (ends[1], ""),
            (ends[2], if b.segmented { "Parts" } else { "" }),
            (ends[3] + hour, "Date"),
        ];
        self.label(left + PAD, b.names, SMALL, DIM, "#");
        self.label(
            left + PAD + RANK,
            b.names,
            SMALL,
            DIM,
            if b.tas { "Local TAS" } else { "Player" },
        );
        for (x, name) in names {
            self.align_right(x, b.names, SMALL, DIM, name);
        }
        if b.lines.is_empty() {
            let mid = top + b.list.rect[3] * 0.4;
            let x = left + width * 0.5;
            self.text(x, mid, BODY, DIM, b.empty, false, true);
        }
        for i in b.list.shown() {
            let l = &b.lines[i];
            let r = b.list.slot(i);
            let y = base(r);
            self.row(r, i == b.selected, b.hover == Hit::Row(i));
            if let Some([red, green, blue]) = l.demoline {
                self.rect(
                    r[0] + 6.,
                    r[1] + 4.,
                    4.,
                    r[3] - 8.,
                    2.,
                    [red, green, blue, 1.],
                );
            }
            let faded = |c: Colour| if l.playable { c } else { alpha(c, 0.55) };
            let first = if i == 0 { GOLD } else { INK };
            self.label(left + PAD, y, SMALL, DIM, &(i + 1).to_string());
            let from = left + PAD + RANK;
            let room = ends[0] - TIME - from;
            self.clipped([from, y], BODY, faded(INK), &l.player, room);
            self.align_right(ends[0], y, BODY, faded(first), &l.time);
            self.align_right(ends[1], y, SMALL, faded(DIM), &l.behind);
            self.align_right(ends[2], y, SMALL, faded(ICE), &l.parts);
            self.align_right(ends[3], y, SMALL, faded(DIM), &l.date[0]);
            if hour > 0. {
                self.align_right(ends[3] + hour, y, SMALL, faded(DIM), &l.date[1]);
            }
        }
        self.bar(&b.list, b.hover == Hit::Rows);
        if b.guide.stages > 0 {
            let [x, y, w, h] = b.panel;
            let buttons = b.guide_buttons();
            let mut right = x + 12.;
            for (r, hit, text) in &buttons {
                let on = b.hover == *hit;
                let primary = matches!(hit, Hit::Guide(0 | 2)) || b.guide.selected(*hit);
                self.button(
                    *r,
                    text,
                    if on {
                        HOVER
                    } else if primary {
                        SELECTED
                    } else {
                        WELL
                    },
                    if primary || on { ICE } else { INK },
                );
                if r[1] + 45. >= y + h - 40. {
                    right = r[0] + r[2] + 12.;
                }
            }
            let tip = if !b.pinned {
                "Tap Tab for Surf Finder controls."
            } else if b.guide.shown.is_none() {
                "Surf Finder    /    Pick a route, then F to find a line."
            } else if b.guide.searching {
                "Searching..."
            } else {
                "C   Camera"
            };
            if right < x + w - 72. {
                self.clipped([right, y + h - 56.], SMALL, DIM, tip, x + w - right - 16.);
            }
        }
        let (tip, colour) = match (&b.note, b.lines.get(b.selected)) {
            (Some(note), _) => (note.as_str(), GOLD),
            _ if !b.pinned => ("Right-click for the pointer", DIM),
            _ if b.hover == Hit::Submit => (
                "Save the verified guide to Local TAS. Never submitted as a human time.",
                ICE,
            ),
            (_, Some(_)) if b.tas => (
                "Local TAS   /   Click a line to replay   /   T for player times",
                ICE,
            ),
            _ if b.tas => (
                "Find a verified line, then choose Submit TAS. Saved on this computer only.",
                DIM,
            ),
            (_, None) => (
                "Left/Right stage   S clean or segmented   T local TAS   Esc closes",
                DIM,
            ),
            (_, Some(l)) if !l.playable => ("Only the time of this run was kept", DIM),
            _ => (
                "Click to watch   Right-click for its demoline   S clean or segmented",
                DIM,
            ),
        };
        let [x, _, w, _] = b.panel;
        self.footer(b.panel, x + w, colour, tip);
        if let Some(menu) = &b.menu {
            self.menu(menu, b.hover);
        }
    }

    fn menu(&mut self, m: &Menu, hover: Hit) {
        let [x, y, w, h] = m.rect;
        self.rect(x - 1., y - 1., w + 2., h + 2., CARD, alpha(DIM, 0.35));
        self.rect(x, y, w, h, CARD, super::PANEL);
        for (i, offer) in m.offers.iter().enumerate() {
            let r = m.slot(i);
            let on = hover == Hit::Menu(i);
            self.row(r, false, on);
            let colour = if on { ICE } else { INK };
            self.label(r[0] + 10., base(r), BODY, colour, offer.text());
        }
    }

    fn bar(&mut self, l: &List, hovered: bool) {
        if l.n > l.rows {
            self.scrollbar(l.track(), l.thumb(), hovered);
        }
    }
}

#[cfg(test)]
mod tests;

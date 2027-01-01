// SPDX-License-Identifier: GPL-2.0-or-later
//! The leaderboard: stages at the left with their best times, the runs of the
//! chosen one at the right.
use super::{
    CARD, Colour, DIM, GOLD, ICE, INK, Ui, WELL, alpha,
    window::{BODY, HOVER, Look, SELECTED, SMALL},
};
use crate::console::board::{Board, Hit, KINDS, List, Menu, PAD, Replay};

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
    pub(super) fn board(
        &mut self,
        b: &Board,
        browser: Option<&crate::console::browser::Browser>,
        hover: u8,
        look: Look,
    ) {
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
        let ranked = b.ranked();
        for (i, name) in KINDS.iter().enumerate() {
            if b.kinds[i][2] == 0. {
                continue;
            }
            let active = if ranked {
                3
            } else if b.tas {
                2
            } else {
                usize::from(b.segmented)
            };
            let (bg, fg) = if active == i {
                (SELECTED, ICE)
            } else if b.hover == Hit::Kind(i) {
                (HOVER, INK)
            } else {
                (WELL, DIM)
            };
            let name = if i == 0 && b.has_ranked {
                "Local clean"
            } else {
                name
            };
            self.button(b.kinds[i], name, bg, fg);
        }
        let [left, top, ..] = b.list.rect;
        let right = left + width;
        // The hour only where the name keeps enough room.
        let hour = if width > 560. { CLOCK } else { 0. };
        let ends = if ranked {
            [right - PAD - 110., right - PAD, right - PAD, right - PAD]
        } else {
            let date = right - PAD - hour;
            let parts = date - DATE;
            let behind = if b.segmented { parts - PARTS } else { parts };
            [behind - BEHIND, behind, parts, date]
        };
        let names = [
            (ends[0], "Time"),
            (ends[1], if ranked { "vs WR" } else { "" }),
            (ends[2], if b.segmented { "Parts" } else { "" }),
            (ends[3] + hour, if ranked { "" } else { "Date" }),
        ];
        self.label(left + PAD, b.names, SMALL, DIM, "#");
        self.label(
            left + PAD + RANK,
            b.names,
            SMALL,
            DIM,
            if b.tas { "Steam name" } else { "Player" },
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
            let faded = |c: Colour| {
                if ranked || l.playable {
                    c
                } else {
                    alpha(c, 0.55)
                }
            };
            let first = if i == 0 { GOLD } else { INK };
            let rank = match l.replay {
                Replay::Ranked(rank) => rank as usize,
                _ => i + 1,
            };
            self.label(left + PAD, y, SMALL, DIM, &rank.to_string());
            let mut from = left + PAD + RANK;
            let d = (r[3] - 2.).min(22.);
            let slot = l.avatar.as_ref().and_then(|id| browser?.avatar(id));
            self.player_icon(
                [from, r[1] + (r[3] - d) / 2., d, d],
                &l.player,
                slot,
                faded(INK)[3],
            );
            from += d + 6.;
            let room = ends[0] - (if ranked { 128. } else { TIME }) - from;
            self.clipped([from, y], BODY, faded(INK), &l.player, room);
            self.align_right(ends[0], y, BODY, faded(first), &l.time);
            self.align_right(ends[1], y, SMALL, faded(DIM), &l.behind);
            if ranked {
                continue;
            }
            self.align_right(ends[2], y, SMALL, faded(ICE), &l.parts);
            self.align_right(ends[3], y, SMALL, faded(DIM), &l.date[0]);
            if hour > 0. {
                self.align_right(ends[3] + hour, y, SMALL, faded(DIM), &l.date[1]);
            }
        }
        self.bar(&b.list, b.hover == Hit::Rows);
        let (tip, colour) = match (&b.note, b.lines.get(b.selected)) {
            (Some(note), _) => (note.as_str(), GOLD),
            _ if ranked
                && matches!(b.hover, Hit::Row(i) if b.lines.get(i).is_some_and(|l| l.recording.is_some())) =>
            {
                ("Right-click for demoline   /   F5 refresh", ICE)
            }
            _ if ranked => (b.summary.as_str(), ICE),
            _ if !b.pinned => ("Right-click for the pointer", DIM),
            (_, Some(_)) if b.tas => (
                "Click to replay   /   Right-click for demoline   /   F5 refresh",
                ICE,
            ),
            _ if b.tas => (
                "Public WOS TAS   /   Left/Right to change course or stage   /   F5 refresh",
                DIM,
            ),
            (_, None) => (
                "Left/Right stage   S clean or segmented   T public WOS TAS   Esc closes",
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

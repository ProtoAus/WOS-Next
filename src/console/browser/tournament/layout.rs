// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared room geometry and enabled controls, in physical pixels.
use super::{Browser, Menu, PAGE, ROUND_SECONDS};
use crate::console::browser::{
    Rect,
    layout::{Layout, part, row},
};
use surf_rooms::cup::{Match, Phase, Rider};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Create,
    Watch(u32),
    Return,
    Leave,
    Seat(u32, bool),
    Scroll(bool),
    Seconds(u16),
    Tier(u16),
    Map(usize),
    Primary,
    /// The rankings instead of the running tournaments.
    Ranks(bool),
    Name,
}

pub struct Panel {
    pub roster: Rect,
    pub stage: Rect,
    pub list: Rect,
    pub rows: usize,
    pub grid: Rect,
    pub status: Rect,
    pub primary: Rect,
    pub timer: Rect,
    s: f32,
}
impl Panel {
    pub fn new(l: &Layout, phase: Option<Phase>) -> Self {
        let [x, y, w, h] = l.welcome();
        let s = l.scale;
        let top = y + l.header() + 8. * s;
        let width = if phase.is_some() {
            (w * 0.31).clamp(248. * s, 370. * s)
        } else {
            w
        };
        let roster = [x, y, width, h];
        let list = [x + 7. * s, top, width - 14. * s, y + h - top - 48. * s];
        let rows = (list[3] / (if phase.is_some() { 50. } else { 66. } * s))
            .floor()
            .max(1.) as usize;
        let dx = x + width + l.gap;
        let dw = w - width - l.gap;
        let stage = [dx, y, dw, h];
        let gx = dx + 10. * s;
        let gw = dw - 20. * s;
        let timer = [dx + dw - 100. * s, y, 86. * s, l.header()];
        let primary = [gx, y + h - 50. * s, gw, 39. * s];
        let status = [gx, primary[1] - 35. * s, gw, 30. * s];
        let gy = top
            + if phase == Some(Phase::Lobby) {
                72. * s
            } else {
                0.
            };
        let grid = [gx, gy, gw, status[1] - gy];
        Self {
            roster,
            stage,
            list,
            rows,
            grid,
            status,
            primary,
            timer,
            s,
        }
    }
    pub(super) fn columns(n: usize) -> usize {
        match n {
            0..=4 => 2,
            5..=9 => 3,
            _ => 4,
        }
    }
    pub fn card(&self, i: usize, n: usize) -> Rect {
        let columns = Self::columns(n);
        let mut r = part(
            row(self.grid, i / columns, n.div_ceil(columns)),
            i % columns,
            columns,
        );
        r[3] -= 4.;
        r
    }
    pub fn tiers(&self, i: usize) -> Rect {
        let [x, y, w, _] = self.grid;
        part([x, y - 36. * self.s, w, 30. * self.s], i, 10)
    }
    pub fn setting(&self, i: usize) -> Rect {
        let [x, y, w, _] = self.grid;
        part(
            [x, y - 72. * self.s, w, 30. * self.s],
            i,
            ROUND_SECONDS.len(),
        )
    }
    pub fn riders<'a>(
        &self,
        m: &'a Match,
        first: usize,
    ) -> impl Iterator<Item = (Rect, &'a Rider)> {
        let mut riders: Vec<_> = m.riders.iter().collect();
        riders.sort_by_key(|r| {
            (
                !r.seated,
                m.order
                    .iter()
                    .position(|id| *id == r.id)
                    .unwrap_or(usize::MAX),
            )
        });
        riders
            .into_iter()
            .skip(first)
            .take(self.rows)
            .enumerate()
            .map(|(i, r)| (row(self.list, i, self.rows), r))
    }
    pub fn count(&self, b: &Browser) -> usize {
        if let Some(r) = b.cup_ranks() {
            return r.top.len();
        }
        b.cup.snapshot.as_ref().map_or(0, |s| {
            s.room.as_ref().map_or(s.list.len(), |m| m.riders.len())
        })
    }
    pub fn panel_button(&self, i: usize) -> Rect {
        let [x, y, w, h] = self.roster;
        let s = self.s;
        match i {
            0 => [x + 8. * s, y + h - 41. * s, w - 102. * s, 32. * s],
            _ => [
                x + w - (93. - (i - 1) as f32 * 43.) * s,
                y + h - 41. * s,
                39. * s,
                32. * s,
            ],
        }
    }
    /// Over the list, right: what else this page can show.
    pub fn corner(&self) -> Rect {
        let [x, y, w, _] = self.roster;
        let s = self.s;
        [x + w - 128. * s, y + 8. * s, 120. * s, 30. * s]
    }
    /// The player's own line above the rankings, then the others.
    pub fn standing(&self, i: usize) -> Rect {
        let [x, y, w, h] = self.list;
        let own = 58. * self.s;
        if i == 0 {
            [x, y, w, own - 8. * self.s]
        } else {
            row([x, y + own, w, h - own], i - 1, self.rows)
        }
    }
    pub fn side_button(&self, [x, y, w, h]: Rect) -> Rect {
        [
            x + w - 78. * self.s,
            y + h * 0.5 - 15. * self.s,
            74. * self.s,
            30. * self.s,
        ]
    }
}

impl Browser {
    pub fn cup_panel(&self) -> Panel {
        let mut p = Panel::new(&self.layout, self.cup.room().map(|m| m.phase));
        if self.cup_ranks().is_some() {
            let s = self.layout.scale;
            p.rows = ((p.list[3] - 58. * s) / (34. * s)).floor().max(1.) as usize;
        }
        p
    }
    pub(in crate::console::browser) fn cup_relayout(&mut self) {
        let panel = self.cup_panel();
        self.cup.first = self
            .cup
            .first
            .min(panel.count(self).saturating_sub(panel.rows));
    }
    pub(in crate::console::browser) fn cup_strip(&self) -> bool {
        self.cup
            .snapshot
            .as_ref()
            .is_some_and(|s| s.room.is_some() || !s.list.is_empty())
    }
    pub(in crate::console::browser) fn cup_scroll(&mut self, by: isize) {
        let panel = self.cup_panel();
        self.cup.first = self
            .cup
            .first
            .saturating_add_signed(by)
            .min(panel.count(self).saturating_sub(panel.rows));
        self.cup.focus = None;
    }
    pub fn cup_buttons(&self) -> Vec<(Button, Rect)> {
        let mut buttons = Vec::new();
        let Some(s) = &self.cup.snapshot else {
            return buttons;
        };
        if self.page == 0 {
            let mut strip = self.layout.filters;
            if self.welcome() {
                strip[1] = self.layout.play[1] + self.layout.play[3] + 12. * self.layout.scale;
                strip[0] = self.layout.play[0];
                strip[2] = self.layout.welcome()[2] * 0.85;
            }
            if s.room.is_some() {
                buttons.push((Button::Return, strip));
            } else {
                let n = s
                    .list
                    .len()
                    .min((strip[2] / (160. * self.layout.scale)).floor().max(1.) as usize);
                for (i, item) in s.list.iter().take(n).enumerate() {
                    buttons.push((Button::Watch(item.id), part(strip, i, n)));
                }
            }
            return buttons;
        }
        if self.page != PAGE {
            return buttons;
        }
        let panel = self.cup_panel();
        if let Some(m) = &s.room {
            let (_, _, pool) = self.cup.settings(m);
            let racers = Menu::racers(m);
            for i in 0..pool.len() {
                if self.cup.host() || self.cup.my_turn(m) && !m.decisions.contains(&(i as u8)) {
                    buttons.push((Button::Map(i), panel.card(i, pool.len())));
                }
            }
            if self.cup.primary(m).is_some() {
                buttons.push((Button::Primary, panel.primary));
            }
            if self.cup.host() {
                for (r, rider) in panel.riders(m, self.cup.first) {
                    if rider.seated || racers < 8 {
                        buttons.push((Button::Seat(rider.id, !rider.seated), panel.side_button(r)));
                    }
                }
                for (i, seconds) in ROUND_SECONDS.into_iter().enumerate() {
                    buttons.push((Button::Seconds(seconds), panel.setting(i)));
                }
                for i in 0..10 {
                    buttons.push((Button::Tier(1 << i), panel.tiers(i)));
                }
            }
            buttons.push((Button::Leave, panel.panel_button(0)));
        } else if let Some(r) = self.cup_ranks() {
            buttons.push((Button::Ranks(false), panel.panel_button(0)));
            if r.me.as_ref().is_some_and(|me| me.guest) && self.cup.ranks.naming.is_none() {
                let [x, y, w, h] = panel.standing(0);
                let s = self.layout.scale;
                let wide = 112. * s;
                buttons.push((
                    Button::Name,
                    [x + w - wide - 6. * s, y + h * 0.5 - 15. * s, wide, 30. * s],
                ));
            }
        } else {
            if self.cup.ranks.standings.is_some() {
                buttons.push((Button::Ranks(true), panel.corner()));
            }
            buttons.push((Button::Create, panel.panel_button(0)));
            for (i, item) in s
                .list
                .iter()
                .skip(self.cup.first)
                .take(panel.rows)
                .enumerate()
            {
                buttons.push((
                    Button::Watch(item.id),
                    panel.side_button(row(panel.list, i, panel.rows)),
                ));
            }
        }
        if self.cup.first > 0 {
            buttons.push((Button::Scroll(false), panel.panel_button(1)));
        }
        if self.cup.first + panel.rows < panel.count(self) {
            buttons.push((Button::Scroll(true), panel.panel_button(2)));
        }
        buttons
    }
}

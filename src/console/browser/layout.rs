// SPDX-License-Identifier: GPL-2.0-or-later
//! Pixel geometry shared by native rendering and hit testing. Never grow the
//! header when changing route; all scrolling is local to the active pane.
use super::{Mode, Rect};
const HEADER: f32 = 46.;
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub screen: [f32; 2],
    pub scale: f32,
    pub small: bool,
    pub gap: f32,
    pub left: Rect,
    pub detail: Rect,
    pub banner: Rect,
    pub board: Rect,
    pub social: Rect,
    pub list: Rect,
    pub arenas: Rect,
    pub board_list: Rect,
    pub people: Rect,
    pub routes: Rect,
    pub live: Rect,
    pub rows: usize,
    pub board_rows: usize,
    pub people_rows: usize,
    pub route_count: usize,
    pub play: Rect,
    pub roster: Rect,
    pub source: Rect,
    pub find: Rect,
    pub installed: Rect,
    pub search: Rect,
    pub toggle: Rect,
    pub close: Rect,
    pub nav: Rect,
    pub filters: Rect,
    pub social_tabs: Rect,
    pub footer: Rect,
}
pub fn inside([x, y, w, h]: Rect, at: [f32; 2]) -> bool {
    at[0] >= x && at[0] < x + w && at[1] >= y && at[1] < y + h
}
pub fn part([x, y, w, h]: Rect, i: usize, n: usize) -> Rect {
    let step = w / n.max(1) as f32;
    [
        x + (i as f32 * step).round(),
        y,
        ((i + 1) as f32 * step).round() - (i as f32 * step).round() - 3.,
        h,
    ]
}
pub fn row([x, y, w, h]: Rect, i: usize, n: usize) -> Rect {
    let step = h / n.max(1) as f32;
    [
        x,
        y + (i as f32 * step).round(),
        w,
        ((i + 1) as f32 * step).round() - (i as f32 * step).round(),
    ]
}
impl Layout {
    // Story uses the full find strip. Only Maps splits it into three controls.
    pub fn map_search(&self) -> Rect {
        let [x, y, w, h] = self.find;
        [x, y, (w - 143. * self.scale).max(w * 0.42), h]
    }
    pub fn mode(&self, mode: Mode) -> Rect {
        let [x, y, w, h] = self.find;
        let start = self.map_search()[2] + 5.;
        part(
            [x + start, y, w - start, h],
            usize::from(mode == Mode::Bhop),
            2,
        )
    }
    /// Reserve the middle of the action strip for the two build buttons.
    pub(super) fn with_editions(&mut self) {
        let end = self.roster[0] + self.roster[2];
        let w = (end - self.play[0]).max(0.);
        self.play[2] = self.play[2].min((w * 0.36).round());
        self.roster[2] = self.roster[2].min((w * 0.28).round());
        self.roster[0] = end - self.roster[2];
    }
    pub fn edition(&self, next: bool) -> Rect {
        let [x, y, w, h] = self.play;
        let left = x + w + 5.;
        let width = (self.roster[0] - left - 3.).min(213. * self.scale);
        part([left, y, width, h], usize::from(next), 2)
    }
    pub fn new(screen: [f32; 2], maps: bool, rail: bool, roster: bool) -> Self {
        let [w, h] = screen;
        let scale = (w / 1680.).min(h / 950.).clamp(0.84, 1.55);
        let s = |v: f32| (v * scale).round();
        let small = w < s(1260.);
        let gap = s(if small { 10. } else { 18. });
        let pad = (w * 0.024).round().min(s(56.));
        let top = s(if h < 620. { 59. } else { 79. });
        let footer = [pad, h - s(35.), w - 2. * pad, s(31.)];
        let height = (footer[1] - top - 4.).max(260.);
        let social_width = s(326.).min(w - 2. * pad);
        let right = w - pad;
        let width = right
            - pad
            - if rail && !small {
                social_width + gap
            } else {
                0.
            };
        let lw = ((width - gap) * 0.52).round();
        let dw = width - lw - gap;
        let left = [pad, top, lw, height];
        let dx = pad + lw + gap;
        let detail = [dx, top, dw, height];
        let social = [right - social_width, top, social_width, height];
        let split = (height * 0.29)
            .round()
            .clamp(s(106.), s(234.))
            .min(height - s(205.));
        let board = [dx, top + split, dw, height - split];
        let banner = [dx, top, dw, split - (gap * 0.5).round()];
        let header = s(HEADER);
        let inset = s(10.);
        let button = s(34.);
        let controls = header + inset;
        let filters = [pad + inset, top + controls, lw - 2. * inset, button];
        let find = [
            pad + inset,
            filters[1] + button + 6.,
            lw - 3. * inset - s(90.),
            button,
        ];
        let installed = [pad + lw - inset - s(90.), find[1], s(90.), button];
        let y = if maps {
            find[1] + button + 6.
        } else {
            top + controls
        };
        let list = [pad + 6., y, lw - 16., top + height - y - 6.];
        let rows = (list[3]
            / s(if maps {
                85.
            } else if h >= 980. {
                55.
            } else {
                62.
            }))
        .floor()
        .max(1.) as usize;
        let social_tabs = [
            social[0] + inset,
            top + controls,
            social_width - 2. * inset,
            button,
        ];
        let search = [social_tabs[0], find[1], social_tabs[2], button];
        let py = search[1] + button + 6.;
        let people = [
            social[0] + 6.,
            py,
            social_width - 16.,
            top + height - py - 6.,
        ];
        let people_rows = (people[3] / s(57.)).floor().max(1.) as usize;
        let routes = [dx + inset, board[1] + controls, dw - 2. * inset, button];
        let live = [routes[0], routes[1] + button, routes[2], s(33.)];
        let route_count = (routes[2] / s(34.)).floor().max(1.) as usize;
        let by = if roster {
            routes[1]
        } else {
            live[1] + live[3] + s(25.)
        };
        let board_list = [dx + 6., by, dw - 16., top + height - by - 6.];
        let board_rows = (board_list[3] / s(if roster { 52. } else { 40. }))
            .floor()
            .max(1.) as usize;
        let play = [
            dx + inset,
            top + banner[3] - inset - s(40.),
            s(150.).min(dw * 0.5),
            s(40.),
        ];
        let roster = [dx + dw - inset - s(127.), play[1], s(127.), play[3]];
        let source = [
            dx + dw - inset - s(146.),
            board[1] + ((header - button) * 0.5).round(),
            s(146.),
            button,
        ];
        let close = [right - s(38.), (top - s(36.)) / 2., s(38.), s(36.)];
        let toggle = [close[0] - s(10.) - s(99.), close[1], s(99.), close[3]];
        let start = pad + if w >= s(1140.) { s(223.) } else { 0. };
        let nav = [
            start,
            close[1],
            (toggle[0] - start - gap).min(s(804.)),
            close[3],
        ];
        Self {
            screen,
            scale,
            small,
            gap,
            left,
            detail,
            banner,
            board,
            social,
            list,
            arenas: [0.; 4],
            board_list,
            people,
            routes,
            live,
            rows,
            board_rows,
            people_rows,
            route_count,
            play,
            roster,
            source,
            find,
            installed,
            search,
            toggle,
            close,
            nav,
            filters,
            social_tabs,
            footer,
        }
    }
    /// Room for the running tournament above the scrollable list.
    #[cfg(feature = "rooms")]
    pub(super) fn with_cup_strip(mut self) -> Self {
        let space = self.filters[3] + 6.;
        self.list[1] += space;
        self.list[3] -= space;
        self.rows = self.rows.saturating_sub(1).max(1);
        self
    }
    /// Reserve fixed destinations before sizing the scrollable suggestion list.
    #[cfg(feature = "rooms")]
    pub(super) fn with_lobbies(mut self, arenas: usize) -> Self {
        if arenas > 0 {
            let height = (self.list[3] * arenas as f32 / self.rows.max(arenas + 1) as f32).round();
            self.arenas = self.list;
            self.arenas[3] = height;
            self.list[1] += height + 4.;
            self.list[3] -= height + 4.;
            self.rows = self.rows.saturating_sub(arenas).max(1);
        }
        self
    }
    pub fn welcome(&self) -> Rect {
        let [x, y, _, h] = self.left;
        let [right, _, w, _] = self.detail;
        [x, y, right + w - x, h]
    }
    pub fn welcome_action(&self) -> Rect {
        let [x, y, w, h] = self.welcome();
        let s = self.scale;
        [x + (w * 0.072).round(), y + h * 0.59, s * 197., s * 51.]
    }
    /// Standalone sections have no map banner. Keep their action in the
    /// card instead of leaving it floating in the empty detail column.
    pub fn placeholder(&self) -> [Rect; 2] {
        let [x, y, w, _] = self.left;
        let s = self.scale;
        let panel = [x, y, w, 154. * s];
        let button = [x + 14. * s, y + 94. * s, 150. * s, 40. * s];
        [panel, button]
    }
    pub fn fitting(&self) -> [Rect; 2] {
        let [sw, sh] = self.screen;
        let gap = self.gap;
        let width = (sw - 2. * self.left[0]).min(1100. * self.scale);
        let height = self.left[3].min(680. * self.scale);
        let w = (width - gap) * 0.49;
        let x = (sw - width) * 0.5;
        let y = ((sh - height) * 0.5).max(self.left[1]);
        [[x, y, w, height], [x + w + gap, y, width - w - gap, height]]
    }
    pub fn swatch(&self, row: usize, i: usize) -> Rect {
        let [x, y, w, h] = self.fitting()[1];
        let size = (w * 0.88 / 8.).min(h * 0.088);
        let gap = (size * 0.10).round();
        [
            x + w * 0.06 + size * (i % 8) as f32,
            y + h * (0.217 + 0.267 * row as f32) + size * (i / 8) as f32,
            size - gap,
            size - gap,
        ]
    }
    pub fn stance(&self, i: usize) -> Rect {
        let [x, y, w, h] = self.fitting()[1];
        part(
            [
                x + w * 0.06,
                y + h * (0.723 + 0.072 * (i / 4) as f32),
                w * 0.88,
                h * 0.065,
            ],
            i % 4,
            4,
        )
    }
    /// Header, including the title and any actions, in physical pixels.
    pub fn header(&self) -> f32 {
        (HEADER * self.scale).round()
    }
    pub fn fitting_header(&self) -> f32 {
        (self.fitting()[1][3] * 0.105).round()
    }
    pub fn lab_toggle(&self) -> Rect {
        let [x, y, w, h] = self.fitting()[1];
        let height = (h * 0.072).round();
        [
            x + w * 0.62,
            y + (self.fitting_header() - height) * 0.5,
            w * 0.31,
            height,
        ]
    }
    pub fn lab_row(&self, row: usize, i: usize, n: usize) -> Rect {
        let [x, y, w, h] = self.fitting()[1];
        let y = y + h * [0.165, 0.292, 0.420, 0.617, 0.541][row];
        part([x + w * 0.06, y, w * 0.88, h * 0.066], i, n)
    }
    pub fn model_switch(&self) -> Rect {
        let [x, y, w, h] = self.fitting()[1];
        [x + w * 0.06, y + h * 0.885, w * 0.88, h * 0.071]
    }
    pub fn turn(&self, right: bool) -> Rect {
        let [x, y, w, h] = self.fitting()[0];
        let z = (h * 0.074).min(w * 0.12);
        [
            x + if right { w - z - 10. } else { 10. },
            y + (h - z) * 0.5,
            z,
            z,
        ]
    }
    pub fn route(&self, i: usize, n: usize) -> Rect {
        let mut bar = self.routes;
        bar[2] = bar[2].min(n as f32 * 60. * self.scale);
        part(bar, i, n)
    }
}

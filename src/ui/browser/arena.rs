// SPDX-License-Identifier: GPL-2.0-or-later
//! Pinned combat destinations share the menu layout, never the course board.
use super::*;
use crate::console::browser::arena::Action;
use surf_rooms::arena::{BUILD, LIMIT, MAP, Mode as Arena};

impl Ui {
    fn arena_badge(&mut self, mode: Arena, x: f32, y: f32, s: f32) {
        let ink = if mode == Arena::Battle { SEA } else { GOLD };
        self.rect(
            x - 20. * s,
            y - 20. * s,
            40. * s,
            40. * s,
            9. * s,
            alpha(ink, 0.12),
        );
        let point = |a: f32, b: f32| [x + a * s, y + b * s];
        match mode {
            Arena::Battle => {
                // Crossed bats with a narrow handle and a heavy barrel.
                for side in [-1., 1.] {
                    self.stroke(
                        [point(-10. * side, 10.), point(9. * side, -9.)],
                        2. * s,
                        ink,
                    );
                    self.stroke(
                        [point(3. * side, -3.), point(10. * side, -10.)],
                        5. * s,
                        ink,
                    );
                    self.stroke(
                        [point(-8. * side, 12.), point(-12. * side, 8.)],
                        2. * s,
                        ink,
                    );
                }
            }
            Arena::Bomb => {
                self.rect(x - 9. * s, y - 6. * s, 18. * s, 18. * s, 9. * s, ink);
                self.stroke([point(0., -5.), point(0., -9.)], 5. * s, ink);
                self.stroke([point(0., -9.), point(6., -12.)], 2. * s, ink);
                self.stroke([point(9., -10.), point(12., -8.)], 2. * s, ink);
                self.stroke([point(9., -13.), point(12., -15.)], 2. * s, ink);
                self.stroke([point(-5., 3.), point(-3., 0.)], 2. * s, WELL);
            }
        }
    }
    pub(super) fn arena_rows(&mut self, b: &Browser) {
        let l = &b.layout;
        let s = l.scale;
        for (i, mode) in Arena::BOTH.into_iter().enumerate() {
            let r = row(l.arenas, i, Arena::BOTH.len());
            let [x, y, w, h] = r;
            let selected = b.arena_selection() == Some(mode);
            self.row(r, selected, b.hover == Hit::Arena(mode));
            let cy = y + h * 0.5;
            self.arena_badge(mode, x + 30. * s, cy, s.min(h / 48.));
            let action = b.arena_action(mode);
            let right = x + w - 10. * s;
            let left = x + 62. * s;
            let online = b.status == Connection::Online;
            let status = match action {
                // Without the server nobody knows whether it is open.
                Action::Unavailable if !online => "Needs the lobby",
                Action::Join => "Open",
                Action::Resume => "Playing",
                _ => action.label(),
            };
            let available = action != Action::Unavailable;
            let room = right - left - self.width(14. * s, status).max(66. * s) - 6. * s;
            self.clipped(
                [left, cy - 2. * s],
                17. * s,
                if selected { SEA } else { INK },
                mode.title(),
                room,
            );
            self.clipped([left, cy + 17. * s], 14. * s, DIM, MAP, room);
            let colour = match action {
                Action::Join | Action::Resume => MINT,
                Action::Unavailable => DIM,
                _ => GOLD,
            };
            if available {
                let n = b.arena_players(mode).count();
                self.align_right(right, cy - 2. * s, 15. * s, INK, &format!("{n} / {LIMIT}"));
            }
            self.align_right(
                right,
                cy + if available { 17. * s } else { 5. * s },
                14. * s,
                colour,
                status,
            );
        }
    }
    pub(super) fn arena_detail(&mut self, b: &Browser, mode: Arena, c: &Console, look: Look) {
        let l = &b.layout;
        let s = l.scale;
        let [x, y, w, _] = l.banner;
        let action = b.arena_action(mode);
        let n = b.arena_players(mode).count();
        let left = x + 12. * s;
        let width = w - 24. * s;
        let top = l.play[1] - y;
        let map = format!("{MAP}   /   BSP {}", &wosnext::digest_hex(BUILD)[..8]);
        self.clipped([left, y + top * 0.33], 14. * s, ICE, &map, width);
        self.clipped(
            [left, y + top * 0.82],
            (top * 0.46).min(31. * s),
            INK,
            mode.title(),
            width,
        );
        if b.status == Connection::Disconnected {
            self.menu_chip(b, Hit::Retry, l.play, "Reconnect  F6", true);
        } else if let Some(download) = b.download_button(c.invited()) {
            self.menu_chip(b, Hit::Load, l.play, &download, true);
        } else {
            let label = b.play_access(c.invited()).err().unwrap_or(action.label());
            self.menu_chip(
                b,
                Hit::Load,
                l.play,
                label,
                matches!(action, Action::Join | Action::Resume),
            );
        }
        let hint = match mode {
            Arena::Battle => "Knock out your rivals",
            Arena::Bomb => "Bat the bomb back",
        };
        let tx = l.play[0] + l.play[2] + 14. * s;
        self.clipped(
            [tx, mid(l.play, 14. * s)],
            14. * s,
            DIM,
            hint,
            x + w - tx - 6. * s,
        );
        self.menu_panel(l.board, l.header(), look);
        self.section(l.board, l.header(), s, Mark::People, "In this arena");
        if action != Action::Unavailable {
            self.align_right(
                x + w - 12. * s,
                l.board[1] + l.header() * 0.5 + 5. * s,
                15. * s,
                ICE,
                &format!("{n} / {LIMIT}"),
            );
        }
        for (i, p) in b
            .arena_players(mode)
            .skip(b.board_first)
            .take(l.board_rows)
            .enumerate()
        {
            self.person_row(
                b,
                p,
                row(l.board_list, i, l.board_rows),
                false,
                true,
                &c.level,
            );
        }
        if n == 0 {
            let (title, note) = match action {
                Action::Join | Action::Resume => ("Open arena", "Join now to warm up on Courtyard"),
                Action::Unavailable if b.status == Connection::Connecting => (
                    "Connecting to the lobby",
                    "Maps, Story Mode and Events already work",
                ),
                Action::Unavailable if b.status != Connection::Online => (
                    "Arenas need the lobby server",
                    "Maps, Story Mode and Events work without it",
                ),
                _ => (action.label(), action.reason()),
            };
            self.empty(l.board_list, Mark::People, title, note, s);
        }
    }
}

#[test]
fn empty_and_occupied_arenas_draw_without_any_catalogue_entries() {
    let mut ui = crate::ui::tick_tests::blank();
    let c = Console::new("", false);
    let mut b = Browser::new(false);
    b.arena_available = [true; 2];
    for screen in [[720., 480.], [1280., 720.], [3840., 2160.]] {
        ui.screen = screen;
        b.resize(screen);
        for players in [
            vec![],
            vec![Player {
                name: "Blue".into(),
                map: Arena::Battle.key().into(),
                build: BUILD,
                route: None,
                avatar: None,
                friend: false,
            }],
        ] {
            b.presence(Connection::Online, players);
            assert_eq!(b.arena_selection(), Some(Arena::Battle));
            ui.verts.clear();
            ui.browser(&b, &c, [0.93, 9., 0.]);
            assert!(!ui.verts.is_empty());
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Linking Steam: the button on the Account page and the window over the menu.
use super::*;
use crate::{console::browser::link::Button, official::State};

impl Ui {
    /// The button, if its place is in the head of this panel.
    pub(super) fn link_chip(&mut self, b: &Browser, panel: Rect) -> bool {
        let (Some(r), Some(text)) = (b.link_button(), b.link.caption()) else {
            return false;
        };
        let here = crate::console::browser::layout::inside(panel, [r[0], r[1]]);
        if here {
            let linked = matches!(b.link.state, State::Linked(_));
            self.menu_chip(b, Hit::Link(Button::Open), r, text, !linked);
        }
        here
    }
    pub(super) fn link_card(&mut self, b: &Browser, look: Look) {
        let s = b.layout.scale;
        let card = b.link_card();
        let [w, h] = b.layout.screen;
        self.rect(0., 0., w, h, 0., alpha(WELL, 0.72));
        self.menu_panel(card.frame, 0., look);
        let [x, y, cw, fh] = card.field;
        let top = card.frame[1];
        let waiting;
        let hello;
        let (title, lines): (&str, [&str; 3]) = match &b.link.state {
            State::Off | State::None => (
                "Put your times on the official boards",
                [
                    "Link your Steam account once. Your clean times then count for Story,",
                    "Events and the World of Surf boards. Saved ones are sent too.",
                    "The game never sees your Steam password.",
                ],
            ),
            State::Checking => ("One moment", ["Asking World of Surf...", "", ""]),
            State::Opening => ("One moment", ["Opening your browser...", "", ""]),
            State::Waiting(page) => (
                "Sign in with Steam in your browser",
                [
                    "The page then shows four digits. Come back and type them here.",
                    "No browser? Copy the address and open it on any device.",
                    if b.link.copied { page } else { "" },
                ],
            ),
            State::Number { name, was } => {
                hello = format!("Hello {name}!");
                waiting = format!("This game was linked to {was} until now.");
                let moved = if was.is_empty() { "" } else { &waiting };
                (&hello, ["Type the four digits from the page.", moved, ""])
            }
            State::Linked(name) => {
                hello = format!("Linked with {name}");
                waiting = match b.link.waiting {
                    0 => "Nothing waits to be sent.".into(),
                    1 => "1 time is on its way.".into(),
                    n => format!("{n} times are on their way."),
                };
                (
                    &hello,
                    [
                        "Clean times go to the official boards by themselves.",
                        &waiting,
                        "Stop sending: run_send 0. Unlink: proto.bar/ftesurf/board/link",
                    ],
                )
            }
            State::Banned(name) => {
                hello = format!("Linked with {name}");
                (
                    &hello,
                    ["This account cannot put times on the boards.", "", ""],
                )
            }
            State::Problem(text) => {
                // Two sentences, two lines.
                let (a, c) = text.split_once(". ").unwrap_or((text, ""));
                ("That did not work", [a, c, ""])
            }
        };
        self.clipped([x, top + 40. * s], 22. * s, INK, title, cw);
        for (i, line) in lines.into_iter().enumerate() {
            let at = [x, top + (72. + 23. * i as f32) * s];
            self.clipped(at, 15. * s, if i == 2 { DIM } else { ICE }, line, cw);
        }
        if let State::Number { .. } = b.link.state {
            self.rect(x, y, cw, fh, 6. * s, alpha(WELL, 0.9));
            self.rect(x, y + fh - 2. * s, cw, 2. * s, 0., SEA);
            let line = mid(card.field, 24. * s);
            let typed = format!("{:_<4}", b.link.number);
            self.label(x + 14. * s, line, 24. * s, INK, &typed);
        }
        if let (Some(r), Some(text)) = (card.yes, b.link.yes()) {
            self.menu_chip(b, Hit::Link(Button::Yes), r, text, true);
        }
        self.menu_chip(b, Hit::Link(Button::No), card.no, b.link.no(), false);
    }
}

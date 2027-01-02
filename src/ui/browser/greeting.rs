// SPDX-License-Identifier: GPL-2.0-or-later
//! The question for a name, on top of everything else in the menu.
use super::*;

impl Ui {
    pub(super) fn greeting(&mut self, b: &Browser, look: Look) {
        let s = b.layout.scale;
        let card = b.greeting_card();
        let [w, h] = b.layout.screen;
        self.rect(0., 0., w, h, 0., alpha(WELL, 0.72));
        self.menu_panel(card.frame, 0., look);
        let [x, y, cw, _] = card.field;
        let top = card.frame[1];
        self.label(
            x,
            top + 40. * s,
            22. * s,
            INK,
            "What should others call you?",
        );
        let note = "For lobbies, tournaments and your times. You can change it later.";
        self.clipped([x, top + 66. * s], 14. * s, DIM, note, cw);
        self.rect(x, y, cw, card.field[3], 6. * s, alpha(WELL, 0.9));
        self.rect(x, y + card.field[3] - 2. * s, cw, 2. * s, 0., SEA);
        let line = mid(card.field, 20. * s);
        let typed = format!("{}_", b.greeting.name);
        self.label(x + 14. * s, line, 20. * s, INK, &typed);
        let (ink, hint) = match b.greeting.problem {
            "" => (DIM, "Up to 10 letters or digits"),
            problem => (GOLD, problem),
        };
        self.align_right(x + cw - 12. * s, line, 13. * s, ink, hint);
        self.menu_chip(b, Hit::Name(true), card.save, "Save  Enter", true);
        self.menu_chip(
            b,
            Hit::Name(false),
            card.skip,
            "Play as a guest  Esc",
            false,
        );
    }
}

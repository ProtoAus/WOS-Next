// SPDX-License-Identifier: GPL-2.0-or-later
//! Who knocked out whom, and with what: top right, the newest at the bottom.
use super::*;
use surf_rooms::arena::Cause;

/// How long a line stays, in ms.
pub(crate) const STAYS: u32 = 7000;

impl Ui {
    pub(super) fn match_feed<'a>(
        &mut self,
        m: &Match,
        feed: impl DoubleEndedIterator<Item = &'a Knock>,
    ) {
        let k = self.grain().max(0.8);
        let px = (17. * k).round();
        let (tall, icon, gap) = (29. * k, 21. * k, 8. * k);
        let w = self.screen[0];
        for (i, n) in feed.enumerate() {
            let age = m.s.now_ms.saturating_sub(n.at);
            let a = (STAYS.saturating_sub(age) as f32 / 500.).min(1.);
            let y = 10. * self.grain() + (tall + 5. * k) * i as f32;
            let alone = n.killer == 0 || n.killer == n.victim;
            let [by, out] = [n.killer, n.victim].map(|who| self.fit(px, m.name(who), 190. * k));
            let what = match n.cause {
                Cause::Bat => (Mark::Bat, WOOD),
                Cause::Stick => (Mark::Stick, WOOD),
                Cause::Lance => (Mark::Lance, WOOD),
                Cause::Bomb => (Mark::Bomb, INK),
                Cause::Fall => (Mark::Skull, BONE),
            };
            let mut icons = vec![what];
            if n.dizzy {
                icons.push((Mark::Star, GOLD));
            }
            if n.hot {
                icons.push((Mark::Flame, EMBER));
            }
            let first = if alone { 0. } else { self.width(px, by) + gap };
            let wide = first + icons.len() as f32 * (icon + 3. * k) + gap + self.width(px, out);
            let mut x = w - 14. * k - wide - 2. * gap;
            if n.killer == m.me || n.victim == m.me {
                let t = (1.5 * k).max(1.);
                let col = if n.victim == m.me { ALERT } else { GOLD };
                let (w, h) = (wide + 2. * (gap + t), tall + 2. * t);
                self.rect(x - t, y - t, w, h, 7. * k + t, alpha(col, 0.85 * a));
                let well = [WELL[0], WELL[1], WELL[2], a];
                self.rect(x, y, wide + 2. * gap, tall, 7. * k, well);
            } else {
                self.rect(x, y, wide + 2. * gap, tall, 7. * k, alpha(WELL, 0.8 * a));
            }
            x += gap;
            let base = (y + tall * 0.5 + px * 0.35).round();
            if !alone {
                self.label(x, base, px, alpha(m.ink(n.killer), a), by);
                x += first;
            }
            for (mark, col) in icons {
                self.mark(mark, [x + icon * 0.5, y + tall * 0.5], icon, alpha(col, a));
                x += icon + 3. * k;
            }
            self.label(x + gap, base, px, alpha(m.ink(n.victim), a), out);
        }
    }
}

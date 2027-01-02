// SPDX-License-Identifier: GPL-2.0-or-later
//! The one question at the first start: what others should call this player.
//! Asked once, answered or not. The console variable "name" keeps the answer.
use super::{Browser, Event, Hit, Rect, inside};
use crate::console::Console;
use surf_rooms::cup::ladder::{NAME, valid_alias};

#[derive(Default)]
pub struct Greeting {
    pub open: bool,
    pub name: String,
    pub problem: &'static str,
}
pub struct Card {
    pub frame: Rect,
    pub field: Rect,
    pub skip: Rect,
    pub save: Rect,
}
/// Nobody was asked before, or they use the name every new player has.
pub const UNNAMED: &str = "Player";

impl Browser {
    pub fn greeting_card(&self) -> Card {
        let [w, h] = self.layout.screen;
        let s = self.layout.scale;
        let (cw, ch) = ((520. * s).min(w - 16.), (232. * s).min(h - 16.));
        let (x, y) = ((w - cw) * 0.5, (h - ch) * 0.42);
        let pad = 22. * s;
        let button = (cw - pad * 2. - 12. * s) * 0.5;
        let low = y + ch - pad - 42. * s;
        Card {
            frame: [x, y, cw, ch],
            field: [x + pad, y + ch * 0.42, cw - pad * 2., 44. * s],
            save: [x + pad, low, button, 42. * s],
            skip: [x + pad + button + 12. * s, low, button, 42. * s],
        }
    }
    /// The answer, when there is one. An empty name means: stay a guest.
    fn greeted(&mut self, e: &Event, key: &str) -> Option<String> {
        let card = self.greeting_card();
        let over = |r| inside(r, [e.x, e.y]);
        let g = &mut self.greeting;
        let mut save = None;
        match (e.kind, key) {
            (5..=7, _) => {
                self.hover = if over(card.save) {
                    Hit::Name(true)
                } else if over(card.skip) {
                    Hit::Name(false)
                } else {
                    Hit::None
                };
                if let (6, 1, Hit::Name(yes)) = (e.kind, e.key, self.hover) {
                    save = Some(yes);
                }
            }
            (4, _) => {
                let allowed = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
                let room = NAME - g.name.len();
                g.name.extend(e.name().chars().filter(allowed).take(room));
                g.problem = "";
            }
            (2, "backspace" | "delete") => {
                g.name.pop();
                g.problem = "";
            }
            (2, "escape") if e.clicks == 0 => save = Some(false),
            (2, "return" | "keypadenter" | "enter") if e.clicks == 0 => save = Some(true),
            _ => return None,
        }
        self.changed();
        match save? {
            false => Some(String::new()),
            true if valid_alias(&self.greeting.name) => Some(self.greeting.name.clone()),
            true => {
                self.greeting.problem = if self.greeting.name.is_empty() {
                    "Type a name first, or play as a guest."
                } else {
                    "Names that start with Guest are taken."
                };
                None
            }
        }
    }
}
impl Console {
    pub fn greet(&mut self) {
        if let Some(b) = self.browser.as_mut() {
            b.greeting.open = true;
            b.changed();
        }
    }
    /// Takes every key while the question is open.
    pub(super) fn greeting_input(&mut self, e: &Event, key: &str) -> bool {
        let screen = self.screen();
        let Some(b) = self.browser.as_mut().filter(|b| b.greeting.open) else {
            return false;
        };
        if e.kind == 2 && matches!(key, "f9" | "f10") {
            return false;
        }
        b.resize(screen);
        if let Some(name) = b.greeted(e, key) {
            b.greeting.open = false;
            b.hover = Hit::None;
            let named = name.is_empty() || self.set("name", &name, true).is_ok();
            if named && self.set("name_asked", "1", true).is_ok() {
                self.dirty = true;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn press(c: &mut Console, key: &str) {
        assert!(c.greeting_input(&Event::sample(0, 2, key), key));
    }
    #[test]
    fn asked_once_and_remembered_whatever_the_answer() {
        for (typed, name) in [("Skye", "Skye"), ("", UNNAMED)] {
            let mut c = Console::new("", false);
            assert!(!c.greeting_input(&Event::sample(0, 2, "escape"), "escape"));
            c.browser = Some(Box::new(Browser::new(false)));
            c.greet();
            press(&mut c, "return");
            assert!(c.browser.as_ref().unwrap().greeting.open);
            c.browser.as_mut().unwrap().greeting.name = typed.into();
            press(&mut c, if typed.is_empty() { "escape" } else { "return" });
            assert!(!c.browser.as_ref().unwrap().greeting.open);
            assert_eq!(
                (c.player(), c.on("name_asked"), c.dirty),
                (name, true, true)
            );
        }
    }
    #[test]
    fn the_card_fits_small_windows() {
        let mut b = Browser::new(false);
        for screen in [[640., 400.], [1280., 720.], [3840., 2160.]] {
            b.resize(screen);
            let c = b.greeting_card();
            for r in [c.field, c.save, c.skip] {
                assert!(inside(c.frame, [r[0], r[1]]));
                assert!(inside(c.frame, [r[0] + r[2] - 1., r[1] + r[3] - 1.]));
            }
            assert!(c.field[1] + c.field[3] <= c.save[1], "{screen:?}");
        }
    }
}

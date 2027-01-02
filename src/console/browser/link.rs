// SPDX-License-Identifier: GPL-2.0-or-later
//! The window in which a player links Steam, so that clean times go to the
//! official World of Surf boards. What happens behind it: src/official.rs.
use super::{ACCOUNT, Browser, Event, Hit, Rect, inside};
use crate::{
    console::Console,
    official::{Ask, State},
};

#[derive(Default)]
pub struct Link {
    pub open: bool,
    pub state: State,
    /// What was typed of the page's four digits.
    pub number: String,
    /// Times that wait for the server.
    pub waiting: usize,
    /// The address is in the clipboard.
    pub copied: bool,
    asks: Vec<Ask>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Open,
    Yes,
    No,
}
pub struct Card {
    pub frame: Rect,
    pub field: Rect,
    /// The step forward, when there is one.
    pub yes: Option<Rect>,
    pub no: Rect,
}

impl Link {
    /// What the left button does now.
    pub fn yes(&self) -> Option<&'static str> {
        match self.state {
            State::Off => Some("Link Steam  Enter"),
            State::Problem(_) => Some("Try again  Enter"),
            State::Waiting(_) if self.copied => Some("Copied"),
            State::Waiting(_) => Some("Copy address  Ctrl+C"),
            State::Number { .. } => Some("Link  Enter"),
            _ => None,
        }
    }
    pub fn no(&self) -> &'static str {
        match self.state {
            State::Waiting(_) | State::Number { .. } | State::Opening => "Cancel  Esc",
            State::Off => "Not now  Esc",
            _ => "Close  Esc",
        }
    }
    /// The page's digits are asked for.
    pub fn typing(&self) -> bool {
        self.open && matches!(self.state, State::Number { .. })
    }
    /// On the button of the Account page.
    pub fn caption(&self) -> Option<&str> {
        match &self.state {
            State::None => None,
            State::Linked(name) => Some(name),
            State::Checking => Some("Steam ..."),
            State::Problem(_) | State::Banned(_) => Some("Steam: look here"),
            _ => Some("Link Steam"),
        }
    }
    fn forward(&mut self) {
        match &self.state {
            State::Off | State::Problem(_) => self.asks.push(Ask::Link),
            State::Waiting(page) => self.copied = crate::video::copy(page),
            State::Number { .. } if self.number.len() == 4 => {
                self.asks
                    .push(Ask::Number(std::mem::take(&mut self.number)));
            }
            _ => (),
        }
    }
}

impl Browser {
    /// On the Account page, in the head of the right panel. The private
    /// helper's own button sits there when it is installed.
    pub fn link_button(&self) -> Option<Rect> {
        self.link.caption()?;
        let free = self.story.public.books.iter().all(|b| b.player.is_empty());
        let l = &self.layout;
        let panel = match (self.account.enabled, free) {
            (false, _) => l.detail,
            (true, true) => l.left,
            (true, false) => return None,
        };
        let h = l.filters[3];
        let w = (150. * l.scale).min(panel[2] * 0.5);
        Some([
            panel[0] + panel[2] - w - 10. * l.scale,
            panel[1] + (l.header() - h) * 0.5,
            w,
            h,
        ])
    }
    pub fn link_card(&self) -> Card {
        let [w, h] = self.layout.screen;
        let s = self.layout.scale;
        let (cw, ch) = ((580. * s).min(w - 16.), (286. * s).min(h - 16.));
        let (x, y) = ((w - cw) * 0.5, (h - ch) * 0.42);
        let pad = 22. * s;
        let button = (cw - pad * 2. - 12. * s) * 0.5;
        let low = y + ch - pad - 42. * s;
        Card {
            frame: [x, y, cw, ch],
            field: [x + pad, low - 60. * s, cw - pad * 2., 44. * s],
            yes: self.link.yes().map(|_| [x + pad, low, button, 42. * s]),
            no: [x + pad + button + 12. * s, low, button, 42. * s],
        }
    }
    fn linking(&mut self, e: &Event, key: &str) {
        let card = self.link_card();
        let over = |r| inside(r, [e.x, e.y]);
        let typing = self.link.typing();
        let l = &mut self.link;
        let mut press = None;
        match (e.kind, key) {
            (5..=7, _) => {
                self.hover = if card.yes.is_some_and(over) {
                    Hit::Link(Button::Yes)
                } else if over(card.no) {
                    Hit::Link(Button::No)
                } else {
                    Hit::None
                };
                if let (6, 1, Hit::Link(button)) = (e.kind, e.key, self.hover) {
                    press = Some(button);
                }
            }
            (4, _) if typing => {
                let room = 4 - l.number.len();
                let text = e.name();
                let digits = text.chars().filter(char::is_ascii_digit);
                l.number.extend(digits.take(room));
            }
            (2, "backspace" | "delete" | "left") if typing => {
                l.number.pop();
            }
            // Without a keyboard: up and down turn the last digit.
            (2, "right") if typing && l.number.len() < 4 => l.number.push('0'),
            (2, "up" | "down") if typing => {
                let last = l.number.pop().and_then(|c| c.to_digit(10));
                let next = last.map_or(0, |n| if key == "up" { n + 1 } else { n + 9 } % 10);
                l.number.extend(char::from_digit(next, 10));
            }
            (2, "c") if e.ctrl == 1 && matches!(l.state, State::Waiting(_)) => {
                press = Some(Button::Yes);
            }
            (2, "escape") if e.clicks == 0 => press = Some(Button::No),
            (2, "return" | "keypadenter" | "enter") if e.clicks == 0 => press = Some(Button::Yes),
            _ => return,
        }
        match press {
            Some(Button::Yes) => l.forward(),
            Some(Button::No) => {
                l.open = false;
                l.number.clear();
                l.asks.push(Ask::Stop);
                self.hover = Hit::None;
            }
            _ => (),
        }
        self.changed();
    }
}

impl Console {
    /// The button on the Account page, and F11.
    pub fn open_link(&mut self) -> bool {
        let Some(b) = self.browser.as_mut() else {
            return false;
        };
        if b.link.state == State::None {
            return false;
        }
        b.link.open = true;
        b.link.copied = false;
        b.changed();
        true
    }
    /// Takes every key while the window is open.
    pub(super) fn link_input(&mut self, e: &Event, key: &str) -> bool {
        let screen = self.screen();
        let Some(b) = self.browser.as_mut() else {
            return false;
        };
        if !b.link.open {
            let click = b.page == ACCOUNT && !b.drawer() && e.kind == 6 && e.key == 1;
            let button = b.link_button().filter(|_| click);
            // F11 is the private helper's where that is installed.
            let key = !b.account.enabled && e.kind == 2 && key == "f11" && e.clicks == 0;
            let asked = key || button.is_some_and(|r| inside(r, [e.x, e.y]));
            return asked && self.open_link();
        }
        if e.kind == 2 && matches!(key, "f9" | "f10") {
            return false;
        }
        b.resize(screen);
        b.linking(e, key);
        true
    }
    pub(crate) fn link_asks(&mut self) -> Vec<Ask> {
        let b = self.browser.as_mut();
        b.map_or_else(Vec::new, |b| std::mem::take(&mut b.link.asks))
    }
    pub(crate) fn link_state(&mut self, state: State) {
        if let Some(b) = self.browser.as_mut() {
            b.link.number.clear();
            b.link.copied = false;
            b.link.state = state;
            b.changed();
        }
    }
    pub(crate) fn link_waiting(&mut self, n: usize) {
        if let Some(b) = self.browser.as_mut() {
            b.link.waiting = n;
            b.changed();
        }
    }
    /// Their own page on the public ladders, unless they picked one already.
    pub(crate) fn link_mark(&mut self, mark: &str) {
        let none = (self.browser.as_ref()).is_some_and(|b| b.story.public.unmarked());
        if none && mark.len() == 8 {
            let _ = self.set("wos_profile", mark, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn console(state: State) -> Console {
        let mut c = Console::new("", false);
        c.browser = Some(Box::new(Browser::new(false)));
        c.link_state(state);
        c
    }
    fn press(c: &mut Console, key: &str) {
        assert!(c.link_input(&Event::sample(0, 2, key), key), "{key}");
    }
    fn open(c: &Console) -> bool {
        c.browser.as_ref().unwrap().link.open
    }

    #[test]
    fn from_the_first_button_to_the_four_digits() {
        let mut c = console(State::None);
        assert!(!c.open_link() && !open(&c));
        c.link_state(State::Off);
        assert!(!c.link_input(&Event::sample(0, 2, "return"), "return"));
        assert!(c.open_link());
        press(&mut c, "return");
        assert_eq!(c.link_asks(), [Ask::Link]);
        c.link_state(State::Number {
            name: "Lex".into(),
            was: String::new(),
        });
        press(&mut c, "return");
        assert!(c.link_asks().is_empty(), "nothing typed yet");
        assert!(c.link_input(&Event::sample(0, 4, "0a42 77"), ""));
        assert_eq!(c.browser.as_ref().unwrap().link.number, "0427");
        press(&mut c, "backspace");
        press(&mut c, "right");
        press(&mut c, "down");
        assert_eq!(c.browser.as_ref().unwrap().link.number, "0429");
        press(&mut c, "up");
        press(&mut c, "return");
        assert_eq!(c.link_asks(), [Ask::Number("0420".into())]);
        c.link_state(State::Linked("Lex".into()));
        press(&mut c, "escape");
        assert!(!open(&c));
        assert_eq!(c.link_asks(), [Ask::Stop]);
    }

    #[test]
    fn leaves_a_chosen_page_alone() {
        for (had, now) in [("", "01234567"), ("abcdefabcdef", "abcdefabcdef")] {
            let mut c = console(State::Off);
            c.set("wos_profile", had, true).unwrap();
            c.link_mark("01234567");
            assert_eq!(c.browser.as_ref().unwrap().story.public.profile, now);
        }
    }

    #[test]
    fn the_card_fits_small_windows() {
        let mut c = console(State::Off);
        let b = c.browser.as_mut().unwrap();
        for screen in [[640., 400.], [1280., 720.], [3840., 2160.]] {
            b.resize(screen);
            b.page = ACCOUNT;
            let card = b.link_card();
            for r in [card.field, card.yes.unwrap(), card.no] {
                assert!(inside(card.frame, [r[0], r[1]]));
                assert!(inside(card.frame, [r[0] + r[2] - 1., r[1] + r[3] - 1.]));
            }
            let r = b.link_button().unwrap();
            assert!(inside(b.layout.detail, [r[0], r[1] + r[3]]), "{screen:?}");
        }
    }
}

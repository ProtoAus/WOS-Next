// SPDX-License-Identifier: GPL-2.0-or-later
//! Playing with a controller. In the game its buttons are binds like any key.
//! In the menus it moves a pointer from one thing to the next: every window
//! already says what is under a pointer, so none needs a second layout and a
//! new button works with a controller without being told.
use super::{
    Button, Console, bindings, board, browser, hud, lab, picker, picker::Rect, window::contains,
};
use crate::{
    rider,
    video::{self, Event},
};

pub const A: i32 = 0;
pub const B: i32 = 1;
pub const X: i32 = 2;
pub const Y: i32 = 3;
pub const BACK: i32 = 4;
pub const START: i32 = 6;
#[cfg(all(feature = "rooms", feature = "menu-web"))]
pub const RS: i32 = 8;
pub const LB: i32 = 9;
pub const RB: i32 = 10;
pub const UP: i32 = 11;
pub const LT: i32 = crate::input::TRIGGERS[0];
pub const RT: i32 = crate::input::TRIGGERS[1];
/// The left stick in the replay viewer, as if it were keys.
const STICK: i32 = 64;

/// SDL's number, the name in binds, and what is printed on an Xbox,
/// PlayStation, Nintendo and Steam Deck controller. By place, so A is always
/// the lowest of the four.
type Name = (i32, &'static str, [&'static str; 4]);
pub const BUTTONS: [Name; 26] = [
    (UP, "pad_up", ["D-pad up"; 4]),
    (12, "pad_down", ["D-pad down"; 4]),
    (13, "pad_left", ["D-pad left"; 4]),
    (14, "pad_right", ["D-pad right"; 4]),
    (A, "pad_a", ["A", "Cross", "B", "A"]),
    (B, "pad_b", ["B", "Circle", "A", "B"]),
    (X, "pad_x", ["X", "Square", "Y", "X"]),
    (Y, "pad_y", ["Y", "Triangle", "X", "Y"]),
    (LB, "pad_lb", ["LB", "L1", "L", "L1"]),
    (RB, "pad_rb", ["RB", "R1", "R", "R1"]),
    (LT, "pad_lt", ["LT", "L2", "ZL", "L2"]),
    (RT, "pad_rt", ["RT", "R2", "ZR", "R2"]),
    (7, "pad_ls", ["LS", "L3", "LS", "L3"]),
    (8, "pad_rs", ["RS", "R3", "RS", "R3"]),
    (BACK, "pad_back", ["View", "Create", "-", "View"]),
    (START, "pad_start", ["Menu", "Options", "+", "Menu"]),
    (17, "pad_l4", ["P3", "L4", "SL", "L4"]),
    (16, "pad_r4", ["P1", "R4", "SR", "R4"]),
    (19, "pad_l5", ["P4", "L5", "SL 2", "L5"]),
    (18, "pad_r5", ["P2", "R5", "SR 2", "R5"]),
    (15, "pad_misc", ["Share", "Mic", "Capture", "..."]),
    (20, "pad_touch", ["Touchpad"; 4]),
    (21, "pad_misc2", ["Extra 2"; 4]),
    (22, "pad_misc3", ["Extra 3"; 4]),
    (23, "pad_misc4", ["Extra 4"; 4]),
    (24, "pad_misc5", ["Extra 5"; 4]),
];
pub fn bind_name(key: i32) -> Option<&'static str> {
    BUTTONS.iter().find(|b| b.0 == key).map(|b| b.1)
}
pub fn is_button(bind: &str) -> bool {
    bind.starts_with("pad_")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Style {
    #[default]
    Xbox,
    PlayStation,
    Nintendo,
    Deck,
}
impl Style {
    pub fn new(n: i32) -> Self {
        match n {
            1 => Self::PlayStation,
            2 => Self::Nintendo,
            3 => Self::Deck,
            _ => Self::Xbox,
        }
    }
    pub fn label(self, key: i32) -> &'static str {
        BUTTONS
            .iter()
            .find(|b| b.0 == key)
            .map_or("?", |b| b.2[self as usize])
    }
    /// For a bind, as in the key bindings window.
    pub fn legend(self, bind: &str) -> Option<&'static str> {
        BUTTONS
            .iter()
            .find(|b| b.1 == bind)
            .map(|b| b.2[self as usize])
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}
impl Dir {
    fn button(key: i32) -> Option<Self> {
        Some(match key {
            11 => Self::Up,
            12 => Self::Down,
            13 => Self::Left,
            14 => Self::Right,
            _ => return None,
        })
    }
    /// Eight directions would only miss the next row.
    fn stick([x, y]: [f32; 2], held: bool) -> Option<Self> {
        let far = x.abs().max(y.abs());
        if far < if held { 0.4 } else { 0.6 } {
            return None;
        }
        Some(match (x.abs() > y.abs(), x > 0., y > 0.) {
            (true, true, _) => Self::Right,
            (true, false, _) => Self::Left,
            (false, _, true) => Self::Down,
            (false, _, false) => Self::Up,
        })
    }
    fn key(self) -> &'static str {
        match self {
            Self::Up => "Up",
            Self::Down => "Down",
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }
    fn step(self) -> [f32; 2] {
        match self {
            Self::Up => [0., -1.],
            Self::Down => [0., 1.],
            Self::Left => [-1., 0.],
            Self::Right => [1., 0.],
        }
    }
}

/// Which window has the controller. In the order in which events find them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Screen {
    #[default]
    None,
    #[cfg_attr(not(feature = "rooms"), allow(dead_code))]
    Chat,
    /// The question for a name at the first start.
    #[cfg_attr(not(feature = "rooms"), allow(dead_code))]
    Name,
    /// Linking Steam.
    #[cfg_attr(not(all(feature = "rooms", feature = "menu-web")), allow(dead_code))]
    Link,
    Hud,
    Browser,
    Account,
    Bindings,
    Console,
    Picker,
    Lab,
    Board,
    Watch,
}
/// One thing to point at.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Hud(hud::Hit),
    Browser(browser::Hit),
    Account(usize),
    Picker(picker::Hit),
    Lab(lab::Hit),
    Board(board::Hit),
}

const DELAY: u64 = 340_000_000;
const AGAIN: u64 = 85_000_000;

#[derive(Default)]
pub struct Pad {
    pub style: Option<Style>,
    pub name: String,
    /// Used last, rather than the mouse: show where it is and what it can do.
    pub active: bool,
    /// Around what it points at.
    pub focus: Option<Rect>,
    pub at: [f32; 2],
    pub sticks: [[f32; 2]; 2],
    screen: Screen,
    want: Option<Spot>,
    lost: u8,
    dpad: Option<Dir>,
    stick: Option<Dir>,
    next: u64,
    now: u64,
    pressed: bool,
    wheel: f32,
    mouse: Option<[f32; 2]>,
    /// Steam's keyboard is up. What it types is not a player at a keyboard.
    typing: bool,
    /// The question for a name is open and was noticed.
    #[cfg(feature = "rooms")]
    greeted: bool,
}
impl Pad {
    fn wake(&mut self) {
        self.mouse = None;
        self.typing = false;
        if !self.active {
            self.active = true;
            video::pointer(false);
        }
    }
    fn sleep(&mut self) {
        if self.active {
            self.active = false;
            self.focus = None;
            self.pressed = false;
            (self.dpad, self.stick) = (None, None);
            video::pointer(true);
        }
    }
    /// The mouse or the keyboard again. A mouse that only shivers is not used.
    fn other(&mut self, e: &Event) {
        match e.kind {
            5 => {
                let [x, y] = *self.mouse.get_or_insert([e.x, e.y]);
                if (e.x - x).hypot(e.y - y) > 6. {
                    self.sleep();
                }
            }
            6 | 8 => self.sleep(),
            2 if !self.typing && e.clicks == 0 => self.sleep(),
            9 => {
                (self.dpad, self.stick, self.pressed) = (None, None, false);
            }
            _ => (),
        }
    }
    fn forget(&mut self) {
        (self.want, self.focus, self.lost) = (None, None, 0);
        (self.dpad, self.stick, self.pressed) = (None, None, false);
        self.wheel = 0.;
    }
}

/// How far `to` is in that direction, or None if it is not there. What lies
/// straight ahead wins over what is nearer but off to the side.
fn distance(from: Rect, at: [f32; 2], to: Rect, dir: Dir) -> Option<f32> {
    let flip = matches!(dir, Dir::Up | Dir::Left);
    let axis = usize::from(matches!(dir, Dir::Up | Dir::Down));
    let span = |r: Rect, i: usize| [r[i], r[i] + r[i + 2]];
    let (mut a, mut b) = (span(from, axis), span(to, axis));
    if flip {
        (a, b) = ([-a[1], -a[0]], [-b[1], -b[0]]);
    }
    let overlap = 0.35 * (a[1] - a[0]).min(b[1] - b[0]);
    if b[0] + b[1] <= a[0] + a[1] + 2. || b[0] < a[1] - overlap {
        return None;
    }
    let (c, d) = (span(from, 1 - axis), span(to, 1 - axis));
    let gap = (c[0].max(d[0]) - c[1].min(d[1])).max(0.);
    let p = at[1 - axis];
    let aside = (d[0] - p).max(p - d[1]).max(0.);
    Some((b[0] - a[1]).max(0.) + 3. * gap + 0.3 * aside)
}

impl Console {
    /// Which controller there is now, if any. Also after a loading screen,
    /// where no window hears about it.
    pub fn pad_device(&mut self, style: Option<Style>, name: &str) {
        #[cfg(feature = "rooms")]
        if style.is_some() {
            self.pad_greet();
        }
        if self.pad.style == style && self.pad.name == name {
            return;
        }
        if let Some(style) = style {
            if self.pad.style.is_none() {
                self.log(&format!(
                    "Controller: {name}. {} opens the menu.",
                    style.label(START)
                ));
            }
        } else {
            self.log("Controller disconnected.");
            self.pad.sleep();
        }
        self.pad.style = style;
        self.pad.name = name.into();
        self.bindings.pad_changed(style);
        self.picker.revision = self.picker.revision.wrapping_add(1);
    }
    pub(super) fn pad_other(&mut self, e: &Event) {
        let was = self.pad.active;
        self.pad.other(e);
        if was != self.pad.active {
            self.picker.revision = self.picker.revision.wrapping_add(1);
        }
    }
    fn pad_wake(&mut self) {
        if !self.pad.active {
            self.picker.revision = self.picker.revision.wrapping_add(1);
        }
        self.pad.wake();
    }

    /// The button that opens and closes the menu, while a controller is used.
    pub(super) fn pad_menu_name(&self) -> Option<&'static str> {
        let style = self.pad.style.filter(|_| self.pad.active)?;
        Some(style.label(START))
    }
    /// The question at the first start is the first thing a player types, and
    /// on a Deck there is nothing to type it with unless this opens.
    #[cfg(feature = "rooms")]
    fn pad_greet(&mut self) {
        let open = (self.browser.as_ref()).is_some_and(|b| b.greeting.open);
        #[cfg(feature = "menu-web")]
        let open = open || (self.browser.as_ref()).is_some_and(|b| b.link.typing());
        if open && !self.pad.greeted {
            self.pad_text(self.pad_screen());
        } else if !open && self.pad.greeted {
            video::keyboard(None);
        }
        self.pad.greeted = open;
    }

    pub fn pad_screen(&self) -> Screen {
        #[cfg(feature = "rooms")]
        if self.picker.open && (self.browser.as_ref()).is_some_and(|b| b.greeting.open) {
            return Screen::Name;
        }
        #[cfg(all(feature = "rooms", feature = "menu-web"))]
        if self.picker.open && (self.browser.as_ref()).is_some_and(|b| b.link.open) {
            return Screen::Link;
        }
        #[cfg(feature = "rooms")]
        if self.room_draft.is_some() {
            return Screen::Chat;
        }
        if self.hud.open {
            Screen::Hud
        } else if self.bindings.open {
            Screen::Bindings
        } else if let (true, Some(b)) = (self.picker.open, &self.browser) {
            if b.account.open {
                Screen::Account
            } else {
                Screen::Browser
            }
        } else if self.visible {
            Screen::Console
        } else if self.picker.open {
            Screen::Picker
        } else if self.lab.open {
            Screen::Lab
        } else if self.board.pinned {
            Screen::Board
        } else if self.watch.open {
            Screen::Watch
        } else {
            Screen::None
        }
    }

    /// Buttons. Sticks are read once a frame, below.
    pub(super) fn pad_event(&mut self, e: &Event) {
        let button = Button::Pad(e.key);
        match e.kind {
            14 | 15 => {
                let shown = self.down("+showscores");
                self.held.retain(|(b, _)| !matches!(b, Button::Pad(_)));
                if shown && !self.down("+showscores") {
                    self.show_scores(false, false);
                }
                #[cfg(feature = "rooms")]
                self.swings.clear();
                self.pad.forget();
            }
            13 => {
                let shown = self.down("+showscores");
                self.held.retain(|(b, _)| *b != button);
                if shown && !self.down("+showscores") {
                    self.show_scores(false, false);
                }
                #[cfg(feature = "rooms")]
                if self.combat.is_some() && self.bound(e) == Some("+showscores") {
                    self.swings.event(&Event::new(3, "Tab"), false, false);
                }
                if Dir::button(e.key) == self.pad.dpad {
                    self.pad.dpad = None;
                }
                if e.key == A && std::mem::take(&mut self.pad.pressed) {
                    self.pad_mouse(7, 1, 1);
                }
            }
            12 => {
                self.pad_wake();
                let screen = self.pad_screen();
                if screen != Screen::None {
                    self.pad_menu(screen, e.key);
                } else {
                    self.pad_game(e, button);
                }
            }
            _ => (),
        }
    }
    fn pad_game(&mut self, e: &Event, button: Button) {
        // Like Escape, it opens the menu whatever is bound.
        if e.key == START {
            return self.toggle_picker();
        }
        #[cfg(feature = "rooms")]
        {
            if let Some(controls) = &mut self.spectator {
                let next = match e.key {
                    LB | 13 => Some(false),
                    RB | 14 => Some(true),
                    _ => None,
                };
                if let Some(next) = next {
                    return controls.switch(next);
                }
            }
            if self.combat.is_some() {
                // The match has its own board, and a vote on it.
                let key = match e.key {
                    _ if self.bound(e) == Some("+showscores") => Some("Tab"),
                    Y if self.swings.scores => Some("F"),
                    _ => None,
                };
                if let Some(key) = key {
                    self.swings.event(&Event::new(2, key), false, true);
                    return;
                }
            }
            if e.key == Y && self.cup_warmup() {
                crate::tournament::ready(self);
                return;
            }
        }
        let name = bind_name(e.key).unwrap_or_default();
        if let Some(cmd) = self.binds.get(name).cloned() {
            self.run_from(&cmd, &button);
        }
    }
    /// The moment before a race in which everybody says that they are ready.
    #[cfg(feature = "rooms")]
    pub fn cup_warmup(&self) -> bool {
        !self.captured()
            && (self.browser.as_ref())
                .and_then(|b| b.cup.room())
                .is_some_and(|m| m.phase == surf_rooms::cup::Phase::Warmup)
    }

    fn pad_key(&mut self, name: &str) {
        self.dispatch(&Event::new(2, name));
        self.dispatch(&Event::new(3, name));
    }
    fn pad_mouse(&mut self, kind: i32, button: i32, clicks: i32) {
        let mut e = Event::new(kind, "");
        (e.key, e.clicks) = (button, clicks);
        [e.x, e.y] = self.pad.at;
        self.dispatch(&e);
    }
    fn pad_wheel(&mut self, up: bool) {
        let mut e = Event::new(8, "");
        [e.x, e.y] = self.pad.at;
        e.dy = if up { 1. } else { -1. };
        self.mouse = self.pad.at;
        self.dispatch(&e);
    }
    fn pad_point(&mut self, at: [f32; 2]) {
        self.pad.at = at;
        self.pad_mouse(5, 0, 0);
    }

    fn pad_menu(&mut self, screen: Screen, key: i32) {
        self.pad_follow(screen);
        if let Some(dir) = Dir::button(key) {
            self.pad.dpad = Some(dir);
            self.pad.next = self.pad.now + DELAY;
            return self.pad_move(screen, dir);
        }
        match (screen, key) {
            (Screen::Watch, _) => self.pad_watch(key),
            (Screen::Bindings, _) => self.pad_bindings(key),
            (Screen::Chat | Screen::Console | Screen::Name | Screen::Link, A) => {
                self.pad_key("Return")
            }
            (Screen::Name | Screen::Link, X) => self.pad_key("Backspace"),
            (Screen::Console, X) => self.pad_key("Tab"),
            (_, START) => match screen {
                // The first menu has nothing behind it.
                Screen::Picker if self.picker.launch => (),
                Screen::Name | Screen::Link => (),
                Screen::Browser => self.browser_action(browser::Hit::Close),
                _ => self.pad_key("Escape"),
            },
            (_, B) => self.pad_back(screen),
            (_, A) => self.pad_press(screen),
            (Screen::Hud | Screen::Board, X) => self.pad_mouse(6, 3, 1),
            (Screen::Browser | Screen::Picker, X) => {
                if self.pad_query() {
                    let mut e = Event::new(2, "Backspace");
                    e.ctrl = 1;
                    self.dispatch(&e);
                }
            }
            (Screen::Board, BACK) => self.pad_key("Escape"),
            (Screen::Browser | Screen::Picker, BACK) => self.open_bindings(),
            (_, Y) => self.pad_text(screen),
            #[cfg(all(feature = "rooms", feature = "menu-web"))]
            (Screen::Browser | Screen::Picker, RS) if self.update_ready() => self.update_key = true,
            (_, LB | RB) => self.pad_tab(screen, key == RB),
            (_, LT | RT) => {
                self.pad_key(if key == LT { "PageUp" } else { "PageDown" });
                self.pad.want = self.pad_selected();
            }
            _ => (),
        }
    }
    /// One step back. Never out of the game: that takes the button for it.
    fn pad_back(&mut self, screen: Screen) {
        let root = self.picker.launch
            && match screen {
                Screen::Picker => true,
                Screen::Browser => self.browser.as_ref().is_some_and(|b| b.at_root()),
                _ => false,
            };
        if !root {
            self.pad_key("Escape");
        }
    }
    fn pad_press(&mut self, screen: Screen) {
        let Some(spot) = self.pad.want else {
            // In the HUD editor the pointer is free.
            if screen == Screen::Hud {
                self.pad.pressed = true;
                self.pad_mouse(6, 1, 1);
            }
            return;
        };
        // The list is still scrolling to it: something else is under the
        // pointer, and that is not what was chosen.
        if self.pad_spot(self.pad.at) != Some(spot) {
            if self.pad_row(spot) && self.pad_selected() == Some(spot) {
                self.pad_key("Return");
            }
            return;
        }
        match spot {
            Spot::Browser(browser::Hit::Search | browser::Hit::Lookup) => {
                self.pad_mouse(6, 1, 1);
                self.pad_mouse(7, 1, 1);
                self.pad_text(screen);
            }
            // What is pointed at is selected already, so one press starts it.
            _ if self.pad_row(spot) => {
                self.pad_mouse(6, 1, 2);
                self.pad_mouse(7, 1, 2);
            }
            _ => {
                self.pad.pressed = true;
                self.pad_mouse(6, 1, 1);
            }
        }
    }
    fn pad_tab(&mut self, screen: Screen, next: bool) {
        let turn = |i: usize, n: usize| (i + if next { 1 } else { n - 1 }) % n;
        match screen {
            Screen::Browser => {
                let b = self.browser.as_mut().unwrap();
                b.turn_page(next);
                self.pad.want = None;
            }
            Screen::Account => self.pad_key(if next { "Right" } else { "Left" }),
            Screen::Picker => {
                let mut e = Event::new(2, "Tab");
                e.ctrl = if next { 0 } else { 2 };
                self.dispatch(&e);
                self.pad.want = None;
            }
            Screen::Board => {
                let order: &[usize] = if self.board.has_ranked {
                    &[3, 0, 1, 2]
                } else {
                    &[0, 1, 2]
                };
                let now = order.iter().position(|&k| k == self.board.kind());
                let [x, y, w, h] = self.board.kinds[order[turn(now.unwrap_or(0), order.len())]];
                let old = std::mem::replace(&mut self.pad.at, [x + w / 2., y + h / 2.]);
                self.pad_mouse(6, 1, 1);
                self.pad_mouse(7, 1, 1);
                self.pad_point(old);
                self.pad.want = None;
            }
            Screen::Lab => self.pad_key(if next { "Right" } else { "Left" }),
            _ => (),
        }
    }
    /// Steam's keyboard for the field of this window. Elsewhere there is a real
    /// one.
    fn pad_text(&mut self, screen: Screen) {
        let field = match screen {
            #[cfg(feature = "rooms")]
            Screen::Chat => {
                let size = self.screen();
                self.room_draft.as_ref().map(|d| d.panel(size).input)
            }
            #[cfg(feature = "rooms")]
            Screen::Name => self.browser.as_ref().map(|b| b.greeting_card().field),
            #[cfg(all(feature = "rooms", feature = "menu-web"))]
            Screen::Link => (self.browser.as_ref())
                .filter(|b| b.link.typing())
                .map(|b| b.link_card().field),
            Screen::Browser => self.browser.as_mut().and_then(|b| b.search_field()),
            Screen::Picker => Some(self.picker.layout.search),
            Screen::Console => {
                let [x, y, w, h] = self.rect();
                Some([x, y + h - 50., w, 50.])
            }
            _ => None,
        };
        if let Some(field) = field {
            self.pad.typing = video::keyboard(Some(field));
        }
    }
    fn pad_query(&self) -> bool {
        match self.pad_screen() {
            Screen::Browser => (self.browser.as_ref()).is_some_and(|b| !b.query.is_empty()),
            Screen::Picker => !self.picker.query.is_empty(),
            _ => false,
        }
    }

    // The replay viewer has no pointer: every button is one of its keys.
    fn pad_watch(&mut self, key: i32) {
        let name = match key {
            A => "Space",
            B => "Escape",
            X => "Return",
            Y => "F",
            LB => ",",
            RB => ".",
            LT => "Home",
            RT => "End",
            START => return self.toggle_picker(),
            BACK => return self.run_from("+showscores", &Button::Pad(BACK)),
            _ => return,
        };
        self.pad_key(name);
    }
    fn pad_bindings(&mut self, key: i32) {
        use bindings::Mode;
        if self.bindings.pad_capture(key) {
            return;
        }
        let browse = self.bindings.mode == Mode::Browse;
        let (name, ctrl) = match key {
            A => ("Return", 0),
            B | START if browse => ("Return", 1),
            Y if browse => ("Escape", 0),
            B => ("Escape", 0),
            X => ("Delete", 0),
            LT => ("PageUp", 0),
            RT => ("PageDown", 0),
            LB | RB if browse => return self.bindings.turn_tab(),
            BACK if browse => return self.bindings.ask_defaults(),
            _ => return,
        };
        let mut e = Event::new(2, name);
        e.ctrl = ctrl;
        self.dispatch(&e);
    }

    fn pad_move(&mut self, screen: Screen, dir: Dir) {
        match screen {
            Screen::Bindings
            | Screen::Watch
            | Screen::Chat
            | Screen::Console
            | Screen::Name
            | Screen::Link => {
                return self.pad_key(dir.key());
            }
            Screen::Hud if self.pad.pressed => {
                // Something is being carried: fine steps, and no snapping.
                let [x, y] = self.pad.at;
                let [dx, dy] = dir.step();
                self.pad.at = [x + 2. * dx, y + 2. * dy];
                let mut e = Event::new(5, "");
                e.ctrl = 2;
                [e.x, e.y] = self.pad.at;
                return self.dispatch(&e);
            }
            _ => (),
        }
        let (Some(spot), Some(from)) = (self.pad.want, self.pad.focus) else {
            return self.pad_start();
        };
        // A list knows its next row, also when it has to scroll for it.
        let vertical = matches!(dir, Dir::Up | Dir::Down);
        if vertical && self.pad_row(spot) {
            let before = self.pad_selected();
            self.pad_key(dir.key());
            let after = self.pad_selected();
            if after != before {
                self.pad.want = after;
                self.pad.lost = 0;
                return self.pad_follow(screen);
            }
        }
        let at = self.pad.at;
        let best = self
            .pad_targets()
            .into_iter()
            .filter(|(s, _)| *s != spot && !(vertical && self.pad_row(*s) && self.pad_row(spot)))
            .filter_map(|(s, r)| Some((distance(from, at, r, dir)?, s, r)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, spot, rect)) = best {
            self.pad_go(spot, rect);
        } else if vertical {
            self.pad_wheel(dir == Dir::Up);
            self.pad.want = self.pad_spot(self.pad.at).or(self.pad.want);
        }
    }
    /// Point at it, at the same height or column where possible.
    fn pad_go(&mut self, spot: Spot, [x, y, w, h]: Rect) {
        // Into a list: back to where you were in it.
        if self.pad_row(spot)
            && let Some(chosen) = self.pad_selected()
            && chosen != spot
            && self.pad.want.is_none_or(|old| !self.pad_row(old))
            && let Some((_, rect)) = self.pad_targets().into_iter().find(|(s, _)| *s == chosen)
        {
            return self.pad_settle(chosen, rect);
        }
        self.pad_settle(spot, [x, y, w, h]);
        // Showing a row's picture and times is what selecting it is for.
        if self.pad_row(spot)
            && self.pad_selected() != Some(spot)
            && !matches!(spot, Spot::Board(_) | Spot::Account(_))
        {
            self.pad_mouse(6, 1, 1);
            self.pad_mouse(7, 1, 1);
        }
    }
    fn pad_settle(&mut self, spot: Spot, [x, y, w, h]: Rect) {
        self.pad.want = Some(spot);
        self.pad.lost = 0;
        let middle = [x + w / 2., y + h / 2.];
        let keep = self.pad.at[0].clamp(x + 0.1 * w, x + 0.9 * w);
        // A small thing may lie on top of a large one.
        let inner = (1..8)
            .flat_map(|i| (1..8).map(move |j| [x + w * i as f32 / 8., y + h * j as f32 / 8.]));
        let at = [[keep, middle[1]], middle]
            .into_iter()
            .chain(inner)
            .find(|&at| self.pad_spot(at) == Some(spot))
            .unwrap_or(middle);
        self.pad_point(at);
        self.pad.focus = Some(self.pad_outline(at, spot));
    }
    /// Where a window begins: at what is selected, or its first thing.
    fn pad_start(&mut self) {
        let targets = self.pad_targets();
        let chosen = self.pad_selected();
        let plain = |s: &Spot| {
            !matches!(
                s,
                Spot::Browser(
                    browser::Hit::Page(_)
                        | browser::Hit::Close
                        | browser::Hit::Players
                        | browser::Hit::Lab
                ) | Spot::Picker(picker::Hit::Close | picker::Hit::Bindings | picker::Hit::Hud)
                    | Spot::Board(board::Hit::Close)
                    | Spot::Lab(lab::Hit::Close)
                    | Spot::Hud(hud::Hit::Close)
            )
        };
        let found = targets
            .iter()
            .find(|(s, _)| Some(*s) == chosen)
            .or_else(|| {
                targets.iter().find(|(s, _)| {
                    matches!(
                        s,
                        Spot::Browser(
                            browser::Hit::Load | browser::Hit::Retry | browser::Hit::Back
                        ) | Spot::Lab(lab::Hit::Find | lab::Hit::Watch)
                    )
                })
            })
            .or_else(|| targets.iter().find(|(s, _)| plain(s)))
            .or_else(|| targets.first())
            .copied();
        match found {
            Some((spot, rect)) => self.pad_settle(spot, rect),
            None => self.pad.want = None,
        }
    }
    /// Lists scroll and windows change: stay on the thing, not on the place.
    fn pad_follow(&mut self, screen: Screen) {
        if matches!(
            screen,
            Screen::None
                | Screen::Bindings
                | Screen::Watch
                | Screen::Chat
                | Screen::Console
                | Screen::Name
                | Screen::Link
        ) {
            self.pad.focus = None;
            return;
        }
        if self.pad.pressed {
            return;
        }
        let Some(want) = self.pad.want else {
            if screen != Screen::Hud || self.pad.at == [0.; 2] {
                self.pad_start();
            }
            return;
        };
        if self.pad_spot(self.pad.at) == Some(want) {
            self.pad.lost = 0;
            self.pad.focus = Some(self.pad_outline(self.pad.at, want));
        } else if let Some((_, rect)) = self.pad_targets().into_iter().find(|(s, _)| *s == want) {
            self.pad_settle(want, rect);
        } else {
            // A list may still be on its way to it.
            self.pad.lost += 1;
            if self.pad.lost > 30 {
                self.pad_start();
            }
        }
    }

    /// What the sticks do in the menus, and everything that goes on while a
    /// button is held. Once a frame.
    pub fn pad_frame(&mut self, now: u64, seconds: f32, sticks: [[f32; 2]; 2]) {
        self.pad.now = now;
        self.pad.sticks = sticks;
        let screen = self.pad_screen();
        if screen != self.pad.screen {
            self.pad.screen = screen;
            self.pad.forget();
        }
        if screen == Screen::None {
            return;
        }
        let [left, right] = sticks;
        let held = self.pad.stick.is_some();
        let far = |[x, y]: [f32; 2]| x.hypot(y);
        if !self.pad.active {
            if far(left) < 0.6 && far(right) < 0.6 {
                return;
            }
            self.pad_wake();
        }
        if screen == Screen::Watch {
            return self.pad_fly(left);
        }
        self.pad_follow(screen);
        // Here the sticks only show what the settings do.
        let trying =
            screen == Screen::Bindings && self.bindings.page.open && self.bindings.pictures();
        if trying {
            self.pad.stick = None;
        } else if screen == Screen::Hud {
            if far(left) > 0.15 {
                let scale = self.screen()[1] / 800. * 900. * seconds * far(left);
                let [x, y] = self.pad.at;
                let [w, h] = self.screen();
                self.pad_point([
                    (x + left[0] * scale).clamp(0., w - 1.),
                    (y + left[1] * scale).clamp(0., h - 1.),
                ]);
                self.pad.want = self.pad_spot(self.pad.at);
                if self.pad.want.is_none() {
                    self.pad.focus = None;
                }
            }
        } else {
            let dir = Dir::stick(left, held);
            if dir != self.pad.stick {
                self.pad.stick = dir;
                if let Some(dir) = dir {
                    self.pad.next = now + DELAY;
                    self.pad_move(screen, dir);
                }
            }
        }
        if let Some(dir) = self.pad.dpad.or(self.pad.stick)
            && now >= self.pad.next
        {
            self.pad.next = now + AGAIN;
            self.pad_move(screen, dir);
        }
        if !trying {
            self.pad_scroll(screen, right, seconds);
        }
    }
    fn pad_scroll(&mut self, screen: Screen, [x, y]: [f32; 2], seconds: f32) {
        if screen == Screen::Browser
            && x.abs() > 0.2
            && let Some(b) = self.browser.as_mut()
            && b.page == rider::PAGE
        {
            b.yaw = (b.yaw + x * 200. * seconds).rem_euclid(360.);
            b.changed();
        }
        if y.abs() < 0.25 {
            self.pad.wheel = 0.;
            return;
        }
        self.pad.wheel += y * y.abs() * 14. * seconds;
        while self.pad.wheel.abs() >= 1. {
            let up = self.pad.wheel < 0.;
            self.pad.wheel += if up { 1. } else { -1. };
            self.pad_wheel(up);
            // The list moved under the pointer. Follow the selection where
            // there is one, else take what is here now.
            self.pad.want = match self.pad.want {
                Some(spot) if self.pad_row(spot) => self.pad_spot(self.pad.at).or(Some(spot)),
                old => old,
            };
            if screen == Screen::Bindings {
                break;
            }
        }
    }
    /// The left stick flies the viewer's free camera with the movement keys.
    fn pad_fly(&mut self, [x, y]: [f32; 2]) {
        for (i, (on, action)) in [
            (y < -0.5, "+forward"),
            (y > 0.5, "+back"),
            (x < -0.5, "+moveleft"),
            (x > 0.5, "+moveright"),
        ]
        .into_iter()
        .enumerate()
        {
            let entry = (Button::Pad(STICK + i as i32), action);
            let held = self.held.contains(&entry);
            if on && !held {
                self.held.push(entry);
            } else if !on && held {
                self.held.retain(|h| *h != entry);
            }
        }
    }

    /// What is under the pointer and worth stopping at.
    fn pad_spot(&self, at: [f32; 2]) -> Option<Spot> {
        self.pad_hits()(at)
    }
    /// What is at a point, prepared once for the many that are asked for.
    fn pad_hits(&self) -> impl Fn([f32; 2]) -> Option<Spot> {
        let screen = self.pad_screen();
        let hud = (screen == Screen::Hud).then(|| self.hud_hits());
        let lab = (screen == Screen::Lab).then(|| lab::Layout::new(self.windows.menu));
        move |at| match screen {
            Screen::Hud => match hud.as_ref()?(at[0], at[1]) {
                hud::Hit::None | hud::Hit::Panel | hud::Hit::Title => None,
                hit => Some(Spot::Hud(hit)),
            },
            Screen::Account => {
                let b = self.browser.as_ref()?;
                b.account.spot(at, self.screen()).map(Spot::Account)
            }
            Screen::Browser => {
                let b = self.browser.as_ref()?;
                match b.hit(at) {
                    browser::Hit::None | browser::Hit::Scroll => None,
                    // Anywhere beside an open drawer closes it.
                    browser::Hit::Players if !contains(b.layout.toggle, at[0], at[1]) => None,
                    hit => Some(Spot::Browser(hit)),
                }
            }
            Screen::Picker => match self.picker.hit(at[0], at[1]) {
                picker::Hit::None | picker::Hit::Scroll => None,
                hit => Some(Spot::Picker(hit)),
            },
            Screen::Lab => match lab.as_ref()?.hit(&self.lab, at[0], at[1]) {
                lab::Hit::None => None,
                hit => Some(Spot::Lab(hit)),
            },
            // Without a timer on the map there is nothing else to press.
            Screen::Board
                if self.board.legs.is_empty()
                    && self.board.kinds.iter().any(|&r| contains(r, at[0], at[1])) =>
            {
                None
            }
            Screen::Board => match self.board.hit(at[0], at[1]) {
                board::Hit::None | board::Hit::Legs | board::Hit::Rows => None,
                hit => Some(Spot::Board(hit)),
            },
            _ => None,
        }
    }
    /// Rows that the arrow keys walk through.
    fn pad_row(&self, spot: Spot) -> bool {
        match spot {
            #[cfg(feature = "rooms")]
            Spot::Browser(browser::Hit::Arena(_)) => true,
            Spot::Browser(
                browser::Hit::Map(_) | browser::Hit::Mission(browser::story::Action::Level(_)),
            )
            | Spot::Picker(picker::Hit::Row(_))
            | Spot::Lab(lab::Hit::Route(_))
            | Spot::Board(board::Hit::Row(_)) => true,
            Spot::Account(i) => i >= browser::account::ROW,
            _ => false,
        }
    }
    fn pad_selected(&self) -> Option<Spot> {
        match self.pad_screen() {
            Screen::Browser => (self.browser.as_ref()?).selected_hit().map(Spot::Browser),
            Screen::Account => (self.browser.as_ref()?)
                .account
                .selected_row()
                .map(Spot::Account),
            Screen::Picker if !self.picker.matches.is_empty() => {
                Some(Spot::Picker(picker::Hit::Row(self.picker.selected)))
            }
            Screen::Lab => Some(Spot::Lab(lab::Hit::Route(self.lab.selected))),
            Screen::Board if self.board.menu.is_some() => Some(Spot::Board(board::Hit::Menu(0))),
            Screen::Board if !self.board.lines.is_empty() => {
                Some(Spot::Board(board::Hit::Row(self.board.selected)))
            }
            _ => None,
        }
    }
    /// Ask the window, point by point. Once per press, not per frame.
    fn pad_targets(&self) -> Vec<(Spot, Rect)> {
        let spot_at = self.pad_hits();
        let [w, h] = self.screen();
        let [x, y, w, h] = match self.pad_screen() {
            Screen::Picker | Screen::Lab | Screen::Board => self.windows.menu,
            _ => [0., 0., w, h],
        };
        let k = (self.screen()[1] / 800.).max(1.);
        let k = if w < 1000. { 1. } else { k };
        let (dx, dy) = (14. * k, 8. * k);
        let mut found: Vec<(Spot, Rect)> = Vec::new();
        let mut last = 0;
        let mut py = y + dy / 2.;
        while py < y + h {
            let mut px = x + dx / 2.;
            while px < x + w {
                if let Some(spot) = spot_at([px, py]) {
                    if found.get(last).is_none_or(|(s, _)| *s != spot) {
                        last = (found.iter().position(|(s, _)| *s == spot)).unwrap_or_else(|| {
                            found.push((spot, [px, py, 0., 0.]));
                            found.len() - 1
                        });
                    }
                    let r = &mut found[last].1;
                    let right = (r[0] + r[2]).max(px);
                    r[0] = r[0].min(px);
                    (r[2], r[3]) = (right - r[0], py - r[1]);
                }
                px += dx;
            }
            py += dy;
        }
        for (_, r) in &mut found {
            *r = [r[0] - dx / 2., r[1] - dy / 2., r[2] + dx, r[3] + dy];
        }
        found
    }
    /// The exact edges of what is at this point.
    fn pad_outline(&self, [x, y]: [f32; 2], spot: Spot) -> Rect {
        let spot_at = self.pad_hits();
        let reach = |[dx, dy]: [f32; 2]| {
            let (mut far, mut step) = (0f32, 32f32);
            while step >= 1. && far < 8192. {
                let next = far + step;
                if spot_at([x + dx * next, y + dy * next]) == Some(spot) {
                    far = next;
                } else {
                    step *= 0.5;
                }
            }
            far
        };
        let [up, down, left, right] =
            [Dir::Up, Dir::Down, Dir::Left, Dir::Right].map(|d| reach(d.step()));
        [x - left, y - up, left + right + 1., up + down + 1.]
    }

    /// What the buttons do here. Empty in the game and with the mouse.
    pub fn pad_hints(&self) -> Vec<(i32, &'static str)> {
        if !self.pad.active {
            return vec![];
        }
        let screen = self.pad_screen();
        let row = self.pad.want.is_some_and(|s| self.pad_row(s));
        let mut out = vec![];
        match screen {
            Screen::None => return out,
            Screen::Bindings => return self.bindings.pad_hints(),
            Screen::Watch => {
                out.extend([
                    (A, "Pause"),
                    (LB, "Tick back"),
                    (RB, "Tick on"),
                    (Y, "Camera"),
                ]);
                if !self.watch.tas {
                    out.push((X, "Play from here"));
                }
                out.push((B, "Close"));
                return out;
            }
            #[cfg(all(feature = "rooms", feature = "menu-web"))]
            Screen::Link => {
                let Some(b) = &self.browser else { return out };
                // The captions name keys of the keyboard at their end.
                let word = |text: &'static str| text.split("  ").next().unwrap_or(text);
                out.extend(b.link.yes().map(|text| (A, word(text))));
                if b.link.typing() {
                    out.push((X, "Delete"));
                    if video::steam() {
                        out.push((Y, "Keyboard"));
                    }
                }
                out.push((B, word(b.link.no())));
                return out;
            }
            Screen::Chat | Screen::Name => {
                let [a, b] = match screen {
                    Screen::Chat => ["Send", "Close"],
                    _ => ["Save", "Play as a guest"],
                };
                return [(A, a), (Y, "Keyboard"), (B, b)]
                    .into_iter()
                    .filter(|&(key, _)| key != Y || video::steam())
                    .collect();
            }
            Screen::Console => {
                out.extend([(A, "Enter"), (X, "Complete")]);
                if video::steam() {
                    out.push((Y, "Keyboard"));
                }
                out.push((B, "Close"));
                return out;
            }
            Screen::Board if self.board.legs.is_empty() => return vec![(B, "Back")],
            Screen::Hud => {
                return vec![(A, "Select, hold to move"), (X, "Put back"), (B, "Done")];
            }
            _ => (),
        }
        out.push((
            A,
            match self.pad.want {
                Some(Spot::Board(board::Hit::Row(_))) => "Watch",
                _ if row && !matches!(screen, Screen::Lab | Screen::Account) => "Play",
                _ => "Select",
            },
        ));
        let root = self.picker.launch
            && (screen == Screen::Picker
                || self.browser.as_ref().is_some_and(|b| b.at_root()) && screen == Screen::Browser);
        if !root {
            out.push((B, "Back"));
        }
        if self.pad_query() {
            out.push((X, "Clear search"));
        } else if screen == Screen::Board {
            out.push((X, "More"));
        }
        if matches!(screen, Screen::Browser | Screen::Picker) {
            out.push((Y, "Search"));
        }
        out.push((
            RB,
            match screen {
                Screen::Browser => "Next page",
                Screen::Lab => "Camera",
                Screen::Board => "Next list",
                _ => "Next tab",
            },
        ));
        if matches!(screen, Screen::Browser | Screen::Picker) {
            out.push((BACK, "Controls"));
            #[cfg(all(feature = "rooms", feature = "menu-web"))]
            if self.update_ready() {
                out.push((RS, "Update"));
            }
            if root && screen == Screen::Browser {
                out.push((START, "Quit"));
            }
        }
        out
    }
    /// The updater's note names a key. With a controller it is a button, and
    /// that one only works in the menu.
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    pub fn pad_update(&self, text: &str) -> String {
        if !self.pad.active {
            return text.into();
        }
        let style = self.pad.style.unwrap_or_default();
        let button = style.label(RS);
        if matches!(self.pad_screen(), Screen::Browser | Screen::Picker) {
            text.replace("F8", button)
        } else {
            text.replace("F8", &format!("{}, then {button}", style.label(START)))
        }
    }
}

#[cfg(test)]
pub(in crate::console) mod tests;

// SPDX-License-Identifier: GPL-2.0-or-later
//! The viewer's bar at the bottom: buttons, the timeline and the keys. What
//! they do is in play/watch.rs.
use super::{Console, picker::Rect, window::contains};
use crate::video::Event;

pub const HEIGHT: f32 = 104.;
const WIDTH: f32 = 860.;
/// A space beside the HUD must be this wide to be used.
const LEAST: f32 = 620.;
const EDGE: f32 = 12.;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Hit {
    Close,
    Play,
    Slower,
    Faster,
    Camera,
    Line,
    Go,
    Save,
    #[default]
    None,
}

#[derive(Clone, Copy, Default)]
pub struct Layout {
    pub panel: Rect,
    pub close: Rect,
    pub play: Rect,
    pub slower: Rect,
    pub speed: Rect,
    pub faster: Rect,
    pub camera: Rect,
    /// The timeline: what is drawn. A click may miss it by a little.
    pub line: Rect,
    /// Play on from here, and only have a save of it.
    pub go: Rect,
    pub save: Rect,
}
impl Layout {
    /// In the widest space beside `pads`, or over them if none is enough.
    /// `hours`: the two times beside the timeline are that long.
    pub fn new([w, h]: [f32; 2], pads: &[Rect], hours: bool) -> Self {
        let times = if hours { 206. } else { 150. };
        let mut pads = pads
            .iter()
            .filter(|p| p[2] > 0. && p[1] + p[3] > h - 2. * EDGE - HEIGHT)
            .map(|p| [p[0], p[0] + p[2]])
            .collect::<Vec<_>>();
        pads.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut gap = [0.; 2];
        let mut from = 0f32;
        for [left, right] in pads.into_iter().chain([[w, w]]) {
            if left - from > gap[1] - gap[0] {
                gap = [from, left];
            }
            from = from.max(right);
        }
        if gap[1] - gap[0] < LEAST {
            gap = [0., w];
        }
        let width = WIDTH.min(gap[1] - gap[0] - 2. * EDGE);
        let x = ((w - width) * 0.5)
            .clamp(gap[0] + EDGE, gap[1] - EDGE - width)
            .round();
        let y = h - EDGE - HEIGHT;
        let top = y + 10.;
        let end = x + width - EDGE;
        let button = |from: f32, w: f32| [from, top, w, 28.];
        let close = button(end - 30., 30.);
        let camera = button(close[0] - 6. - 108., 108.);
        let faster = button(camera[0] - 14. - 28., 28.);
        let speed = button(faster[0] - 54., 54.);
        let slower = button(speed[0] - 28., 28.);
        let play = [x + EDGE, y + 44., 36., 26.];
        let from = play[0] + play[2] + 16.;
        let go = [end - 124., y + 74., 124., 24.];
        let save = [go[0] - 6. - 88., go[1], 88., go[3]];
        Self {
            panel: [x, y, width, HEIGHT],
            close,
            play,
            slower,
            speed,
            faster,
            camera,
            line: [from, y + 51., end - times - from, 12.],
            go,
            save,
        }
    }
    fn hit(&self, x: f32, y: f32) -> Hit {
        let [a, b, w, h] = self.line;
        [
            (self.close, Hit::Close),
            (self.play, Hit::Play),
            (self.slower, Hit::Slower),
            (self.faster, Hit::Faster),
            (self.camera, Hit::Camera),
            (self.go, Hit::Go),
            (self.save, Hit::Save),
            ([a - 6., b - 8., w + 12., h + 16.], Hit::Line),
        ]
        .into_iter()
        .find(|(r, _)| contains(*r, x, y))
        .map_or(Hit::None, |(_, hit)| hit)
    }
}

pub const SPEEDS: [f32; 7] = [0.1, 0.25, 0.5, 1., 2., 4., 8.];

pub struct Bar {
    pub open: bool,
    /// A Finder line uses the same controls but has no playable snapshot.
    pub tas: bool,
    pub can_submit: bool,
    last_input: Option<std::time::Instant>,
    pub(crate) hidden: bool,
    /// The right button is held: the mouse turns the free camera.
    pub look: bool,
    pub hover: Hit,
    /// Where on the timeline the pointer is.
    pub pointed: Option<f32>,
    drag: bool,
    speed: usize,
    /// The key and the mouse display, as last drawn.
    pub pads: [Rect; 2],
    /// The run shown takes an hour or more.
    pub hours: bool,
    /// It is the player's own, to go back in.
    pub own: bool,
}
impl Default for Bar {
    fn default() -> Self {
        Self {
            open: false,
            tas: false,
            can_submit: false,
            last_input: None,
            hidden: false,
            look: false,
            hover: Hit::None,
            pointed: None,
            drag: false,
            speed: 3,
            pads: Default::default(),
            hours: false,
            own: false,
        }
    }
}

impl Bar {
    fn wake(&mut self) {
        self.last_input = Some(std::time::Instant::now());
        self.hidden = false;
    }
    pub(crate) fn idle(&mut self, paused: bool) {
        self.hidden = self.tas
            && !paused
            && !self.drag
            && self.hover == Hit::None
            && self
                .last_input
                .is_some_and(|t| t.elapsed().as_secs_f32() >= 2.7);
    }
    pub(super) fn release(&mut self) {
        self.wake();
        (self.look, self.drag) = (false, false);
        (self.hover, self.pointed) = (Hit::None, None);
    }
    /// A run is shown, or no longer.
    pub fn show(&mut self, open: bool) {
        if self.open != open || self.tas {
            *self = Self {
                open,
                pads: self.pads,
                ..Self::default()
            };
        }
    }
}

impl Console {
    pub(crate) fn show_tas(&mut self, visible: bool, rate: f32) {
        if visible != self.watch.tas {
            self.release();
            self.watch.show(visible);
            self.watch.tas = visible;
            self.watch.wake();
        }
        if visible {
            self.watch.speed = SPEEDS.iter().position(|&s| s == rate).unwrap_or(3);
        }
    }
    pub fn watch_layout(&self) -> Layout {
        Layout::new(self.screen(), &self.watch.pads, self.watch.hours)
    }

    pub(super) fn close_watch(&mut self) {
        self.actions.push_back("viewer close".into());
    }

    fn change_speed(&mut self, up: bool) {
        let s = &mut self.watch.speed;
        *s = if up {
            (*s + 1).min(SPEEDS.len() - 1)
        } else {
            s.saturating_sub(1)
        };
        self.actions
            .push_back(format!("viewer speed {}", SPEEDS[*s]));
    }

    pub(super) fn watch_event(&mut self, e: &Event, name: &str) {
        let hidden = self.watch.hidden;
        if matches!(e.kind, 2 | 5 | 6 | 8) {
            self.watch.wake();
        }
        // A click that reveals a hidden transport must never submit a time.
        if hidden && e.kind == 6 && e.key == 1 {
            return;
        }
        let send = |c: &mut Self, what: &str| c.actions.push_back(format!("viewer {what}"));
        match e.kind {
            2 | 3 => self.watch_key(e, name),
            6 | 7 if e.key == 3 => {
                // Look around as long as the button is held.
                self.watch.look = e.kind == 6;
                (self.watch.hover, self.watch.pointed) = (Hit::None, None);
            }
            5..=7 if !self.watch.look => {
                let l = self.watch_layout();
                let [x, _, w, _] = l.line;
                let along = ((e.x - x) / w).clamp(0., 1.);
                self.watch.hover = if self.watch.drag {
                    Hit::Line
                } else {
                    l.hit(e.x, e.y)
                };
                let on = self.watch.hover == Hit::Line;
                self.watch.pointed = on.then_some(along);
                if self.watch.drag && e.kind != 6 {
                    send(self, &format!("to {along}"));
                    self.watch.drag = e.kind == 5;
                }
                if e.kind == 6 && e.key == 1 {
                    match self.watch.hover {
                        Hit::Close => self.close_watch(),
                        Hit::Play => send(self, "pause"),
                        Hit::Slower => self.change_speed(false),
                        Hit::Faster => self.change_speed(true),
                        Hit::Camera => send(self, "camera"),
                        Hit::Go if self.watch.tas => {
                            if self.watch.can_submit {
                                self.actions.push_back("surfline submit".into());
                            }
                        }
                        Hit::Save if self.watch.tas => send(self, "replay"),
                        Hit::Go => send(self, "go"),
                        Hit::Save => send(self, "save"),
                        Hit::Line => {
                            self.watch.drag = true;
                            send(self, &format!("to {along}"));
                        }
                        Hit::None => {}
                    }
                }
            }
            8 if e.dy != 0. && self.watch.own => {
                send(self, &format!("tick {}", e.dy.signum() * 10.));
            }
            8 if e.dy != 0. => send(self, &format!("skip {}", e.dy.signum())),
            _ => {}
        }
    }

    fn watch_key(&mut self, e: &Event, name: &str) {
        let button = super::Button::Key(e.key);
        if e.kind == 3 {
            let shown = self.down("+showscores");
            self.held.retain(|(owner, _)| *owner != button);
            if shown && !self.down("+showscores") {
                self.show_scores(false, false);
            }
            return;
        }
        // Keys that repeat while they are held.
        let step = match name {
            "left" => Some("skip -5"),
            "right" => Some("skip 5"),
            "," => Some("tick -1"),
            "." => Some("tick 1"),
            _ => None,
        };
        if let Some(step) = step {
            return self.actions.push_back(format!("viewer {step}"));
        }
        if e.clicks != 0 {
            return;
        }
        match name {
            "escape" => return self.close_watch(),
            "space" => return self.actions.push_back("viewer pause".into()),
            "home" => return self.actions.push_back("viewer to 0".into()),
            "end" => return self.actions.push_back("viewer to 1".into()),
            "up" => return self.change_speed(true),
            "down" => return self.change_speed(false),
            "f" => return self.actions.push_back("viewer camera".into()),
            "return" | "keypadenter" | "r" if self.watch.tas => {
                return self.actions.push_back("viewer replay".into());
            }
            "return" | "keypadenter" => {
                return self.actions.push_back("viewer go".into());
            }
            _ => {}
        }
        // Back and forth, flying the camera, and what is still held when play
        // goes on from here.
        const HELD: [&str; 11] = [
            "+forward",
            "+back",
            "+moveleft",
            "+moveright",
            "+moveup",
            "+movedown",
            "+speed",
            "+jump",
            "+duck",
            "+left",
            "+right",
        ];
        // What means the same everywhere. Never what would start something in the
        // game underneath.
        const SAME: [&str; 7] = [
            "surflab",
            "+showscores",
            "screenshot",
            "quit",
            "keybinds",
            "mapmenu",
            "toggle cl_showfps 0 1 2",
        ];
        let Some(cmd) = self.binds.get(&super::event_key(e, name)).cloned() else {
            return;
        };
        match cmd.as_str() {
            "sl_save" | "savepos" | "sl_load" | "loadpos" | "+sl_hold" | "rewind"
                if self.watch.tas => {}
            // The save keys work as in the game: one more, or back to the last.
            "sl_save" | "savepos" => self.actions.push_back("viewer save".into()),
            "sl_load" | "loadpos" => self.actions.push_back("sl_load".into()),
            "+sl_hold" => {
                self.held.push((button, "+sl_hold"));
                self.actions.push_back("sl_load".into());
            }
            "rewind" => self.actions.push_back("rewind".into()),
            cmd if SAME.contains(&cmd) => self.run_from(cmd, &button),
            cmd => {
                if let Some(action) = HELD.iter().find(|k| **k == cmd) {
                    self.held.push((button, action));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;

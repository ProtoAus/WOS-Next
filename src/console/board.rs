// SPDX-License-Identifier: GPL-2.0-or-later
//! The times of this map, on the key of +showscores. Held, it is only a look
//! and the mouse stays with the game. A short press, or a right click while it
//! is held, keeps it open with the pointer. A page of the menus' window.
mod guide;
mod tas;
use super::{
    Console,
    picker::Rect,
    window::{INSET, TEXT, close},
};
use crate::{
    course::Kind,
    play::{Game, board::Row, saves::clock, tas::Submission},
    video::Event,
};
use std::time::{Duration, Instant};

/// Pressed for less than this, it stays.
const TAP: Duration = Duration::from_millis(250);
const HEAD: f32 = super::window::HEADER + 8.;
const FOOTER: f32 = 40.;
const ROW: f32 = 26.;
/// Width of the list of stages.
const SIDE: f32 = 176.;
pub const KINDS: [&str; 3] = ["Clean", "Segmented", "TAS"];

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Hit {
    Close,
    Kind(usize),
    Guide(usize),
    Submit,
    Leg(usize),
    Row(usize),
    /// An entry of a row's menu.
    Menu(usize),
    /// The bars beside the stages and the times.
    Legs,
    Rows,
    #[default]
    None,
}

/// A stretch of rows that may be longer than its space.
#[derive(Clone, Copy, Default)]
pub struct List {
    pub rect: Rect,
    pub row: f32,
    pub rows: usize,
    pub first: usize,
    pub n: usize,
}
impl List {
    fn place(&mut self, rect: Rect) {
        self.rect = rect;
        self.rows = ((rect[3] / ROW).floor() as usize).max(1);
        self.row = rect[3] / self.rows as f32;
        self.scroll(self.first);
    }
    fn scroll(&mut self, first: usize) {
        self.first = first.min(self.n.saturating_sub(self.rows));
    }
    fn show(&mut self, i: usize) {
        self.scroll(self.first.clamp((i + 1).saturating_sub(self.rows), i));
    }
    pub fn track(&self) -> Rect {
        let [x, y, w, h] = self.rect;
        [x + w + 1., y, 12., h]
    }
    pub fn thumb(&self) -> (f32, f32) {
        let [_, top, _, height] = self.rect;
        let h = (height * self.rows as f32 / self.n.max(self.rows) as f32)
            .max(30.)
            .min(height);
        let last = self.n.saturating_sub(self.rows).max(1);
        (top + (height - h) * self.first as f32 / last as f32, h)
    }
    fn at(&self, x: f32, y: f32) -> Option<usize> {
        super::window::contains(self.rect, x, y)
            .then(|| self.first + (((y - self.rect[1]) / self.row) as usize).min(self.rows - 1))
            .filter(|&i| i < self.n)
    }
    /// Where row i is on the screen.
    pub fn slot(&self, i: usize) -> Rect {
        let [x, y, w, _] = self.rect;
        let edge = |i: usize| (y + (i - self.first) as f32 * self.row).round();
        [x, edge(i) + 1., w, edge(i + 1) - edge(i) - 2.]
    }
    pub fn shown(&self) -> std::ops::Range<usize> {
        self.first..(self.first + self.rows).min(self.n)
    }
}

/// What a right click on a row offers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Offer {
    Watch,
    Show,
    Hide,
    /// All of them, if there are more.
    HideAll,
}
impl Offer {
    pub fn text(self) -> &'static str {
        match self {
            Self::Watch => "Watch",
            Self::Show => "Show demoline",
            Self::Hide => "Hide demoline",
            Self::HideAll => "Hide all demolines",
        }
    }
}
pub struct Menu {
    /// Of which row.
    pub line: usize,
    pub rect: Rect,
    pub offers: Vec<Offer>,
}
impl Menu {
    pub const WIDTH: f32 = 190.;
    pub const ROW: f32 = 30.;
    /// Around its entries.
    pub const EDGE: f32 = 5.;
    pub fn slot(&self, i: usize) -> Rect {
        let [x, y, w, _] = self.rect;
        let top = y + Self::EDGE + i as f32 * Self::ROW;
        [x + Self::EDGE, top, w - 2. * Self::EDGE, Self::ROW]
    }
}

pub struct Leg {
    pub leg: (usize, usize),
    pub name: String,
    pub best: Option<String>,
}
#[derive(Clone, Copy)]
pub enum Replay {
    Player(Row),
    Tas(usize),
}
pub struct Line {
    pub replay: Replay,
    pub player: String,
    pub time: String,
    pub behind: String,
    pub parts: String,
    pub date: [String; 2],
    pub playable: bool,
    /// The colour of its line in the world.
    pub demoline: Option<[f32; 3]>,
}

#[derive(Default)]
pub struct Board {
    pub open: bool,
    /// Open without the key, with the pointer.
    pub pinned: bool,
    since: Option<Instant>,
    pub revision: u64,
    pub panel: Rect,
    pub kinds: [Rect; 3],
    pub tas: bool,
    pub submit: Option<Rect>,
    pub submission: Submission,
    pub side: List,
    pub list: List,
    /// The line with the column names.
    pub names: f32,
    pub legs: Vec<Leg>,
    pub leg: usize,
    pub segmented: bool,
    pub lines: Vec<Line>,
    pub selected: usize,
    pub hover: Hit,
    pub menu: Option<Menu>,
    pub(super) drag: Option<(Hit, f32)>,
    /// Why the last click did nothing.
    pub note: Option<String>,
    pub guide: guide::Guide,
    /// Still reading the folder, or no courses here at all.
    pub empty: &'static str,
    /// So many lines are shown in the world.
    demolines: usize,
    // What the lines were made from.
    seen: Option<(u64, u64, usize, bool, bool, u64)>,
    // Go to the leg being flown, at the next look.
    fresh: bool,
}

pub fn leg_name((track, stage): (usize, usize)) -> String {
    match (track, stage) {
        (0, 0) => "Main".into(),
        (0, n) => format!("Stage {n}"),
        (n, _) => format!("Bonus {n}"),
    }
}

/// "30 Dec 2026" and "14:05", where the player is.
pub fn date(unix: u64) -> [String; 2] {
    #[repr(C)]
    #[derive(Default)]
    struct DateTime {
        year: i32,
        month: i32,
        day: i32,
        hour: i32,
        minute: i32,
        second: i32,
        nanosecond: i32,
        day_of_week: i32,
        utc_offset: i32,
    }
    unsafe extern "C" {
        fn SDL_TimeToDateTime(ns: i64, out: *mut DateTime, local: bool) -> bool;
    }
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut d = DateTime::default();
    let ns = i64::try_from(unix)
        .unwrap_or(0)
        .saturating_mul(1_000_000_000);
    let month = |m: i32| MONTHS.get((m - 1) as usize);
    if unsafe { SDL_TimeToDateTime(ns, &mut d, true) }
        && let Some(month) = month(d.month)
    {
        [
            format!("{} {month} {}", d.day, d.year),
            format!("{:02}:{:02}", d.hour, d.minute),
        ]
    } else {
        ["--".into(), String::new()]
    }
}

/// "+4.250", "+1:04.250"; from an hour on without the thousandths.
fn behind(seconds: f64) -> String {
    match seconds {
        s if s <= 0. => String::new(),
        s if s < 60. => format!("+{s:.3}"),
        s if s < 3600. => format!("+{}", clock(s)),
        s => {
            let text = clock(s.floor());
            format!("+{}", text.split('.').next().unwrap_or(""))
        }
    }
}

impl Board {
    pub(super) fn layout(&mut self, panel: Rect) {
        let [x, y, w, h] = panel;
        self.panel = panel;
        let (left, right) = (x + INSET, x + w - INSET);
        let top = y + HEAD;
        let bottom = y + h - FOOTER - self.guide.height();
        self.side
            .place([left, top, SIDE - 14., (bottom - top).max(1.)]);
        let from = left + SIDE + 8.;
        let width = ((right - from - 206.) * 0.5).clamp(83., 104.);
        self.kinds = [
            [from, top, width, 30.],
            [from + width + 6., top, width, 30.],
            [from + 2. * width + 12., top, 61., 30.],
        ];
        let start = from + 2. * width + 80.;
        self.submit =
            (right - start >= 68.).then_some([start, top, (right - start).min(127.), 30.]);
        self.names = top + 52.;
        let rows = top + 60.;
        self.list
            .place([from, rows, right - 14. - from, (bottom - rows).max(1.)]);
        self.menu = None;
        self.release();
        self.touch();
    }
    fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    pub(super) fn release(&mut self) {
        self.drag = None;
        if self.hover != Hit::None {
            self.hover = Hit::None;
            self.touch();
        }
    }
    /// Another map has other stages. The kind of times stays chosen.
    pub(super) fn leave_level(&mut self) {
        *self = Self {
            revision: self.revision.wrapping_add(1),
            segmented: self.segmented,
            tas: self.tas,
            ..Self::default()
        };
    }
    pub(super) fn close(&mut self) {
        (self.open, self.pinned, self.since) = (false, false, None);
        (self.note, self.menu) = (None, None);
        self.release();
    }

    /// Beside the pointer, inside the window.
    pub(crate) fn open_menu(&mut self, i: usize, [x, y]: [f32; 2]) {
        if self.tas {
            return;
        }
        self.select(i);
        self.hover = Hit::Row(i);
        self.note = None;
        let Some(l) = self.lines.get(i).filter(|l| l.playable) else {
            return;
        };
        let mut offers = vec![Offer::Watch];
        offers.push(match l.demoline {
            Some(_) => Offer::Hide,
            None => Offer::Show,
        });
        if self.demolines > usize::from(l.demoline.is_some()) {
            offers.push(Offer::HideAll);
        }
        let h = offers.len() as f32 * Menu::ROW + 2. * Menu::EDGE;
        let [left, top, w, height] = self.panel;
        let x = x.min(left + w - Menu::WIDTH - 8.).max(left);
        let y = y.min(top + height - h - 8.).max(top);
        self.menu = Some(Menu {
            line: i,
            rect: [x.round(), y.round(), Menu::WIDTH, h],
            offers,
        });
    }

    fn select(&mut self, i: usize) {
        self.selected = i.min(self.list.n.saturating_sub(1));
        self.list.show(self.selected);
        self.hover = Hit::None;
    }
    fn pick_leg(&mut self, i: usize) {
        self.leg = i.min(self.legs.len().saturating_sub(1));
        self.side.show(self.leg);
        (self.selected, self.list.first) = (0, 0);
        self.note = None;
    }
    fn pick_kind(&mut self, i: usize) {
        self.segmented = i == 1;
        self.tas = i == 2;
        self.seen = None;
        self.menu = None;
        self.touch();
        (self.selected, self.list.first) = (0, 0);
        self.note = None;
    }

    fn hit(&self, x: f32, y: f32) -> Hit {
        let inside = |r| super::window::contains(r, x, y);
        if let Some(m) = &self.menu {
            let on = (0..m.offers.len()).find(|&i| inside(m.slot(i)));
            return on.map_or(Hit::None, Hit::Menu);
        }
        if inside(close(self.panel)) {
            return Hit::Close;
        }
        if let Some((_, hit, _)) = self
            .guide_buttons()
            .into_iter()
            .find(|(r, _, _)| inside(*r))
        {
            return hit;
        }
        if self.submission == Submission::Ready && self.submit.is_some_and(inside) {
            return Hit::Submit;
        }
        if let Some(i) = self.kinds.iter().position(|&r| inside(r)) {
            return Hit::Kind(i);
        }
        for (list, bar) in [(&self.side, Hit::Legs), (&self.list, Hit::Rows)] {
            if list.n > list.rows && inside(list.track()) {
                return bar;
            }
        }
        if let Some(i) = self.side.at(x, y) {
            return Hit::Leg(i);
        }
        self.list.at(x, y).map_or(Hit::None, Hit::Row)
    }
    fn bar(&mut self, hit: Hit) -> &mut List {
        match hit {
            Hit::Legs => &mut self.side,
            _ => &mut self.list,
        }
    }

    /// The row to watch, if that is what the event asked for.
    fn handle(&mut self, e: &Event, key: &str) -> Hit {
        let old = (self.hover, self.selected, self.leg, self.segmented);
        let firsts = (self.side.first, self.list.first);
        let menu = self.menu.is_some();
        let mut done = Hit::None;
        // Anything but the pointer on its way to an entry ends the menu.
        if menu && matches!(e.kind, 2 | 6 | 8) {
            self.hover = self.hit(e.x, e.y);
            let entry = self.hover;
            let row = self.menu.take().map(|m| m.line);
            self.touch();
            if e.kind != 6 || e.key != 3 {
                if e.kind == 6 && e.key == 1 && entry != Hit::None {
                    done = entry;
                }
                self.hover = row.map_or(Hit::None, Hit::Row);
                return done;
            }
        }
        match e.kind {
            2 => match key {
                "up" => self.select(self.selected.saturating_sub(1)),
                "down" => self.select(self.selected + 1),
                "pageup" => self.select(self.selected.saturating_sub(self.list.rows)),
                "pagedown" => self.select(self.selected + self.list.rows),
                "home" => self.select(0),
                "end" => self.select(self.list.n),
                "left" => self.pick_leg(self.leg.saturating_sub(1)),
                "right" => self.pick_leg(self.leg + 1),
                "s" if e.clicks == 0 => self.pick_kind(usize::from(!self.segmented && !self.tas)),
                "t" if e.clicks == 0 => self.pick_kind(if self.tas { 0 } else { 2 }),
                _ if e.clicks == 0 && self.guide_key(key) != Hit::None => {
                    done = self.guide_key(key)
                }
                "return" | "enter" | "keypadenter" if e.clicks == 0 => {
                    done = Hit::Row(self.selected);
                }
                _ => {}
            },
            5..=7 => {
                let release = e.kind == 7 && e.key == 1;
                if let Some((bar, offset)) = self.drag
                    && (e.kind == 5 || release)
                {
                    let list = self.bar(bar);
                    let [_, top, _, height] = list.track();
                    let room = (height - list.thumb().1).max(1.);
                    let part = (e.y - top - offset) / room;
                    let last = list.n.saturating_sub(list.rows) as f32;
                    list.scroll((part * last).round() as usize);
                    if release {
                        self.drag = None;
                    }
                }
                self.hover = self.hit(e.x, e.y);
                if let (6, 3, Hit::Row(i)) = (e.kind, e.key, self.hover) {
                    self.open_menu(i, [e.x, e.y]);
                    self.touch();
                }
                if e.kind == 6 && e.key == 1 {
                    match self.hover {
                        bar @ (Hit::Legs | Hit::Rows) => {
                            let list = self.bar(bar);
                            let (top, h) = list.thumb();
                            if e.y < top {
                                list.scroll(list.first.saturating_sub(list.rows));
                            } else if e.y >= top + h {
                                list.scroll(list.first + list.rows);
                            } else {
                                self.drag = Some((bar, e.y - top));
                            }
                        }
                        Hit::Leg(i) => self.pick_leg(i),
                        Hit::Kind(i) => self.pick_kind(i),
                        Hit::Row(i) => {
                            self.select(i);
                            done = Hit::Row(i);
                        }
                        other => done = other,
                    }
                }
            }
            8 if e.dy != 0. => {
                let [x, _, w, _] = self.side.rect;
                let side = (x..x + w + 14.).contains(&e.x);
                let list = self.bar(if side { Hit::Legs } else { Hit::Rows });
                let by = (-3. * e.dy).round() as isize;
                list.scroll(list.first.saturating_add_signed(by));
                self.hover = Hit::None;
            }
            _ => {}
        }
        if old != (self.hover, self.selected, self.leg, self.segmented)
            || firsts != (self.side.first, self.list.first)
        {
            self.touch();
        }
        done
    }

    /// Before each drawing: bring in new times, or another stage's.
    pub fn sync(&mut self, g: &Game) {
        let Some(course) = &g.course else {
            self.empty = "This map has no timer, so there are no times.";
            return;
        };
        if self.legs.is_empty() {
            let legs = course.legs().into_iter();
            self.legs = legs
                .map(|leg| Leg {
                    leg,
                    name: leg_name(leg),
                    best: None,
                })
                .collect();
            self.side.n = self.legs.len();
        }
        if std::mem::take(&mut self.fresh) {
            let a = course.attempt();
            let (track, stage) = a.leg();
            let now = match (track, a.single()) {
                (0, true) => (0, stage),
                (0, false) => (0, 0),
                _ => (track, 0),
            };
            let now = g
                .finder
                .target
                .filter(|_| self.tas)
                .map_or(now, |t| t.leg());
            if let Some(i) = self.legs.iter().position(|l| l.leg == now)
                && i != self.leg
            {
                self.pick_leg(i);
            }
            self.side.show(self.leg);
        }
        let lines = &g.demolines;
        let submission = g.submission();
        if self.submission != submission {
            self.submission = submission;
            self.touch();
        }
        let key = (
            g.times.revision,
            lines.revision,
            self.leg,
            self.segmented,
            self.tas,
            g.tas.revision,
        );
        if self.seen == Some(key) {
            return;
        }
        self.seen = Some(key);
        if self.tas {
            self.sync_tas(g, self.legs[self.leg].leg);
            return;
        }
        let kind = [Kind::Clean, Kind::Segmented][usize::from(self.segmented)];
        for l in &mut self.legs {
            let rows = g.times.rows(l.leg, kind);
            l.best = rows.first().map(|r| clock(r.time.seconds));
        }
        let leg = self.legs[self.leg].leg;
        self.lines = g
            .times
            .rows(leg, kind)
            .into_iter()
            .map(|row| {
                let f = &g.times.files[row.file];
                let shown = lines.shows(f.which(&row.time, row.tick));
                Line {
                    demoline: shown.map(|i| lines.colour(i, None)),
                    player: f.head.player.clone(),
                    time: clock(row.time.seconds),
                    behind: behind(row.behind),
                    parts: match row.time.kind {
                        Kind::Clean => String::new(),
                        _ => row.time.segments.to_string(),
                    },
                    date: date(row.time.at),
                    playable: f.playable && g.times.same_map(f),
                    replay: Replay::Player(row),
                }
            })
            .collect();
        self.empty = if !g.times.ready() {
            "Reading the times..."
        } else if self.segmented {
            "No runs with saves here yet."
        } else {
            "No times here yet."
        };
        self.demolines = lines.lines.len();
        self.finish_list();
    }
    fn finish_list(&mut self) {
        self.list.n = self.lines.len();
        self.menu = None;
        self.select(self.selected);
        self.list.scroll(self.list.first);
        self.side.scroll(self.side.first);
        self.touch();
    }
}

impl Console {
    /// The key of +showscores went down or up.
    pub(super) fn show_scores(&mut self, down: bool, typed: bool) {
        let b = &mut self.board;
        if !down {
            // Let go: a short press keeps it.
            let Some(since) = b.since.take().filter(|_| !b.pinned) else {
                return;
            };
            if since.elapsed() < TAP {
                self.pin_board();
            } else {
                b.close();
            }
            return;
        }
        if b.open || self.level.is_empty() {
            return;
        }
        self.hud.close();
        b.layout(self.windows.menu);
        b.open = true;
        b.fresh = !self.watch.open || self.watch.tas;
        b.since = Some(Instant::now());
        b.touch();
        if typed {
            self.visible = false;
            self.pin_board();
        }
    }
    pub(super) fn pin_board(&mut self) {
        let b = &mut self.board;
        (b.pinned, b.since) = (true, None);
        b.touch();
        // Keys held now belong to the menu: nothing may stay pressed.
        self.release();
    }
    /// A run is shown: the list makes room for it.
    pub fn board_done(&mut self) {
        self.board.close();
        self.release();
    }
    /// A run could not be shown.
    pub fn board_failed(&mut self, why: &str) {
        let b = &mut self.board;
        if !b.open {
            b.layout(self.windows.menu);
            b.open = true;
            self.pin_board();
        }
        self.board.note = Some(why.to_owned());
        self.board.touch();
    }
    /// Something to say, if the list is there to say it.
    pub fn board_note(&mut self, why: &str) {
        if self.board.open {
            self.board.note = Some(why.to_owned());
            self.board.touch();
        }
    }
    pub(super) fn board_event(&mut self, e: &Event, name: &str) {
        let bound = self.binds.get(&super::event_key(e, name));
        let own = bound.is_some_and(|b| b == "+showscores");
        if matches!(e.kind, 2 | 6) && e.clicks <= 1 && own || e.kind == 2 && name == "escape" {
            if e.kind == 2 && name == "escape" && self.board.menu.take().is_some() {
                self.board.touch();
            } else if e.kind == 6 || e.clicks == 0 {
                self.board.close();
                self.release();
            }
            return;
        }
        // The rest of the keys that mean the same everywhere.
        if e.kind == 2 && e.clicks == 0 {
            match bound.map(String::as_str) {
                Some("quit") => return self.actions.push_back("quit".into()),
                Some("screenshot") => return self.actions.push_back("screenshot".into()),
                _ => {}
            }
        }
        let line = self.board.menu.as_ref().map(|m| (m.line, m.offers.clone()));
        let hit = match (self.board.handle(e, name), line) {
            (Hit::Menu(i), Some((line, offers))) => match offers[i] {
                Offer::Watch => Hit::Row(line),
                Offer::HideAll => return self.actions.push_back("demoline clear".into()),
                Offer::Show | Offer::Hide => {
                    let Some(l) = self.board.lines.get(line) else {
                        return;
                    };
                    let Replay::Player(row) = l.replay else {
                        return;
                    };
                    let (track, stage) = row.time.leg;
                    let place = line + 1;
                    let run = format!("{} {} {track} {stage} {place}", row.file, row.tick);
                    return self.actions.push_back(format!("demoline {run}"));
                }
            },
            (hit, _) => hit,
        };
        match hit {
            Hit::Guide(i) => self.guide_action(i),
            Hit::Submit => self.actions.push_back("surfline submit".into()),
            Hit::Close => {
                self.board.close();
                self.release();
            }
            Hit::Row(i) => {
                // A second input can arrive before the new tab has drawn.
                let Some(l) = self
                    .board
                    .lines
                    .get(i)
                    .filter(|l| self.board.tas == matches!(l.replay, Replay::Tas(_)))
                else {
                    return;
                };
                let row = match l.replay {
                    Replay::Tas(index) => {
                        return self.actions.push_back(format!("watch_tas {index}"));
                    }
                    Replay::Player(row) => row,
                };
                let (track, stage) = row.time.leg;
                self.actions
                    .push_back(format!("watch {} {} {track} {stage}", row.file, row.tick));
                self.board.note = None;
            }
            _ => {}
        }
    }
}

/// Space inside a row, the same for drawing and for the names above.
pub const PAD: f32 = TEXT;

#[cfg(test)]
mod tests;

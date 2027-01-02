// SPDX-License-Identifier: GPL-2.0-or-later
//! SurfLab is a separate tool. The leaderboard never needs to build its controls.
use super::{
    Console,
    picker::Rect,
    window::{self, contains},
};
use crate::{
    play::{
        Game,
        finder::{Mode, Target},
        tas::Submission,
    },
    video::Event,
};
use std::time::{Duration, Instant};
use wosnext::labfeed::Phase;

const ROUTE_SETTLE: Duration = Duration::from_millis(200);
const GAP: f32 = 5.;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Hit {
    #[default]
    None,
    Close,
    Route(usize),
    Camera(Mode),
    Find,
    Deep,
    Load,
    Resume,
    Watch,
    Practice,
    Hide,
    Submit,
    Prev,
    Next,
}
#[derive(Default, Clone, Copy, PartialEq)]
pub struct Status {
    pub target: Option<Target>,
    pub searching: bool,
    pub memory_note: &'static str,
    pub progress: Option<(u32, u32)>,
    pub result: Option<(Phase, usize)>,
    pub submission: Submission,
}
#[derive(Default)]
pub struct Lab {
    pub open: bool,
    pub panel: Rect,
    pub routes: Vec<Target>,
    pub selected: usize,
    pub first: usize,
    tas_after: Option<Instant>,
    pub camera: Mode,
    pub status: Status,
    pub hover: Hit,
    pub revision: u64,
    pub map: String,
    pub local: bool,
    pub untimed: bool,
    pub error: Option<String>,
}

/// UI and pointer tests use the same geometry. No rows are constructed in play.
pub struct Layout {
    pub panel: Rect,
    pub side: Rect,
    pub content: Rect,
    pub rows: usize,
    pub row: f32,
    pub compact: bool,
}
impl Layout {
    pub fn new(panel: Rect) -> Self {
        let [x, y, w, h] = panel;
        let compact = h < 438. || w < 615.;
        let top = y + window::HEADER + 8.;
        let height = (h - window::HEADER - 56.).max(128.);
        let width = ((w - 44.) * 0.265).clamp(115., 230.);
        let rows = (height / if compact { 28. } else { 31. }).floor().max(1.) as usize;
        Self {
            panel,
            side: [x + 14., top, width, height],
            content: [x + width + 32., top, w - width - 46., height],
            rows,
            row: height / rows as f32,
            compact,
        }
    }
    pub fn slot(&self, n: usize) -> Rect {
        let [x, y, w, _] = self.side;
        [x + 3., y + self.row * n as f32 + 1., w - 6., self.row - 2.]
    }
    fn action_row(&self) -> (f32, f32) {
        let [_, y, _, h] = self.content;
        if self.compact {
            (y + 91., 32.)
        } else {
            (y + if h < 420. { 108. } else { 132. }, 38.)
        }
    }
    /// Use the space between actions and cameras. In short windows the
    /// camera buttons stay available; their explanatory text yields first.
    pub fn standings(&self, l: &Lab) -> (Rect, bool) {
        let [x, y, w, h] = self.content;
        let (top, button) = self.action_row();
        let bottom = top
            + button
            + if l.current() && l.status.result.is_some() {
                button + GAP
            } else {
                0.
            };
        let free = y + h - 33. - bottom;
        let describe = !self.compact && free >= 194.;
        let space = free - if describe { 68. } else { 0. };
        let margin = (space * 0.1).clamp(6., 18.);
        ([x, bottom + margin, w, space - 2. * margin], describe)
    }
    pub fn controls(&self, l: &Lab, mut visit: impl FnMut(Rect, Hit, &'static str)) {
        use Hit::*;
        let [x, y, w, h] = self.content;
        let camera = y + h - 33.;
        let active = l.current();
        let gap = GAP;
        let tab = (w - 4. * gap) / 5.;
        for (i, mode) in Mode::ALL.into_iter().enumerate() {
            let name = if mode == Mode::First && tab < 94. {
                "First"
            } else {
                mode.label()
            };
            visit(
                [x + i as f32 * (tab + gap), camera, tab, 32.],
                Camera(mode),
                name,
            );
        }
        let (top, button) = self.action_row();
        if active && l.status.result.is_some() {
            let half = (w - gap) / 2.;
            visit([x, top, half, button], Watch, "Watch line");
            visit([x + half + gap, top, half, button], Practice, "Practise");
            let submit = l.status.submission == Submission::Ready;
            let n = 1 + usize::from(!l.untimed) + usize::from(submit);
            let col = (w - (n - 1) as f32 * gap) / n as f32;
            let rect = |i: usize| [x + i as f32 * (col + gap), top + button + gap, col, button];
            visit(
                rect(0),
                Hide,
                if col < 110. { "Hide" } else { "Hide guide" },
            );
            if !l.untimed {
                visit(rect(1), Resume, "Resume");
            }
            if submit {
                visit(
                    rect(n - 1),
                    Submit,
                    if col < 110. { "Post" } else { "Post to WOS" },
                );
            }
        } else if active && l.status.searching {
            visit([x, top, w, button], Hide, "Cancel search");
        } else if l.untimed {
            visit([x, top, w, button], Find, "Find line");
        } else {
            let col = (w - 3. * gap) / 4.;
            visit(
                [x, top, col, button],
                Find,
                if l.status.searching {
                    "Replace"
                } else {
                    if col < 100. { "Find" } else { "Find line" }
                },
            );
            visit([x + col + gap, top, col, button], Deep, "Deep");
            visit([x + 2. * (col + gap), top, col, button], Load, "Load");
            visit([x + 3. * (col + gap), top, col, button], Resume, "Resume");
        }
        if l.routes.len() > self.rows {
            let [x, y, w, h] = self.side;
            if l.first > 0 {
                visit([x, y + h + 8., 34., 27.], Prev, "<");
            }
            if l.first + self.rows < l.routes.len() {
                visit([x + w - 34., y + h + 8., 34., 27.], Next, ">");
            }
        }
    }
    pub(super) fn hit(&self, l: &Lab, x: f32, y: f32) -> Hit {
        if contains(window::close(self.panel), x, y) {
            return Hit::Close;
        }
        if contains(self.side, x, y) {
            let i = l.first + ((y - self.side[1]) / self.row) as usize;
            if i < l.first + self.rows && i < l.routes.len() {
                return Hit::Route(i);
            }
        }
        let mut result = Hit::None;
        self.controls(l, |r, hit, _| {
            if contains(r, x, y) {
                result = hit
            }
        });
        result
    }
}
impl Lab {
    pub(super) fn leave_level(&mut self) {
        *self = Self {
            revision: self.revision.wrapping_add(1),
            ..Self::default()
        };
    }
    pub fn current(&self) -> bool {
        self.status.target.is_some()
            && self.routes.get(self.selected) == self.status.target.as_ref()
    }
    /// The renderer may show cached times immediately. Only a settled, visible
    /// route can trigger a public read, never the routes scrolled past.
    pub(crate) fn tas_leg(&self) -> Option<(usize, usize)> {
        if self.local || !self.open || self.tas_after.is_some_and(|after| Instant::now() < after) {
            return None;
        }
        self.routes.get(self.selected).map(|route| route.leg())
    }
    fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn sync(&mut self, g: &Game) {
        let f = &g.finder;
        let status = Status {
            target: f.target,
            searching: f.searching(),
            memory_note: f.memory_note,
            progress: f
                .frame
                .as_ref()
                .filter(|b| !b.final_line())
                .map(|b| (b.kept, b.steps)),
            submission: g.submission(),
            result: f
                .frame
                .as_ref()
                .filter(|b| b.final_line())
                .map(|b| (b.phase, b.lead.len() - b.zero - 1)),
        };
        if self.status != status {
            self.status = status;
            self.touch();
        }
    }
    pub(super) fn layout(&mut self, panel: Rect) {
        self.panel = panel;
        let n = Layout::new(panel).rows;
        self.first = self
            .first
            .min(self.selected)
            .max((self.selected + 1).saturating_sub(n))
            .min(self.routes.len().saturating_sub(n));
        self.hover = Hit::None;
        self.touch();
    }
    fn select(&mut self, i: usize, panel: Rect) {
        let selected = i.min(self.routes.len().saturating_sub(1));
        if selected != self.selected {
            self.tas_after = Some(Instant::now() + ROUTE_SETTLE);
            self.selected = selected;
        }
        self.error = None;
        self.layout(panel);
    }
    pub fn message(&mut self, text: &str) {
        if self.open {
            self.error = Some(text.into());
            self.touch();
        }
    }
}
impl Console {
    pub(crate) fn finder_menu(&mut self, g: &Game) {
        if self.visible {
            self.toggle();
        }
        self.board.close();
        self.bindings.open = false;
        self.hud.close();
        self.picker.open = false;
        self.release();
        let lab = &mut self.lab;
        lab.local = g.guide_files.is_some();
        lab.untimed = g.course.is_none();
        if lab.open {
            lab.open = false;
            return;
        }
        lab.open = true;
        lab.tas_after = Some(Instant::now() + ROUTE_SETTLE);
        lab.error = None;
        if lab.routes.is_empty() {
            lab.map = self
                .level
                .strip_prefix("surf_")
                .unwrap_or(&self.level)
                .replace('_', " ");
            if let Some(c) = lab.map.get_mut(..1) {
                c.make_ascii_uppercase();
            }
            let Some(course) = &g.course else {
                lab.routes.push(Target::Main);
                lab.camera = Mode::Chase;
                lab.sync(g);
                lab.layout(self.windows.menu);
                return;
            };
            lab.routes = course
                .legs()
                .into_iter()
                .map(|(track, stage)| match (track, stage) {
                    (0, 0) => Target::Main,
                    (0, n) => Target::Stage(n),
                    (n, _) => Target::Bonus(n),
                })
                .collect();
            let (track, n) = course.attempt().leg();
            let route = if track > 0 {
                Target::Bonus(track)
            } else if course.staged() {
                Target::Stage(n)
            } else {
                Target::Main
            };
            lab.selected = lab.routes.iter().position(|&t| t == route).unwrap_or(0);
            lab.camera = Mode::Chase;
        }
        if let Some(target) = g.finder.target {
            lab.selected = lab.routes.iter().position(|&t| t == target).unwrap_or(0);
            lab.camera = g.finder.camera;
        }
        lab.sync(g);
        lab.layout(self.windows.menu);
    }
    pub(super) fn lab_close(&mut self) {
        self.lab.open = false;
        self.release();
    }
    pub(super) fn lab_event(&mut self, e: &Event, key: &str) {
        let panel = self.windows.menu;
        let layout = Layout::new(panel);
        let l = &mut self.lab;
        let selected = l.selected;
        let step = |n: isize| selected.saturating_add_signed(n);
        let hit = match e.kind {
            5 | 6 => {
                let hit = layout.hit(l, e.x, e.y);
                if l.hover != hit {
                    l.hover = hit;
                    l.touch();
                }
                if e.kind != 6 || e.key != 1 || e.clicks > 1 {
                    return;
                }
                hit
            }
            8 if e.dy != 0. => Hit::Route(step(if e.dy > 0. { -1 } else { 1 })),
            2 => match key {
                "up" => Hit::Route(step(-1)),
                "down" => Hit::Route(step(1)),
                "home" => Hit::Route(0),
                "end" => Hit::Route(usize::MAX),
                "pageup" => Hit::Prev,
                "pagedown" => Hit::Next,
                _ if e.clicks != 0 => return,
                "escape" => Hit::Close,
                "f5" => return self.actions.push_back("refresh_tas".into()),
                "left" => Hit::Camera(
                    Mode::ALL
                        .into_iter()
                        .find(|m| m.next() == l.camera)
                        .unwrap_or(Mode::Chase),
                ),
                "right" | "c" => Hit::Camera(l.camera.next()),
                "enter" | "return" | "keypadenter" | "f" => {
                    if !l.current() {
                        Hit::Find
                    } else if l.status.searching {
                        Hit::Close
                    } else {
                        Hit::Watch
                    }
                }
                "d" if !l.untimed && !l.status.searching => Hit::Deep,
                "l" if !l.untimed && !l.status.searching => Hit::Load,
                "r" if !l.untimed && !l.status.searching => Hit::Resume,
                "p" if l.current() && l.status.result.is_some() => Hit::Practice,
                "h" if l.current() => Hit::Hide,
                _ => match self
                    .binds
                    .get(&super::event_key(e, key))
                    .map(String::as_str)
                {
                    Some("surflab") => Hit::Close,
                    Some("+showscores") => {
                        self.lab_close();
                        return self.show_scores(true, true);
                    }
                    Some("screenshot" | "quit") => {
                        self.actions
                            .push_back(self.binds[&super::event_key(e, key)].clone());
                        return;
                    }
                    _ => return,
                },
            },
            _ => return,
        };
        let Some(&target) = l.routes.get(l.selected) else {
            return self.lab_close();
        };
        let cmd = match hit {
            Hit::None => return,
            Hit::Route(i) => return l.select(i, panel),
            Hit::Next => return l.select(step(layout.rows as isize), panel),
            Hit::Prev => return l.select(step(-(layout.rows as isize)), panel),
            Hit::Camera(mode) => {
                l.camera = mode;
                l.touch();
                if !l.current() {
                    return;
                }
                format!("surfline camera {}", mode.id())
            }
            Hit::Find => format!("lab_find {} {}", target.token(), l.camera.id()),
            Hit::Deep => format!("lab_find deep {} {}", target.token(), l.camera.id()),
            Hit::Load | Hit::Resume => {
                let act = if hit == Hit::Load { "load" } else { "resume" };
                format!("lab_find {act} {} {}", target.token(), l.camera.id())
            }
            Hit::Watch => {
                self.actions
                    .push_back(format!("surfline camera {}", l.camera.id()));
                "surfline replay".into()
            }
            Hit::Practice => "guide_practice".into(),
            Hit::Hide => "surfline off".into(),
            Hit::Submit => {
                self.actions.push_back("surfline submit".into());
                return;
            }
            Hit::Close => return self.lab_close(),
        };
        self.actions.push_back(cmd);
        self.lab_close();
    }
}

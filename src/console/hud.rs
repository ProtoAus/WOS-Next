// SPDX-License-Identifier: GPL-2.0-or-later
//! `hud_edit`: one switch per HUD part, a few settings behind it, and parts
//! you drag. It only writes the hud settings; `ui::place` turns them into
//! places, for drawing and for this editor alike.
use super::{Console, VARS, event_key, pairs, picker::Rect, window::contains};
use crate::{
    ui::place::{PARTS, Part, Place},
    video::Event,
};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
};
mod snap;
mod table;
#[cfg(test)]
mod tests;
pub use table::{Kind, Opt, ROWS, row};

pub const WIDTH: f32 = 330.;
pub const HEADER: f32 = super::window::HEADER;
pub const LINE: f32 = 28.;
const FOOTER: f32 = 72.;
/// Same as the HUD's own margin.
const MARGIN: f32 = 16.;
const MOVE: u8 = 16;
const SHIFT: i32 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Hit {
    #[default]
    None,
    Panel,
    Title,
    Close,
    Switch(usize),
    Row(usize),
    /// Row, option, and the button: -1 minus, 1 plus or the only one.
    Opt(usize, usize, i8),
    Reset,
    Done,
    Part(Part),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line {
    Row(usize),
    Opt(usize, usize),
}
struct Drag {
    part: Option<Part>,
    /// Cursor to the corner of what it holds.
    grip: [f32; 2],
    from: [f32; 2],
    before: [String; 2],
    moved: bool,
}
#[derive(Default)]
pub struct Editor {
    pub open: bool,
    pub hover: Hit,
    pub unfolded: Option<usize>,
    pub first: usize,
    /// "Reset all" was pressed once.
    pub sure: bool,
    /// Lines a dragged part snapped to, x and y.
    pub guides: [Option<f32>; 2],
    /// Whether the timer last had its stage line; it decides the card's height.
    pub stage_row: Cell<bool>,
    corner: Option<[f32; 2]>,
    drag: Option<Drag>,
    from_picker: bool,
    /// What a switched-off row had, for this session.
    memory: BTreeMap<&'static str, String>,
}
impl Editor {
    pub fn dragged(&self) -> Option<Part> {
        self.drag.as_ref().filter(|d| d.moved)?.part
    }
    pub(super) fn close(&mut self) {
        self.open = false;
        self.release();
    }
    pub(super) fn release(&mut self) {
        self.drag = None;
        self.guides = [None; 2];
        self.sure = false;
        self.hover = Hit::None;
    }
}

/// The menu as it is on screen, for drawing and clicking.
pub struct View {
    pub rect: Rect,
    pub lines: Vec<Line>,
    pub first: usize,
    pub shown: usize,
}
impl View {
    pub fn line(&self, i: usize) -> Rect {
        let [x, y, w, _] = self.rect;
        [x + 6., y + HEADER + i as f32 * LINE, w - 12., LINE]
    }
    pub fn switch([x, y, _, h]: Rect) -> Rect {
        [x + 8., y + (h - 20.) * 0.5, 38., 20.]
    }
    /// The one button of an option, or minus and plus around its value.
    pub fn control([x, y, w, h]: Rect, kind: Kind, side: i8) -> Rect {
        let (right, y) = (x + w - 10., y + (h - 22.) * 0.5);
        match (kind, side) {
            (Kind::Flag, _) => [right - 38., y + 1., 38., 20.],
            (Kind::Pick(_), _) => [right - 118., y, 118., 22.],
            (Kind::Step(..), -1) => [right - 118., y, 26., 22.],
            (Kind::Step(..), _) => [right - 26., y, 26., 22.],
        }
    }
    pub fn reset(&self) -> Rect {
        let [x, y, _, h] = self.rect;
        [x + 12., y + h - 38., 112., 28.]
    }
    pub fn done(&self) -> Rect {
        let [x, y, w, h] = self.rect;
        [x + w - 12. - 88., y + h - 38., 88., 28.]
    }
}

impl Console {
    /// Shown by its own setting and by the ones that can overrule it.
    fn shown(&self, var: &str) -> bool {
        self.on(var)
            && match var {
                "hud_speed" => self.num("hud_speed_show") != 2.,
                "hud_energy" => self.num("hud_speed_show") != 0.,
                _ => true,
            }
    }
    pub fn hud_row(&self, row: usize) -> bool {
        ROWS[row].switch.iter().any(|(var, _)| self.shown(var))
    }
    /// Whether a part is on; only those have a box.
    pub fn hud_part(&self, part: Part) -> bool {
        let var = match part {
            Part::Speed => {
                return self.on("cl_drawhud") && row(part).is_some_and(|i| self.hud_row(i));
            }
            Part::Budget => "r_budget",
            Part::Pipeline => "r_pipelinehud",
            Part::Frames => "r_frametime",
            Part::Net => "net_graph",
            Part::Fps => "showfps",
            Part::Timer => "hud_timer",
            Part::Strafe => "hud_strafe",
            Part::Board => "hud_board",
            Part::Boarding => "hud_boarding",
            Part::Keys => "hud_keys",
            Part::Mouse => "hud_mouse",
        };
        self.on(var) && (self.on("cl_drawhud") || !var.starts_with("hud_"))
    }
    /// Whether an option can do anything now.
    pub fn hud_usable(&self, row: usize, opt: &Opt) -> bool {
        self.hud_row(row) && (opt.needs.is_empty() || self.shown(opt.needs))
    }
    pub fn hud_flag(&self, opt: &Opt) -> bool {
        self.shown(opt.var)
    }
    pub fn hud_value(&self, opt: &Opt) -> String {
        let v = self.num(opt.var);
        match opt.kind {
            Kind::Pick(list) => list
                .iter()
                .find(|(value, _)| value.parse() == Ok(v))
                .map_or_else(|| v.to_string(), |(_, name)| (*name).into()),
            Kind::Step(_, _, _, "%") => format!("{:.0}%", v * 100.),
            Kind::Step(_, _, _, unit) => format!("{}{unit}", (v * 100.).round() / 100.),
            Kind::Flag => String::new(),
        }
    }
    pub fn hud_view(&self) -> View {
        let mut lines = Vec::with_capacity(ROWS.len() + 5);
        for (i, row) in ROWS.iter().enumerate() {
            lines.push(Line::Row(i));
            if self.hud.unfolded == Some(i) {
                lines.extend((0..row.options.len()).map(|j| Line::Opt(i, j)));
            }
        }
        let [sw, sh] = self.screen();
        let height = |n: usize| HEADER + n as f32 * LINE + FOOTER;
        let room = ((sh - 8. - height(0)) / LINE).max(1.) as usize;
        let shown = lines.len().min(room);
        // Opening a row lets the menu grow down; it does not jump.
        let [x, y] = self
            .hud
            .corner
            .unwrap_or([MARGIN, (sh - height(ROWS.len())) * 0.5]);
        let (w, h) = (WIDTH.min(sw), height(shown));
        View {
            rect: [
                x.clamp(0., sw - w).round(),
                y.clamp(0., (sh - h).max(0.)).round(),
                w,
                h,
            ],
            first: self.hud.first.min(lines.len() - shown),
            shown,
            lines,
        }
    }

    pub(super) fn toggle_hud(&mut self) {
        if self.hud.open {
            self.close_hud();
            return;
        }
        self.release();
        self.hud.open = true;
        self.hud.from_picker = self.picker.open || self.picker.launch;
        self.picker.open = false;
        self.bindings.open = false;
        self.board.close();
        self.visible = false;
    }
    fn close_hud(&mut self) {
        self.hud.close();
        self.picker.open = self.hud.from_picker;
        self.release();
    }
    pub(super) fn put(&mut self, var: &str, value: &str) {
        if let Err(e) = self.set(var, value, true) {
            self.log(&format!("error: {e}"));
        }
    }
    fn reveal(&mut self, var: &str) {
        if self.on(var) && !self.shown(var) {
            self.put("hud_speed_show", "1");
        }
    }
    fn flip_row(&mut self, i: usize) {
        let switch = ROWS[i].switch;
        if self.hud_row(i) {
            for (var, _) in switch {
                let old = if self.shown(var) {
                    self.vars[*var].text.clone()
                } else {
                    "0".into()
                };
                self.hud.memory.insert(var, old);
                self.put(var, "0");
            }
            return;
        }
        for (var, default) in switch {
            let value = self.hud.memory.remove(var);
            self.put(var, value.as_deref().unwrap_or(default));
        }
        for (var, _) in switch {
            self.reveal(var);
        }
    }
    fn press_option(&mut self, i: usize, j: usize, side: i8) {
        let opt = &ROWS[i].options[j];
        if !self.hud_usable(i, opt) {
            return;
        }
        let v = self.num(opt.var);
        let next = match opt.kind {
            Kind::Flag => if self.hud_flag(opt) { "0" } else { "1" }.into(),
            Kind::Pick(list) => {
                let at = list.iter().position(|(value, _)| value.parse() == Ok(v));
                list[at.map_or(0, |k| (k + 1) % list.len())].0.into()
            }
            Kind::Step(low, high, by, _) => {
                // Whole steps, also from a value typed in the console.
                let n = v / by;
                let n = if side < 0 {
                    (n - 0.001).ceil() - 1.
                } else {
                    (n + 0.001).floor() + 1.
                };
                (((n * by).clamp(low, high) * 1000.).round() / 1000.).to_string()
            }
        };
        self.put(opt.var, &next);
        self.reveal(opt.var);
    }
    /// Everything this menu can change; settings only the console has stay.
    fn reset_hud(&mut self) {
        let mut names: BTreeSet<&str> = ["hud_speed_show"].into();
        for row in ROWS {
            names.extend(row.switch.iter().map(|(var, _)| *var));
            names.extend(row.options.iter().map(|o| o.var));
        }
        names.extend(PARTS.iter().flat_map(|p| p.vars()));
        let defaults = pairs(VARS);
        for name in names {
            self.put(name, &defaults[name]);
        }
        self.hud.memory.clear();
    }

    pub(super) fn hud_hit(&self, x: f32, y: f32) -> Hit {
        self.hud_hits()(x, y)
    }
    /// The same with everything worked out once, to ask for many points.
    pub(super) fn hud_hits(&self) -> impl Fn(f32, f32) -> Hit {
        let view = self.hud_view();
        let place = Place::new(self);
        let parts: Vec<(Part, Rect)> = PARTS
            .into_iter()
            .filter(|&p| self.hud_part(p))
            .map(|p| (p, place.spot(p).rect))
            .collect();
        // Small parts win over big ones.
        let area = |&(_, [_, _, w, h]): &(Part, Rect)| w * h;
        move |x, y| {
            if contains(view.rect, x, y) {
                if contains(super::window::close(view.rect), x, y) {
                    return Hit::Close;
                }
                if y < view.rect[1] + HEADER {
                    return Hit::Title;
                }
                if contains(view.reset(), x, y) {
                    return Hit::Reset;
                }
                if contains(view.done(), x, y) {
                    return Hit::Done;
                }
                for i in 0..view.shown {
                    let r = view.line(i);
                    if !contains(r, x, y) {
                        continue;
                    }
                    return match view.lines[view.first + i] {
                        // A generous switch: the whole left end of the row.
                        Line::Row(i) if x < r[0] + 54. => Hit::Switch(i),
                        Line::Row(i) => Hit::Row(i),
                        Line::Opt(i, j) => {
                            let kind = ROWS[i].options[j].kind;
                            let on = |side| contains(View::control(r, kind, side), x, y);
                            if matches!(kind, Kind::Step(..)) && on(-1) {
                                Hit::Opt(i, j, -1)
                            } else if on(1) {
                                Hit::Opt(i, j, 1)
                            } else {
                                Hit::Panel
                            }
                        }
                    };
                }
                return Hit::Panel;
            }
            parts
                .iter()
                .copied()
                .filter(|&(_, [l, t, w, h])| contains([l - 4., t - 4., w + 8., h + 8.], x, y))
                .min_by(|a, b| area(a).total_cmp(&area(b)))
                .map_or(Hit::None, |(p, _)| Hit::Part(p))
        }
    }
    fn grab(&mut self, part: Option<Part>, [x, y]: [f32; 2]) {
        let rect = match part {
            Some(part) => Place::new(self).spot(part).rect,
            None => self.hud_view().rect,
        };
        self.hud.drag = Some(Drag {
            part,
            grip: [x - rect[0], y - rect[1]],
            from: [x, y],
            before: part.map_or_else(Default::default, |p| {
                p.vars().map(|k| self.vars[k].text.clone())
            }),
            moved: false,
        });
    }
    fn drag_hud(&mut self, [x, y]: [f32; 2], free: bool) {
        let Some(drag) = &mut self.hud.drag else {
            return;
        };
        // A click that shakes is not a move.
        drag.moved |= (x - drag.from[0]).hypot(y - drag.from[1]) >= 3.;
        if !drag.moved {
            return;
        }
        let want = [x - drag.grip[0], y - drag.grip[1]];
        let Some(part) = drag.part else {
            let [_, _, w, h] = self.hud_view().rect;
            let [sw, sh] = self.screen();
            self.hud.corner = Some([
                want[0].clamp(0., sw - w).round(),
                want[1].clamp(0., (sh - h).max(0.)).round(),
            ]);
            return;
        };
        let place = Place::new(self);
        let [_, _, w, h] = place.spot(part).rect;
        let others: Vec<Rect> = PARTS
            .into_iter()
            .filter(|&p| p != part && self.hud_part(p))
            // An attached mouse panel moves along with the keys.
            .filter(|&p| !(part == Part::Keys && p == Part::Mouse && self.num("hud_mouse_x") < 0.))
            .map(|p| place.spot(p).rect)
            .collect();
        let snapped = snap::snap(want, [w, h], place.screen, part.inset(), &others, free);
        let values = place.settings(part, snapped.low, snapped.dock);
        for (k, v) in part.vars().into_iter().zip(values) {
            let text = format!("{v:.5}");
            self.put(k, text.trim_end_matches('0').trim_end_matches('.'));
        }
        self.hud.guides = snapped.guides;
    }
    fn undo_drag(&mut self) -> bool {
        let Some(drag) = self.hud.drag.take() else {
            return false;
        };
        self.hud.guides = [None; 2];
        if let Some(part) = drag.part.filter(|_| drag.moved) {
            for (k, v) in part.vars().into_iter().zip(&drag.before) {
                self.put(k, v);
            }
        }
        true
    }
    fn hover_hud(&mut self, x: f32, y: f32) {
        self.hud.hover = match &self.hud.drag {
            Some(d) => d.part.map_or(Hit::Title, Hit::Part),
            None => self.hud_hit(x, y),
        };
        let shape = match self.hud.hover {
            Hit::Title | Hit::Part(_) => MOVE,
            _ => 0,
        };
        if self.hover != shape {
            self.hover = shape;
            crate::video::cursor(shape);
        }
    }
    pub(super) fn hud_event(&mut self, e: &Event, name: &str) {
        let at = [e.x, e.y];
        match e.kind {
            2 if e.clicks != 0 => (),
            2 if name == "escape" => {
                if !self.undo_drag() {
                    self.close_hud();
                }
            }
            2 if e.key == 53 => self.toggle(),
            2 if name == "f10" => self.actions.push_back("quit".into()),
            2 | 6
                if (e.kind == 2 || e.key > 3)
                    && self.binds.get(&event_key(e, name)).map(String::as_str)
                        == Some("hud_edit") =>
            {
                self.close_hud()
            }
            5 => {
                self.mouse = at;
                self.drag_hud(at, e.ctrl & SHIFT != 0);
                self.hover_hud(e.x, e.y);
            }
            6 if self.hud.drag.is_none() => {
                self.mouse = at;
                let hit = self.hud_hit(e.x, e.y);
                let sure = std::mem::take(&mut self.hud.sure);
                match (e.key, hit) {
                    (1, Hit::Close | Hit::Done) => return self.close_hud(),
                    (1, Hit::Title) => self.grab(None, at),
                    (1, Hit::Part(p)) => self.grab(Some(p), at),
                    (1, Hit::Switch(i)) => self.flip_row(i),
                    (1, Hit::Row(i)) if !ROWS[i].options.is_empty() => {
                        let open = self.hud.unfolded == Some(i);
                        self.hud.unfolded = (!open).then_some(i);
                        self.show_row(i);
                    }
                    (1, Hit::Opt(i, j, side)) => self.press_option(i, j, side),
                    (1, Hit::Reset) if sure => self.reset_hud(),
                    (1, Hit::Reset) => self.hud.sure = true,
                    (3, Hit::Part(p)) => {
                        let defaults = pairs(VARS);
                        for k in p.vars() {
                            self.put(k, &defaults[k]);
                        }
                    }
                    _ => (),
                }
                self.hover_hud(e.x, e.y);
            }
            7 if e.key == 1 => {
                self.drag_hud(at, e.ctrl & SHIFT != 0);
                self.hud.drag = None;
                self.hud.guides = [None; 2];
                self.hover_hud(e.x, e.y);
            }
            8 if self.hud.drag.is_none() => {
                let view = self.hud_view();
                self.hud.first = view
                    .first
                    .saturating_add_signed(-e.dy.signum() as isize)
                    .min(view.lines.len() - view.shown);
                let [x, y] = self.mouse;
                self.hover_hud(x, y);
            }
            _ => (),
        }
    }
    /// Scroll an opened row's settings into view.
    fn show_row(&mut self, i: usize) {
        let view = self.hud_view();
        let top = view.lines.iter().position(|l| *l == Line::Row(i)).unwrap();
        let last = view
            .lines
            .iter()
            .rposition(|l| matches!(l, Line::Row(k) | Line::Opt(k, _) if *k == i))
            .unwrap();
        self.hud.first = view
            .first
            .max((last + 1).saturating_sub(view.shown))
            .min(top);
    }
}

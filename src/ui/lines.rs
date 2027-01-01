// SPDX-License-Identifier: GPL-2.0-or-later
//! The lines of recorded runs over the world, seen through walls, and what
//! happened on them: a sign for each jump, landing, top and bottom with the
//! speed and the energy there. Looks as it did in WOS.
mod finder;
mod lab;
use super::{Colour, Console, Ui};
use crate::{
    play::{
        Game,
        demoline::{
            AHEAD, BEHIND, Demoline, Point,
            marks::{Mark, Sort},
        },
    },
    scene::{LIFT, V, add, dot, scale},
    video::View,
};
use std::collections::HashMap;

/// Nothing nearer than this is drawn, in units.
const NEAR: f32 = 8.;
/// Lines and labels end here, fading over the last third.
const FAR: f32 = 3000.;
/// Half the width of a sign, and the size of the numbers.
const SIGN: f32 = 4.;
const SIZE: f32 = 16.;
/// Of a name, in letters.
const NAME: usize = 18;
/// The most labels in one picture.
const LABELS: usize = 96;
/// Seconds for one to come and to go when it finds room or loses it.
const COME: f32 = 0.15;
const GO: f32 = 0.1;
/// Fainter than this it takes no room from the others.
const FAINT: f32 = 0.25;
/// A way that a teleport cut short.
const APART: f32 = 0.3;

const SPEED: V = [1., 1., 0.2];
const ENERGY: V = [0.267, 1., 0.4];
const WHITE: V = [1.; 3];

/// At the height of the chest, like the other lines in the world.
fn over(p: V) -> V {
    add(p, [0., 0., LIFT])
}

fn look(sort: Sort) -> V {
    match sort {
        Sort::Land => [1., 0.62, 0.2],
        Sort::Leave => [0.92, 0.95, 1.],
        Sort::Jump => [0.35, 0.85, 1.],
        Sort::Top => [1., 0.35, 0.65],
        Sort::Bottom => [0.7, 0.4, 1.],
        Sort::Load => [0.72, 0.74, 0.78],
    }
}

fn with([r, g, b]: V, a: f32) -> Colour {
    [r, g, b, a]
}

/// From the world to the screen.
struct Eye {
    at: V,
    axes: [V; 3],
    /// Pixels for a slope of one.
    size: [f32; 2],
    mid: [f32; 2],
}
impl Eye {
    fn new(v: &View, [w, h]: [f32; 2]) -> Self {
        let (sp, cp) = v.pitch.to_radians().sin_cos();
        let (sy, cy) = v.yaw.to_radians().sin_cos();
        // As in video.rs: the angle is meant at 4:3.
        let aspect = w / h;
        let tan = (v.fov.to_radians() * 0.5).tan() * 0.75 * aspect;
        let size = w * 0.5 / tan;
        Self {
            at: v.eye,
            axes: [
                [sy, -cy, 0.],
                [sp * cy, sp * sy, cp],
                [cp * cy, cp * sy, -sp],
            ],
            size: [size, size],
            mid: [w * 0.5, h * 0.5],
        }
    }
    /// Right, up and forward of it.
    fn of(&self, p: V) -> V {
        let d = add(p, scale(self.at, -1.));
        self.axes.map(|a| dot(a, d))
    }
    fn point(&self, [x, y, z]: V) -> [f32; 2] {
        [
            self.mid[0] + x / z * self.size[0],
            self.mid[1] - y / z * self.size[1],
        ]
    }
    /// None: behind the eye.
    fn seen(&self, p: V) -> Option<[f32; 2]> {
        let p = self.of(p);
        (p[2] >= NEAR).then(|| self.point(p))
    }
    /// The part of a way that is on the screen, or a little beside it.
    fn way(&self, a: V, b: V) -> Option<[[f32; 2]; 2]> {
        let (mut a, mut b) = (self.of(a), self.of(b));
        let cut = |near: V, far: V| {
            let t = (NEAR - near[2]) / (far[2] - near[2]);
            std::array::from_fn(|i| near[i] + (far[i] - near[i]) * t)
        };
        match (a[2] < NEAR, b[2] < NEAR) {
            (true, true) => return None,
            (true, false) => a = cut(a, b),
            (false, true) => b = cut(b, a),
            _ => {}
        }
        self.inside(self.point(a), self.point(b))
    }
    fn inside(&self, a: [f32; 2], b: [f32; 2]) -> Option<[[f32; 2]; 2]> {
        const EDGE: f32 = 8.;
        let (mut from, mut to) = (0f32, 1f32);
        for i in 0..2 {
            let (lo, hi) = (-EDGE, self.mid[i] * 2. + EDGE);
            let d = b[i] - a[i];
            if d == 0. {
                if a[i] < lo || a[i] > hi {
                    return None;
                }
                continue;
            }
            let (t, u) = ((lo - a[i]) / d, (hi - a[i]) / d);
            from = from.max(t.min(u));
            to = to.min(t.max(u));
        }
        let at = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        (from < to).then(|| [at(from), at(to)])
    }
    fn far(&self, p: V) -> f32 {
        let d = add(p, scale(self.at, -1.));
        dot(d, d).sqrt()
    }
}

/// How strong something so far away is.
fn reach(far: f32) -> f32 {
    ((FAR - far) * 3. / FAR).clamp(0., 1.)
}
/// And at such a tick of a window: it fades in and out over a sixth of it.
fn edge(at: f32, [from, to]: [f32; 2]) -> f32 {
    let k = 6. / (to - from);
    ((at - from) * k).min((to - at) * k).clamp(0., 1.)
}

struct Label {
    key: u64,
    at: [f32; 2],
    size: [f32; 2],
    alpha: f32,
    /// The nearest comes first, one that is there already a little earlier.
    far: f32,
    text: Text,
}
enum Text {
    /// Speed and energy, and what a ramp took.
    Numbers([String; 2], Option<String>),
    Name(String, V),
}

// In a pack, give the first visible rider the nameplate, not a pile of
// overprinted glyphs. The full roster stays in the room panel. Never sort or
// allocate for this: membership order is stable and there are at most 31 peers.
#[cfg(feature = "rooms")]
#[derive(Default)]
struct RiderTags {
    placed: [[f32; 3]; surf_rooms::CAPACITY],
    count: usize,
}
#[cfg(feature = "rooms")]
impl RiderTags {
    fn claim(&mut self, x: f32, y: f32, width: f32) -> bool {
        let half = width * 0.5 + 5.;
        if self.placed[..self.count]
            .iter()
            .any(|&[a, b, w]| (b - y).abs() < 19. && (a - x).abs() < w + half)
        {
            return false;
        }
        self.placed[self.count] = [x, y, half];
        self.count += 1;
        true
    }
}

/// How strong each label was in the last picture.
#[derive(Default)]
pub(super) struct Labels(HashMap<u64, f32>);

fn whole(x: f32) -> i64 {
    x.round() as i64
}

/// "701 u/s", "E -28", and "boarding dE -3".
fn numbers(m: &Mark, zero: f32) -> ([String; 2], Option<String>) {
    let boarding = m.boarding.map(|d| format!("boarding dE {:+}", whole(d)));
    let energy = format!("E {}", whole(m.level - zero));
    ([format!("{} u/s", whole(m.speed)), energy], boarding)
}

impl Ui {
    /// Pixels of these signs and labels for one of an ordinary screen.
    fn line_scale(&self) -> f32 {
        // The narrow font has letters for these three only.
        (self.screen[1] / 1080.).round().clamp(1., 3.)
    }

    pub(super) fn stroke(&mut self, line: [[f32; 2]; 2], width: f32, colour: Colour) {
        let [w, h] = self.screen;
        self.stroke_in(line, width, colour, [0., 0., w, h]);
    }
    pub(super) fn stroke_in(
        &mut self,
        [a, b]: [[f32; 2]; 2],
        width: f32,
        colour: Colour,
        clip: [f32; 4],
    ) {
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        if len > 1e-3 && colour[3] > 0. {
            let style = [3., (width + 1.) * 0.5, 1. / len, 0.];
            self.quad([b[0], b[1], d[0], d[1]], clip, colour, style);
        }
    }

    /// Everything that lies over the world and under the HUD, for the next
    /// drawing of that.
    pub fn over_world(&mut self, c: &Console, g: &Game, view: &View, t: f32) {
        self.verts.clear();
        self.lines(c, g, view, t);
        self.under.clone_from(&self.verts);
    }

    #[cfg(feature = "rooms")]
    pub(crate) fn room_chat(&mut self, text: &str, room: &crate::social::Room) {
        let mut line = std::mem::take(&mut self.scratch);
        line.clear();
        line.push_str(if text.trim_start().starts_with('/') {
            "Command > "
        } else if room.directory() {
            "Global > "
        } else {
            "Room > "
        });
        line.push_str(text);
        line.push('_');
        let [w, h] = self.screen;
        let width = (w - 48.).clamp(180., 920.);
        let mut shown = line.as_str();
        while self.width(16., shown) > width {
            shown = &shown[1..];
        }
        let x = (w - width) * 0.5;
        let y = h - 92.;
        let n = ((y - 70.) / 18.).clamp(0., 12.) as usize;
        let top = y - n as f32 * 18. - 34.;
        self.card(x - 9., top, width + 18., y - top + 27.);
        let help = if room.directory() {
            "Global chat    /map TEXT    /tell NAME TEXT    /mute NAME    Esc close"
        } else {
            "Room chat    /mute NAME    Esc close"
        };
        self.clipped([x, top + 5.], 14., super::DIM, help, width);
        if let Some(client) = room.client() {
            let mut left = n;
            for message in client.history().rev() {
                if left == 0 {
                    break;
                }
                let mut rows = [""; 12];
                let mut rest = message;
                let mut used = 0;
                while !rest.is_empty() && used < rows.len() {
                    let end = self.room_break(rest, 14., width);
                    rows[used] = &rest[..end];
                    used += 1;
                    rest = rest[end..].trim_start();
                }
                if used > left {
                    break;
                }
                for row in rows[..used].iter().rev() {
                    self.label(
                        x,
                        y - (n - left + 1) as f32 * 18. - 5.,
                        14.,
                        super::INK,
                        row,
                    );
                    left -= 1;
                }
            }
        }
        self.label(x, y, 16., super::ICE, shown);
        self.scratch = line;
    }
    #[cfg(feature = "rooms")]
    pub(crate) fn room<'a>(
        &mut self,
        room: &crate::social::Room,
        view: &View,
        ghosts: impl Iterator<Item = (&'a str, V, surf_rooms::Ghost)>,
        mut queue: impl FnMut(V, surf_rooms::Ghost),
    ) {
        use surf_rooms::Status;
        let eye = Eye::new(view, self.screen);
        let [w, h] = self.screen;
        let mut tags = RiderTags::default();
        for (name, [r, g, b], ghost) in ghosts {
            queue([r, g, b], ghost);
            let lift = if ghost.pose.ducked { 61. } else { 84. };
            if let Some([x, y]) = eye.seen(add(ghost.pose.feet, [0., 0., lift]))
                && (0.0..w).contains(&x)
                && (16.0..h).contains(&y)
                && tags.claim(x, y, self.width(15., name))
            {
                self.text(
                    x + 1.,
                    y + 1.,
                    15.,
                    [0., 0., 0., ghost.alpha],
                    name,
                    false,
                    true,
                );
                self.text(x, y, 15., [r, g, b, ghost.alpha], name, false, true);
            }
        }
        let x = 18.;
        let y = (h * 0.68).min(h - 45.).max(20.);
        let width = (w - 2. * x).clamp(0., 475.);
        if width < 120. || h < 80. {
            return;
        }
        let Some(client) = room.client() else {
            self.clipped(
                [x, y],
                15.,
                super::DIM,
                room.notice().unwrap_or("Room left  /  join to reconnect"),
                width,
            );
            return;
        };
        let status = match client.status() {
            Status::Joining => "Joining room...",
            Status::Offline if room.retrying() => "Reconnecting...",
            Status::Offline => client.problem().unwrap_or("Room offline  /  join to retry"),
            Status::Online => client.name().unwrap_or(""),
        };
        self.scratch.clear();
        self.scratch.push_str("ROOM   /   ");
        self.scratch.push_str(status);
        if client.status() == Status::Online {
            if let Some(rtt) = client.latency() {
                use std::fmt::Write;
                let _ = write!(self.scratch, "   {} ms", rtt.as_millis());
            }
            self.scratch.push_str(if room.directory() {
                "   /   Y global"
            } else {
                "   /   Y chat"
            });
        }
        for m in client.peers() {
            self.scratch.push_str("   ");
            self.scratch.push_str(m.name());
        }
        let title = std::mem::take(&mut self.scratch);
        // All room text is bounded printable ASCII. Wrap on actual advance,
        // preferring spaces. When short of height keep the newest chat rows.
        let mut rows = [("", 0.); 48];
        let mut used = 0;
        let mut longest = 0f32;
        for (line, size) in std::iter::once((title.as_str(), 15.))
            .chain(client.lines().chain(room.notice()).map(|s| (s, 14.)))
        {
            let mut rest = line;
            while !rest.is_empty() && used < rows.len() {
                let n = self.room_break(rest, size, width);
                let text = &rest[..n];
                longest = longest.max(self.width(size, text));
                rows[used] = (text, size);
                used += 1;
                rest = rest[n..].trim_start();
            }
        }
        let capacity = (((h - 36.) / 19.) as usize).min(used);
        let top = y.min(h - 22. - capacity as f32 * 19.);
        self.card(
            x - 7.,
            top - 16.,
            longest + 16.,
            13. + capacity as f32 * 19.,
        );
        let first = rows[..used]
            .iter()
            .take_while(|(_, size)| *size == 15.)
            .count()
            .min(capacity);
        for (i, &(text, size)) in rows[..first]
            .iter()
            .chain(rows[used - (capacity - first)..used].iter())
            .enumerate()
        {
            self.label(
                x,
                top + 19. * i as f32,
                size,
                if i < first { super::ICE } else { super::INK },
                text,
            );
        }
        self.scratch = title;
    }
    #[cfg(feature = "rooms")]
    fn room_break(&self, text: &str, size: f32, max: f32) -> usize {
        let mut width = 0.;
        let mut split = 0;
        for i in 0..text.len() {
            width += self.width(size, &text[i..i + 1]);
            if width > max {
                return if split == 0 { i.max(1) } else { split };
            }
            if text.as_bytes()[i] == b' ' {
                split = i + 1;
            }
        }
        text.len()
    }
    fn lines(&mut self, c: &Console, g: &Game, view: &View, t: f32) {
        let dt = (t - self.lines_at).clamp(0., 0.1);
        self.lines_at = t;
        let eye = Eye::new(view, self.screen);
        if g.finder.active() && g.watch.is_none() && !c.hud.open {
            self.finder_overlay(c, view, &g.finder);
        }
        let mut labels = vec![];
        let watched = g.watch.as_ref().filter(|w| w.loading().is_none());
        let green = watched.filter(|_| c.num("run_line") > 0.);
        let zero = g.energy_zero(c);
        for (i, l) in g.demolines.lines.iter().enumerate() {
            let same = watched.is_some_and(|w| w.shows(l.which));
            let Some(window) = l.window().filter(|_| !same) else {
                continue;
            };
            let colour = g.demolines.colour(i, green.map(|w| w.time));
            self.demoline(&eye, l, window, colour);
            let marks = l.marks.iter();
            let first = l.marks.partition_point(|m| m.at < window[0]);
            let shown = marks.skip(first).take_while(|m| m.at <= window[1]);
            let zero = zero.unwrap_or(l.level);
            let key = (i as u64 + 2) << 40;
            self.signs(&eye, shown, window, key, zero, &mut labels);
            self.name(&eye, l, window, colour, i as u64, &mut labels);
        }
        if let Some(w) = green {
            let now = (w.at - 1.) as f32;
            let window = [now - BEHIND, now + AHEAD];
            let marks = w.marks(window[0].max(w.from as f32 - 1.), window[1]);
            let zero = zero.unwrap_or(0.);
            self.signs(&eye, marks, window, 1 << 40, zero, &mut labels);
        }
        self.place_labels(labels, dt);
    }

    fn demoline(&mut self, eye: &Eye, l: &Demoline, window: [f32; 2], colour: V) {
        let px = self.line_scale();
        let first = l.points.partition_point(|p| p.tick < window[0]);
        let mut last: Option<&Point> = first.checked_sub(1).map(|i| &l.points[i]);
        for p in &l.points[first..] {
            if p.tick > window[1] {
                break;
            }
            let Some(old) = last.replace(p) else {
                continue;
            };
            let (from, to) = (over(old.pos), over(p.pos));
            let near = eye.far(from).min(eye.far(to));
            let alpha = edge(p.tick, window) * reach(near);
            if alpha <= 0. {
                continue;
            }
            if p.apart {
                self.dashes(eye, [from, to], with(colour, alpha * APART), px);
            } else if let Some(way) = eye.way(from, to) {
                self.stroke(way, px, with(colour, alpha));
            }
        }
    }

    /// From one side of a teleport to the other.
    fn dashes(&mut self, eye: &Eye, ends: [V; 2], colour: Colour, px: f32) {
        if let Some([a, b]) = eye.way(ends[0], ends[1]) {
            let d = [b[0] - a[0], b[1] - a[1]];
            let len = d[0].hypot(d[1]);
            let step = (8. * px).max(len / 64.);
            let at = |s: f32| [a[0] + d[0] * s / len, a[1] + d[1] * s / len];
            let mut from = 0.;
            while from < len {
                let to = (from + step).min(len);
                self.stroke([at(from), at(to)], px, colour);
                from += step * 2.;
            }
        }
        for [x, y] in ends.into_iter().filter_map(|p| eye.seen(p)) {
            let (x, y, s) = (x.round(), y.round(), 5. * px);
            let dark = with([0.; 3], colour[3] * 0.7);
            self.rect(
                x - s * 0.5 - px,
                y - s * 0.5 - px,
                s + 2. * px,
                s + 2. * px,
                0.,
                dark,
            );
            self.rect(x - s * 0.5, y - s * 0.5, s, s, 0., colour);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn signs<'a>(
        &mut self,
        eye: &Eye,
        marks: impl Iterator<Item = &'a Mark>,
        window: [f32; 2],
        key: u64,
        zero: f32,
        labels: &mut Vec<Label>,
    ) {
        let px = self.line_scale();
        for m in marks {
            let at = over(m.pos);
            let far = eye.far(at);
            let alpha = edge(m.at, window) * reach(far);
            let Some([x, y]) = eye.seen(at).filter(|_| alpha > 0.) else {
                continue;
            };
            let [w, h] = self.screen;
            if !(0. ..w).contains(&x) || !(0. ..h).contains(&y) {
                continue;
            }
            let (x, y) = (x.round(), y.round());
            self.sign(m.sort, [x, y], px, alpha);
            let (text, below) = numbers(m, zero);
            let size = SIZE * px;
            let mut width = self.numbers_width(&text, size);
            let mut height = size;
            if let Some(below) = &below {
                width = width.max(self.display_width(size, below));
                height = size * 2. + 2. * px;
            }
            labels.push(Label {
                key: key | u64::from((m.at * 64.) as u32) << 3 | m.sort as u64,
                at: [x + 6. * px, y - (size + 4. * px)],
                size: [width, height],
                alpha,
                far,
                text: Text::Numbers(text, below),
            });
        }
    }

    fn sign(&mut self, sort: Sort, [x, y]: [f32; 2], px: f32, alpha: f32) {
        let s = SIGN * px;
        let mut lines = vec![];
        // Upwards from the point, or down to it.
        let mut chevrons = |up: f32, n: i32| {
            for i in 0..n {
                let tip = [x, y - up * (s + i as f32 * (s + px))];
                lines.push([[x - s, tip[1] + up * s], tip]);
                lines.push([tip, [x + s, tip[1] + up * s]]);
            }
        };
        match sort {
            Sort::Land => chevrons(-1., 1),
            Sort::Leave => chevrons(1., 1),
            Sort::Jump => chevrons(1., 2),
            Sort::Top | Sort::Bottom => {
                let up = if sort == Sort::Top { 1. } else { -1. };
                let tip = [x, y - up * s];
                let (left, right) = ([x - s, y + up * s], [x + s, y + up * s]);
                lines.extend([[left, tip], [tip, right], [right, left]]);
            }
            Sort::Load => {
                let h = s * 1.5;
                for left in [x - 3. * px, x + px] {
                    let dark = with([0.; 3], alpha * 0.7);
                    let (w, h) = (2. * px, h * 2.);
                    let top = y - h * 0.5;
                    self.rect(left - px, top - px, w + 2. * px, h + 2. * px, 0., dark);
                    self.rect(left, top, w, h, 0., with(look(sort), alpha));
                }
            }
        }
        // A dark edge: white is lost against a bright sky.
        for (wider, colour) in [
            (2. * px, with([0.; 3], alpha * 0.6)),
            (0., with(look(sort), alpha)),
        ] {
            for &line in &lines {
                self.stroke(line, SIGN * 0.5 * px + wider, colour);
            }
        }
    }

    /// The player's name, at the nearest point of the line that has room for it.
    fn name(
        &mut self,
        eye: &Eye,
        l: &Demoline,
        [from, to]: [f32; 2],
        colour: V,
        key: u64,
        labels: &mut Vec<Label>,
    ) {
        let px = self.line_scale();
        let size = SIZE * px;
        let short = l.name.chars().take(NAME).collect::<String>();
        let name = format!("{} {}", l.place, short.trim_end());
        let width = self.width(size, &name);
        let [w, h] = self.screen;
        // Not where the line is only just coming or going.
        let less = (to - from) / 12.;
        let first = l.points.partition_point(|p| p.tick < from + less);
        let points = l.points[first..].iter();
        let mut best: Option<(f32, [f32; 2])> = None;
        for p in points.take_while(|p| p.tick <= to - less) {
            let at = over(p.pos);
            let far = eye.far(at);
            if best.is_some_and(|(b, _)| b <= far) {
                continue;
            }
            let Some([x, y]) = eye.seen(at) else {
                continue;
            };
            let fits = (w * 0.02..w * 0.98 - 6. - width).contains(&x)
                && (h * 0.06 + size + 6. ..h * 0.86).contains(&y);
            if fits {
                best = Some((far, [x, y]));
            }
        }
        let Some((far, [x, y])) = best else { return };
        let alpha = 0.95 * reach(far);
        if alpha > 0. {
            labels.push(Label {
                key,
                at: [x.round() + 6., y.round() - size - 6.],
                size: [width, size],
                alpha,
                far: far * 0.5,
                text: Text::Name(name, colour),
            });
        }
    }

    /// Each where it belongs, the nearest first; one without room fades away.
    fn place_labels(&mut self, mut labels: Vec<Label>, dt: f32) {
        let old = std::mem::take(&mut self.labels.0);
        for l in &mut labels {
            if old.get(&l.key).is_some_and(|&a| a > 0.5) {
                l.far *= 0.85;
            }
        }
        labels.sort_by(|a, b| a.far.total_cmp(&b.far));
        labels.truncate(LABELS);
        let mut taken: Vec<[f32; 4]> = vec![];
        for l in labels {
            let ([x, y], [w, h]) = (l.at, l.size);
            let r = [x - 2., y - 1., x + w + 2., y + h + 1.];
            let free = !taken
                .iter()
                .any(|o| r[0] < o[2] && r[2] > o[0] && r[1] < o[3] && r[3] > o[1]);
            if free && l.alpha >= FAINT {
                taken.push(r);
            }
            let was = old.get(&l.key).copied().unwrap_or(0.);
            let now = if free {
                (was + dt / COME).min(1.)
            } else {
                (was - dt / GO).max(0.)
            };
            self.labels.0.insert(l.key, now);
            let alpha = l.alpha * now;
            if alpha > 0. {
                self.put_label(&l, alpha);
            }
        }
    }

    fn put_label(&mut self, l: &Label, alpha: f32) {
        let px = self.line_scale();
        let size = SIZE * px;
        let [x, y] = l.at;
        let shadow = with([0.; 3], alpha * 0.74);
        // Text stands on its base line.
        let base = y + size * 0.82;
        match &l.text {
            Text::Name(name, colour) => {
                self.label(x + px, base + px, size, shadow, name);
                self.label(x, base, size, with(*colour, alpha), name);
            }
            Text::Numbers([speed, energy], below) => {
                let next = x + self.display_width(size, speed) + self.display_width(size, "  ");
                for (d, dark) in [(px, true), (0., false)] {
                    let mut put = |x: f32, y: f32, colour: V, text: &str| {
                        let colour = if dark { shadow } else { with(colour, alpha) };
                        self.text(x + d, y + d, size, colour, text, true, false);
                    };
                    put(x, base, SPEED, speed);
                    put(next, base, ENERGY, energy);
                    if let Some(below) = below {
                        put(x, base + size + 2. * px, WHITE, below);
                    }
                }
            }
        }
    }

    fn numbers_width(&self, [speed, energy]: &[String; 2], size: f32) -> f32 {
        [speed, "  ", energy]
            .iter()
            .map(|t| self.display_width(size, t))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::STEP;

    fn view(yaw: f32) -> View {
        View {
            eye: [0.; 3],
            yaw,
            fov: 90.,
            ..View::default()
        }
    }

    #[test]
    fn points_land_where_the_camera_has_them_and_ways_end_at_its_edges() {
        let eye = Eye::new(&view(0.), [1600., 1200.]);
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 0.01;
        assert!(near(eye.seen([100., 0., 0.]).unwrap(), [800., 600.]));
        // 45 degrees to the left is the edge at 4:3, and up is up.
        assert!(near(eye.seen([100., 100., 0.]).unwrap(), [0., 600.]));
        assert!(near(eye.seen([100., 0., 75.]).unwrap(), [800., 0.]));
        assert!(eye.seen([-5., 0., 0.]).is_none());
        let [a, b] = eye.way([-100., -20., 0.], [100., -20., 0.]).unwrap();
        assert!(a[0] <= 1608.1 && near(b, [960., 600.]), "{a:?} {b:?}");
        assert!(eye.way([-9., 0., 0.], [-90., 3., 0.]).is_none());
        assert!(eye.way([50., 90., 0.], [50., 190., 0.]).is_none());
        // Turned around it is the same picture.
        let back = Eye::new(&view(180.), [1600., 1200.]);
        assert!(near(back.seen([-100., 0., 0.]).unwrap(), [800., 600.]));
    }

    #[cfg(feature = "rooms")]
    #[test]
    fn overlapping_rider_names_share_space_not_glyphs() {
        let mut tags = RiderTags::default();
        assert!(tags.claim(400., 128., 42.));
        assert!(!tags.claim(440., 131., 48.));
        assert!(tags.claim(400., 148., 45.));
        assert!(tags.claim(457., 131., 48.));
    }
    #[cfg(feature = "rooms")]
    #[test]
    #[ignore = "private loopback measuring the UI and ghost draw preparation, not GPU time"]
    fn room_frame_cost() {
        use crate::{
            scene::{Frustum, queue_rider},
            social::Room,
        };
        use std::time::{Duration, Instant};
        let mut ui = super::super::tick_tests::blank();
        ui.resize([1920., 1200.]);
        let mut room = Room::open(
            &std::env::var("SURF_ROOM_BENCH").unwrap(),
            surf_rooms::Scope::Local,
            false,
        );
        let size: usize = std::env::var("ROOM_SIZE").unwrap().parse().unwrap();
        let (game, mut console) = (
            Game::new("", Some(([0.; 3], [0.; 3]))).unwrap(),
            Console::new("surf_anubis", true),
        );
        let view = view(0.);
        let frustum = Frustum::new(
            view.eye,
            [1., 0., 0.],
            [0., -1., 0.],
            [0., 0., 1.],
            1.2,
            1.6,
            1920.,
        );
        let mut instances = crate::rider::Batch::default();
        let mut actors = crate::rider::Actors::default();
        let mut samples = Vec::with_capacity(4096);
        let begin = Instant::now();
        while samples.len() < 4096 {
            let now = Instant::now();
            assert!(now.duration_since(begin) < Duration::from_secs(8));
            room.frame(&game, &mut console, now);
            instances.clear();
            ui.verts.clear();
            ui.room(&room, &view, room.ghosts(now, view.eye), |_, ghost| {
                queue_rider(
                    &mut instances,
                    &mut actors,
                    frustum,
                    ghost,
                    (now - begin).as_secs_f32(),
                    game.scenery(),
                );
            });
            std::hint::black_box((&ui.verts, &instances));
            let duration = now.elapsed();
            if room.ghosts(now, view.eye).count() == size - 1 {
                assert_eq!(instances.instances.len(), size - 1);
                samples.push(duration.as_nanos());
            } else {
                std::thread::sleep(Duration::from_millis(4));
            }
            if samples.len() % 128 == 0 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        room.disconnect().unwrap().join().unwrap();
        samples.sort_unstable();
        let us = |p| samples[samples.len() * p / 100] as f64 / 1e3;
        println!(
            "{size} players, 4096 iterations: room pump + HUD + CPU rider instances p50/p95/p99: {:.1}/{:.1}/{:.1} us",
            us(50usize),
            us(95usize),
            us(99usize)
        );
    }
    #[cfg(feature = "rooms")]
    #[test]
    fn full_roster_and_long_messages_wrap_without_losing_text() {
        let ui = super::super::tick_tests::blank();
        for text in ["W".repeat(114), "abcdefghijklmnop   ".repeat(8)] {
            let mut remaining = text.as_str();
            let mut all = String::new();
            while !remaining.is_empty() {
                let n = ui.room_break(remaining, 15., 475.);
                assert!(n > 0 && ui.width(15., &remaining[..n]) <= 475.);
                all.push_str(&remaining[..n]);
                remaining = &remaining[n..];
            }
            assert_eq!(all, text);
        }
    }

    #[test]
    fn numbers_read_as_they_did() {
        let m = Mark {
            sort: Sort::Land,
            at: 0.,
            pos: [0.; 3],
            speed: 700.6,
            level: 71.7,
            boarding: Some(-3.2),
        };
        let (text, below) = numbers(&m, 100.);
        assert_eq!(text, ["701 u/s", "E -28"]);
        assert_eq!(below.unwrap(), "boarding dE -3");
        let level = Mark {
            boarding: None,
            ..m
        };
        assert_eq!(numbers(&level, 71.9).0[1], "E 0", "never -0");
    }

    #[test]
    fn what_is_far_or_nearly_over_fades() {
        assert_eq!((reach(1000.), reach(2500.), reach(4000.)), (1., 0.5, 0.));
        let w = [0., 300.];
        assert_eq!(
            [0., 25., 150., 275., 300.].map(|t| edge(t, w)),
            [0., 0.5, 1., 0.5, 0.]
        );
        assert!(BEHIND * STEP.as_secs_f32() > 0.99 && AHEAD * STEP.as_secs_f32() < 4.01);
    }

    #[test]
    fn labels_keep_apart_and_come_and_go_softly() {
        use crate::play::demoline::{Point, tests::line};
        let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        let c = Console::new("surf_test", false);
        // Two runs beside each other, with a sign every few ticks.
        for run in 0..2 {
            let at = |i: usize| [i as f32 * 14., run as f32 * 6. - 3., -60.];
            let points = (0..400).map(|i| Point {
                pos: at(i),
                tick: i as f32 * 2.,
                apart: i == 90,
            });
            let mut l = line(40. + run as f64, (0, 0), points.collect());
            l.marks = (0..80)
                .map(|i| Mark {
                    sort: [Sort::Jump, Sort::Top, Sort::Land, Sort::Load][i % 4],
                    at: i as f32 * 10.,
                    pos: at(i * 5),
                    speed: 700.,
                    level: 200.,
                    boarding: (i % 4 == 2).then_some(-3.),
                })
                .collect();
            l.at = Some(0);
            g.demolines.lines.push(l);
        }
        let mut ui = crate::ui::panels::tests::preview();
        let v = view(0.);
        ui.over_world(&c, &g, &v, 0.);
        let first = ui.under.len();
        assert!(first > 300 && ui.under.iter().flatten().all(|x| x.is_finite()));
        // All that found room are there after a moment, the others are not.
        for i in 1..30 {
            ui.over_world(&c, &g, &v, i as f32 * 0.016);
        }
        let (full, none): (Vec<f32>, Vec<f32>) = ui.labels.0.values().partition(|&&a| a > 0.);
        assert!(full.iter().all(|&a| a == 1.) && full.len() > 5, "{full:?}");
        assert!(!none.is_empty() && ui.under.len() > first);
        // Looking away takes everything along.
        ui.over_world(&c, &g, &view(180.), 1.);
        assert!(ui.under.is_empty() && ui.labels.0.is_empty());
        // Far from the line nothing is left of it.
        let far = View {
            eye: [-4000., 0., 0.],
            ..view(0.)
        };
        ui.over_world(&c, &g, &far, 2.);
        assert!(ui.under.is_empty(), "{}", ui.under.len());
    }
}

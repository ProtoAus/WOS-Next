// SPDX-License-Identifier: GPL-2.0-or-later
//! Lines of practice saves: the way to the selected save, and the last try
//! flown from it. And the green line of a watched run. Depth-tested.
//!
//! Each line is cut into stretches and sent to the graphics card once. A picture
//! then needs only the list of segments in view, and that list lasts until the
//! camera has moved on.
use super::{Frustum, Scene, V, Vertex, add, frustum::Bound, zones::Lines};
use crate::{
    console::Console,
    play::{
        Game,
        saves::{Line, joined},
    },
};
use std::time::{Duration, Instant};

/// Above the feet: between the crouched and the standing eye. A player on the
/// same path looks along the line instead of at a ramp hiding it.
pub(crate) const LIFT: f32 = 55.;
const WIDTH: f32 = 2.;
const WAY: (V, f32) = ([0.45, 0.72, 1.], 0.7);
const TRY: (V, f32) = ([1., 0.78, 0.42], 0.38);
const RUN: (V, f32) = ([0.2, 1., 0.36], 0.9);
/// The shown player, seen from the free camera: half as wide as tall.
const BODY: f32 = 16.;
const TALL: f32 = 72.;
const AIM: f32 = 48.;

/// How far a drawn line may be from the true one, near and further away. Each
/// step needs far fewer segments than the one before.
const DETAIL: [f32; 5] = [0.2, 0.75, 3., 12., 48.];
/// And how many segments of the step before one may replace.
const JOIN: usize = 16;
/// Off by no more than this many pixels, of a line three wide.
const OFF: f32 = 1.;
/// Segments of one line in one picture.
const MOST: usize = 4000;
/// Cutting a line up takes milliseconds after a long run. So much of it in one
/// frame; the line that was there stays until the new one is ready.
const SLICE: Duration = Duration::from_micros(300);
/// When not all fits: choose again once the shown moment is so many stretches on.
const MOVED: usize = 4;

/// In ticks: a run longer than this comes by the same places again and again.
/// So much around the shown moment is bright, then it fades.
const LONG: u32 = 20_000;
const BRIGHT: f32 = 2000.;
const FADE: f32 = 4000.;
const FAINT: f32 = 0.3;

/// For gpu.c, which keeps the points.
#[repr(C)]
pub struct Path {
    points: *const [f32; 4],
    first: u32,
    count: u32,
    picks: *const u32,
    picked: u32,
    fresh: u32,
    colour: [f32; 4],
    look: [f32; 4],
    width: f32,
    spare: f32,
}
const _: () = assert!(size_of::<Path>() == 72);

/// A stretch of a line, a second or two long.
struct Stretch {
    /// Its points on the card, for each detail. A segment has the number of the
    /// point it starts from.
    detail: [(u32, u32); DETAIL.len()],
    bound: Bound,
    /// Of the whole line, at its end.
    ticks: u32,
}

/// A line cut up, and what of it still has to go to the card.
#[derive(Default)]
struct Cut {
    line: Vec<Stretch>,
    /// The same by time. A watched run is not prepared from one end to the other.
    order: Vec<u32>,
    points: Vec<[f32; 4]>,
    sent: u32,
}
impl Cut {
    fn add(&mut self, part: &Line) {
        let mut pairs = part.pairs();
        for p in pairs.iter_mut().flatten() {
            p[2] += LIFT;
        }
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for p in pairs.iter().flatten() {
            for i in 0..3 {
                (lo[i], hi[i]) = (lo[i].min(p[i]), hi[i].max(p[i]));
            }
        }
        if pairs.is_empty() {
            (lo, hi) = ([0.; 3], [0.; 3]);
        }
        let detail = DETAIL.map(|loose| {
            pairs = joined(&pairs, loose, JOIN);
            self.push(&pairs, part.ticks as f32)
        });
        let place = self.count(|s| s.ticks <= part.ticks);
        self.order.insert(place, self.line.len() as u32);
        self.line.push(Stretch {
            detail,
            bound: Bound::from_box(lo, hi),
            ticks: part.ticks,
        });
    }
    /// How many are so, of those that are before all others.
    fn count(&self, so: impl Fn(&Stretch) -> bool) -> usize {
        self.order.partition_point(|&i| so(&self.line[i as usize]))
    }
    /// Each point once, with the time where a segment starts from it.
    fn push(&mut self, pairs: &[[V; 2]], ticks: f32) -> (u32, u32) {
        const END: f32 = -1.;
        let first = self.sent + self.points.len() as u32;
        let mut last = None;
        for &[a, b] in pairs {
            if last == Some(a) {
                self.points.last_mut().unwrap()[3] = ticks;
            } else {
                self.points.push([a[0], a[1], a[2], ticks]);
            }
            self.points.push([b[0], b[1], b[2], END]);
            last = Some(b);
        }
        let end = self.sent + self.points.len() as u32;
        (first, end.saturating_sub(1).max(first))
    }
}
impl Stretch {
    /// The coarsest that looks the same.
    fn seen(&self, camera: &Frustum) -> (u32, u32) {
        let fits = |&i: &usize| camera.size(&self.bound, DETAIL[i]) <= OFF;
        let i = (1..DETAIL.len()).rev().find(fits).unwrap_or(0);
        self.detail[i]
    }
}

/// One of the lines, as it is drawn.
#[derive(Default)]
struct Drawn {
    cut: Cut,
    /// The next one, while it is being cut: its parts, last first.
    next: Option<(Vec<Line>, Cut)>,
    /// Segments in view, and whether the card has that list already.
    picks: Vec<u32>,
    fresh: bool,
    /// Chosen for this camera and stretch, out of so many. `all`: they fit.
    camera: Option<Frustum>,
    now: usize,
    of: usize,
    all: bool,
    shown: bool,
}
impl Drawn {
    fn set(&mut self, mut parts: Vec<Line>) {
        parts.reverse();
        self.next = Some((parts, Cut::default()));
    }
    fn work(&mut self, until: Instant) {
        let Some((parts, cut)) = &mut self.next else {
            return;
        };
        while let Some(part) = parts.pop() {
            cut.add(&part);
            if Instant::now() >= until && !parts.is_empty() {
                return;
            }
        }
        self.cut = self.next.take().unwrap().1;
        self.camera = None;
    }

    /// What to draw. `now`: the stretch being looked at, by time. Hours of tries at the
    /// same ramps can be more than fits: then the parts nearest to that one in
    /// time are there, and all of them have their true shape.
    fn choose(&mut self, camera: Frustum, now: usize) {
        let line = &self.cut.line[..];
        let now = now.min(line.len());
        let old = self.camera.as_ref().is_some_and(|c| {
            c.width == camera.width
                && c.covers(&camera)
                && (self.all || self.now.abs_diff(now) <= MOVED)
        });
        if old && (self.of == line.len() || !self.all) {
            return;
        }
        let grown;
        let mut order = &self.cut.order[..];
        if old {
            // It only grew.
            grown = (self.of as u32..line.len() as u32).collect::<Vec<_>>();
            order = &grown;
        } else {
            self.picks.clear();
            self.camera = Some(camera);
            self.now = now;
            self.all = true;
        }
        self.of = line.len();
        self.fresh = true;
        let camera = self.camera.as_ref().unwrap();
        let now = now.min(order.len());
        for far in 0..now.max(order.len() - now) {
            for s in [now.checked_sub(far + 1), Some(now + far)] {
                let Some(&s) = s.and_then(|i| order.get(i)) else {
                    continue;
                };
                let s = &line[s as usize];
                if camera.visible(&s.bound, 0.) {
                    let (first, end) = s.seen(camera);
                    let left = MOST - self.picks.len();
                    let n = ((end - first) as usize).min(left) as u32;
                    self.picks.extend(first..first + n);
                    if first + n < end {
                        self.all = false;
                        return;
                    }
                }
            }
        }
    }

    fn path(&self, (colour, opacity): (V, f32), look: [f32; 4], width: f32) -> Path {
        let on = |n: usize| if self.shown { n as u32 } else { 0 };
        Path {
            points: self.cut.points.as_ptr(),
            first: self.cut.sent,
            count: on(self.cut.points.len()),
            picks: self.picks.as_ptr(),
            picked: on(self.picks.len()),
            fresh: self.fresh.into(),
            colour: [colour[0], colour[1], colour[2], opacity],
            look,
            width,
            spare: 0.,
        }
    }
    fn sent(&mut self) {
        if self.shown {
            self.cut.sent += self.cut.points.len() as u32;
            self.cut.points.clear();
            self.fresh = false;
        }
    }
}
/// For the shader: a long run is bright around the shown moment, then fades.
fn look(cut: &Cut, now: u32) -> [f32; 4] {
    let long = cut.count(|s| s.ticks < LONG) < cut.order.len();
    let fade = if long { 1. - FAINT } else { 0. };
    [now as f32, BRIGHT, 1. / FADE, fade]
}

#[derive(Default)]
pub(super) struct Trails {
    key: Option<u64>,
    // The fainter one first, so the way there stays on top.
    lines: [Drawn; 2],
    run: Drawn,
    run_key: u64,
    /// Ticks since the clock of the watched run started.
    run_now: u32,
    body: Vec<[V; 2]>,
    #[cfg(feature = "rooms")]
    ghosts: Vec<(V, surf_rooms::Ghost)>,
    riders: crate::rider::Batch,
    #[cfg(feature = "rooms")]
    arena: Option<(crate::rider::arena::Stage, crate::rider::arena::Crew)>,
    #[cfg(feature = "rooms")]
    actors: crate::rider::Actors,
    #[cfg(feature = "rooms")]
    probe: u8,
    #[cfg(feature = "rooms")]
    probe_limit: f32,
    local: Option<crate::rider::Local>,
    finder: Option<crate::rider::Local>,
    debris: Option<Box<crate::rider::Debris>>,
    local_skid: Option<crate::rider::Skid>,
    #[cfg(feature = "rooms")]
    minimal: bool,
}

/// A box around the player and where they look.
fn body(p: &crate::play::Player) -> Vec<[V; 2]> {
    let corner = |i: usize| {
        let side = |on: bool| if on { BODY } else { -BODY };
        let up = if i & 4 == 0 { 0. } else { p.eye * TALL / 64. };
        add(p.pos, [side(i & 1 != 0), side(i & 2 != 0), up])
    };
    let mut out = vec![];
    for i in 0..8 {
        for bit in [1, 2, 4] {
            if i & bit == 0 {
                out.push([corner(i), corner(i | bit)]);
            }
        }
    }
    let eye = add(p.pos, [0., 0., p.eye]);
    let (sp, cp) = p.pitch.to_radians().sin_cos();
    let (sy, cy) = p.yaw.to_radians().sin_cos();
    out.push([eye, add(eye, [cp * cy * AIM, cp * sy * AIM, -sp * AIM])]);
    out
}

impl Scene {
    pub fn configure_trails(&mut self, c: &Console, g: &mut Game, hud: bool) {
        self.configure_run(c, g, hud);
        let t = &mut self.trails;
        t.local_skid = if g.player.boarding != 0 && c.on("r_drawparticles") {
            match &t.local {
                Some(rider) => rider.skid,
                None => crate::rider::Skid::local(g, c.num("rider_gear") as u8 & 1 != 0),
            }
        } else {
            None
        };
        let shown = hud
            && !g.watching()
            && c.on("cl_drawhud")
            && match c.num("save_line") {
                0. => false,
                1. => c.saves || g.saves.practising(),
                _ => true,
            };
        for line in &mut t.lines {
            line.shown = shown;
        }
        if !shown {
            return;
        }
        if t.key != Some(g.saves.revision) {
            t.key = Some(g.saves.revision);
            let last_try = g.saves.current().map(|s| s.last_try.parts());
            t.lines[0].set(last_try.unwrap_or_default());
            t.lines[1].set(g.saves.line().parts());
        }
        // The way to the save first.
        let until = Instant::now() + SLICE;
        t.lines[1].work(until);
        if t.lines[1].next.is_none() {
            t.lines[0].work(until);
        }
    }

    fn configure_run(&mut self, c: &Console, g: &Game, hud: bool) {
        let t = &mut self.trails;
        let watched = g.watch.as_ref().is_some_and(|w| w.loading().is_none());
        t.run.shown = hud
            && match c.num("run_line") {
                0. => false,
                1. => watched,
                _ => !g.watching() || watched,
            };
        t.body.clear();
        if watched && g.watch.as_ref().is_some_and(|w| w.camera.is_some()) {
            // Between two ticks, like the first person view.
            let mut p = g.player;
            let back = add(g.prev.pos, super::scale(p.pos, -1.));
            p.pos = add(p.pos, super::scale(back, 1. - g.render_alpha));
            t.body = body(&p);
        }
        if let Some(w) = &g.watch {
            t.run_now = (w.at - w.from).max(0.) as u32;
        }
        if let Some((key, line)) = &g.run_line {
            if t.run_key != *key || t.run.cut.line.len() > line.len() {
                t.run_key = *key;
                t.run.cut = Cut::default();
                t.run.camera = None;
            }
            // It grows while the run is prepared.
            let until = Instant::now() + SLICE;
            for part in &line[t.run.cut.line.len()..] {
                t.run.cut.add(part);
                if Instant::now() >= until {
                    break;
                }
            }
        }
    }

    #[cfg(feature = "rooms")]
    pub(crate) fn room_ghosts(
        &mut self,
        minimal: bool,
        probe: u8,
        limit: f32,
    ) -> &mut Vec<(V, surf_rooms::Ghost)> {
        self.trails.minimal = minimal;
        self.trails.probe = probe;
        self.trails.probe_limit = limit;
        self.trails.ghosts.clear();
        &mut self.trails.ghosts
    }
    #[cfg(feature = "rooms")]
    pub(crate) fn arena(
        &mut self,
        snapshot: &surf_rooms::arena::Snapshot,
        time: f32,
        me: u32,
        fallen: &[crate::combat::Body],
        flash: f32,
        boxes: u8,
    ) {
        let (stage, _) = self.trails.arena.get_or_insert_with(Default::default);
        stage.snapshot.clone_from(snapshot);
        stage.time = time;
        stage.me = me;
        stage.own = None;
        stage.flash = flash;
        stage.boxes = boxes;
        stage.bodies.clear();
        stage.bodies.extend_from_slice(fallen);
    }
    /// After draw_trails: what the match adds to the riders and the effects.
    #[cfg(feature = "rooms")]
    pub(crate) fn draw_arena(
        &mut self,
        view: &crate::video::View,
        camera: Frustum,
        terrain: Option<&crate::play::surf::Hulls>,
    ) {
        let t = &mut self.trails;
        let Some((stage, crew)) = &mut t.arena else {
            return;
        };
        crate::rider::arena::draw(&mut t.riders, stage, crew, view, terrain);
        let mut sparks = super::skid::Nearby::default();
        if self.layers.particles {
            for &(size, skid) in &crew.skids {
                sparks.offer(size, skid);
            }
        }
        sparks.draw(&mut self.effects, camera, view.t);
        for r in &crew.ribbons {
            if self.effects.len() + 6 > super::zones::FULL {
                break;
            }
            let corner = |i: usize| Vertex {
                pos: r.quad[i],
                light: [
                    // Nothing at the hands' end, all of it at the barrel's.
                    if matches!(i, 1 | 2) {
                        r.alpha[i / 2]
                    } else {
                        0.
                    },
                    1.,
                ],
                colour: [1., 0.96, 0.88],
                ..Default::default()
            };
            let [a, b, c, d] = [0, 1, 2, 3].map(corner);
            self.effects.extend_from_slice(&[a, b, c, a, c, d]);
        }
    }
    pub(crate) fn riders(&self) -> &crate::rider::Batch {
        &self.trails.riders
    }
    pub(crate) fn finder_rider(&mut self, rider: Option<crate::rider::Local>) {
        self.trails.finder = rider;
    }
    pub(crate) fn local_rider(&mut self, rider: Option<crate::rider::Local>) {
        // In a match the one you see of yourself is the one with the bat.
        #[cfg(feature = "rooms")]
        if let Some((stage, _)) = &mut self.trails.arena
            && stage.me != 0
        {
            stage.own = rider.map(|r| r.own(stage.me));
            self.trails.local = None;
            return;
        }
        self.trails.local = rider;
    }
    pub(crate) fn debris(&mut self, debris: Option<crate::rider::Debris>) {
        if let Some(d) = debris {
            **self.trails.debris.get_or_insert_with(|| Box::new(d)) = d;
        } else {
            self.trails.debris = None;
        }
    }
    pub(crate) fn draw_trails(
        &mut self,
        camera: Frustum,
        now: f32,
        terrain: Option<&crate::play::surf::Hulls>,
    ) {
        let t = &mut self.trails;
        t.riders.clear();
        if self.layers.particles
            && let Some(local) = t.local_skid
        {
            super::skid::draw(&mut self.effects, camera, now, local);
        }
        #[cfg(feature = "rooms")]
        {
            t.actors.retain(&t.ghosts);
            let mut sparks = super::skid::Nearby::default();
            for &(rgb, ghost) in &t.ghosts {
                if t.minimal {
                    draw_ghost(&mut self.effects, camera, rgb, ghost);
                } else if let Some((size, skid)) =
                    queue_rider(&mut t.riders, &mut t.actors, camera, ghost, now, terrain)
                    && self.layers.particles
                {
                    sparks.offer(size, skid);
                }
            }
            sparks.draw(&mut self.effects, camera, now);
            // A depth-tested normal, not a hitmarker that leaks through walls.
            if t.probe != 0 && !t.riders.instances.is_empty() {
                let (eye, forward, _, _, _) = camera.axes();
                if let Some(hit) = t.riders.probe(eye, forward, t.probe_limit, t.probe == 2) {
                    let point = add(eye, super::scale(forward, hit.distance - 0.25));
                    let colour = if t.probe == 2 {
                        [1., 0.76, 0.2]
                    } else {
                        [0.2, 1., 0.8]
                    };
                    let v = Vertex {
                        light: [1., 1.],
                        colour,
                        ..Default::default()
                    };
                    let pen = Lines::new(camera, 2.);
                    pen.emit(
                        [point, add(point, super::scale(hit.normal, 12.))],
                        v,
                        &mut self.effects,
                    );
                    pen.emit([point, add(point, [0., 0., 2.5])], v, &mut self.effects);
                }
            }
        }
        #[cfg(not(feature = "rooms"))]
        let _ = (now, terrain);
        // Don't let the room crosshair probe hit our own model.
        if let Some(guide) = &t.finder {
            guide.draw(&mut t.riders);
        }
        if let Some(local) = &t.local {
            local.draw(&mut t.riders);
        }
        if let Some(d) = t.debris.as_deref() {
            if d.instance.visible() {
                t.riders.push(d.instance, d.pose, 0);
            }
            if self.layers.particles {
                emit_wreck(&mut self.effects, camera, d);
            }
        }
        let pen = Lines::new(camera, 3.);
        for &edge in &t.body {
            let vertex = Vertex {
                light: [1., 1.],
                colour: RUN.0,
                ..Vertex::default()
            };
            if !pen.emit(edge, vertex, &mut self.effects) {
                break;
            }
        }
        if t.run.shown {
            let now = t.run.cut.count(|s| s.ticks < t.run_now);
            t.run.choose(camera, now);
        }
        for line in t.lines.iter_mut().filter(|l| l.shown) {
            line.choose(camera, usize::MAX);
        }
    }

    /// In this order over each other, and always the same line in its place.
    pub(crate) fn paths(&self) -> [Path; 3] {
        let t = &self.trails;
        let [last_try, way] = &t.lines;
        [
            t.run.path(RUN, look(&t.run.cut, t.run_now), 3.),
            last_try.path(TRY, [0.; 4], WIDTH),
            way.path(WAY, [0.; 4], WIDTH),
        ]
    }
    pub(crate) fn paths_sent(&mut self) {
        let t = &mut self.trails;
        t.run.sent();
        t.lines.iter_mut().for_each(Drawn::sent);
    }
}

// Keep the near group contiguous with one swap, so two draws cover every
// rider. Bound includes the entire pose envelope and outstretched arms.
#[cfg(feature = "rooms")]
pub(crate) fn queue_rider(
    out: &mut crate::rider::Batch,
    actors: &mut crate::rider::Actors,
    camera: Frustum,
    g: surf_rooms::Ghost,
    t: f32,
    terrain: Option<&crate::play::surf::Hulls>,
) -> Option<(f32, crate::rider::Skid)> {
    let centre = add(g.pose.feet, [0., 0., 34.]);
    let b = Bound {
        centre,
        radius: 58.,
    };
    if !camera.shows(&b) {
        return None;
    }
    let size = camera.size(&b, 68.);
    let skid = actors.add(out, g, size >= 48., t, terrain)?;
    (size >= 76.).then_some((size, skid))
}

fn emit_wreck(out: &mut Vec<Vertex>, camera: Frustum, d: &crate::rider::Debris) {
    if let Some(spill) = d.spill {
        spill.draw(d.age, camera.axes().0, out, super::zones::FULL, |out, f| {
            super::skid::fleck(out, camera, f)
        });
    }
    if let Some(flash) = d.flash {
        flash.emit(|f| super::skid::fleck(out, camera, f));
    }
    if d.age >= 0.32 {
        return;
    }
    let pen = Lines::new(camera, 2.);
    let v = Vertex {
        light: [1. - d.age / 0.32, 1.],
        colour: [1., 0.66, 0.14],
        ..Vertex::default()
    };
    let [x, y, _] = d.normal;
    for i in 0..12 {
        let (s, c) = (i as f32 * 2.4).sin_cos();
        let at = |t: f32| {
            add(
                d.impact,
                super::scale(
                    [
                        x * 80. - y * 95. * s,
                        y * 80. + x * 95. * s,
                        100. * c + 45. - 360. * t,
                    ],
                    t,
                ),
            )
        };
        pen.emit([at((d.age - 0.023).max(0.)), at(d.age)], v, out);
    }
}

// A small pose glyph in the existing depth-tested effects batch. No world
// entity, collision, shadow, light query, model asset or additional pass.
#[cfg(feature = "rooms")]
fn draw_ghost(out: &mut Vec<Vertex>, camera: Frustum, colour: V, ghost: surf_rooms::Ghost) {
    let p = ghost.pose;
    let (sy, cy) = p.yaw.to_radians().sin_cos();
    let (sp, cp) = p.pitch.to_radians().sin_cos();
    let height = if p.ducked { 0.66 } else { 1. };
    let at = |forward: f32, side: f32, z: f32| {
        add(
            p.feet,
            [
                cy * forward - sy * side,
                sy * forward + cy * side,
                z * height,
            ],
        )
    };
    let head = at(3., 0., 65.);
    let neck = at(1., 0., 56.);
    let hips = at(-3., 0., 34.);
    let tip = add(head, [cp * cy * 15., cp * sy * 15., -sp * 15.]);
    let pen = Lines::new(camera, 3.);
    let vertex = Vertex {
        // The solid FX pass multiplies light.x by .95 when light.y is set.
        light: [ghost.alpha * 0.83 / 0.95, 1.],
        colour,
        ..Vertex::default()
    };
    let head_left = at(3., -5., 65.);
    let head_right = at(3., 5., 65.);
    let crown = at(3., 0., 72.);
    for edge in [
        [head, tip],
        [head_left, crown],
        [crown, head_right],
        [head_right, neck],
        [neck, head_left],
        [neck, hips],
        [neck, at(3., -17., 41.)],
        [neck, at(3., 17., 41.)],
        [hips, at(-7., -8., 2.)],
        [hips, at(8., 7., 2.)],
    ] {
        if !pen.emit(edge, vertex, out) {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        play::saves::Track,
        scene::{dot, scale},
    };

    #[cfg(feature = "rooms")]
    #[test]
    fn room_geometry_is_bounded_and_behind_eye_is_culled() {
        let mut out = vec![];
        let ghost = surf_rooms::Ghost {
            id: 1,
            segment: 1,
            gear: 0,
            pose: surf_rooms::Pose {
                feet: [250., 0., 0.],
                ..Default::default()
            },
            alpha: 0.25,
            velocity: [0.; 3],
            phase: 0.,
            paint: [0x353d4c, 0x30d9ef],
        };
        let mut instances = crate::rider::Batch::default();
        let mut actors = crate::rider::Actors::default();
        let f = camera([0., 0., 64.], 0.);
        queue_rider(
            &mut instances,
            &mut actors,
            camera([0., 0., 64.], 180.),
            ghost,
            0.,
            None,
        );
        assert!(instances.instances.is_empty());
        let mut far = ghost;
        far.pose.feet[0] = 2800.;
        queue_rider(&mut instances, &mut actors, f, far, 0., None);
        queue_rider(&mut instances, &mut actors, f, ghost, 0., None);
        assert_eq!(
            (instances.palettes.len(), instances.instances.len()),
            (1, 2)
        );
        assert_eq!(instances.instances[0].origin[0], 250.);
        draw_ghost(&mut out, camera([0., 0., 64.], 180.), [1.; 3], ghost);
        assert!(out.is_empty());
        draw_ghost(&mut out, camera([0., 0., 64.], 0.), [1.; 3], ghost);
        assert!(!out.is_empty() && out.len() <= 60);
        for v in out {
            assert_eq!(v.light[1], 1.);
            assert!((v.light[0] * 0.95 - ghost.alpha * 0.83).abs() < 1e-6);
        }
    }

    fn camera(eye: V, yaw: f32) -> Frustum {
        let (s, c) = yaw.to_radians().sin_cos();
        Frustum::new(eye, [c, s, 0.], [s, -c, 0.], [0., 0., 1.], 1.09, 1.6, 1920.)
    }
    /// Down a map of ramps, over and over; each try ends back at the start.
    fn track(n: u32) -> Vec<Line> {
        let mut line = Track::default();
        for i in 0..n * 6000 {
            let (lap, t) = (i / 6000, (i % 6000) as f32 * 0.015);
            let off = (lap % 13) as f32 * 9.;
            let x = t * 220. - 9000.;
            let pos = [x, 900. * (t * 1.7).sin() + off, 4000. - t * 60. + off];
            line.fly(pos, i > 0 && i % 6000 == 0);
        }
        line.end(None);
        line.parts
    }
    fn tries(n: u32) -> Drawn {
        let mut line = Drawn {
            shown: true,
            ..Drawn::default()
        };
        track(n).iter().for_each(|p| line.cut.add(p));
        line
    }
    const VIEWS: [(V, f32); 4] = [
        ([-9100., 0., 4060.], 0.),
        ([0., 0., 1500.], 0.),
        ([0., 0., 1500.], 180.),
        ([-30_000., 0., 4000.], 0.),
    ];
    /// The segments as the shader reads them.
    fn segments(line: &Drawn, picks: impl IntoIterator<Item = u32>) -> Vec<[V; 2]> {
        let point = |i: u32| {
            let p = line.cut.points[i as usize];
            ([p[0], p[1], p[2]], p[3])
        };
        let picks = picks.into_iter().filter(|&i| point(i).1 >= 0.);
        picks.map(|i| [point(i).0, point(i + 1).0]).collect()
    }

    #[test]
    fn a_line_far_away_needs_less_and_looks_the_same() {
        let mut line = tries(1);
        let whole = {
            let all = line
                .cut
                .line
                .iter()
                .flat_map(|s| s.detail[0].0..s.detail[0].1);
            segments(&line, all).len()
        };
        for (eye, yaw) in VIEWS {
            let camera = camera(eye, yaw);
            line.choose(camera, 0);
            assert!(line.all && line.picks.len() < whole);
            for s in line.cut.line.iter() {
                let (first, end) = s.seen(&camera);
                let there = (first..end).filter(|i| line.picks.contains(i)).count();
                if !camera.visible(&s.bound, 0.) {
                    assert_eq!(there, 0);
                    continue;
                }
                // Never cut short, and nowhere more than a pixel or so off.
                assert_eq!(there as u32, end - first);
                let seen = segments(&line, first..end);
                let all = segments(&line, s.detail[0].0..s.detail[0].1);
                assert!(!seen.is_empty());
                assert_eq!(seen[0][0], all[0][0]);
                assert_eq!(seen.last().unwrap()[1], all.last().unwrap()[1]);
                for p in all.iter().flatten() {
                    let off = seen.iter().map(|e| {
                        let [v, w] = [e[1], *p].map(|q| add(q, scale(e[0], -1.)));
                        let t = (dot(v, w) / dot(v, v).max(1e-6)).clamp(0., 1.);
                        let d = add(w, scale(v, -t));
                        dot(d, d).sqrt()
                    });
                    let off = off.fold(f32::INFINITY, f32::min);
                    assert!(off < 0.25 || camera.size(&s.bound, off) < 1.5, "{off}");
                }
            }
        }
        line.choose(camera(VIEWS[3].0, 0.), 0);
        assert!(line.picks.len() * 3 < whole);
    }

    #[test]
    fn the_points_are_the_line_and_a_teleport_stays_a_gap() {
        let parts = track(3);
        let line = tries(3);
        assert_eq!(parts.len(), line.cut.line.len());
        let mut gaps = 0;
        for (part, s) in parts.iter().zip(&line.cut.line) {
            gaps += part.breaks.len();
            for (level, loose) in DETAIL.iter().enumerate() {
                let (first, end) = s.detail[level];
                let mut want = part.pairs();
                want.iter_mut().flatten().for_each(|p| p[2] += LIFT);
                for &finer in &DETAIL[..=level] {
                    want = joined(&want, finer, JOIN);
                }
                assert_eq!(segments(&line, first..end), want, "{loose}");
                let time = |i: u32| line.cut.points[i as usize][3];
                assert!((first..end).all(|i| time(i) == s.ticks as f32 || time(i) == -1.));
                // The last point starts nothing.
                assert_eq!(time(end), -1.);
            }
        }
        assert_eq!(gaps, 2);
    }

    #[test]
    fn a_long_run_is_bright_where_it_is_shown() {
        // As the shader does it.
        let light = |line: &Drawn, at: usize, now: u32| {
            let [now, bright, fade, most] = look(&line.cut, now);
            let far = (line.cut.line[at].ticks as f32 - now).abs() - bright;
            1. - most * (far * fade).clamp(0., 1.)
        };
        let (short, long) = (tries(3), tries(4));
        let last = long.cut.line.len() - 1;
        assert!((0..short.cut.line.len()).all(|i| light(&short, i, 0) == 1.));
        assert_eq!([light(&long, 0, 0), light(&long, last, 24_000)], [1., 1.]);
        assert!((light(&long, last, 0) - FAINT).abs() < 1e-6);
        let middle = long.cut.line.iter().position(|s| s.ticks > 4000).unwrap();
        assert!((0.5..0.8).contains(&light(&long, middle, 0)));
    }

    #[test]
    fn hours_of_tries_cost_no_more_and_keep_what_is_near_in_time() {
        let mut line = tries(360);
        let n = line.cut.line.len();
        for (eye, yaw) in VIEWS {
            let camera = camera(eye, yaw);
            for now in [0, n / 3, n] {
                line.choose(camera, now);
                let mut seen = (0..n).collect::<Vec<_>>();
                seen.retain(|&i| camera.visible(&line.cut.line[i].bound, 0.));
                seen.sort_by_key(|&i| {
                    let i = i as isize - now as isize;
                    if i < 0 { -2 * i - 2 } else { 2 * i + 1 }
                });
                let all = seen.iter().flat_map(|&i| {
                    let (first, end) = line.cut.line[i].seen(&camera);
                    first..end
                });
                let all = all.collect::<Vec<_>>();
                assert_eq!(line.all, all.len() <= MOST);
                assert_eq!(line.picks, all[..all.len().min(MOST)]);
            }
        }
    }

    #[test]
    fn the_choice_lasts_until_the_camera_or_the_moment_moves_on() {
        let mut line = tries(2);
        let parts = track(3);
        let look = |line: &mut Drawn, eye: V, yaw: f32, now: usize| {
            line.choose(camera(eye, yaw), now);
            std::mem::take(&mut line.fresh)
        };
        let [x, y, z] = VIEWS[1].0;
        assert!(look(&mut line, [x, y, z], 0., 0));
        assert!(!look(&mut line, [x, y, z], 0., 0));
        assert!(!look(&mut line, [x + 50., y, z], 3., 50));
        assert!(look(&mut line, [x + 150., y, z], 0., 0));
        assert!(look(&mut line, [x + 150., y, z], 20., 0));
        // The rest of it comes: only that is added, and it is the same choice.
        for p in &parts[line.cut.line.len()..] {
            line.cut.add(p);
            assert!(line.of < line.cut.line.len());
            look(&mut line, [x + 150., y, z], 20., 0);
        }
        let mut grown = std::mem::take(&mut line.picks);
        line.camera = None;
        assert!(look(&mut line, [x + 150., y, z], 20., 0));
        grown.sort();
        line.picks.sort();
        assert_eq!(grown, line.picks);
        // The card has the points now: numbers go on, nothing is sent twice.
        let n = line.cut.points.len() as u32;
        line.sent();
        assert_eq!((line.cut.sent, line.cut.points.len()), (n, 0));
        line.cut.add(&parts[0]);
        assert_eq!(line.cut.line.last().unwrap().detail[0].0, n);
        let path = line.path(RUN, [0.; 4], 3.);
        assert_eq!((path.first, path.count), (n, line.cut.points.len() as u32));
        line.shown = false;
        let path = line.path(RUN, [0.; 4], 3.);
        assert_eq!((path.count, path.picked), (0, 0));
    }

    #[test]
    fn a_new_line_takes_the_place_of_the_old_one_when_it_is_whole() {
        let mut line = tries(1);
        line.choose(camera(VIEWS[1].0, 0.), 0);
        let (old, picks) = (line.cut.line.len(), line.picks.clone());
        line.set(track(2));
        let mut frames = 0;
        while line.next.is_some() {
            assert_eq!((line.cut.line.len(), &line.picks), (old, &picks));
            line.work(Instant::now());
            frames += 1;
        }
        assert_eq!(frames, track(2).len());
        assert!(line.camera.is_none());
        let want = tries(2);
        assert_eq!(line.cut.points, want.cut.points);
        assert_eq!(
            (line.cut.sent, line.cut.line.len()),
            (0, want.cut.line.len())
        );
        // No line at all is ready at once.
        line.set(vec![]);
        line.work(Instant::now());
        assert!(line.next.is_none() && line.cut.line.is_empty());
    }
}

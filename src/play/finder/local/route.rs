// SPDX-License-Identifier: GPL-2.0-or-later
//! The route planner's view of a local map: the same brushes and triggers as
//! the mover, asked read-only, and the goals of the real course clock.
use super::{Player, V, distance};
use crate::play::surf::{Chart, Warp};
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};
use wosnext::{
    course::Course,
    labroute::{Evidence, Field, Space, Under},
};

/// Far enough to see the next ramp under a fast drop.
const DEPTH: f32 = 1400.;

struct Leg {
    goals: Vec<(V, V)>,
    from: V,
    avoid: Vec<bool>,
    warps: Vec<Warp>,
}
struct Map {
    chart: Chart,
    legs: Vec<Leg>,
}
struct Terrain<'a>(&'a Map, usize);
impl Terrain<'_> {
    fn leg(&self) -> &Leg {
        &self.0.legs[self.1]
    }
}
impl Space for Terrain<'_> {
    fn vacant(&self, lo: V, hi: V) -> bool {
        self.0.chart.hulls.vacant(lo, hi, &self.leg().avoid)
    }
    fn passes(&self, a: V, b: V) -> bool {
        self.0.chart.hulls.passes(a, b, &self.leg().avoid)
    }
    fn under(&self, at: V) -> (Under, f32) {
        match self.0.chart.hulls.footing(at, DEPTH, &self.leg().avoid) {
            Some((n, drop)) if slope(n) => (Under::Ramp, drop),
            Some((_, drop)) => (Under::Floor, drop),
            None => (Under::Nothing, DEPTH),
        }
    }
    fn depth(&self) -> f32 {
        DEPTH
    }
    fn warps(&self) -> Vec<(V, V, V)> {
        let warps = self.leg().warps.iter();
        warps.map(|w| (w.lo, w.hi, w.to)).collect()
    }
}
fn slope(n: V) -> bool {
    (0.1..0.7).contains(&n[2])
}

/// Where an untouched flight ends, the one thing a surfer checks constantly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Fate {
    /// Still flying after the look-ahead. Place and speed then.
    Air(V, f32),
    /// A ramp: where, and the speed left after clipping onto it.
    Ramp(V, f32, f32),
    /// Solid ground without a reset on it: safe, but the speed is gone.
    Floor(V, f32),
    /// A wall or a reset, after this many seconds.
    Lost(f32),
}

/// The plan for one leg: from about where the rider is to the gate the clock
/// wants next.
pub(super) struct Guide {
    map: Arc<Map>,
    gate: usize,
    field: Field,
}
impl Guide {
    fn solve(
        map: &Arc<Map>,
        gate: usize,
        from: V,
        after: Option<&Self>,
        seen: &Evidence,
        like: Option<&Self>,
    ) -> Option<Self> {
        let world = map.chart.hulls.extent()?;
        let goals = &map.legs.get(gate)?.goals;
        let rest = after.map(|g| move |at: V| g.cost(at));
        let beyond = rest.as_ref().map(|f| f as &dyn Fn(V) -> Option<f32>);
        let space = Terrain(map, gate);
        let like = like.map(|g| &g.field);
        let field = Field::solve(&space, world, from, goals, beyond, seen, like)?;
        Some(Self {
            map: map.clone(),
            gate,
            field,
        })
    }
    fn terrain(&self) -> Terrain<'_> {
        Terrain(&self.map, self.gate)
    }
    pub fn cost(&self, at: V) -> Option<f32> {
        self.field.cost(&self.terrain(), at)
    }
    pub fn ahead(&self, at: V, reach: f32) -> Option<V> {
        self.field.ahead(&self.terrain(), at, reach)
    }
    /// Where the flight could end: straight on, or in a steady turn either
    /// way. A surfer who leaves one ramp for the next is usually turning, and
    /// judged on a straight line alone every such transfer looks like a fall.
    /// Also how near the gate the flight gets on the way, so that missing a
    /// ledge by a hand is better than missing it by a house.
    /// Contacts here are never fed to the mover.
    pub fn fate(&self, p: &Player, gravity: f32) -> (Fate, f32) {
        // Strafing adds at most 30 units/s sideways in each 0.015 s tick.
        let most = (30. / p.speed().max(60.)).min(0.5) / 0.015;
        let worth = |f: &(Fate, f32)| match *f {
            (Fate::Ramp(_, left, t), near) => 200. - near + 0.4 * left - 60. * t,
            (Fate::Air(_, left), near) => -300. - near + 0.3 * left,
            (Fate::Floor(_, t), near) => -400. - near - 60. * t,
            (Fate::Lost(t), near) => -2000. - near + 100. * t,
        };
        [0., 0.85, -0.85, 0.4, -0.4]
            .into_iter()
            .map(|k| self.flight(p, k * most, gravity))
            .max_by(|a, b| worth(a).total_cmp(&worth(b)))
            .unwrap()
    }
    fn flight(&self, p: &Player, turn: f32, gravity: f32) -> (Fate, f32) {
        const STEP: f32 = 0.16;
        const COUNT: usize = 14;
        let land = &self.terrain();
        let hulls = &land.0.chart.hulls;
        let avoid = &land.leg().avoid;
        let (s, c) = (turn * STEP).sin_cos();
        let mut v = p.vel;
        let mut from = p.pos;
        let mut near = 1e5f32;
        for i in 1..=COUNT {
            let t = i as f32 * STEP;
            let [x, y, z] = v;
            let after = [x * c - y * s, x * s + y * c, z - gravity * STEP];
            let to = std::array::from_fn(|k| from[k] + 0.5 * (v[k] + after[k]) * STEP);
            if !hulls.passes(from, to, avoid) {
                let Some((spot, n)) = hulls.contact(from, to) else {
                    return (Fate::Lost(t), near);
                };
                if !hulls.passes(from, spot, avoid) {
                    return (Fate::Lost(t), near);
                }
                if n[2] < 0.05 {
                    // Against the face of a ledge: how far below its edge is
                    // exactly what the next try has to gain.
                    return (Fate::Lost(t), near.min(self.cost(spot).unwrap_or(1e5)));
                }
                // From a landing the way goes on. What was passed before it
                // no longer matters.
                let rest = self.cost(spot).unwrap_or(1e5);
                if !slope(n) {
                    return (Fate::Floor(spot, t), rest);
                }
                let into: f32 = (0..3).map(|k| after[k] * n[k]).sum();
                let along: V = std::array::from_fn(|k| after[k] - into * n[k]);
                return (Fate::Ramp(spot, distance(along, [0.; 3]), t), rest);
            }
            if i % 2 == 0 || near < 1200. {
                near = near.min(self.cost(to).unwrap_or(1e5));
            }
            v = after;
            from = to;
        }
        (Fate::Air(from, distance(v, [0.; 3])), near)
    }
}

/// Plans ahead of the search on a few threads, so that it rarely waits.
pub(super) struct Planner {
    map: Arc<Map>,
    work: Arc<Work>,
}
/// Each leg is solved twice: once plainly, to learn where its gate is best
/// entered from, and once aiming at the good end of its own gate.
struct Work {
    plain: Vec<Slot>,
    full: Vec<Slot>,
    first: usize,
    /// Gate being searched, and the next job to hand out.
    current: AtomicUsize,
    next: AtomicUsize,
    over: AtomicBool,
}
#[derive(Default)]
struct Slot {
    state: Mutex<State>,
    ready: Condvar,
}
#[derive(Default)]
enum State {
    #[default]
    Waiting,
    Done(Option<Arc<Guide>>),
}
impl Slot {
    fn put(&self, g: Option<Arc<Guide>>) {
        *self.state.lock().unwrap() = State::Done(g);
        self.ready.notify_all();
    }
    fn get(&self) -> Option<Arc<Guide>> {
        let mut state = self.state.lock().unwrap();
        loop {
            match &*state {
                State::Done(g) => return g.clone(),
                State::Waiting => state = self.ready.wait(state).unwrap(),
            }
        }
    }
}
/// Legs planned beyond the one being searched. Each holds tens of megabytes.
const LEAD: usize = 3;

impl Drop for Planner {
    fn drop(&mut self) {
        self.work.over.store(true, Ordering::Release);
    }
}
impl Planner {
    pub fn new(chart: Chart, course: &Course, track: usize, first: usize, start: V) -> Self {
        let stages = course.display(0.).stages.max(1);
        let mut from = start;
        let volumes = course.guide_volumes(track);
        let legs: Vec<_> = volumes
            .into_iter()
            .enumerate()
            .map(|(gate, goals)| {
                let stage = (gate + 1).min(stages);
                // Back to this start or an earlier one, or to another track:
                // the clock never credits that, so no plan may use it.
                let lost = |to: V| {
                    (1..=stage).any(|s| course.start_contains(track, s, to))
                        || (0..32).any(|t| t != track && course.start_contains(t, 1, to))
                        || distance(to, start) < 96.
                };
                let (avoid, warps) = chart.warps(lost);
                let centre = |g: &(V, V)| std::array::from_fn(|i| (g.0[i] + g.1[i]) * 0.5);
                let begin = if gate <= first { start } else { from };
                if let Some(at) = goals
                    .iter()
                    .map(centre)
                    .min_by(|a, b| distance(*a, from).total_cmp(&distance(*b, from)))
                {
                    from = at;
                }
                Leg {
                    goals,
                    from: begin,
                    avoid,
                    warps,
                }
            })
            .collect();
        let count = legs.len();
        let map = Arc::new(Map { chart, legs });
        let slots = || (0..count).map(|_| Slot::default()).collect();
        let work = Arc::new(Work {
            plain: slots(),
            full: slots(),
            first,
            current: AtomicUsize::new(first),
            next: AtomicUsize::new(2 * first),
            over: AtomicBool::new(false),
        });
        let cores = thread::available_parallelism().map_or(4, |n| n.get());
        for _ in 0..(cores * 3 / 8).clamp(3, 6) {
            let (map, work) = (map.clone(), work.clone());
            thread::spawn(move || work.run(&map));
        }
        Self { map, work }
    }
    /// The plan for this gate, or one made for the actual arrival if the
    /// advance guess does not reach it.
    pub fn take(&self, gate: usize, from: V) -> Option<Arc<Guide>> {
        self.work.current.store(gate, Ordering::Release);
        let ready = self.work.full.get(gate)?.get();
        ready
            .filter(|g| g.cost(from).is_some())
            .or_else(|| self.replan(gate, from, &Evidence::default()))
    }
    pub fn replan(&self, gate: usize, from: V, seen: &Evidence) -> Option<Arc<Guide>> {
        let after = self.work.plain.get(gate + 1).and_then(Slot::get);
        let like = self.work.full.get(gate).and_then(Slot::get);
        let (after, like) = (after.as_deref(), like.as_deref());
        Guide::solve(&self.map, gate, from, after, seen, like).map(Arc::new)
    }
    pub fn gates(&self) -> usize {
        self.map.legs.len()
    }
}
impl Work {
    /// Jobs in order: plain 0, plain 1, full 0, plain 2, full 1... A full plan
    /// waits for its own plain one and the one after it. Other threads have
    /// those already.
    fn run(&self, map: &Arc<Map>) {
        let count = self.full.len();
        loop {
            let job = self.next.fetch_add(1, Ordering::AcqRel);
            let (gate, full) = match job {
                _ if job == 2 * self.first => (self.first, false),
                _ if job % 2 == 1 => (job.div_ceil(2), false),
                _ => (job / 2 - 1, true),
            };
            if gate >= count && full {
                return;
            }
            if gate >= count {
                continue;
            }
            while gate > self.current.load(Ordering::Acquire) + LEAD + usize::from(!full) {
                if self.over.load(Ordering::Acquire) {
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
            if self.over.load(Ordering::Acquire) {
                return;
            }
            let none = Evidence::default();
            let plain = |gate: usize| self.plain.get(gate).filter(|_| full).and_then(Slot::get);
            let (after, like) = (plain(gate + 1), plain(gate));
            let (after, like) = (after.as_deref(), like.as_deref());
            let plan = Guide::solve(map, gate, map.legs[gate].from, after, &none, like);
            let slot = if full { &self.full } else { &self.plain };
            slot[gate].put(plan.map(Arc::new));
        }
    }
}

/// `--surf-study route`: show the plans without running a search.
pub(in super::super) fn describe(
    game: &mut super::Game,
    chart: Chart,
    leg: super::Leg,
) -> wosnext::Result<()> {
    game.place(leg.0, leg.1.max(1), leg != (0, 0))?;
    let course = game.course.as_ref().ok_or("no timer to plan for")?;
    let first = leg.1.saturating_sub(1);
    let planner = Planner::new(chart, course, leg.0, first, game.player.pos);
    let last = if leg.1 == 0 {
        planner.gates()
    } else {
        first + 1
    };
    for gate in first..last {
        let from = planner.map.legs[gate].from;
        let clock = std::time::Instant::now();
        let Some(g) = planner.take(gate, from) else {
            println!("gate {gate}: no route from {from:.0?}");
            continue;
        };
        let way = g.field.path(&g.terrain(), from);
        let goals = &planner.map.legs[gate].goals;
        println!(
            "gate {gate}: from {from:.0?} route {:.0} straight {:.0} grain {} cells {} waited_ms {}",
            g.cost(from).unwrap_or(f32::NAN),
            goals
                .iter()
                .map(|&(a, _)| distance(a, from))
                .fold(f32::INFINITY, f32::min),
            g.field.grain(),
            g.field.cells,
            clock.elapsed().as_millis()
        );
        for p in way.iter().step_by((way.len() / 12).max(1)) {
            let under = g.terrain().under(*p);
            println!("  {p:.0?} {:.0} {under:?}", g.cost(*p).unwrap_or(f32::NAN));
        }
    }
    Ok(())
}

/// `--surf-study scan map:route x0 y0 x1 y1 z step`: what lies below a level.
/// Letters: normal towards +x e, -x w, +y n, -y s; digits: depth / 128.
pub(in super::super) fn scan(chart: &Chart, course: &Course, track: usize, v: &[f32]) {
    if let [x, y, z] = *v {
        // One column, as numbers.
        let (avoid, _) = chart.warps(|to| course.start_contains(track, 1, to));
        println!(
            "{x} {y} {:?}",
            chart.hulls.footing([x, y, z], 4000., &avoid)
        );
        return;
    }
    let [x0, y0, x1, y1, z, step] = *v else {
        return;
    };
    let (avoid, _) = chart.warps(|to| course.start_contains(track, 1, to));
    let mut y = y1;
    while y >= y0 {
        let mut row = format!("{y:7.0} ");
        let mut x = x0;
        while x <= x1 {
            let at = [x, y, z];
            row += &if !chart.hulls.passes(at, at, &avoid) {
                " ##".into()
            } else {
                match chart.hulls.footing(at, 4000., &avoid) {
                    None => "  .".to_string(),
                    Some((n, d)) => {
                        let c = if !slope(n) {
                            if n[2] > 0.7 { '_' } else { '|' }
                        } else if n[0].abs() > n[1].abs() {
                            if n[0] > 0. { 'e' } else { 'w' }
                        } else if n[1] > 0. {
                            'n'
                        } else {
                            's'
                        };
                        format!("{:2}{c}", (d / 128.) as i32)
                    }
                }
            };
            x += step;
        }
        println!("{row}");
        y -= step;
    }
}

/// `--surf-study cost map:route gate x y z ...`: the plan's value at points.
pub(in super::super) fn cost(
    game: &mut super::Game,
    chart: Chart,
    leg: super::Leg,
    v: &[f32],
) -> wosnext::Result<()> {
    game.place(leg.0, leg.1.max(1), leg != (0, 0))?;
    let course = game.course.as_ref().ok_or("no timer")?;
    let first = leg.1.saturating_sub(1);
    let planner = Planner::new(chart, course, leg.0, first, game.player.pos);
    let (gate, points) = v.split_first().ok_or("which gate?")?;
    let guide = planner
        .take(*gate as usize, game.player.pos)
        .ok_or("no plan")?;
    for p in points.chunks_exact(3) {
        let at = [p[0], p[1], p[2]];
        println!(
            "{at:?} {:?} ahead {:.0?}",
            guide.cost(at),
            guide.ahead(at, 150.)
        );
    }
    Ok(())
}

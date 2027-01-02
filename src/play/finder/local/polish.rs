// SPDX-License-Identifier: GPL-2.0-or-later
//! Turn near misses into hits. A beam and an archive both decide one short
//! stride at a time. Here whole lines are varied a little anywhere along the
//! leg, ridden to their end and judged only by how near the gate they got, so
//! a slower first ramp may pay for a better launch from the last one.
//! Steering is stored relative to the direction of travel: after a change the
//! rest of the line still turns the same way at the same moments.
use super::adapt::Adapt;
use super::archive::Archive;
use super::crew::{Crew, Job};
use super::guided::{clone, rank};
use super::route::Guide;
use super::steering::Sampler;
use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};
use wosnext::labsteer::Wish;

/// Ticks between snapshots.
const PART: usize = 16;
/// Lines varied together, and variations per round.
const ELITES: usize = 24;
const COUNT: usize = 384;
/// Rounds without a gain before it gives up, and rounds in which different
/// lines are kept from being crowded out by variations of the first.
const PATIENCE: usize = 70;
const MINGLE: usize = 60;
/// Ticks a line may fly on towards the gate after its last command.
const BEYOND: usize = 96;

/// What follows a changed stretch. The line arrives there at another moment,
/// speed or place than it used to.
#[derive(Clone, Copy, PartialEq)]
enum Tail {
    /// The same commands at the same ticks.
    Blind,
    /// The same commands, from the nearest point of the old path.
    Matched,
    /// Steer along the old path, keeping whatever speed was won.
    Tracked,
}
/// Ticks ahead on the old path that a tracking rider aims for.
const LOOK: usize = 10;

struct Elite {
    /// Where the line was after each command.
    path: Vec<V>,
    /// One snapshot every PART ticks, the first at the start of the leg.
    nodes: Vec<Node>,
    genes: Vec<Wish>,
    value: f32,
    family: usize,
}
impl Elite {
    fn copy(&self) -> Self {
        Self {
            path: self.path.clone(),
            nodes: self.nodes.iter().map(clone).collect(),
            genes: self.genes.clone(),
            ..*self
        }
    }
}
enum Trial {
    Elite(Elite),
    Crossed(Node),
    Finished(Node),
}

/// The start of one line with the end of another.
struct Splice {
    /// Whose path and family the end belongs to.
    elite: usize,
    start: Node,
    genes: Vec<Wish>,
    /// Commands from the first line, and how many more than it replaces.
    last: usize,
    moved: isize,
    tail: Tail,
}

/// One line whose steering is being leaned to either side, a little more here
/// and a little less there, by numbers that Adapt chooses.
struct Lean {
    base: Elite,
    /// First command that may change.
    from: usize,
    adapt: Adapt,
    tries: Vec<Vec<f32>>,
    best: f32,
    stale: usize,
}
/// Ticks between two of those numbers, how many there may be, and how many
/// leanings are tried per round.
const SPAN: usize = 14;
const LEANS: usize = 56;
const LEANED: usize = 192;

fn lean(genes: &[Wish], from: usize, by: &[f32]) -> Vec<Wish> {
    let mut out = genes.to_vec();
    let mut owed = 0.;
    for (i, g) in out[from..].iter_mut().enumerate().filter(|(_, g)| !g.still) {
        let (k, t) = (i / SPAN, (i % SPAN) as f32 / SPAN as f32);
        let at = |k: usize| by[k.min(by.len() - 1)];
        let more = at(k) + (at(k + 1) - at(k)) * t;
        let was = if g.push == 0. { 0. } else { g.turn.signum() };
        // A coast stays one until the lean is worth a strafe.
        if was == 0. && more.abs() < 0.08 {
            continue;
        }
        // Spread a partial turn over ticks to either side: all of them gain.
        let want = was + more;
        owed += want.clamp(-1., 1.);
        let side = if owed > 0. { 1. } else { -1. };
        owed -= side;
        let sharp = if side == was { g.turn.abs() - 90. } else { 0. };
        let sharp = sharp + (want.abs() - 1.).max(0.) * 40. - (1. - want.abs()).max(0.) * 20.;
        *g = Wish::turn(side * (90. + sharp.max(0.)));
    }
    out
}

struct Vary {
    guide: Arc<Guide>,
    gate: usize,
    elites: Vec<Elite>,
    splices: Vec<Splice>,
    lean: Option<Lean>,
    /// The first round only replays the lines it was given.
    replay: bool,
    count: usize,
    seed: u32,
    next: AtomicUsize,
    steps: AtomicUsize,
    out: Mutex<Vec<(usize, Trial)>>,
}
impl Job for Vary {
    fn work(&self, game: &mut Game, plan: &Plan) -> Result<()> {
        loop {
            let i = self.next.fetch_add(1, Ordering::Relaxed);
            if let Some(i) = i.checked_sub(self.count) {
                let Some((elite, nodes, genes, change, tail)) = self.other(i) else {
                    return Ok(());
                };
                if let Some(t) = self.ride(game, plan, elite, nodes, &genes, change, tail)? {
                    self.out.lock().unwrap().push((self.count + i, t));
                }
                continue;
            }
            let elite = &self.elites[i % self.elites.len()];
            let mut genes = elite.genes.clone();
            let mut tail = Tail::Blind;
            let mut change = (0, 0, 0);
            if !self.replay {
                let mut random = Sampler::new(super::crew::mix(self.seed, i));
                change = mutate(&mut genes, &mut random);
                tail = match (random.uniform() * 4.) as usize {
                    0..=1 => Tail::Blind,
                    2 => Tail::Matched,
                    _ => Tail::Tracked,
                };
            }
            let part = (change.0 / PART).min(elite.nodes.len() - 1);
            let nodes = elite.nodes[..=part].iter().map(clone).collect();
            if let Some(trial) = self.ride(game, plan, elite, nodes, &genes, change, tail)? {
                self.out.lock().unwrap().push((i, trial));
            }
        }
    }
}

/// Change the line in one or two places. Returns the first changed tick, the
/// end of the changes, and how many ticks the rest moved by.
fn mutate(genes: &mut Vec<Wish>, random: &mut Sampler) -> (usize, usize, isize) {
    let (mut first, mut last) = (genes.len(), 0);
    let long = genes.len();
    for _ in 0..1 + (random.uniform() * 2.) as usize {
        let n = genes.len();
        // The last ramp decides most often, but any may be to blame.
        let back = random
            .uniform()
            .powf(if random.uniform() < 0.5 { 2. } else { 1. });
        let a = n.saturating_sub(1 + (back * n as f32) as usize);
        let b = (a + 1 + (random.uniform().powi(2) * 45.) as usize).min(n);
        let mut end = b;
        match (random.uniform() * 7.) as usize {
            // A steady turn: full, gentle, or sharper than it can gain from.
            0..=2 => {
                let turn = (random.uniform() - 0.5) * 2.4;
                let mut owed = random.uniform() - 0.5;
                for g in genes[a..b].iter_mut().filter(|g| !g.still) {
                    owed += turn.clamp(-1., 1.);
                    let side = if owed > 0. { 1. } else { -1. };
                    owed -= side;
                    g.turn = side * (90. + (turn.abs() - 1.).max(0.) * 60.);
                    g.push = 450.;
                }
            }
            // The rest of the line a moment later or sooner.
            3 => {
                let copy = genes[a];
                let shift = 1 + (random.uniform() * 6.) as usize;
                genes.splice(a..a, std::iter::repeat_n(copy, shift));
                end = a + shift;
                last += if last > a { shift } else { 0 };
            }
            4 => {
                let shift = (1 + (random.uniform() * 6.) as usize).min(n - a);
                genes.drain(a..a + shift);
                end = a;
                last = last.saturating_sub(if last > a { shift } else { 0 });
            }
            // Turns that cost speed, made no sharper than they need to be.
            5 => {
                let b = (a + 8 * (b - a)).min(n);
                end = b;
                for g in genes[a..b].iter_mut().filter(|g| !g.still) {
                    g.turn = g.turn.clamp(-90., 90.);
                }
            }
            _ => {
                let add = (random.uniform() - 0.5) * 24.;
                let coast = random.uniform() < 0.4;
                for g in &mut genes[a..b] {
                    if g.still {
                        g.turn = angle(g.turn + add);
                    } else if coast {
                        g.push = 0.;
                    } else {
                        g.turn += add * g.turn.signum() * 0.5;
                    }
                }
            }
        }
        first = first.min(a);
        last = last.max(end);
        if genes.is_empty() {
            break;
        }
    }
    let end = genes.len().saturating_sub(1);
    (first.min(end), last, genes.len() as isize - long as isize)
}

type Order<'a> = (&'a Elite, Vec<Node>, Vec<Wish>, (usize, usize, isize), Tail);
impl Vary {
    /// What to ride after the plain variations: splices, then leanings.
    fn other(&self, i: usize) -> Option<Order<'_>> {
        if let Some(s) = self.splices.get(i) {
            let change = (0, s.last, s.moved);
            let nodes = vec![clone(&s.start)];
            return Some((
                &self.elites[s.elite],
                nodes,
                s.genes.clone(),
                change,
                s.tail,
            ));
        }
        let l = self.lean.as_ref()?;
        let by = l.tries.get(i - self.splices.len())?;
        let nodes = l.base.nodes[..=l.from / PART].iter().map(clone).collect();
        let genes = lean(&l.base.genes, l.from, by);
        Some((&l.base, nodes, genes, (l.from, 0, 0), Tail::Blind))
    }

    #[allow(clippy::too_many_arguments)]
    fn ride(
        &self,
        game: &mut Game,
        plan: &Plan,
        elite: &Elite,
        mut nodes: Vec<Node>,
        genes: &[Wish],
        (_, last, moved): (usize, usize, isize),
        tail: Tail,
    ) -> Result<Option<Trial>> {
        let gravity = game.cmd.gravity;
        let mut used = genes[..((nodes.len() - 1) * PART).min(genes.len())].to_vec();
        let mut value = f32::NEG_INFINITY;
        let mut budget = Budget {
            deadline: Instant::now(),
            preview_at: Instant::now(),
            limit: 0,
            steps: 0,
            round: 0,
        };
        // The next command to read. Runs ahead or behind once matched.
        let mut at = used.len();
        let old = |i: usize| elite.path.get(i.checked_add_signed(-moved)?).copied();
        let mut result = None;
        loop {
            let n = nodes.last().unwrap();
            let left = (genes.len() + BEYOND).saturating_sub(at);
            let span = PART.min(left).min(LAST - n.block.len());
            if span < PART {
                break;
            }
            if tail != Tail::Blind && (last..genes.len()).contains(&at) {
                let near = (at.saturating_sub(12)..at + 12)
                    .filter_map(|i| Some((distance(old(i.checked_sub(1)?)?, n.p.pos), i)))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                at = near.map_or(at, |n| n.1);
            }
            let aim = if at + span > genes.len() {
                self.guide.ahead(n.p.pos, 700.).unwrap_or(n.p.pos)
            } else {
                n.p.pos
            };
            let child = super::deep::rollout(game, plan, n, span, &mut budget, false, |p, i| {
                let track = old(at + i + LOOK)
                    .filter(|_| tail == Tail::Tracked && at + i >= last && p.speed() > 200.);
                let gene = match (genes.get(at + i), track) {
                    (Some(g), Some(to)) if !g.still && p.grounded == 0 => Wish::towards(p, to),
                    (Some(g), _) => *g,
                    (None, _) => Wish::towards(p, aim),
                };
                used.push(gene);
                gene.input(p)
            })?;
            at += span;
            let Some(mut child) = child else {
                break;
            };
            if game.course.as_ref().unwrap().finished() {
                result = child.zero.is_some().then_some(Trial::Finished(child));
                break;
            }
            if child.gate > self.gate {
                result = Some(Trial::Crossed(child));
                break;
            }
            // The look-ahead costs more than the riding. Leave it out where
            // the line is nowhere near its best yet.
            child.way = self.guide.cost(child.p.pos).unwrap_or(n.way + 250.);
            if child.way < -elite.value + 2500. || self.replay {
                rank(&mut child, n.way, &self.guide, gravity);
                value = value.max(-child.reach + 0.02 * child.p.mechanical_energy(gravity));
            }
            nodes.push(child);
        }
        self.steps
            .fetch_add(budget.steps as usize, Ordering::Relaxed);
        if result.is_some() || value == f32::NEG_INFINITY {
            return Ok(result);
        }
        used.truncate((nodes.len() - 1) * PART);
        let ticks = nodes[1..].iter().flat_map(|n| &n.block.ticks);
        Ok(Some(Trial::Elite(Elite {
            path: ticks.map(|t| t.1.pos).collect(),
            nodes,
            genes: used,
            value,
            family: elite.family,
        })))
    }
}

/// The commands between a leg's arrival and a rider further on.
fn genes(n: &Node, from: &[Node]) -> Option<(Node, Vec<Wish>)> {
    let mut blocks = vec![];
    let mut at = &n.block;
    let start = loop {
        if let Some(start) = from.iter().find(|f| Arc::ptr_eq(&f.block, at)) {
            break start;
        }
        blocks.push(at);
        at = at.previous.as_ref()?;
    };
    let mut before = start.p;
    let mut out = vec![];
    for (input, dot) in blocks.iter().rev().flat_map(|b| &b.ticks) {
        out.push(Wish::read(*input, &before));
        before.vel = dot.vel;
        before.pos = dot.pos;
        before.grounded = i32::from(dot.flags & 2 != 0);
    }
    Some((clone(start), out))
}

/// Riders who pass a good line in the same direction, but with more to spare,
/// each followed by the rest of that line.
fn splices(elites: &[Elite], seen: &Archive, from: &[Node], gravity: f32) -> Vec<Splice> {
    let mut out = vec![];
    for (elite, e) in elites.iter().enumerate().take(6) {
        for (k, n) in e.nodes.iter().enumerate().skip(1).step_by(2) {
            let Some((start, mut genes)) = seen.better(&n.p, gravity).and_then(|n| genes(n, from))
            else {
                continue;
            };
            let last = genes.len();
            genes.extend(&e.genes[(k * PART).min(e.genes.len())..]);
            for tail in [Tail::Matched, Tail::Tracked] {
                out.push(Splice {
                    elite,
                    start: clone(&start),
                    genes: genes.clone(),
                    last,
                    moved: last as isize - (k * PART) as isize,
                    tail,
                });
            }
        }
    }
    out
}

pub(super) enum Found {
    Crossed(Vec<Node>),
    Finished(Node),
    /// The nearest lines, as riders for another archive.
    Nothing(Vec<Node>),
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    game: &mut Game,
    plan: &Plan,
    guide: &Arc<Guide>,
    crew: &Crew,
    gate: usize,
    from: &[Node],
    seen: &Archive,
    seed: u32,
    search: &mut Search,
) -> Result<Found> {
    let mut random = Sampler::new(seed);
    let gravity = game.cmd.gravity;
    let mut elites: Vec<Elite> = seen
        .nearest(16)
        .iter()
        .filter_map(|n| genes(n, from))
        .filter(|g| !g.1.is_empty())
        .enumerate()
        .map(|(family, (start, genes))| Elite {
            path: vec![],
            nodes: vec![start],
            genes,
            value: f32::NEG_INFINITY,
            family,
        })
        .collect();
    let mut crossed = vec![];
    let mut finished: Option<Node> = None;
    let (mut stale, mut extra, mut round) = (0, 0, 0);
    let mut lean: Option<Lean> = None;
    let mut leans = 0;
    while !elites.is_empty() && stale < PATIENCE && extra < 12 && crossed.len() < 200 {
        let replay = round == 0;
        let count = if replay { elites.len() } else { COUNT };
        if !search.budget.available((count * 600) as u32) {
            break;
        }
        let top = elites
            .iter()
            .map(|e| e.value)
            .fold(f32::NEG_INFINITY, f32::max);
        let splices = if round % 15 == 5 {
            splices(&elites, seen, from, gravity)
        } else {
            vec![]
        };
        if !replay && lean.as_ref().is_none_or(|l: &Lean| l.stale > 25) {
            // Work on the best line first, then on others in turn.
            let base = elites[leans % elites.len().min(6)].copy();
            leans += 1;
            let from = base.genes.len().saturating_sub(LEANS * SPAN) / PART * PART;
            let size = (base.genes.len() - from).div_ceil(SPAN).max(2);
            lean = Some(Lean {
                from,
                adapt: Adapt::new(size, LEANED, 0.12),
                tries: vec![],
                best: base.value,
                stale: 0,
                base,
            });
        }
        if let Some(l) = &mut lean {
            l.tries = l.adapt.ask(&mut random);
        }
        let first = count + splices.len();
        let job = Arc::new(Vary {
            guide: guide.clone(),
            gate,
            splices,
            lean: lean.take(),
            elites,
            replay,
            count,
            seed: (random.uniform() * 16777216.) as u32,
            next: AtomicUsize::new(0),
            steps: AtomicUsize::new(0),
            out: Mutex::default(),
        });
        crew.run(game, plan, job.clone())?;
        let job = Arc::into_inner(job).ok_or("a search thread kept its job")?;
        search.budget.steps += job.steps.into_inner() as u32;
        let mut out = job.out.into_inner().unwrap();
        out.sort_by_key(|o| o.0);
        lean = job.lean;
        if let Some(l) = &mut lean {
            let mut values = vec![f32::NEG_INFINITY; l.tries.len()];
            for (i, trial) in &out {
                if let Some(v) = i.checked_sub(first).and_then(|i| values.get_mut(i)) {
                    *v = match trial {
                        Trial::Elite(e) => e.value,
                        _ => 1e6,
                    };
                }
            }
            let now = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            l.stale = if now > l.best + 0.5 { 0 } else { l.stale + 1 };
            l.best = l.best.max(now);
            l.adapt.tell(&values);
            if l.adapt.sigma() < 0.002 {
                l.stale = usize::MAX;
            }
        }
        let mut pool = if replay { vec![] } else { job.elites };
        for (_, trial) in out {
            match trial {
                Trial::Elite(e) => pool.push(e),
                Trial::Crossed(n) => crossed.push(n),
                Trial::Finished(n) => {
                    let time = |n: &Node| n.zero.map(|z| n.block.len() - z);
                    if finished.as_ref().is_none_or(|old| time(&n) < time(old)) {
                        finished = Some(n);
                    }
                }
            }
        }
        if let Some(n) = finished {
            return Ok(Found::Finished(n));
        }
        // Keep the nearest, but let several different lines go on for a
        // while: the one in front first is often not the one that arrives.
        pool.sort_by(|a, b| b.value.total_cmp(&a.value));
        let share = if round < MINGLE { 4 } else { ELITES / 2 };
        elites = vec![];
        for e in pool {
            let kin = || elites.iter().filter(|o: &&Elite| o.family == e.family);
            if elites.len() < ELITES
                && kin().count() < share
                && kin().all(|o| (o.value - e.value).abs() > 0.3)
            {
                elites.push(e);
            }
        }
        let now = elites.first().map_or(f32::NEG_INFINITY, |e| e.value);
        stale = if now > top + 1. { 0 } else { stale + 1 };
        extra += usize::from(!crossed.is_empty());
        round += 1;
    }
    if !crossed.is_empty() {
        return Ok(Found::Crossed(crossed));
    }
    Ok(Found::Nothing(
        elites.into_iter().flat_map(|e| e.nodes).collect(),
    ))
}

#[test]
fn variations_report_the_first_tick_they_touch() {
    let gene = Wish::turn(90.);
    for seed in 0..500 {
        let mut genes = vec![gene; 200];
        let (first, last, moved) = mutate(&mut genes, &mut Sampler::new(super::crew::mix(7, seed)));
        assert!(first < genes.len() && first <= last && last <= genes.len());
        assert_eq!(genes.len() as isize, 200 + moved);
        for g in &genes[..first] {
            assert_eq!((g.turn, g.push), (90., 450.));
        }
    }
}

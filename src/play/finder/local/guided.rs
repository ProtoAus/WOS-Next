// SPDX-License-Identifier: GPL-2.0-or-later
//! Follow a planned route one gate at a time. Progress is the way left along
//! the plan, not the distance through a wall. Several arrivals survive each
//! gate, and a passage that keeps failing makes the next plan look elsewhere.
use super::archive::Archive;
use super::crew::{Crew, Round};
use super::route::{Fate, Guide, Planner};
use super::steering::Sampler;
use super::*;
use wosnext::labroute::Evidence;

/// Arrivals kept per gate. They differ in place, speed and heading.
const ARRIVALS: usize = 24;

/// How riders are compared. No single view wins every leg: the straight line
/// is better on open ramps, the plan where the way bends, and an archive when
/// the winning line looks worse for a while.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Style {
    /// The Quick beam's moves and lanes, and those of its recovery pass.
    Quick,
    Retry,
    /// The older Deep beam, measured straight to the gate.
    Straight,
    /// Measured along the plan.
    Route,
    /// Every distinct rider any attempt has reached, in cells this wide.
    Archive(f32),
}
impl Style {
    pub fn quick(self) -> bool {
        matches!(self, Self::Quick | Self::Retry)
    }
}
/// What one attempt at a leg may spend, from quick to stubborn.
pub(super) struct Effort {
    pub style: Style,
    width: usize,
    pub adaptive: bool,
    /// Rounds without getting closer.
    patience: usize,
    /// Plan around the passages that failed so far.
    detour: bool,
}
const fn effort(style: Style, width: usize, adaptive: bool, patience: usize) -> Effort {
    Effort {
        style,
        width,
        adaptive,
        patience,
        detour: false,
    }
}
const EFFORTS: [Effort; 8] = [
    effort(Style::Quick, WIDTH, false, 24),
    effort(Style::Retry, WIDTH, false, 24),
    effort(Style::Straight, WIDTH, true, 16),
    effort(Style::Route, 48, false, 14),
    Effort {
        detour: true,
        ..effort(Style::Route, 96, true, 20)
    },
    effort(Style::Archive(128.), 240, true, 300),
    effort(Style::Archive(128.), 240, true, 1500),
    Effort {
        detour: true,
        ..effort(Style::Archive(80.), 240, true, 900)
    },
];
/// The effort that is repeated when there is nothing else left to try.
const AGAIN: usize = 6;
/// Short beams for riders with energy to spare. Next to others they would be
/// dropped long before it pays.
const RELAY: Effort = effort(Style::Route, 64, false, 9);
const CHARGED: usize = 32;
/// Steps without progress after which a relay leaves its time to others.
const DRY: u32 = 40_000_000;
/// Varying whole lines pays once they nearly arrive.
const CLOSE: f32 = 3000.;
/// Moves tried per visit in an archive. It comes back for the others.
pub(super) const SAMPLE: usize = 9;

fn flat(p: &Player, to: V) -> f32 {
    let (x, y) = (to[0] - p.pos[0], to[1] - p.pos[1]);
    (x * p.vel[0] + y * p.vel[1]) / x.hypot(y).max(1.)
}

pub(super) fn rank(n: &mut Node, parent: f32, guide: &Guide, gravity: f32) {
    let p = n.p;
    // Off the planned space, remember the last known distance and get a
    // little worse: such a detour may still come back into it.
    let way = guide.cost(p.pos).unwrap_or(parent + 250.);
    n.way = way;
    let speed = p.speed();
    let energy = distance(p.vel, [0.; 3]).powi(2) / (2. * gravity);
    let aim = guide.ahead(p.pos, 400. + 0.4 * speed).unwrap_or(p.pos);
    let along = flat(&p, aim);
    let board = p.boarding != 0;
    // The last stretch is flown through the gate, whatever lies behind it.
    let far = ((way - 250.) / 900.).clamp(0., 1.);
    n.alive = true;
    let (future, left, risk) = if board || p.grounded != 0 {
        let soon = std::array::from_fn(|i| p.pos[i] + 0.35 * p.vel[i]);
        (guide.cost(soon).unwrap_or(way), speed, 0.)
    } else {
        let (fate, near) = guide.fate(&p, gravity);
        // Whoever lands on open ground hops on, as long as the way does not
        // lead up from there.
        let hop = match fate {
            Fate::Floor(at, _) if p.speed() > 500. => {
                guide.ahead(at, 500.).is_some_and(|to| to[2] < at[2] + 60.)
            }
            _ => false,
        };
        n.alive = hop || matches!(fate, Fate::Ramp(..) | Fate::Air(..));
        let near = |spare: f32| if near < 9e4 { near } else { way + spare };
        match fate {
            Fate::Ramp(_, left, t) => (near(200.), left, 130. - 50. * t),
            Fate::Air(_, left) => (near(400.), left * 0.8, -150.),
            Fate::Floor(..) if hop => (near(300.), 0.8 * speed, -100. * far),
            Fate::Floor(..) => (near(400.), 0.2 * speed, -250. * far),
            Fate::Lost(t) => (near(0.).min(way), 0., far * (420. * t - 1000.)),
        }
    };
    n.reach = future;
    n.worth = n.p.mechanical_energy(gravity) + 0.35 * (way - future + 0.4 * left + risk);
    n.score = [
        -way + 0.45 * along + 0.15 * energy + 0.5 * risk,
        -future + 0.4 * left + risk,
        -0.5 * way + energy + 0.25 * speed + 0.4 * risk,
        -way + 0.9 * p.vel[2] + 0.45 * energy + 0.5 * risk,
        -0.65 * way + 0.9 * speed + 320. * f32::from(board) + 0.5 * risk,
        -way.min(future) + 0.4 * along + 0.3 * energy + risk,
        -future + 0.5 * energy + 0.5 * p.vel[2].max(0.) + risk,
    ];
}

pub(super) fn clone(n: &Node) -> Node {
    Node {
        block: n.block.clone(),
        state: n.state.clone(),
        ..*n
    }
}

/// Spread the beam for the next leg over really different arrivals.
fn arrivals(mut all: Vec<Node>, next: Option<&Guide>, gravity: f32) -> Vec<Node> {
    if let Some(g) = next {
        for n in &mut all {
            rank(n, 1e6, g, gravity);
        }
    }
    let mut kept: Vec<Node> = vec![];
    let mut cells = BTreeSet::new();
    for coarse in [true, false] {
        for lane in [1, 2, 0, 3] {
            all.sort_by(|a, b| b.score[lane].total_cmp(&a.score[lane]));
            for n in &all {
                let p = n.p;
                let bin = if coarse { 192. } else { 48. };
                let key = (
                    coarse,
                    p.pos.map(|v| (v / bin).floor() as i32),
                    p.vel.map(|v| (v / (bin * 2.)).round() as i32),
                );
                if kept.len() < ARRIVALS && cells.insert(key) {
                    kept.push(clone(n));
                }
            }
        }
    }
    kept
}

/// Will this arrival live long enough to steer towards the next gate?
fn viable(n: &Node, next: &Guide, gravity: f32) -> bool {
    n.p.boarding != 0
        || n.p.grounded != 0
        || !matches!(next.fate(&n.p, gravity).0, Fate::Lost(t) if t < 0.9)
}

enum Outcome {
    /// Arrivals for the next leg. This climb can be continued for more.
    Across(Vec<Node>, Arc<Guide>),
    Finished(Node),
    /// Nothing left to try from here. Where the closest attempt got to.
    Stuck(V),
    Spent,
}

/// One beam on one leg. It can hand over arrivals and be resumed later.
struct Climb {
    guide: Arc<Guide>,
    effort: &'static Effort,
    beam: Vec<Node>,
    sampler: Sampler,
    closest: (f32, V),
    nearest: Option<Arc<Block>>,
    peak: f32,
    /// Rounds without getting closer along the plan, by whatever measure the
    /// attempt itself goes.
    astray: usize,
    stale: usize,
    rounds: usize,
    handed: usize,
}
impl Climb {
    fn new(guide: Arc<Guide>, effort: &'static Effort, from: &[Node], seed: u32, g: f32) -> Self {
        let mut beam: Vec<Node> = from.iter().map(clone).collect();
        for n in &mut beam {
            rank(n, 1e6, &guide, g);
        }
        Self {
            closest: (f32::INFINITY, beam[0].p.pos),
            nearest: None,
            peak: f32::NEG_INFINITY,
            astray: 0,
            guide,
            effort,
            beam,
            sampler: Sampler::new(seed),
            stale: 0,
            rounds: 0,
            handed: 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        &mut self,
        game: &mut Game,
        plan: &Plan,
        planner: &Planner,
        crew: &Crew,
        gate: usize,
        begin: Player,
        seen: &mut Archive,
        send: &mut impl FnMut(Batch) -> Result<()>,
        search: &mut Search,
        best: &mut Option<Line>,
    ) -> Result<Outcome> {
        let gravity = game.cmd.gravity;
        let effort = self.effort;
        let mut crossed: Vec<Node> = vec![];
        let mut doubtful: Vec<Node> = vec![];
        let mut ahead: Option<Arc<Guide>> = None;
        let mut extra = 0;
        let archive = matches!(effort.style, Style::Archive(_));
        let quick = effort.style.quick();
        let retry = effort.style != Style::Quick;
        let limit = if archive { 6000 } else { LAST / STRIDE };
        while self.rounds < limit {
            self.rounds += 1;
            let budget = &mut search.budget;
            budget.round = self.rounds.min(ROUNDS) as u32;
            let moves = if archive { SAMPLE + 3 } else { 24 };
            let cost = (self.beam.len() * moves * STRIDE) as u32;
            if !budget.available(cost) {
                search.memory.stop = if budget.steps + cost > budget.limit {
                    Stop::Steps
                } else {
                    Stop::Timeout
                };
                return Ok(Outcome::Spent);
            }
            let round = Round::new(
                &self.guide,
                effort,
                std::mem::take(&mut self.beam),
                (gate, begin),
                search.memory.generation,
                (self.sampler.uniform() * 16777216.) as u32,
            );
            let mut next = vec![];
            let mut finish: Option<Node> = None;
            for mut part in crew.expand(game, plan, round)? {
                budget.steps += part.steps;
                next.append(&mut part.open);
                for n in part.finished {
                    let time = |n: &Node| n.zero.map(|z| n.block.len() - z);
                    if finish.as_ref().is_none_or(|old| time(&n) < time(old)) {
                        finish = Some(n);
                    }
                }
                for n in part.crossed {
                    let line = Line::partial(&n);
                    if best.as_ref().is_none_or(|old| line.gate > old.gate) {
                        *best = Some(line);
                    }
                    if ahead.is_none() {
                        ahead = planner.take(gate + 1, n.p.pos);
                    }
                    // Touching the gate on the way down a shaft is not an
                    // approach to anything.
                    if ahead.as_ref().is_none_or(|g| viable(&n, g, gravity)) {
                        crossed.push(n);
                    } else if doubtful.len() < 4 * ARRIVALS {
                        doubtful.push(n);
                    }
                }
            }
            if let Some(n) = finish {
                return Ok(Outcome::Finished(n));
            }
            let mut better = false;
            // Falling into a pit below the gate is not getting closer to it.
            let counts = |n: &&Node| n.zero.is_some() && (n.alive || n.reach < 400.);
            for n in next.iter().filter(counts) {
                if n.way + if archive { 8. } else { 24. } < self.closest.0 {
                    self.closest = (n.way, n.p.pos);
                    self.nearest = Some(n.block.clone());
                    better = true;
                    let line = Line {
                        score: -n.way,
                        ..Line::partial(n)
                    };
                    if best.as_ref().is_none_or(|old| line.beats(old)) {
                        *best = Some(line);
                    }
                }
            }
            self.astray = if better { 0 } else { self.astray + 1 };
            if (quick || effort.style == Style::Straight) && self.astray < 90 {
                // These do not know the plan and improve by their own measure.
                let value = |n: &Node| n.score[0] + n.boards.min(96) as f32 * 0.6;
                let top = next.iter().map(value).fold(f32::NEG_INFINITY, f32::max);
                if top > self.peak {
                    self.peak = top;
                    better = true;
                }
            }
            self.stale = if better { 0 } else { self.stale + 1 };
            let over = self.stale >= effort.patience || next.is_empty() && !archive;
            let preview = Instant::now() >= search.budget.preview_at;
            let mut pruned = vec![];
            self.beam = if archive {
                for n in next {
                    seen.add(n);
                }
                seen.pick(effort.width, gravity, &mut self.sampler)
            } else if next.is_empty() {
                vec![]
            } else {
                for n in &next {
                    seen.add(clone(n));
                }
                let (kept, cut) = choose(next, retry, preview, false, effort.width);
                pruned = cut;
                kept
            };
            if !crossed.is_empty() {
                // The first one across is rarely the one with the best line
                // into the next ramp. Give slower approaches their turn.
                extra += 1;
                let wait = if archive { 40 } else { 8 };
                if over || extra >= wait || (extra >= 3 && crossed.len() >= 60) {
                    self.stale = 0;
                    self.handed += 1;
                    if let Some(guide) = ahead {
                        return Ok(Outcome::Across(crossed, guide));
                    }
                    return Ok(Outcome::Stuck(self.closest.1));
                }
            }
            if over && !doubtful.is_empty() {
                // The look-ahead is only a guess. Let the mover decide.
                self.stale = 0;
                self.handed += 1;
                if let Some(guide) = ahead {
                    return Ok(Outcome::Across(doubtful, guide));
                }
            }
            if over {
                search.memory.stop = if self.beam.is_empty() {
                    Stop::Exhausted
                } else {
                    Stop::Stalled
                };
                self.beam.clear();
                break;
            }
            // An archive may hand back the start itself, which has no line yet.
            let lead = self
                .beam
                .iter()
                .filter(|n| n.block.len() > n.zero.unwrap_or(0))
                .min_by(|a, b| a.way.total_cmp(&b.way));
            if preview && let Some(lead) = lead {
                let budget = &mut search.budget;
                send(Batch {
                    phase: Phase::Search,
                    width: effort.width as u32,
                    round: budget.round,
                    steps: budget.steps,
                    kept: self.beam.len() as u32,
                    zero: lead.zero.unwrap_or(0),
                    lead: lead.block.line().into_iter().map(|(_, dot)| dot).collect(),
                    paths: self
                        .beam
                        .iter()
                        .skip(1)
                        .take(PREVIEW_PATHS)
                        .map(|n| n.block.tail())
                        .filter(|v| v.len() >= 2)
                        .collect(),
                    pruned,
                })?;
                budget.preview_at = Instant::now() + PREVIEW_INTERVAL;
            }
        }
        // Out of rounds is out of ideas. Nothing may resume this one.
        self.beam.clear();
        Ok(Outcome::Stuck(self.closest.1))
    }
}

/// A gate that was reached, and everything tried from it so far.
struct Stage {
    guide: Arc<Guide>,
    from: Vec<Node>,
    climb: Option<Climb>,
    tries: usize,
    evidence: Evidence,
    seen: Archive,
}
/// How often one climb is asked for other arrivals before a fresh effort.
const REFILLS: usize = 8;

pub(super) fn explore(
    game: &mut Game,
    plan: &Plan,
    planner: &Planner,
    crew: &Crew,
    send: &mut impl FnMut(Batch) -> Result<()>,
    search: &mut Search,
) -> Result<Option<Line>> {
    // One line per attempt on stderr, for --surf-search and --surf-study.
    let trace = std::env::var_os("WOS_LAB_TRACE").is_some();
    let empty = Block {
        offset: 0,
        previous: None,
        ticks: vec![],
    };
    let anchor = Node::save(game, empty, None, 0, plan, false)?;
    let first = anchor.gate;
    let gravity = game.cmd.gravity;
    let mut best: Option<Line> = None;
    let Some(guide) = planner.take(first, anchor.p.pos) else {
        return Ok(None);
    };
    let mut first_leg;
    let mut stages = vec![Stage {
        guide,
        from: vec![anchor],
        climb: None,
        tries: 0,
        evidence: Evidence::default(),
        seen: Archive::new(128.),
    }];
    while let Some(stage) = {
        first_leg = stages.len() == 1;
        stages.last_mut()
    } {
        let gate = stage.from[0].gate;
        let begin = stage.from[0].p;
        // Continue for other arrivals, or start over with more effort.
        let climb = match &mut stage.climb {
            Some(c) if !c.beam.is_empty() && c.handed < REFILLS => c,
            slot => {
                // With no leg before it to blame, the first one gets all the
                // time that is left, every other time from an empty archive.
                let again = (first_leg && stage.tries >= EFFORTS.len()).then_some(AGAIN);
                if again.is_some() && stage.tries % 2 == 0 {
                    stage.seen = Archive::new(128.);
                }
                let Some(effort) = EFFORTS.get(stage.tries).or(again.map(|i| &EFFORTS[i])) else {
                    if trace {
                        eprintln!("gate {gate}: back to the leg before");
                    }
                    stages.pop();
                    continue;
                };
                let seed = search.memory.generation + (stage.tries * 7919) as u32;
                stage.tries += 1;
                let guide = if effort.detour && !stage.evidence.is_empty() {
                    planner.replan(gate, begin.pos, &stage.evidence)
                } else {
                    None
                };
                let guide = guide.unwrap_or_else(|| stage.guide.clone());
                let mut from: Vec<Node> = stage.from.iter().map(clone).collect();
                if let Style::Archive(grain) = effort.style {
                    let old = std::mem::replace(&mut stage.seen, Archive::new(grain));
                    stage.seen = old.rebuild(grain, |n| rank(n, n.way, &guide, gravity));
                    for n in &mut from {
                        rank(n, 1e6, &guide, gravity);
                        stage.seen.add(clone(n));
                    }
                }
                slot.insert(Climb::new(guide, effort, &from, seed, gravity))
            }
        };
        let (clock, steps, rounds) = (Instant::now(), search.budget.steps, climb.rounds);
        let mut out = climb.run(
            game,
            plan,
            planner,
            crew,
            gate,
            begin,
            &mut stage.seen,
            send,
            search,
            &mut best,
        )?;
        let used = climb.rounds - rounds;
        if trace {
            let what = match &out {
                Outcome::Across(n, _) => format!("{} arrivals", n.len()),
                Outcome::Finished(n) => format!("finish at {}", n.block.len()),
                Outcome::Stuck(at) => format!(
                    "stuck at {at:.0?}, {:.0} of {:.0} left",
                    climb.closest.0,
                    climb.guide.cost(begin.pos).unwrap_or(f32::NAN)
                ),
                Outcome::Spent => "out of budget".into(),
            };
            eprintln!(
                "gate {gate} try {} width {} archive {} from {}: {what}; rounds {used} steps {} ms {}",
                stage.tries,
                climb.effort.width,
                stage.seen.len(),
                stage.from.len(),
                search.budget.steps - steps,
                clock.elapsed().as_millis()
            );
        }
        let style = climb.effort.style;
        let planned = matches!(style, Style::Route | Style::Archive(_));
        let mut near = climb.closest.0;
        while planned && matches!(out, Outcome::Stuck(_)) {
            let (before, begun) = (near, search.budget.steps);
            let groups = stage.seen.charged(CHARGED, gravity);
            for (k, from) in groups.into_iter().enumerate() {
                let seed = search.budget.steps + 977 * k as u32;
                let mut relay = Climb::new(climb.guide.clone(), &RELAY, &from, seed, gravity);
                let got = relay.run(
                    game,
                    plan,
                    planner,
                    crew,
                    gate,
                    begin,
                    &mut stage.seen,
                    send,
                    search,
                    &mut best,
                )?;
                near = near.min(relay.closest.0);
                let dry = search.budget.steps - begun > DRY && near > 0.97 * before;
                if !matches!(got, Outcome::Stuck(_)) {
                    out = got;
                    break;
                }
                if dry {
                    break;
                }
            }
            if trace {
                eprintln!(
                    "relay: {before:.0} to {near:.0} left, steps {} ms {}",
                    search.budget.steps - steps,
                    clock.elapsed().as_millis()
                );
            }
            if near > 0.97 * before {
                break;
            }
        }
        if let (Outcome::Stuck(_), Style::Archive(_)) = (&out, style)
            && near < CLOSE
        {
            let seed = search.memory.generation + 31 * stage.tries as u32;
            let found = polish::run(
                game,
                plan,
                &climb.guide,
                crew,
                gate,
                &stage.from,
                &stage.seen,
                seed,
                search,
            )?;
            match found {
                polish::Found::Finished(n) => out = Outcome::Finished(n),
                polish::Found::Crossed(nodes) => {
                    if let Some(guide) = planner.take(gate + 1, nodes[0].p.pos) {
                        best = Some(Line::partial(&nodes[0]));
                        out = Outcome::Across(nodes, guide);
                    }
                }
                polish::Found::Nothing(nodes) => {
                    for n in nodes {
                        stage.seen.add(n);
                    }
                }
            }
        }
        match out {
            Outcome::Finished(n) => {
                let ticks = n.block.len() - 1 - n.zero.ok_or("missing departure")?;
                return Ok(Some(Line {
                    finish: Some(ticks),
                    ..Line::partial(&n)
                }));
            }
            Outcome::Across(nodes, guide) => {
                let from = arrivals(nodes, Some(&guide), gravity);
                // Only the leg before this one is likely to be continued.
                if let Some(old) = stages.len().checked_sub(2) {
                    stages[old].seen = Archive::new(128.);
                }
                stages.push(Stage {
                    guide,
                    from,
                    climb: None,
                    tries: 0,
                    evidence: Evidence::default(),
                    seen: Archive::new(128.),
                });
            }
            Outcome::Stuck(at) => {
                // Arrivals that die at once will not do better with a wider
                // beam. Ask the leg before for others.
                if stages.len() > 1 && used <= 6 && stages.last().unwrap().tries >= 5 {
                    stages.pop();
                    continue;
                }
                let stage = stages.last_mut().unwrap();
                // Blame the stretch right after the closest approach. Later
                // efforts alternate between this plan and a detour.
                for k in 0..4 {
                    if let Some(p) = stage.guide.ahead(at, 300. * k as f32) {
                        stage.evidence.blame(p, 0.8);
                    }
                }
            }
            Outcome::Spent => return Ok(best),
        }
    }
    Ok(best)
}

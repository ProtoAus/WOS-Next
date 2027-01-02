// SPDX-License-Identifier: GPL-2.0-or-later
//! Branch one round of a planned search on several threads. Every thread has
//! its own copy of the map and the timer. Which thread expands a rider never
//! matters: seeds belong to the rider and results are put back in order.
use super::guided::{Effort, SAMPLE, Style, rank};
use super::route::Guide;
use super::steering::{Population, Sampler};
use super::*;
use std::{
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};
use wosnext::labsteer::Wish;

/// Opens another copy of the mounted map.
pub(in super::super) type Open = dyn Fn() -> Result<Game> + Send + Sync;

pub(super) struct Round {
    guide: Arc<Guide>,
    effort: &'static Effort,
    nodes: Vec<Node>,
    gate: usize,
    /// How the leg was entered.
    begin: Player,
    generation: u32,
    seed: u32,
    next: AtomicUsize,
    out: Mutex<Vec<(usize, Branches)>>,
}
#[derive(Default)]
pub(super) struct Branches {
    pub steps: u32,
    pub open: Vec<Node>,
    /// Reached the next gate, or the end.
    pub crossed: Vec<Node>,
    pub finished: Vec<Node>,
}

/// Something every thread takes a share of. Shares are handed out and results
/// collected by the job itself.
pub(super) trait Job: Send + Sync {
    fn work(&self, game: &mut Game, plan: &Plan) -> Result<()>;
}

pub(super) struct Crew {
    jobs: Vec<Sender<Arc<dyn Job>>>,
    done: Receiver<std::result::Result<(), String>>,
}
impl Crew {
    /// Leaves half of the machine to the game and everything else.
    pub fn size() -> usize {
        let cores = thread::available_parallelism().map_or(1, |n| n.get());
        (cores / 2).clamp(1, 8) - 1
    }
    pub fn new(open: Option<Arc<Open>>, leg: Leg) -> Self {
        let (send, done) = channel();
        let count = if open.is_some() { Self::size() } else { 0 };
        let jobs = (0..count)
            .map(|_| {
                let (job, jobs) = channel::<Arc<dyn Job>>();
                let (open, send) = (open.clone().unwrap(), send.clone());
                thread::spawn(move || {
                    // A thread that cannot open the map leaves its share to
                    // the others, and must still answer.
                    let mut own = open().and_then(|mut game| {
                        game.place(leg.0, leg.1.max(1), leg != (0, 0))?;
                        let plan = Plan::new(&game, leg);
                        Ok((game, plan))
                    });
                    while let Ok(job) = jobs.recv() {
                        let end = match &mut own {
                            Ok((game, plan)) => job.work(game, plan).map_err(|e| e.to_string()),
                            Err(_) => Ok(()),
                        };
                        // The owner takes the results back once nobody else
                        // holds the job.
                        drop(job);
                        if send.send(end).is_err() {
                            return;
                        }
                    }
                });
                job
            })
            .collect();
        Self { jobs, done }
    }
    /// Returns when every thread is done with it, this one included.
    pub fn run(&self, game: &mut Game, plan: &Plan, job: Arc<dyn Job>) -> Result<()> {
        for thread in &self.jobs {
            thread.send(job.clone())?;
        }
        let mut end = job.work(game, plan);
        for _ in &self.jobs {
            if let Err(e) = self.done.recv()? {
                end = end.and(Err(e.into()));
            }
        }
        end
    }
    pub fn expand(&self, game: &mut Game, plan: &Plan, round: Round) -> Result<Vec<Branches>> {
        let round = Arc::new(round);
        self.run(game, plan, round.clone())?;
        let mut parts = std::mem::take(&mut *round.out.lock().unwrap());
        parts.sort_by_key(|p| p.0);
        check(parts.len() == round.nodes.len(), "a search thread stopped")?;
        Ok(parts.into_iter().map(|p| p.1).collect())
    }
}

/// Neighbouring seeds of a linear generator give neighbouring samples.
pub(super) fn mix(seed: u32, i: usize) -> u32 {
    let mut x = seed ^ (i as u32).wrapping_mul(0x9e37_79b9);
    x = (x ^ (x >> 16)).wrapping_mul(0x45d9_f3b5);
    x = (x ^ (x >> 15)).wrapping_mul(0x2c1b_3c6d);
    x ^ (x >> 16)
}

impl Job for Round {
    fn work(&self, game: &mut Game, plan: &Plan) -> Result<()> {
        loop {
            let i = self.next.fetch_add(1, Ordering::Relaxed);
            let Some(n) = self.nodes.get(i) else {
                return Ok(());
            };
            let found = self.branch(game, plan, n, i)?;
            self.out.lock().unwrap().push((i, found));
        }
    }
}
impl Round {
    pub fn new(
        guide: &Arc<Guide>,
        effort: &'static Effort,
        nodes: Vec<Node>,
        (gate, begin): (usize, Player),
        generation: u32,
        seed: u32,
    ) -> Self {
        Self {
            guide: guide.clone(),
            effort,
            nodes,
            gate,
            begin,
            generation,
            seed,
            next: AtomicUsize::new(0),
            out: Mutex::default(),
        }
    }

    fn menu(&self, plan: &Plan, n: &Node) -> Vec<Move> {
        let style = self.effort.style;
        if style.quick() {
            return actions(
                n,
                plan,
                n.block.len() == 0,
                style == Style::Retry,
                self.generation,
            );
        }
        let mut menu = super::deep::moves(n, plan, self.begin.yaw, true);
        if style == Style::Straight {
            return menu;
        }
        for reach in [250., 700., 1600.] {
            let Some(at) = self.guide.ahead(n.p.pos, reach) else {
                continue;
            };
            menu.push(Move::Towards(at));
            menu.push(Move::Weave(at));
            if n.p.grounded != 0 || n.p.speed() < 60. {
                for jump in [0, 10, STRIDE] {
                    menu.push(Move::Run(heading(n.p, at), jump));
                }
            }
        }
        for sign in [-1., 1.] {
            menu.push(Move::Arc(sign, 3));
            menu.push(Move::Arc(sign, 5));
        }
        menu
    }

    fn branch(&self, game: &mut Game, plan: &Plan, n: &Node, idx: usize) -> Result<Branches> {
        let gravity = game.cmd.gravity;
        let style = self.effort.style;
        let mut out = Branches::default();
        let mut span = STRIDE.min(LAST - n.block.len());
        if span == 0 {
            return Ok(out);
        }
        let mut menu = self.menu(plan, n);
        let mut random = Sampler::new(mix(self.seed, idx));
        let free = n.p.grounded == 0 && n.p.speed() > 300.;
        let windows = if matches!(style, Style::Archive(_)) {
            // A few moves per visit, and not always for the full stride:
            // some exits are one exact moment.
            span = span.min([STRIDE, STRIDE, 9, 5][(random.uniform() * 4.) as usize]);
            for i in 0..SAMPLE.min(menu.len()) {
                let left = (menu.len() - i) as f32;
                menu.swap(i, i + (random.uniform() * left) as usize);
            }
            menu.truncate(SAMPLE);
            if free { 3 } else { 0 }
        } else if self.effort.adaptive && idx % 3 == 0 && free {
            Population::COUNT
        } else {
            0
        };
        let mut population = Population::default();
        // Counts steps only. The search checks its limits between rounds.
        let mut budget = Budget {
            deadline: Instant::now(),
            preview_at: Instant::now(),
            limit: 0,
            steps: 0,
            round: 0,
        };
        for k in 0..menu.len() + windows {
            let action = menu.get(k);
            let window = action
                .is_none()
                .then(|| population.sample(&mut random, k - menu.len(), &out.open));
            let retry = style == Style::Retry;
            let hops = n.zero.is_some() && matches!(style, Style::Route | Style::Archive(_));
            let child = super::deep::rollout(game, plan, n, span, &mut budget, retry, |p, i| {
                if hops && Wish::hops(&p) {
                    return Wish::hop().input(p);
                }
                match window {
                    Some(w) => w.input(p, i),
                    None => action.unwrap().input(p, i),
                }
            })?;
            let Some(mut child) = child else {
                continue;
            };
            if game.course.as_ref().unwrap().finished() {
                if child.zero.is_some() {
                    out.finished.push(child);
                }
                continue;
            }
            if child.gate > self.gate {
                out.crossed.push(child);
                continue;
            }
            let plain = child.score;
            rank(&mut child, n.way, &self.guide, gravity);
            let lane = if style.quick() {
                child.score = plain;
                4
            } else if style == Style::Straight {
                child.score = plain;
                let Player { pos, yaw, .. } = self.begin;
                super::deep::rank(&mut child, pos, yaw, plan, true);
                5
            } else {
                1
            };
            if let Some(w) = window {
                population.record(child.score[lane], w, out.open.len());
            }
            out.open.push(child);
        }
        out.steps = budget.steps;
        Ok(out)
    }
}

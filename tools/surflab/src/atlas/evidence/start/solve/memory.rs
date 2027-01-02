// SPDX-License-Identifier: GPL-2.0-or-later
//! A saved line is evidence to replay, never a source of player or timer state.
use super::{
    Action, Chart, Contact, HOP, Input, LAST, Map, Node, NonZeroUsize, Path, Player, Route, Sample,
    Search, Snapshot, Target, feed, rank,
};
use std::collections::BTreeSet;
use wosnext::{
    Result, check,
    course::Attempt,
    labmemory::{Line, MAX_LINES, Mode, Session, Stop},
};

impl Chart {
    #[allow(dead_code)] // Desktop only; the standalone CLI keeps Chart::solve.
    pub(crate) fn solve_worker(
        &self,
        maps: &Path,
        map: &'static Map,
        route: Route,
        bonus: Option<NonZeroUsize>,
        memory: &mut Session,
    ) -> Result<()> {
        let (mut search, start) = Search::open(self, maps, map, route, true, bonus)?;
        if matches!(memory.mode, Mode::Fresh | Mode::Resume) {
            search.frontier = Some(Frontier::default());
        }
        let node = match memory.mode {
            Mode::Watch | Mode::Resume => search.restore_lines(memory)?,
            // A Deep job sent the path that its local scout found.
            _ if !memory.scout.is_empty() => {
                let (best, credited) = search.follow(memory)?;
                match best {
                    Some(n) if n.finished() => n,
                    best => {
                        // End with the search that runs without a scout, so a
                        // path that leads nowhere costs time but no progress.
                        let more = if bonus.is_some() {
                            search.run(start, 56)?
                        } else if map.stages > 1 {
                            let on = match credited {
                                Some(n) => search.deep(start, Some(n))?,
                                None => None,
                            };
                            match on {
                                Some(n) if n.finished() => Some(n),
                                on => {
                                    let anew = search.deep(start, None)?;
                                    let key = |n: &Node| (n.finished(), progress(n.state.attempt));
                                    [anew, on].into_iter().flatten().max_by_key(key)
                                }
                            }
                        } else {
                            search.find(start, None)?
                        };
                        let target = search.target;
                        let merit = |n: &Node| {
                            let near = -target.distance(n.state.p);
                            (n.finished(), progress(n.state.attempt), near)
                        };
                        match (more, best) {
                            (Some(a), Some(b)) if merit(&b) > merit(&a) => b,
                            (Some(n), _) | (None, Some(n)) => n,
                            _ => return Err("No usable timed line; no verified finish.".into()),
                        }
                    }
                }
            }
            _ if bonus.is_none()
                && map.stages > 1
                && std::env::var("WOS_LAB_DEEP").as_deref() == Ok("1") =>
            {
                search
                    .deep(start, None)?
                    .ok_or("No usable timed line; no verified finish.")?
            }
            _ if bonus.is_some() || (route == Route::MAIN && map.stages > 1) => search
                .run(start, 56)?
                .ok_or("No usable timed line; no verified finish.")?,
            _ => return search.solve(start, None, memory),
        };
        search.report(node, memory)
    }
}

pub(super) fn check_clock(now: Attempt, i: usize, zero: usize, dt: f32) -> Result<()> {
    let clock = i.checked_sub(zero).map(|t| t as f64 * f64::from(dt));
    check(
        now.clock() == clock && (i != zero || now.running()),
        "replay clock diverged",
    )
}

fn progress(a: Attempt) -> (usize, usize) {
    (a.leg().1, a.checkpoints())
}

fn line(inputs: Vec<Input>, zero: usize, a: Attempt, p: Player) -> Line {
    let (stage, gates) = progress(a);
    Line::new(inputs, zero, a.over() || a.handed_over(), stage, gates, p)
}

// Keep some of the furthest survivors even when the closest approach came
// earlier. A resumed pass can then search beyond the previous round limit.
#[derive(Default)]
pub(super) struct Frontier {
    near: Vec<Line>,
    horizon: Vec<Line>,
    nearest: f32,
    capped: bool,
}

struct Rebuilt {
    node: Node,
    cut: usize,
    split: Option<(Attempt, Player)>,
}

impl Search<'_> {
    pub(super) fn remember(&mut self, beam: &[Node], horizon: bool) {
        let Some(f) = &mut self.frontier else { return };
        f.capped |= horizon;
        let Some(first) = beam.first() else { return };
        let split = progress(first.state.attempt);
        if let Some(old) = f.near.first() {
            if split < (old.stage, old.gates) {
                return;
            }
            if split > (old.stage, old.gates) {
                f.near.clear();
                f.horizon.clear();
            }
        }
        let mut order: Vec<_> = beam.iter().collect();
        order.sort_by(|a, b| {
            self.target
                .distance(a.state.p)
                .total_cmp(&self.target.distance(b.state.p))
        });
        let out = if horizon {
            if f.horizon
                .first()
                .is_some_and(|old| old.inputs.len() >= order[0].path.len())
            {
                return;
            }
            &mut f.horizon
        } else {
            let distance = self.target.distance(order[0].state.p);
            if !f.near.is_empty() && distance >= f.nearest {
                return;
            }
            f.nearest = distance;
            &mut f.near
        };
        // The beam already separates fine position/velocity cells. First
        // favour distinct exit histories and approach sectors among them.
        let mut seen = BTreeSet::new();
        let (distinct, rest): (Vec<_>, Vec<_>) = order
            .into_iter()
            .partition(|n| seen.insert((n.via, rank::corridor(n.state.p))));
        *out = distinct
            .into_iter()
            .chain(rest)
            .map(|n| {
                line(
                    n.path.clone(),
                    n.path.len() - 1 - n.elapsed as usize,
                    n.state.attempt,
                    n.state.p,
                )
            })
            // Keep earlier options if most of this beam just died.
            .chain(std::mem::take(out))
            .take(MAX_LINES)
            .collect();
    }

    // Reconstruct the native state, trail, and ramp history together. A
    // rewind must not inherit the previous leg's target or cross departure.
    fn rebuild(
        &mut self,
        inputs: &[Input],
        zero: usize,
        done: bool,
        generation: u32,
    ) -> Result<Rebuilt> {
        let mut vis = feed::Trail::default();
        let mut contact = Contact::default();
        let mut via = [None; 2];
        let mut off = false;
        let mut split = (self.world.route.start(), 0);
        let mut crossing = None;
        let mut earliest = zero;
        let mut departure = None;
        let mut exit = None;
        let p = self.replay_commands(inputs, zero, done, |search, i, before, p| {
            search.feed.note(&mut vis, &p, search.stats.steps);
            let now = search.world.course.attempt();
            if now.running() && departure.is_none() {
                departure = Some(i);
            }
            if i >= zero {
                if now.running() && split != progress(now) {
                    earliest = i;
                    split = progress(now);
                    crossing = Some((now, p));
                    exit = None;
                }
                off = i > zero && contact.update(before, Sample::read(p));
                if off {
                    exit = Some(i);
                    contact.remember(search.world.chart, &mut via);
                }
            }
            Ok(())
        })?;
        let node = Node {
            vis,
            state: Snapshot::capture(p, &self.world.course)?,
            path: inputs.to_vec(),
            elapsed: (inputs.len() - 1 - departure.ok_or("missing departure")?) as u32,
            contact,
            via,
            off,
        };
        Ok(Rebuilt {
            node,
            cut: decision(earliest, exit, inputs.len(), generation),
            split: crossing,
        })
    }

    fn restore_lines(&mut self, memory: &mut Session) -> Result<Node> {
        check(
            (1..=MAX_LINES).contains(&memory.saved.len()),
            "missing or oversized solver frontier",
        )?;
        let mut forward = Vec::new();
        let mut upstream = Vec::new();
        let mut incumbent = None;
        let mut reused = 0;
        let mut target = self.target;
        self.feed.width = 1;
        for (index, saved) in memory.saved.iter().enumerate() {
            check(index == 0 || !saved.finished, "finished alternate prefix")?;
            let Rebuilt { node, cut, split } =
                self.rebuild(&saved.inputs, saved.zero, saved.finished, memory.generation)?;
            let (stage, gates) = progress(node.state.attempt);
            check(
                saved.matches(
                    node.path.len() - 1 - node.elapsed as usize,
                    node.finished(),
                    stage,
                    gates,
                    node.state.p,
                ),
                "saved solver line diverged",
            )?;
            if memory.mode == Mode::Watch {
                return Ok(node);
            }
            // Aim from the real crossing, not from a failed terminal pose.
            if index == 0
                && let Some((a, p)) = split
            {
                target = Target::from_map(
                    self.world.chart,
                    &self.world.course,
                    a.leg(),
                    a.checkpoints(),
                    p,
                )?;
            }
            let rewind = cut < saved.inputs.len()
                && !upstream
                    .iter()
                    .any(|n: &Node| n.path == saved.inputs[..cut]);
            if rewind {
                let fork =
                    self.rebuild(&saved.inputs[..cut], saved.zero, false, memory.generation)?;
                upstream.push(fork.node);
            }
            let extend = !node.finished()
                && node.path.len() < LAST
                && !forward.iter().any(|n: &Node| n.path == node.path);
            if index == 0 {
                if extend {
                    forward.push(self.copy_running(&node)?);
                }
                incumbent = Some(node);
            } else if extend {
                forward.push(node);
            }
            reused += u32::from(extend || rewind);
        }
        let mut best = incumbent.ok_or("no saved incumbent")?;
        // Keep the upstream forks separate: a fast but doomed suffix will
        // otherwise outscore every earlier decision in the very first round.
        for beam in [forward, upstream] {
            let Some(first) = beam.first() else { continue };
            let a = first.state.attempt;
            check(
                beam.iter()
                    .all(|n| progress(n.state.attempt) == progress(a)),
                "mixed solver splits",
            )?;
            self.target = target;
            self.feed.width = 32;
            self.feed.round = 1;
            self.remember(&beam, false);
            let pass = Resume {
                generation: memory.generation,
                limit: if best.finished() {
                    best.elapsed
                } else {
                    u32::MAX
                },
            };
            if let Some(candidate) = self.expand(beam, false, Some(pass))? {
                let wins = if candidate.finished() {
                    !best.finished() || candidate.elapsed < best.elapsed
                } else {
                    let merit =
                        |n: &Node| (progress(n.state.attempt), -self.target.distance(n.state.p));
                    !best.finished() && merit(&candidate) > merit(&best)
                };
                if wins {
                    best = candidate;
                }
            }
        }
        memory.resumed = reused;
        Ok(best)
    }
}

// Exclusive prefix length. Vary the amount of the last ride to redo; if
// there was no measured exit, branch several steering windows before the end.
fn decision(earliest: usize, exit: Option<usize>, len: usize, generation: u32) -> usize {
    let back = (1 + generation as usize % 7) * HOP;
    exit.unwrap_or_else(|| len.saturating_sub(3 * HOP))
        .saturating_sub(back)
        .max(earliest + 1)
}

#[derive(Clone, Copy)]
pub(super) struct Resume {
    generation: u32,
    pub limit: u32,
}

impl Resume {
    pub(super) fn vary(self, actions: &mut Vec<Action>, round: usize) {
        let phase = (self.generation as usize % 17 + round) % 17;
        for side in [-1., 1.] {
            actions.push(Action::Carve(side * (84. + phase as f32), 1 + phase % HOP));
        }
    }
}

// Called only after independent replay and successful terminal emission.
pub(super) fn record(
    memory: &mut Session,
    frontier: Option<Frontier>,
    inputs: Vec<Input>,
    zero: usize,
    a: Attempt,
    p: Player,
) {
    if memory.mode == Mode::Off {
        return;
    }
    let displayed = line(inputs, zero, a, p);
    memory.stop = if memory.mode == Mode::Watch {
        Stop::Replay
    } else if displayed.finished {
        Stop::Finish
    } else if displayed.inputs.len() == LAST || frontier.as_ref().is_some_and(|f| f.capped) {
        Stop::Horizon
    } else {
        Stop::Exhausted
    };
    memory.output.push(displayed);
    if let Some(f) = frontier {
        for candidate in f.horizon.into_iter().take(3).chain(f.near) {
            if memory.output.len() == MAX_LINES {
                break;
            }
            if !memory.output.contains(&candidate) {
                memory.output.push(candidate);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wosnext::simulation::Cmd;

    #[test]
    #[ignore = "requires SURFLAB_GARDEN_MAPS with pinned Garden BSP and zones"]
    fn garden_rebuilds_from_commands_and_rejects_changed_evidence() -> Result<()> {
        let maps = std::env::var_os("SURFLAB_GARDEN_MAPS").unwrap();
        let maps = Path::new(&maps);
        let map = Map::named("surf_garden").unwrap();
        let chart = Chart::prepare(maps, map, false)?;
        let route = Route::stage(7)?;
        let open = || Search::open(&chart, maps, map, route, false, None);
        let mut memory = Session {
            mode: Mode::Fresh,
            ..Session::default()
        };
        {
            let (mut search, start) = open()?;
            search.frontier = Some(Frontier::default());
            search.solve(start, None, &mut memory)?;
        }
        let winner = memory.output[0].clone();
        assert!(winner.finished && winner.stage == 7);
        assert_eq!(winner.inputs.len() - 1 - winner.zero, 593);
        assert!((2..=MAX_LINES).contains(&memory.output.len()));
        memory.saved = std::mem::take(&mut memory.output);
        memory.mode = Mode::Watch;
        {
            let (mut search, _) = open()?;
            let node = search.restore_lines(&mut memory)?;
            assert_eq!(search.stats.steps, winner.inputs.len());
            search.report(node, &mut memory)?;
            assert_eq!(memory.output, std::slice::from_ref(&winner));
            assert_eq!(memory.stop, Stop::Replay);
            memory.saved[0].gates += 1;
            assert!(search.restore_lines(&mut memory).is_err());
            memory.saved[0] = winner.clone();
            memory.saved[0].zero += 1;
            assert!(search.restore_lines(&mut memory).is_err());
        }
        memory.saved[0] = winner;
        memory.mode = Mode::Resume;
        memory.output.clear();
        memory.generation = 1;
        let (mut search, _) = open()?;
        search.frontier = Some(Frontier::default());
        let node = search.restore_lines(&mut memory)?;
        assert!(memory.resumed > 1 && node.finished() && node.elapsed <= 593);
        search.report(node, &mut memory)?;
        assert_eq!(memory.stop, Stop::Finish);
        Ok(())
    }

    #[test]
    #[ignore = "requires SURFLAB_GARDEN_MAPS with pinned Garden BSP and zones"]
    fn deep_main_replays_every_stage_and_watches_the_saved_finish() -> Result<()> {
        let root = std::env::var_os("SURFLAB_GARDEN_MAPS").unwrap();
        let maps = Path::new(&root);
        let map = Map::named("surf_garden").unwrap();
        let chart = Chart::prepare(maps, map, false)?;
        let open = || Search::open(&chart, maps, map, Route::MAIN, false, None);
        let mut memory = Session {
            mode: Mode::Fresh,
            ..Session::default()
        };
        {
            let (mut search, start) = open()?;
            search.frontier = Some(Frontier::default());
            let node = search.deep(start, None)?.expect("timed path");
            assert!(node.state.attempt.over());
            assert_eq!(node.state.attempt.leg(), (0, map.stages as usize));
            assert!(node.path.iter().all(|i| !i.restarts()));
            assert!(search.stats.steps <= wosnext::labfeed::MAX_STEPS as usize);
            search.report(node, &mut memory)?;
        }
        assert_eq!(memory.stop, Stop::Finish);
        memory.saved = std::mem::take(&mut memory.output);
        memory.mode = Mode::Watch;
        let (mut search, _) = open()?;
        let node = search.restore_lines(&mut memory)?;
        assert_eq!(search.stats.steps, memory.saved[0].inputs.len());
        search.report(node, &mut memory)?;
        assert_eq!(memory.output, memory.saved[..1]);
        assert_eq!(memory.stop, Stop::Replay);
        Ok(())
    }

    #[test]
    fn rewind_precedes_the_exit_but_never_crosses_the_split() {
        assert_eq!(decision(100, Some(300), 340, 0), 300 - HOP);
        assert_eq!(decision(100, Some(300), 340, 1), 300 - 2 * HOP);
        assert_eq!(decision(290, Some(300), 340, 2), 291);
        assert_eq!(decision(20, None, 21, u32::MAX), 21);
        assert!(decision(20, None, LAST, u32::MAX) < LAST);
    }

    #[test]
    fn effective_clock_distinguishes_waiting_departure_and_finish() {
        let waiting = Attempt::default();
        let running = Attempt::parse("running 0 2 0 0 0 1 held 0 - -").unwrap();
        let finish = Attempt::parse("finished 0 2 0 0 0.25 1 held 0 - -").unwrap();
        assert!(check_clock(waiting, 2, 3, 0.125).is_ok());
        assert!(check_clock(waiting, 3, 3, 0.125).is_err());
        assert!(check_clock(running, 3, 3, 0.125).is_ok());
        assert!(check_clock(running, 3, 4, 0.125).is_err());
        assert!(check_clock(finish, 5, 3, 0.125).is_ok());
        assert!(check_clock(finish, 5, 2, 0.125).is_err());
        let no_departure = Attempt::parse("finished 0 2 0 0 0 1 held 0 - -").unwrap();
        assert!(check_clock(no_departure, 3, 3, 0.125).is_err());
    }

    #[test]
    fn replayed_handover_is_first_and_frontier_is_bounded() {
        let player = Player {
            pos: [2.; 3],
            vel: [3.; 3],
            ..Player::default()
        };
        let a = Attempt::parse("handover 0 6 1 0 0.25 2 held 0 - -").unwrap();
        let input = Input::capture([0.; 2], &Cmd::default()).unwrap();
        let mut memory = Session::default();
        record(&mut memory, None, vec![input; 4], 1, a, player);
        assert!(memory.output.is_empty());
        assert_eq!(memory.stop, Stop::Unknown);
        memory.mode = Mode::Fresh;
        let mut f = Frontier::default();
        for len in 10..10 + MAX_LINES {
            f.near
                .push(Line::new(vec![input; len], 1, false, 7, 2, player));
        }
        f.horizon.push(f.near[0].clone());
        record(&mut memory, Some(f), vec![input; 4], 1, a, player);
        assert_eq!(memory.stop, Stop::Finish);
        assert_eq!(memory.output.len(), MAX_LINES);
        assert!(memory.output[0].matches(1, true, 7, 2, player));
        for (i, alt) in memory.output.iter().enumerate().skip(1) {
            assert!(!alt.finished && !memory.output[..i].contains(alt));
        }
    }
}

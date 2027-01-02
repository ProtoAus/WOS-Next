// SPDX-License-Identifier: GPL-2.0-or-later
//! The only source of durable arrivals is a clean, command-by-command replay.
//! Branch snapshots are process-local and are rebuilt, never deserialized.
use super::*;
use wosnext::{
    labfeed::{GROUND, JUMP},
    labmemory::Line as Saved,
};

pub(super) struct Replay {
    ticks: Vec<(Input, Dot)>,
    arrivals: Vec<(usize, usize, Player)>,
    zero: Option<usize>,
    pub(super) finish: Option<usize>,
}
impl Replay {
    fn run(
        game: &mut Game,
        plan: &Plan,
        inputs: impl Iterator<Item = (Input, Option<Dot>)>,
        mut budget: Option<&mut Budget>,
    ) -> Result<Self> {
        plan.reset(game)?;
        let mut cmd = game.cmd;
        let mut ticks = vec![];
        let mut arrivals = vec![];
        let mut zero = None;
        let mut finish = None;
        for (input, expected) in inputs {
            let index = ticks.len();
            check(index < LAST && !input.restarts(), "bad guide command")?;
            check(finish.is_none(), "input after guide finish")?;
            if let Some(b) = &mut budget {
                check(b.available(1), "guide replay budget exhausted")?;
                b.steps += 1;
            }
            let before = game.player;
            input.apply(&mut game.player, &mut cmd);
            let first = game.step_observed(cmd, None, false);
            // The free-play HUD reports only the first jump; search marks
            // all accepted takeoffs. Saved inputs are timed routes only.
            let takeoff = if game.course.is_some() {
                first
            } else {
                expected.is_some_and(|d| d.flags & JUMP != 0)
            };
            let actual = Dot::sample(
                &game.player,
                game.player.teleports != before.teleports,
                takeoff,
            );
            check(
                expected.is_none_or(|d| d == actual),
                "guide diverged on replay",
            )?;
            if plan.timed {
                check(
                    plan.clock(game, index, &mut zero),
                    "guide left selected route",
                )?;
                let c = game.course.as_ref().unwrap();
                let a = c.attempt();
                let elapsed = zero.map(|z| index - z);
                check(
                    a.clock() == elapsed.map(|n| n as f64 * f64::from(cmd.dt)),
                    "wrong guide time",
                )?;
                if c.finished() {
                    finish = Some(elapsed.ok_or("missing departure")?);
                }
                arrivals.push((a.leg().1, a.checkpoints(), game.player));
            }
            ticks.push((input, actual));
        }
        Ok(Self {
            ticks,
            arrivals,
            zero,
            finish,
        })
    }

    pub(super) fn verify(
        game: &mut Game,
        plan: &Plan,
        line: &Line,
        budget: Option<&mut Budget>,
    ) -> Result<Self> {
        let commands = line
            .block
            .line()
            .into_iter()
            .map(|(input, dot)| (input, Some(dot)));
        let replay = Self::run(game, plan, commands, budget)?;
        check(
            replay.zero == line.zero && replay.finish == line.finish,
            "guide timer mismatch",
        )?;
        Ok(replay)
    }

    pub(super) fn load(
        game: &mut Game,
        plan: &Plan,
        saved: &Saved,
        budget: &mut Budget,
    ) -> Result<Self> {
        check(
            plan.timed && saved.zero < saved.inputs.len() && saved.inputs.len() <= LAST,
            "invalid saved guide",
        )?;
        let commands = saved.inputs.iter().copied().map(|input| (input, None));
        let replay = Self::run(game, plan, commands, Some(budget))?;
        let (stage, gates, p) = *replay.arrivals.last().ok_or("missing guide arrival")?;
        check(
            saved.matches(
                replay.zero.ok_or("missing departure")?,
                replay.finish.is_some(),
                stage,
                gates,
                p,
            ),
            "saved guide no longer matches",
        )?;
        Ok(replay)
    }

    fn prefix(&self, len: usize) -> Saved {
        let (stage, gates, p) = self.arrivals[len - 1];
        Saved::new(
            self.ticks[..len].iter().map(|t| t.0).collect(),
            self.zero.unwrap(),
            len == self.ticks.len() && self.finish.is_some(),
            stage,
            gates,
            p,
        )
    }
    pub(super) fn saved(&self) -> Option<Saved> {
        self.zero.map(|_| self.prefix(self.ticks.len()))
    }

    pub(super) fn backtracks(&self) -> Vec<Saved> {
        let Some(z) = self.zero else { return vec![] };
        let len = self.ticks.len();
        let mut cuts: Vec<usize> = vec![];
        let mut add = |n: usize| {
            if z < n
                && n < len
                && cuts.len() < MAX_LINES - 1
                && cuts.iter().all(|m| m.abs_diff(n) >= 4)
            {
                cuts.push(n);
            }
        };
        // Stop *on* the board, before the exit, and further back on the
        // previous transfer. Ignore short intermittent gaps in ramp contact.
        let mut last = None;
        for i in (z + 1..len).rev() {
            let from = self.ticks[i - 1].1.flags;
            let to = self.ticks[i].1.flags;
            if from & BOARD != 0 && to & BOARD == 0 && last.is_none_or(|n| n - i >= STRIDE) {
                add(i);
                add(i.saturating_sub(STRIDE / 2));
                if last.is_some() {
                    break;
                }
                last = Some(i);
            }
        }
        if let Some(i) = (z + 1..len).rev().find(|&i| {
            self.ticks[i].1.flags & CUT != 0
                || (self.ticks[i - 1].1.flags & GROUND != 0 && self.ticks[i].1.flags & GROUND == 0)
        }) {
            add(i);
        }
        for n in [
            len.saturating_sub(STRIDE),
            (len + z) / 2,
            len.saturating_sub(4 * STRIDE),
            len.saturating_sub(5),
            z + 1,
        ] {
            add(n);
        }
        cuts.into_iter().map(|n| self.prefix(n)).collect()
    }

    pub(super) fn node(self, game: &Game, plan: &Plan) -> Result<Node> {
        let boards = self
            .ticks
            .iter()
            .filter(|(_, d)| d.flags & BOARD != 0)
            .count();
        let block = Block {
            offset: 0,
            previous: None,
            ticks: self.ticks,
        };
        Node::save(game, block, self.zero, boards, plan, true)
    }

    pub(super) fn batch(self, budget: &Budget) -> Batch {
        Batch {
            phase: if self.finish.is_some() {
                Phase::Verified
            } else {
                Phase::Partial
            },
            width: WIDTH as u32,
            round: budget.round,
            steps: budget.steps,
            kept: 1,
            zero: self.zero.unwrap_or(0),
            lead: self.ticks.into_iter().map(|(_, dot)| dot).collect(),
            paths: vec![],
            pruned: vec![],
        }
    }
}

#[test]
fn backtracks_precede_the_last_two_board_exits() -> Result<()> {
    let input = Input::capture([0., 0.], &Cmd::default())?;
    let mut replay = Replay {
        ticks: vec![],
        arrivals: vec![],
        zero: Some(12),
        finish: Some(87),
    };
    for i in 0..100 {
        let p = Player {
            boarding: i32::from((16..32).contains(&i) || (60..84).contains(&i)),
            pos: [i as f32, 0., 0.],
            ..Default::default()
        };
        replay.ticks.push((input, Dot::sample(&p, false, false)));
        replay.arrivals.push((if i < 50 { 1 } else { 2 }, 0, p));
    }
    let prefixes = replay.backtracks();
    for (len, stage) in [(84, 2), (76, 2), (32, 1), (24, 1)] {
        let p = prefixes.iter().find(|p| p.inputs.len() == len).unwrap();
        assert_eq!((p.stage, p.finished, p.zero), (stage, false, 12));
        assert_eq!(p.pos[0], (len - 1) as f32);
    }
    Ok(())
}

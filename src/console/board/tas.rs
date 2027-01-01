// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Board, Game, Line, Replay, behind, clock, date};
use crate::{play::tas::Leg, telemetry::STEP};

fn duration(ticks: usize) -> f64 {
    ticks as f64 * STEP.as_secs_f64()
}

impl Board {
    pub fn tas_result(&mut self, leg: Leg, rank: usize) {
        self.pick_kind(2);
        if let Some(i) = self.legs.iter().position(|l| l.leg == leg) {
            self.pick_leg(i);
        }
        self.selected = rank - 1;
    }
    pub(super) fn sync_tas(&mut self, g: &Game, leg: Leg) {
        for row in &mut self.legs {
            row.best = g
                .tas
                .rows(row.leg)
                .next()
                .map(|(_, e)| clock(duration(e.ticks())));
        }
        let best = g.tas.rows(leg).next().map_or(0, |(_, e)| e.ticks());
        self.lines = g
            .tas
            .rows(leg)
            .map(|(index, e)| Line {
                replay: Replay::Tas(index),
                player: "Surf Finder".into(),
                time: clock(duration(e.ticks())),
                behind: behind(duration(e.ticks() - best)),
                parts: String::new(),
                date: date(e.at),
                playable: true,
                demoline: None,
            })
            .collect();
        self.empty = if g.tas.busy() {
            "Loading TAS lines..."
        } else if g.tas.problem {
            "Couldn't open this TAS board."
        } else if leg.0 > 0 {
            "Bonus previews aren't ranked."
        } else {
            "No local TAS submissions yet."
        };
        self.finish_list();
    }
}

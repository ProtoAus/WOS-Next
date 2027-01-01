// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Board, Game, Line, Replay, behind, clock, date};
use crate::telemetry::STEP;

fn duration(ticks: usize) -> f64 {
    ticks as f64 * STEP.as_secs_f64()
}

impl Board {
    pub fn tas_result(&mut self, leg: (usize, usize)) {
        self.pick_kind(2);
        if let Some(i) = self.legs.iter().position(|l| l.leg == leg) {
            self.pick_leg(i);
        }
    }
    pub(super) fn sync_tas(&mut self, g: &Game, leg: (usize, usize)) {
        for row in &mut self.legs {
            row.best = g
                .tas
                .rows(row.leg)
                .first()
                .map(|e| clock(duration(e.ticks)));
        }
        let rows = g.tas.rows(leg);
        let best = rows.first().map_or(0, |e| e.ticks);
        self.lines = rows
            .iter()
            .map(|e| Line {
                replay: Replay::Tas(e.id),
                player: e.player.clone(),
                avatar: None,
                time: clock(duration(e.ticks)),
                behind: behind(duration(e.ticks - best)),
                parts: String::new(),
                date: date(e.at),
                playable: true,
                demoline: None,
            })
            .collect();
        self.empty = g.tas.empty(leg);
        self.finish_list();
    }
}

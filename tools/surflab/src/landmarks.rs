// SPDX-License-Identifier: GPL-2.0-or-later
//! Use the same stage-clock landmarks for recorded and solver-discovered lines.
use crate::adviser::Ride;
use std::fmt::Write;
use wosnext::simulation::Player;

pub fn seconds(ticks: u32) -> String {
    let ms = u64::from(ticks) * 15;
    format!("{}.{:03}s", ms / 1000, ms % 1000)
}

/// Frames and ride indices both start at the timed departure, not the spawn.
pub fn describe(text: &mut String, frames: &[Player], rides: &[Ride]) {
    for (i, r) in rides.iter().enumerate() {
        let [x, y, z] = frames[r.board].pos;
        let [u, v, w] = frames[r.off].pos;
        writeln!(
            text,
            "  {:>2}. +{}..{}  ({x:.0}, {y:.0}, {z:.0}) -> ({u:.0}, {v:.0}, {w:.0})  {:.0} -> {:.0} u/s",
            i+1,
            seconds(r.board as u32),
            seconds(r.off as u32),
            r.entry,
            r.exit_h
        ).unwrap();
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Real flights for tests: the controls of a private recording, by hand.
use super::{Move, Replay};
use crate::{console::Console, pack::Result};
use std::fs;

pub const IDLE: Move = Move {
    moves: [0.; 3],
    buttons: 0,
    p: 0.,
    y: 0.,
};

// The private pack starts in flight. Supply the missing run-up using
// forward, side, yaw and jump, *not* the initial condition of that flight.
pub fn approach() -> Result<Vec<Move>> {
    fs::read_to_string(".local/qa/anubis-approach.txt")?
        .lines()
        .map(|line| {
            let mut fields = line.split_whitespace();
            let mut next = || fields.next().ok_or("incomplete approach");
            let mut m = IDLE;
            m.moves[0] = next()?.parse()?;
            m.moves[1] = next()?.parse()?;
            m.y = next()?.parse()?;
            m.buttons = next()?.parse()?;
            assert!(fields.next().is_none());
            Ok(m)
        })
        .collect()
}

// Reproduce fractional key presses with the desktop's adjustable axis speeds.
pub fn controls(c: &mut Console, m: Move) {
    let [forward, side, up] = m.moves;
    assert!(forward >= 0. && up == 0. && m.buttons & !(2 | 8) == 0);
    for (key, down) in [
        ("forward", forward != 0.),
        ("moveleft", side < 0.),
        ("moveright", side > 0.),
        ("jump", m.buttons & 2 != 0),
        ("duck", m.buttons & 8 != 0),
    ] {
        if c.down(&format!("+{key}")) != down {
            let action = if down { '+' } else { '-' };
            c.run(&format!("{action}{key}"));
        }
    }
    for (key, value) in [("cl_forwardspeed", forward), ("cl_sidespeed", side.abs())] {
        if value != 0. && c.num(key) != value {
            c.run(&format!("{key} {value}"));
        }
    }
}

/// All of a main run from rest to the finish, each with its view.
pub fn main() -> Result<Vec<Move>> {
    let mut main = approach()?;
    main.extend(Replay::read(".local/qa/pack-0.2.22/r10.rec", "surf_anubis")?.inputs);
    Ok(main)
}
impl Move {
    pub fn forward(mut self) -> Self {
        self.moves[0] = 450.;
        self
    }
    pub fn view(&self) -> [f32; 2] {
        [self.p, self.y]
    }
    pub fn turned(self, yaw: f32) -> Self {
        Self {
            y: self.y + yaw,
            ..self
        }
    }
}

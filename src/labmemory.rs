// SPDX-License-Identifier: GPL-2.0-or-later
//! Replayable SurfLab inputs. Never pass an in-memory world snapshot across processes.
use crate::{V, commands::Input, simulation::Player};

pub const MAX_LINES: usize = 9;
#[cfg(any(feature = "desktop", feature = "local-checker"))]
pub const LOCAL_ID: &str = env!("LAB_LOCAL_ID");
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Mode {
    #[default]
    Off,
    Fresh,
    Watch,
    Resume,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum Stop {
    #[default]
    Unknown,
    Finish,
    Exhausted,
    Stalled,
    Horizon,
    Steps,
    Timeout,
    Replay,
    Practice,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub inputs: Vec<Input>,
    /// First sample after departure; elapsed ticks = inputs.len() - 1 - zero.
    pub zero: usize,
    pub finished: bool,
    pub stage: usize,
    pub gates: usize,
    pub pos: V,
    pub vel: V,
}
impl Line {
    pub fn new(
        inputs: Vec<Input>,
        zero: usize,
        finished: bool,
        stage: usize,
        gates: usize,
        p: Player,
    ) -> Self {
        Self {
            inputs,
            zero,
            finished,
            stage,
            gates,
            pos: p.pos,
            vel: p.vel,
        }
    }
    pub fn matches(
        &self,
        zero: usize,
        finished: bool,
        stage: usize,
        gates: usize,
        p: Player,
    ) -> bool {
        (
            self.zero,
            self.finished,
            self.stage,
            self.gates,
            self.pos,
            self.vel,
        ) == (zero, finished, stage, gates, p.pos, p.vel)
    }
}
#[derive(Default)]
pub struct Session {
    pub mode: Mode,
    /// Loaded from disk. First is the displayed incumbent, remaining entries are alternate prefixes.
    pub saved: Vec<Line>,
    /// Where `saved[0]` went on another mover: a path to try, not evidence.
    pub scout: Vec<crate::labfeed::Dot>,
    /// Replayed displayed result first, then optional diverse prefixes. Empty for untimed or Off.
    pub output: Vec<Line>,
    /// Number of prior committed search attempts, for deterministic diversification.
    pub generation: u32,
    /// Number of actual validated prefixes reused, not just loaded.
    pub resumed: u32,
    pub stop: Stop,
}

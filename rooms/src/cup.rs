// SPDX-License-Identifier: GPL-2.0-or-later
//! Tournament directory. IDs are scoped to one relay session.
mod codec;
#[cfg(feature = "relay")]
mod judge;
pub mod ladder;
#[cfg(feature = "relay")]
pub(crate) mod record;
#[cfg(feature = "relay")]
mod rules;
#[cfg(feature = "relay")]
pub(crate) use rules::Referee;

/// Inputs in one command. Catching up after a stall needs few commands.
pub const BATCH: usize = 64;

/// The only legal race durations, shared by host buttons and relay validation.
pub const ROUND_SECONDS: [u16; 5] = [180, 300, 420, 600, 900];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Map {
    pub id: String,
    pub tier: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Lobby,
    Veto,
    Locked,
    Loading,
    Warmup,
    Countdown,
    Race,
    LastRun,
    Results,
    Winner,
}
/// A place in a tournament outlives the connection that took it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Presence {
    #[default]
    Here,
    /// Connection lost. The place waits, and reconnecting takes it up again.
    Away,
    /// Chose Leave. May come back until this round's results are in.
    Left,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rider {
    pub id: u32,
    pub name: String,
    pub seated: bool,
    pub out: bool,
    pub loaded: bool,
    pub ready: bool,
    /// Times in simulation microseconds, not rounded HUD milliseconds. Zero = no result.
    pub best: u64,
    pub attempt: u32,
    pub elapsed: u64,
    /// 0..=1000, or None on a layout without milestones.
    pub progress: Option<u16>,
    pub chasing: bool,
    pub target: u64,
    pub presence: Presence,
}
impl Rider {
    /// Still competing, whether or not the connection is up right now.
    pub fn racing(&self) -> bool {
        self.seated && !self.out && self.presence != Presence::Left
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Match {
    pub id: u32,
    pub host: u32,
    pub phase: Phase,
    pub remaining_ms: u32,
    pub seconds: u16,
    pub tiers: u16,
    pub pool: Vec<Map>,
    pub riders: Vec<Rider>,
    /// Original turns (ban in order, pick in reverse), pool indices, then shuffled pool indices.
    pub order: Vec<u32>,
    pub decisions: Vec<u8>,
    pub schedule: Vec<u8>,
    /// Zero-based, reserve last.
    pub round: u8,
    pub build: Option<[u8; 32]>,
    /// One bit per pool index: maps this server cannot run.
    pub bad: u16,
    pub note: String,
}
impl Match {
    pub fn current(&self) -> Option<&Map> {
        self.pool
            .get(*self.schedule.get(self.round as usize)? as usize)
    }
    pub fn rider(&self, id: u32) -> Option<&Rider> {
        self.riders.iter().find(|r| r.id == id)
    }
    pub fn turn(&self) -> Option<u32> {
        self.order
            .iter()
            .chain(self.order.iter().rev())
            .nth(self.decisions.len())
            .copied()
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub id: u32,
    pub host: String,
    pub phase: Phase,
    pub map: String,
    pub racers: u8,
    pub viewers: u8,
    /// The reader left this one and can still take their place back.
    pub seat: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Set by the directory operator only. Never selected in a host command.
    pub verified: bool,
    pub me: u32,
    /// Where my reports continue: the next input slot when verified, else the
    /// last attempt seen. A new connection resends from here.
    pub resume: u32,
    /// My inputs are ignored until a restart at the main start.
    pub resync: bool,
    pub list: Vec<Listing>,
    pub room: Option<Match>,
    pub error: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Create,
    Watch(u32),
    Leave,
    Seat(u32, bool),
    Configure {
        seconds: u16,
        tiers: u16,
        pool: Vec<Map>,
    },
    Begin,
    Choose {
        turn: u8,
        index: u8,
    },
    Launch,
    Loaded,
    Ready,
    /// Ordered 24-byte movement inputs. No times, positions or score fields.
    /// `first` counts 15 ms slots since GO. A skipped slot was never simulated.
    Inputs {
        first: u32,
        data: Vec<[u8; 24]>,
    },
    Start(u32),
    Cancel(u32),
    Progress {
        attempt: u32,
        elapsed: u64,
        progress: Option<u16>,
    },
    Finish {
        attempt: u32,
        elapsed: u64,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub room: u32,
    pub round: u8,
    pub action: Action,
}
impl Snapshot {
    pub fn command(&self, action: Action) -> Command {
        Command {
            room: self.room.as_ref().map_or(0, |m| m.id),
            round: self.room.as_ref().map_or(0, |m| m.round),
            action,
        }
    }
}

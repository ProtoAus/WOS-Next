// SPDX-License-Identifier: GPL-2.0-or-later
//! Courtyard combat: a directory activity denotes a match, never a map alias
//! to pass to the map loader. Positions in this module are feet, in map units.
pub mod codec;
pub mod pipe;
pub mod sim;
pub type V = [f32; 3];
pub const MAP: &str = "surf_courtyard";
pub const BUILD: [u8; 32] = [
    0x03, 0xc0, 0x85, 0xf0, 0xaa, 0x86, 0xf0, 0xc2, 0x11, 0xd6, 0x9c, 0xf4, 0xea, 0x0c, 0xad, 0xfa,
    0x7f, 0x42, 0x62, 0x6f, 0xae, 0x80, 0xbb, 0x1b, 0xd2, 0x0e, 0x84, 0x8d, 0x4e, 0x4d, 0x1a, 0xa2,
];
pub const LIMIT: usize = 12;
pub const STEP_MS: u32 = 15;
#[derive(Default, Copy, Clone, Debug, Eq, PartialEq)]
pub enum Mode {
    #[default]
    Battle,
    Bomb,
}
impl Mode {
    pub const BOTH: [Self; 2] = [Self::Battle, Self::Bomb];
    pub fn key(self) -> &'static str {
        match self {
            Self::Battle => "arena_battlesurf",
            Self::Bomb => "arena_bombsurf",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Battle => "BattleSurf",
            Self::Bomb => "BombSurf",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        Self::BOTH.into_iter().find(|m| m.key() == key)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    pub seq: u32,
    pub round: u32,
    pub seen_ms: u32,
    pub yaw: f32,
    pub pitch: f32,
    pub forward: f32,
    pub side: f32,
    pub jump: bool,
    pub duck: bool,
    pub walk: bool,
    /// Primary = 1, secondary = 2, prefer FFA = 4, prefer teams = 8.
    pub press: u8,
}
#[derive(Default, Copy, Clone, Debug, Eq, PartialEq)]
pub enum Phase {
    #[default]
    Warmup,
    Freeze,
    Live,
    Result,
}
#[derive(Default, Copy, Clone, Debug, Eq, PartialEq)]
pub enum Weapon {
    #[default]
    Bat,
    Stick,
    Lance,
}
#[derive(Default, Copy, Clone, Debug, Eq, PartialEq)]
pub enum Kind {
    #[default]
    Ball,
    Fire,
    Stick,
    Lance,
    Bomb,
}
#[derive(Default, Copy, Clone, Debug, Eq, PartialEq)]
pub enum Flight {
    #[default]
    Rest,
    Toss,
    Flying,
    Held,
    Latched,
}
#[derive(Default, Copy, Clone, Debug, Eq, PartialEq)]
pub enum Cause {
    /// Nobody's doing.
    #[default]
    Fall,
    Bat,
    Stick,
    Lance,
    Bomb,
}
/// How somebody was knocked out: for the feed, and for how the body goes.
#[derive(Default, Copy, Clone, Debug, PartialEq)]
pub struct Blow {
    pub cause: Cause,
    /// A bomb that the sending side had struck twice.
    pub hot: bool,
    /// They were dizzy already.
    pub dizzy: bool,
    /// Where it met the body, from the feet, in the axes of the map.
    pub spot: V,
    /// The barrel arrives this many ms after the verdict (`ko_ms`).
    pub wait: u8,
}
#[derive(Default, Copy, Clone, Debug, PartialEq)]
pub struct Rider {
    pub id: u32,
    pub team: u8,
    pub alive: bool,
    pub life: u32,
    pub ack: u32,
    pub pos: V,
    pub vel: V,
    pub pitch: f32,
    pub yaw: f32,
    pub eye: f32,
    pub duck: bool,
    pub ground: bool,
    /// Named fields of the standard mover, not ABI bytes (motion/arena/carry.c).
    pub carry: [f32; 14],
    pub weapon: Weapon,
    pub balls: u8,
    pub fires: u8,
    pub kos: u16,
    pub round_kos: u16,
    pub deaths: u16,
    /// Battle: others made dizzy with a ball. Bomb: times it was sent back.
    pub hits: u16,
    /// Rounds won in a free-for-all.
    pub wins: u16,
    /// Relay-measured round trip, capped. For the board and replay only.
    pub ping: u16,
    pub vote_ffa: bool,
    /// Absolute match times in ms. 0 means inactive. side: 1 fore, 2 back.
    pub swing_ms: u32,
    pub swing_side: u8,
    pub ready_ms: u32,
    pub toss_ms: u32,
    pub dizzy_until: u32,
    pub ko_ms: u32,
    pub hit_ms: u32,
    pub pickup_ms: u32,
    pub killer: u32,
    /// Velocity of the knocked-out body. Zero while standing.
    pub launch: V,
    pub blow: Blow,
}
#[derive(Default, Copy, Clone, Debug, PartialEq)]
pub struct Object {
    pub id: u32,
    pub kind: Kind,
    pub state: Flight,
    pub pos: V,
    pub vel: V,
    pub owner: u32,
    pub target: u32,
    pub hot: bool,
    pub hits: u16,
    pub since_ms: u32,
    pub deadline_ms: u32,
}
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub mode: Mode,
    pub now_ms: u32,
    pub round: u32,
    pub phase: Phase,
    pub until_ms: u32,
    pub score: [u16; 2],
    pub winner: u8,
    pub ffa: bool,
    pub champion: u32,
    pub riders: Vec<Rider>,
    pub objects: Vec<Object>,
}
impl Snapshot {
    pub fn rider(&self, id: u32) -> Option<&Rider> {
        self.riders.iter().find(|r| r.id == id)
    }
}
/// Commands arriving before this step. Include a row (possibly empty)
/// for every connected rider. RTT measured by relay, not self-reported.
#[derive(Clone, Debug, Default)]
pub struct Seat {
    pub id: u32,
    pub rtt_ms: u32,
    pub inputs: Vec<Input>,
}
/// Collision and movement adapter for the headless local mover.
pub trait World {
    fn spawn(&mut self, rider: &mut Rider, ordinal: usize);
    fn step(&mut self, rider: &mut Rider, input: Input);
    /// Earliest hit (fraction 0..1, normal) or unobstructed.
    fn trace(&self, from: V, to: V, radius: f32) -> Option<(f32, V)>;
    fn pickups(&self) -> Vec<(Kind, V)>;
}
/// A driver owns a separate authoritative match. Relay polls it off its I/O thread.
pub trait Driver: Send {
    fn tick(&mut self, seats: &[Seat]) -> std::io::Result<Snapshot>;
}

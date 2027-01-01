// SPDX-License-Identifier: GPL-2.0-or-later
//! One recorded run: text lines first, then what happened, in order. Enough to
//! play the run again and to see which device sent what, and when.
pub use super::data::Spot;
use super::{
    data::{self, Data, Piece},
    export::Lead,
    snap::Snap,
};
use crate::{
    course::{Attempt, Kind},
    pack::*,
    play::{
        Cmd, Player,
        saves::{
            Line, POINTS,
            file::{Carried, Head},
        },
    },
    scene::{V, add, dot, scale},
    telemetry::STEP,
};
use std::{
    fmt::Write as _,
    fs,
    io::{Read, Write as _},
    path::Path,
    sync::Arc,
    time::SystemTime,
};

const MAGIC: &str = "WOS-NEXT-RUN 3";
/// All bytes as they are, in the file itself.
const SECOND: &str = "WOS-NEXT-RUN 2";
/// Without the player's name, the result and the items after FocusLost.
const FIRST: &str = "WOS-NEXT-RUN 1";
/// Unpacked. 15 hours of a hand that never rests, at 8000 reports a second.
pub const LONGEST: usize = 2 << 30;
const TEXT: usize = 4 << 20;
/// Packed. A longer recording keeps its pieces in files of their own, shared
/// with the others in its folder, but for the smallest.
const WHOLE: usize = 1 << 19;
const SMALL: usize = 4 << 10;
/// The folder of those.
pub const PARTS: &str = "parts";
/// The movement's sources, from build.rs. Another version may fly differently.
pub const MOTION: &str = env!("MOTION_ID");

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    Tick,
    /// Forward, side, up; bits for jump, duck, walk.
    Moves([f32; 3], u8),
    /// Tick length and the sv_ values, in the order of rules().
    Rules([f32; 9]),
    /// Pitch and yaw that no mouse movement explains: turn keys, a stick.
    View([f32; 2]),
    /// Sensitivity, m_yaw, m_pitch, from here on.
    Look([f32; 3]),
    /// The device of the input that follows, an index into the devices.
    From(u8),
    Mouse(i64, [f32; 2]),
    /// Kind (0 key, 1 mouse button, 2 pad button), code, down.
    Key(i64, u8, u32, bool),
    Wheel(i64, f32),
    Axis(i64, u8, f32),
    FocusLost(i64),
    /// The clock, the feet and the speed, every so many ticks, to compare with.
    Mark(i64, V, Option<V>),
    /// Where the tick led, as the difference to what Trace expects. Should the
    /// movement ever change, an old run can still be shown.
    Path([i32; 3]),
    /// Back at a save or a rewound moment, exactly as it was then.
    Cut,
    /// Put here by a save from an earlier session (cut), or by a retry of the
    /// same stage that costs time. Position, speed, view, eye; then the mover.
    Place {
        cut: bool,
        grounded: bool,
        ducked: bool,
        pose: [f32; 9],
        carried: Carried,
    },
}

/// The feet in steps of 1/32 unit. Each tick is expected to repeat the last
/// one's motion, so what remains to be written is tiny.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Trace(pub [[i32; 3]; 2]);
impl Trace {
    pub fn at(pos: V) -> Self {
        Self([steps(pos); 2])
    }
    fn expected(&self) -> [i32; 3] {
        let [a, b] = self.0;
        std::array::from_fn(|i| b[i].wrapping_mul(2).wrapping_sub(a[i]))
    }
    pub fn write(&mut self, pos: V) -> Item {
        let (next, guess) = (steps(pos), self.expected());
        self.0 = [self.0[1], next];
        Item::Path(std::array::from_fn(|i| next[i].wrapping_sub(guess[i])))
    }
    pub fn read(&mut self, off: [i32; 3]) -> V {
        let guess = self.expected();
        let next = std::array::from_fn(|i| guess[i].wrapping_add(off[i]));
        self.0 = [self.0[1], next];
        next.map(|n| n as f32 / 32.)
    }
}
/// When input came, between the ticks. A tick has no time of its own, but it
/// came before the input after it and after the input before it.
#[derive(Clone, Copy, Default, Debug)]
pub struct Pace {
    pub tick: u32,
    /// Microseconds after it, of the last input.
    pub late: i64,
}
impl Pace {
    /// The same moment, seen from another tick.
    pub fn from(self, tick: u32) -> Self {
        let passed = (i64::from(tick) - i64::from(self.tick)) * TICK_US;
        let late = self.late.saturating_sub(passed);
        Self { tick, late }
    }
    /// In ticks. `us`: how long after the input before it.
    pub fn time(&mut self, tick: u32, us: i64) -> f64 {
        *self = self.from(tick);
        // Corrects itself: a load or a slow frame moves the clock.
        self.late = self.late.saturating_add(us).clamp(0, TICK_US);
        f64::from(tick) + self.late as f64 / TICK_US as f64
    }
}
const TICK_US: i64 = STEP.as_micros() as i64;

fn steps(pos: V) -> [i32; 3] {
    pos.map(|x| (x * 32.).round() as i32)
}
/// Too far for one tick: put there.
pub fn far(a: V, b: V) -> bool {
    let way = add(b, scale(a, -1.));
    dot(way, way) > 256. * 256.
}
/// Whether a position is the one that was written.
pub fn same(a: V, b: V) -> bool {
    steps(a) == steps(b)
}

impl Item {
    /// Microseconds since the one before it, if this one has a time.
    pub fn us(&self) -> Option<i64> {
        match *self {
            Self::Mouse(us, _)
            | Self::Key(us, ..)
            | Self::Wheel(us, _)
            | Self::Axis(us, ..)
            | Self::FocusLost(us)
            | Self::Mark(us, ..) => Some(us),
            _ => None,
        }
    }
    pub fn place(p: &Player, carried: Carried, cut: bool) -> Self {
        let ([x, y, z], [u, v, w]) = (p.pos, p.vel);
        Self::Place {
            cut,
            grounded: p.grounded != 0,
            ducked: p.ducked != 0,
            pose: [x, y, z, u, v, w, p.pitch, p.yaw, p.eye],
            carried,
        }
    }
}
/// The player a Place item describes.
pub fn placed(grounded: bool, ducked: bool, pose: [f32; 9]) -> Player {
    let [x, y, z, u, v, w, pitch, yaw, eye] = pose;
    Player {
        pos: [x, y, z],
        vel: [u, v, w],
        pitch,
        yaw,
        eye,
        grounded: grounded.into(),
        ducked: ducked.into(),
        ..Player::default()
    }
}

pub fn rules(c: &Cmd) -> [f32; 9] {
    [
        c.dt,
        c.gravity,
        c.airaccelerate,
        c.accelerate,
        c.friction,
        c.stopspeed,
        c.maxspeed,
        c.maxvelocity,
        c.noclipspeed,
    ]
}

/// Forward, side, up, and bits for jump, duck and walk.
pub fn held(c: &Cmd) -> ([f32; 3], u8) {
    let keys = [c.jump, c.duck, c.walk];
    let on = |bits, (i, &on): (usize, &i32)| bits | (u8::from(on != 0) << i);
    let bits = keys.iter().enumerate().fold(0, on);
    ([c.forward, c.side, c.up], bits)
}
pub fn moves(cmd: &mut Cmd, [forward, side, up]: [f32; 3], bits: u8) {
    (cmd.forward, cmd.side, cmd.up) = (forward, side, up);
    [cmd.jump, cmd.duck, cmd.walk] = [0, 1, 2].map(|i| i32::from(bits >> i & 1));
}
/// All of a short piece.
pub fn items(bytes: &[u8]) -> impl Iterator<Item = Result<Item>> {
    let mut r = Reader(bytes);
    std::iter::from_fn(move || {
        let more = !r.0.is_empty();
        more.then(|| r.item().ok_or_else(|| "damaged recording".into()))
    })
}

fn varint(out: &mut Vec<u8>, mut n: u64) {
    while n > 127 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}
fn zigzag(n: i64) -> u64 {
    ((n << 1) ^ (n >> 63)) as u64
}

impl Item {
    pub fn put(self, out: &mut Vec<u8>) {
        let floats = |out: &mut Vec<u8>, v: &[f32]| {
            out.extend(v.iter().flat_map(|x| x.to_le_bytes()));
        };
        let timed = |out: &mut Vec<u8>, tag: u8, us: i64| {
            out.push(tag);
            varint(out, zigzag(us));
        };
        match self {
            Self::Tick => out.push(0),
            Self::Moves(v, bits) => {
                out.push(1);
                floats(out, &v);
                out.push(bits);
            }
            Self::Rules(v) => {
                out.push(2);
                floats(out, &v);
            }
            Self::View(v) => {
                out.push(3);
                floats(out, &v);
            }
            Self::Look(v) => {
                out.push(4);
                floats(out, &v);
            }
            Self::From(i) => out.extend([5, i]),
            // A fast mouse sends a count or two at a time: two bytes in all.
            Self::Mouse(us, d)
                if us >= 0 && d.iter().all(|&x| whole(x) && (-4. ..4.).contains(&x)) =>
            {
                out.push(128 | (d[0] as i32 + 4) as u8 * 8 | (d[1] as i32 + 4) as u8);
                varint(out, us as u64);
            }
            // Whole counts take a byte each.
            Self::Mouse(us, d) if d.iter().all(|x| whole(*x)) => {
                timed(out, 6, us);
                d.iter().for_each(|&x| varint(out, zigzag(x as i64)));
            }
            Self::Mouse(us, d) => {
                timed(out, 7, us);
                floats(out, &d);
            }
            Self::Key(us, kind, code, down) => {
                timed(out, 8, us);
                out.push(kind << 1 | u8::from(down));
                varint(out, u64::from(code));
            }
            Self::Wheel(us, y) => {
                timed(out, 9, us);
                floats(out, &[y]);
            }
            Self::Axis(us, axis, value) => {
                timed(out, 10, us);
                out.push(axis);
                floats(out, &[value]);
            }
            Self::FocusLost(us) => timed(out, 11, us),
            Self::Mark(us, pos, vel) => {
                timed(out, if vel.is_some() { 13 } else { 12 }, us);
                floats(out, &pos);
                floats(out, vel.as_ref().map_or(&[], |v| v));
            }
            Self::Path(off) => {
                out.push(16);
                off.iter().for_each(|&x| varint(out, zigzag(x.into())));
            }
            Self::Cut => out.push(14),
            Self::Place {
                cut,
                grounded,
                ducked,
                pose,
                carried,
            } => {
                let bits = [cut, grounded, ducked].map(u8::from);
                out.extend([15, bits[0] | bits[1] << 1 | bits[2] << 2]);
                floats(out, &pose);
                floats(out, &carried);
            }
        }
    }
}
fn whole(x: f32) -> bool {
    x.abs() < 65536. && x.fract() == 0. && x.to_bits() != (-0f32).to_bits()
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (&b, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(b)
    }
    fn int(&mut self) -> Option<u64> {
        let mut n = 0;
        for shift in (0..64).step_by(7) {
            let b = self.byte()?;
            n |= u64::from(b & 127) << shift;
            if b < 128 {
                return Some(n);
            }
        }
        None
    }
    fn signed(&mut self) -> Option<i64> {
        let n = self.int()?;
        Some((n >> 1) as i64 ^ -((n & 1) as i64))
    }
    fn floats<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut out = [0.; N];
        for x in &mut out {
            let (b, rest) = self.0.split_first_chunk()?;
            self.0 = rest;
            *x = f32::from_le_bytes(*b);
        }
        out.iter().all(|x| x.abs() <= 1e6).then_some(out)
    }
    fn item(&mut self) -> Option<Item> {
        Some(match self.byte()? {
            0 => Item::Tick,
            1 => Item::Moves(self.floats()?, self.byte()?),
            2 => Item::Rules(self.floats()?),
            3 => Item::View(self.floats()?),
            4 => Item::Look(self.floats()?),
            5 => Item::From(self.byte()?),
            6 => {
                let us = self.signed()?;
                let mut d = [0.; 2];
                for x in &mut d {
                    *x = self.signed().filter(|n| n.abs() < 65536)? as f32;
                }
                Item::Mouse(us, d)
            }
            7 => Item::Mouse(self.signed()?, self.floats()?),
            8 => {
                let us = self.signed()?;
                let b = self.byte()?;
                Item::Key(us, b >> 1, self.int()?.try_into().ok()?, b & 1 != 0)
            }
            9 => Item::Wheel(self.signed()?, self.floats::<1>()?[0]),
            10 => Item::Axis(self.signed()?, self.byte()?, self.floats::<1>()?[0]),
            11 => Item::FocusLost(self.signed()?),
            12 => Item::Mark(self.signed()?, self.floats()?, None),
            13 => Item::Mark(self.signed()?, self.floats()?, Some(self.floats()?)),
            14 => Item::Cut,
            15 => {
                let bits = self.byte().filter(|b| *b < 8)?;
                Item::Place {
                    cut: bits & 1 != 0,
                    grounded: bits & 2 != 0,
                    ducked: bits & 4 != 0,
                    pose: self.floats()?,
                    carried: self.floats()?,
                }
            }
            16 => {
                let mut off = [0; 3];
                for x in &mut off {
                    *x = self.signed()?.try_into().ok()?;
                }
                Item::Path(off)
            }
            b @ 128..192 => {
                let us = self.int()?.try_into().ok()?;
                Item::Mouse(us, [b >> 3 & 7, b & 7].map(|n| f32::from(n) - 4.))
            }
            _ => return None,
        })
    }
}

/// One line on the leaderboard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Time {
    /// Track and stage; stage 0 is the whole track.
    pub leg: (usize, usize),
    pub kind: Kind,
    /// Parts it was flown in: loads and rewinds, plus one.
    pub segments: u32,
    pub seconds: f64,
    /// When, in Unix time.
    pub at: u64,
}

impl Time {
    fn text(&self) -> String {
        let (track, stage) = self.leg;
        let (kind, n) = (self.kind as u8, self.segments);
        format!("{track} {stage} {kind} {n} {} {}", self.seconds, self.at)
    }
    fn parse(s: &str) -> Option<Self> {
        let f = s.split(' ').collect::<Vec<_>>();
        let [track, stage, kind, segments, seconds, at] = f[..] else {
            return None;
        };
        Some(Self {
            leg: (track.parse().ok()?, stage.parse().ok()?),
            kind: match kind {
                "0" => Kind::Clean,
                "1" => Kind::Segmented,
                _ => return None,
            },
            segments: segments.parse().ok()?,
            seconds: seconds.parse().ok().filter(|s| (0. ..1e7).contains(s))?,
            at: at.parse().ok()?,
        })
    }
}

/// One stage on the way through the course: a time of that stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Split {
    pub time: Time,
    /// Recorded ticks up to its end.
    pub tick: u32,
}

#[derive(Clone, Default)]
pub struct Run {
    pub map: String,
    pub motion: String,
    pub player: String,
    pub start: Head,
    /// None of an unfinished try.
    pub time: Option<Time>,
    pub splits: Vec<Split>,
    /// Ticks after which a save was loaded or time rewound, and how often that
    /// happened before the recording began.
    pub cuts: Vec<u32>,
    pub earlier: u32,
    /// The last tick on which the current stage was still clean.
    pub clean: u32,
    /// The timer when this was written.
    pub end: Option<Attempt>,
    pub ticks: u32,
    /// Kind, number and model: "mouse 7 Some Model".
    pub devices: Vec<String>,
    /// Kind, code and command of each bound key that was used.
    pub keys: Vec<(u8, u32, String)>,
    /// Moments to begin showing it from, in order. Nothing that checks a run
    /// ever begins at one.
    pub snaps: Vec<Arc<Snap>>,
    /// How the last restart leads to its start. None: nobody can say.
    pub lead: Option<Lead>,
    pub data: Data,
}

/// A piece as the text of a file has it: its own file's name, how long it is
/// and how long packed.
struct Part {
    name: Option<String>,
    len: usize,
    packed: usize,
}
impl Part {
    fn parse(s: &str) -> Option<Self> {
        let f = s.split(' ').collect::<Vec<_>>();
        let [name, len, packed] = f[..] else {
            return None;
        };
        let part = Self {
            name: (name != "-").then(|| name.to_owned()),
            len: len.parse().ok()?,
            packed: packed.parse().ok()?,
        };
        let named = part.name.as_deref().is_none_or(data::named);
        let fits = part.len <= data::PIECE && (1..=part.len).contains(&part.packed);
        (named && fits).then_some(part)
    }
}

/// All of a file but the bytes behind the text.
struct Header {
    run: Run,
    text: usize,
    inside: usize,
    parts: Vec<Part>,
    all: usize,
    /// How long its lead is, and how long packed.
    lead: (usize, usize),
}

impl Run {
    /// The next item, and on to the one after it. None at the end.
    pub fn next(&self, spot: &mut Spot) -> Result<Option<Item>> {
        let Some(rest) = spot.rest(&self.data)? else {
            return Ok(None);
        };
        let mut r = Reader(rest);
        let item = r.item().ok_or("damaged recording")?;
        let used = rest.len() - r.0.len();
        spot.skip(used);
        Ok(Some(item))
    }

    /// Back to an earlier moment, which was between two items.
    pub fn truncate(&mut self, bytes: usize) {
        self.data.truncate(bytes);
        let bytes = self.data.len();
        while self.snaps.pop_if(|s| s.at > bytes).is_some() {}
    }

    /// The way of the last `ticks` before `end`, as far as a save shows one.
    pub fn line(&self, end: u32, ticks: u32) -> Result<Line> {
        let first = end.saturating_sub(ticks);
        let long = end.saturating_sub(POINTS as u32 * 2);
        let near = |s: &&Arc<Snap>| s.ticks <= first.max(long);
        let from = self.snaps.iter().rev().find(near);
        let (mut spot, mut trace, mut tick) = match from {
            Some(s) => (Spot::at(&self.data, s.at), s.trace, s.ticks),
            None => (Spot::default(), Trace::at(self.start.player.pos), 0),
        };
        let mut line = Line {
            ticks: tick.saturating_sub(first),
            ..Line::default()
        };
        let mut last = None;
        while tick < end
            && let Some(item) = self.next(&mut spot)?
        {
            match item {
                Item::Path(off) => {
                    tick += 1;
                    let old = last.replace(trace.read(off));
                    if tick > first {
                        line.fly(last.unwrap(), old.is_some_and(|p| far(p, last.unwrap())));
                        line.shorten();
                    }
                }
                Item::Place { pose, .. } => {
                    trace = Trace::at([pose[0], pose[1], pose[2]]);
                    last = None;
                }
                _ => {}
            }
        }
        Ok(line)
    }

    #[cfg(test)]
    pub fn items(&self) -> Result<Vec<Item>> {
        let mut spot = Spot::default();
        std::iter::from_fn(|| self.next(&mut spot).transpose()).collect()
    }

    /// `connected`: the mice this system lists, whoever moved.
    fn text(&self, connected: &[String]) -> String {
        let mut t = format!(
            "{MAGIC}\nmap {} {}\ngame {} {} {}\nplayer {}\n",
            self.map,
            self.start.map_bytes,
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            self.motion,
            plain(&self.player),
        );
        if let Some(time) = &self.time {
            writeln!(t, "time {}", time.text()).unwrap();
        }
        for s in &self.splits {
            writeln!(t, "split {} {}", s.tick, s.time.text()).unwrap();
        }
        if !self.cuts.is_empty() || self.earlier != 0 {
            write!(t, "cuts {} {}", self.clean, self.earlier).unwrap();
            for c in &self.cuts {
                write!(t, " {c}").unwrap();
            }
            t.push('\n');
        }
        t.push_str(&self.start.text());
        if let Some(end) = &self.end {
            writeln!(t, "end {}", end.text()).unwrap();
        }
        writeln!(t, "ticks {}", self.ticks).unwrap();
        for d in &self.devices {
            writeln!(t, "device {}", plain(d)).unwrap();
        }
        for d in connected {
            writeln!(t, "connected {}", plain(d)).unwrap();
        }
        for (kind, code, command) in &self.keys {
            writeln!(t, "key {kind} {code} {}", plain(command)).unwrap();
        }
        for s in &self.snaps {
            writeln!(t, "snap {}", s.text()).unwrap();
        }
        t
    }

    /// The whole file. What gets a file of its own is written on the way.
    pub fn file(&self, connected: &[String], parts: Option<&Path>) -> Result<Vec<u8>> {
        let mut text = self.text(connected);
        let mut body = vec![];
        let sealed = self.data.pieces();
        let sizes = sealed.iter().map(|p| p.packed());
        let sizes = sizes.collect::<Result<Vec<_>>>()?;
        let long = sizes.iter().sum::<usize>() > WHOLE;
        for (p, size) in sealed.iter().zip(sizes) {
            let mut name = "-";
            if let Some(dir) = parts.filter(|_| long && size >= SMALL) {
                name = &p.name;
                store(p, size, &dir.join(name))?;
            } else {
                body.extend(&*p.pack()?);
            }
            writeln!(text, "part {name} {} {size}", p.len).unwrap();
        }
        let rest = self.data.rest();
        if !rest.is_empty() {
            let packed = crate::zstd::pack(rest);
            let bytes = packed.as_deref().unwrap_or(rest);
            body.extend(bytes);
            writeln!(text, "part - {} {}", rest.len(), bytes.len()).unwrap();
        }
        if let Some(lead) = &self.lead {
            writeln!(text, "lead {}", lead.text()?).unwrap();
            body.extend(&*lead.data.pack()?);
        }
        writeln!(text, "data {}", body.len()).unwrap();
        let mut out = text.into_bytes();
        out.append(&mut body);
        Ok(out)
    }

    pub fn read(path: &Path) -> Result<Self> {
        let info = fs::symlink_metadata(path)?;
        check(
            info.is_file() && info.len() <= (LONGEST + TEXT) as u64,
            "not a run recording",
        )?;
        let run = Self::parse(&fs::read(path)?, Some(&path.with_file_name(PARTS)))?;
        run.data.fetch();
        Ok(run)
    }

    /// Everything but the input, and how much of that there is: for a list.
    pub fn head(path: &Path) -> Result<(Self, usize)> {
        let h = Self::header(path)?;
        Ok((h.run, h.all))
    }
    /// The files beside this one that it needs.
    pub fn parts(path: &Path) -> Result<Vec<String>> {
        let parts = Self::header(path)?.parts;
        Ok(parts.into_iter().filter_map(|p| p.name).collect())
    }

    fn header(path: &Path) -> Result<Header> {
        let mut file = fs::File::open(path)?;
        let info = file.metadata()?;
        check(info.is_file(), "not a run recording")?;
        let mut bytes = Vec::with_capacity(4096);
        for size in [4096, 64 << 10, TEXT as u64] {
            Read::by_ref(&mut file)
                .take(size - bytes.len() as u64)
                .read_to_end(&mut bytes)?;
            if let Some(n) = bytes.windows(6).position(|w| w == b"\ndata ")
                && bytes[n + 1..].contains(&b'\n')
            {
                break;
            }
        }
        let h = Self::lines(&bytes)?;
        check(
            info.len() == (h.text + h.inside) as u64,
            "cut or changed recording",
        )?;
        Ok(h)
    }

    pub fn parse(bytes: &[u8], dir: Option<&Path>) -> Result<Self> {
        let h = Self::lines(bytes)?;
        let mut run = h.run;
        check(bytes.len() == h.text + h.inside, "cut or changed recording")?;
        let mut inside = &bytes[h.text..];
        if h.parts.is_empty() {
            run.data = inside.to_vec().into();
        }
        for p in h.parts {
            let piece = match &p.name {
                None => {
                    let (piece, rest) = inside.split_at(p.packed);
                    inside = rest;
                    Piece::stored(p.len, piece.to_vec())
                }
                Some(name) => {
                    let dir = dir.ok_or("a part of this recording is missing")?;
                    Piece::open(name, dir.join(name), p.len, p.packed)?
                }
            };
            run.data.push(piece);
        }
        if let Some(lead) = run.lead.as_mut().filter(|_| h.lead.0 > 0) {
            lead.data = Piece::stored(h.lead.0, inside.to_vec());
        }
        Ok(run)
    }

    fn lines(bytes: &[u8]) -> Result<Header> {
        let mut run = Self::default();
        let mut parts = Vec::<Part>::new();
        let mut lead = (0, 0);
        let mut mapped = false;
        let mut version = None;
        let mut at = 0;
        loop {
            let rest = &bytes[at..];
            let n = rest
                .iter()
                .take(TEXT.saturating_sub(at))
                .position(|&b| b == b'\n')
                .ok_or("unfinished recording")?;
            let line = std::str::from_utf8(&rest[..n])?;
            at += n + 1;
            let Some(version) = version else {
                check(
                    [MAGIC, SECOND, FIRST].contains(&line),
                    "recording of another game version",
                )?;
                version = Some(line);
                continue;
            };
            let (k, v) = line.split_once(' ').ok_or("bad recording line")?;
            let bad = || format!("bad {k} in recording");
            match k {
                "map" => {
                    let (map, size) = v.split_once(' ').ok_or_else(bad)?;
                    run.map = map.into();
                    run.start.map_bytes = size.parse()?;
                    mapped = true;
                }
                "game" => run.motion = v.rsplit(' ').next().unwrap_or("").into(),
                "player" => run.player = v.into(),
                "time" => run.time = Some(Time::parse(v).ok_or_else(bad)?),
                "split" if run.splits.len() < 4096 => {
                    let (tick, time) = v.split_once(' ').ok_or_else(bad)?;
                    let time = Time::parse(time).ok_or_else(bad)?;
                    let tick = tick.parse()?;
                    run.splits.push(Split { time, tick });
                }
                "cuts" => {
                    let mut n = v.split(' ').map(str::parse);
                    run.clean = n.next().ok_or_else(bad)??;
                    run.earlier = n.next().ok_or_else(bad)??;
                    run.cuts = n.collect::<std::result::Result<_, _>>()?;
                }
                "end" => run.end = Some(Attempt::parse(v).ok_or_else(bad)?),
                "ticks" => run.ticks = v.parse()?,
                "device" if run.devices.len() < 256 => run.devices.push(v.into()),
                "key" if run.keys.len() < 1024 => {
                    let f = v.splitn(3, ' ').collect::<Vec<_>>();
                    let [kind, code, command] = f[..] else {
                        return Err(bad().into());
                    };
                    run.keys
                        .push((kind.parse()?, code.parse()?, command.into()));
                }
                // One that makes no sense, or a later version's, is not
                // needed: the run is all there without it.
                "snap" => {
                    let last = run.snaps.last();
                    let next = Snap::parse(v).filter(|s| {
                        last.is_none_or(|l| (l.at, l.ticks) < (s.at, s.ticks) && l.ticks <= s.ticks)
                    });
                    run.snaps.extend(next.map(Arc::new));
                }
                "part" => parts.push(Part::parse(v).ok_or_else(bad)?),
                "lead" if version == MAGIC => {
                    let (what, len, packed) = Lead::parse(v).ok_or_else(bad)?;
                    (run.lead, lead) = (Some(what), (len, packed));
                }
                "data" => {
                    let inside = v.parse::<usize>()?;
                    let own = parts.iter().filter(|p| p.name.is_none());
                    let (all, listed) = if version == MAGIC {
                        let all = parts.iter().map(|p| p.len).sum::<usize>();
                        (all, own.map(|p| p.packed).sum::<usize>() + lead.1)
                    } else {
                        parts.clear();
                        (inside, inside)
                    };
                    check(all <= LONGEST && inside == listed, &bad())?;
                    run.snaps.retain(|s| s.at <= all && s.ticks <= run.ticks);
                    let whole = mapped && run.start.whole() && run.start.carried.is_some();
                    check(whole, "incomplete recording")?;
                    if version == FIRST {
                        let clean = |a: Attempt| a.of([Kind::Clean; 2]);
                        run.start.attempt = run.start.attempt.map(clean);
                        run.time = run.end.and_then(|a| {
                            Some(Time {
                                leg: leg(&a),
                                kind: Kind::Clean,
                                segments: 1,
                                seconds: a.clock()?,
                                at: run.start.created + u64::from(run.ticks) * 15 / 1000,
                            })
                        });
                    }
                    return Ok(Header {
                        run,
                        text: at,
                        inside,
                        parts,
                        all,
                        lead,
                    });
                }
                _ => run.start.line(k, v)?, // or a later version's extra
            }
        }
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let parts = path.with_file_name(PARTS);
        let file = self.file(&connected_mice(), Some(&parts))?;
        Ok(put(path, &file)?)
    }
}

/// Never half a file under the real name.
pub fn put(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    disk::step(path)?;
    let tmp = path.with_added_extension("tmp");
    // On the disk before it gets the name: the whole computer may crash.
    #[cfg(windows)]
    let mut file = crate::paths::recording_temp(&tmp)?;
    #[cfg(unix)]
    let mut file = fs::File::create(&tmp)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let done = written.and_then(|()| crate::paths::publish(&tmp, path));
    if done.is_err() && disk::step(path).is_ok() {
        let _ = fs::remove_file(&tmp);
    }
    done
}
/// Names are on the disk as well after this, not only what is in the files.
pub fn settle(dir: &Path) -> std::io::Result<()> {
    disk::step(dir)?;
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    #[cfg(windows)]
    if !crate::paths::directory(&dir.symlink_metadata()?) {
        return Err(std::io::Error::other("expected recording directory"));
    }
    Ok(())
}

/// A test takes the disk away here: from some step on nothing works any more in
/// a folder, or it is full for a while.
pub mod disk {
    use std::{io::Result, path::Path};
    #[cfg(not(test))]
    pub fn step(_: &Path) -> Result<()> {
        Ok(())
    }
    #[cfg(test)]
    pub static ENDS: std::sync::Mutex<Vec<(std::path::PathBuf, u32)>> =
        std::sync::Mutex::new(vec![]);
    #[cfg(test)]
    pub fn step(path: &Path) -> Result<()> {
        let mut ends = ENDS.lock().unwrap();
        let end = ends.iter_mut().find(|(dir, _)| path.starts_with(dir));
        match end.map(|(_, left)| left) {
            Some(0) => Err(std::io::Error::other("no space left")),
            Some(left) => {
                *left -= 1;
                Ok(())
            }
            None => Ok(()),
        }
    }
}

/// Once: a piece never changes. For the same reason one that is in another
/// folder already takes no more room: both are names of one file.
fn store(piece: &Piece, size: usize, path: &Path) -> Result<()> {
    let there = || {
        let info = fs::symlink_metadata(path);
        info.is_ok_and(|i| i.is_file() && i.len() == size as u64)
    };
    if there() {
        return Ok(());
    }
    let home = piece.home.lock().unwrap().clone();
    if let Some((home, dir)) = home.zip(path.parent()) {
        disk::step(path)?;
        fs::create_dir_all(dir)?;
        if fs::hard_link(home, path).is_ok() && there() {
            // As new for a sweep, until something in this folder names it.
            return Ok(fs::File::options()
                .read(true)
                .write(cfg!(windows))
                .open(path)?
                .set_modified(SystemTime::now())?);
        }
    }
    put(path, &piece.pack()?)?;
    *piece.home.lock().unwrap() = Some(path.to_owned());
    Ok(())
}

/// What a finished attempt was a run of.
pub fn leg(a: &Attempt) -> (usize, usize) {
    match a.leg() {
        (0, stage) if a.single() => (0, stage),
        (track, _) => (track, 0),
    }
}

/// Text from a device or a config must stay on its line.
fn plain(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(96)
        .collect()
}

/// Without ".run". `at` is now, in Unix time.
pub fn name(run: &Run, at: u64) -> String {
    match run.time {
        Some(r) => {
            let leg = match r.leg {
                (0, 0) => "main".into(),
                (0, stage) => format!("stage{stage}"),
                (track, _) => format!("bonus{track}"),
            };
            let kind = if r.kind == Kind::Clean {
                ""
            } else {
                "-segmented"
            };
            format!("{at}-{leg}-{:.3}{kind}", r.seconds)
        }
        None => format!("{at}-unfinished"),
    }
}

/// Model and maker number of the mice Linux lists. Wayland names no models to
/// a game. Never the serial number (uniq), and no other devices.
fn connected_mice() -> Vec<String> {
    let mut out = vec![];
    #[cfg(target_os = "linux")]
    for e in fs::read_dir("/sys/class/input")
        .into_iter()
        .flatten()
        .flatten()
    {
        if !e.file_name().to_string_lossy().starts_with("mouse") {
            continue;
        }
        let get = |f: &str| {
            let text = fs::read_to_string(e.path().join("device").join(f)).unwrap_or_default();
            text.trim().to_owned()
        };
        out.push(format!(
            "mouse {}:{} {}",
            get("id/vendor"),
            get("id/product"),
            get("name")
        ));
    }
    out.sort();
    out.dedup();
    out
}

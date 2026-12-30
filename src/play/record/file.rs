// SPDX-License-Identifier: GPL-2.0-or-later
//! One recorded run: text lines first, then what happened, in order. Enough to
//! play the run again and to see which device sent what, and when.
use crate::{
    course::Attempt,
    pack::*,
    play::{Cmd, saves::file::Head},
    scene::V,
};
use std::{fmt::Write as _, fs, io::Write as _, path::Path};

const MAGIC: &str = "WOS-NEXT-RUN 1";
/// Over an hour with an ordinary mouse. Longer is not a run.
pub const LONGEST: usize = 64 << 20;
const TEXT: usize = 64 << 10;
/// Newest recordings to keep of one map.
const KEEP: usize = 100;
/// The movement's sources, from build.rs. Another version may fly differently.
pub const MOTION: &str = env!("MOTION_ID");

/// What the mover carries between ticks besides the pose, see motion_start.
pub type Carried = [f32; 14];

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
    /// The clock and the feet, every so many ticks, to compare with.
    Mark(i64, V),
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
            // Whole counts, as nearly every mouse sends, take a byte each.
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
            Self::Mark(us, pos) => {
                timed(out, 12, us);
                floats(out, &pos);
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
            12 => Item::Mark(self.signed()?, self.floats()?),
            _ => return None,
        })
    }
}

#[derive(Clone, Default)]
pub struct Run {
    pub map: String,
    pub motion: String,
    pub start: Head,
    pub carried: Carried,
    /// The timer when this was written. None of an unfinished try.
    pub end: Option<Attempt>,
    pub ticks: u32,
    /// Kind, number and model: "mouse 7 Some Model".
    pub devices: Vec<String>,
    /// Kind, code and command of each bound key that was used.
    pub keys: Vec<(u8, u32, String)>,
    pub data: Vec<u8>,
}

impl Run {
    pub fn items(&self) -> Result<Vec<Item>> {
        let mut r = Reader(&self.data);
        let mut out = vec![];
        while !r.0.is_empty() {
            out.push(r.item().ok_or("damaged recording")?);
        }
        Ok(out)
    }

    /// `connected`: the mice this system lists, whoever moved.
    pub fn text(&self, connected: &[String]) -> String {
        let mut t = format!(
            "{MAGIC}\nmap {} {}\ngame {} {} {}\n{}",
            self.map,
            self.start.map_bytes,
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            self.motion,
            self.start.text(),
        );
        t.push_str("carried");
        for x in self.carried {
            write!(t, " {x}").unwrap();
        }
        if let Some(end) = &self.end {
            write!(t, "\nend {}", end.text()).unwrap();
        }
        write!(t, "\nticks {}\n", self.ticks).unwrap();
        for d in &self.devices {
            writeln!(t, "device {}", plain(d)).unwrap();
        }
        for d in connected {
            writeln!(t, "connected {}", plain(d)).unwrap();
        }
        for (kind, code, command) in &self.keys {
            writeln!(t, "key {kind} {code} {}", plain(command)).unwrap();
        }
        writeln!(t, "data {}", self.data.len()).unwrap();
        t
    }

    pub fn read(path: &Path) -> Result<Self> {
        let info = fs::symlink_metadata(path)?;
        check(
            info.is_file() && info.len() <= (LONGEST + TEXT) as u64,
            "not a run recording",
        )?;
        Self::parse(&fs::read(path)?)
    }

    pub fn parse(mut bytes: &[u8]) -> Result<Self> {
        let mut run = Self::default();
        let mut seen = 0;
        let mut first = true;
        loop {
            let n = bytes
                .iter()
                .take(TEXT)
                .position(|&b| b == b'\n')
                .ok_or("unfinished recording")?;
            let line = std::str::from_utf8(&bytes[..n])?;
            bytes = &bytes[n + 1..];
            if first {
                check(line == MAGIC, "unknown recording version")?;
                first = false;
                continue;
            }
            let (k, v) = line.split_once(' ').ok_or("bad recording line")?;
            let bad = || format!("bad {k} in recording");
            match k {
                "map" => {
                    let (map, size) = v.split_once(' ').ok_or_else(bad)?;
                    run.map = map.into();
                    run.start.map_bytes = size.parse()?;
                    seen |= 1;
                }
                "game" => run.motion = v.rsplit(' ').next().unwrap_or("").into(),
                "carried" => {
                    let v = v
                        .split(' ')
                        .map(str::parse)
                        .collect::<std::result::Result<Vec<f32>, _>>()?;
                    run.carried = v.try_into().map_err(|_| bad())?;
                    check(run.carried.iter().all(|x| x.abs() <= 1e6), &bad())?;
                    seen |= 2;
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
                "data" => {
                    check(v.parse() == Ok(bytes.len()), "cut or changed recording")?;
                    check(seen == 3 && run.start.whole(), "incomplete recording")?;
                    run.data = bytes.into();
                    return Ok(run);
                }
                _ => {
                    run.start.line(k, v)?; // or a later version's extra
                }
            }
        }
    }

    /// Off the game's thread: finishing a run must not cost a frame.
    pub fn write(&self, dir: &Path, name: &str) -> Result<()> {
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("{name}.tmp"));
        let done = fs::File::create(&tmp)
            .and_then(|mut f| {
                f.write_all(self.text(&connected_mice()).as_bytes())?;
                f.write_all(&self.data)
            })
            .and_then(|()| fs::rename(&tmp, dir.join(name)));
        if done.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        done?;
        prune(dir)
    }
}

/// Text from a device or a config must stay on its line.
fn plain(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(96)
        .collect()
}

pub fn name(run: &Run, created: u64) -> String {
    let (track, stage) = run.start.attempt.map_or((0, 1), |a| a.leg());
    let leg = match (track, run.end.is_some_and(|a| a.single())) {
        (0, false) => "main".into(),
        (0, true) => format!("stage{}", run.end.map_or(stage, |a| a.leg().1)),
        _ => format!("bonus{track}"),
    };
    match run.end.and_then(|a| a.clock()) {
        Some(t) => format!("{created}-{leg}-{t:.3}.run"),
        None => format!("{created}-{leg}-unfinished.run"),
    }
}

/// Oldest first. Only files with a name this module gives.
fn prune(dir: &Path) -> Result<()> {
    let mut ours = fs::read_dir(dir)?
        .filter_map(|e| {
            let name = e.ok()?.file_name().into_string().ok()?;
            let (created, rest) = name.split_once('-')?;
            let known = ["main-", "stage", "bonus"]
                .iter()
                .any(|p| rest.starts_with(p));
            (known && rest.ends_with(".run")).then_some((created.parse::<u64>().ok()?, name))
        })
        .collect::<Vec<_>>();
    ours.sort();
    for (_, name) in ours.iter().rev().skip(KEEP) {
        fs::remove_file(dir.join(name))?;
    }
    Ok(())
}

/// Model and maker number of the mice Linux lists. Wayland names no models to
/// a game. Never the serial number (uniq), and no other devices.
fn connected_mice() -> Vec<String> {
    let mut out = vec![];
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

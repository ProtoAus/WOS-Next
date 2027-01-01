// SPDX-License-Identifier: GPL-2.0-or-later
//! One save, one file: a few text lines, then the line's points as raw floats.
//! A pose, never mover memory. It has to survive restarts and new versions.
use super::{Line, line::POINTS};
use crate::{
    course::{Attempt, Kind},
    pack::*,
    play::{Player, record::file::put},
    scene::V,
};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::fs::MetadataExt,
    path::Path,
    sync::{Arc, Mutex},
};

const MAGIC: &str = "WOS-NEXT-SAVE 1";
const HEAD: u64 = 4096;
const BREAKS: usize = 4096;

pub type Carried = [f32; 14];

/// What the list shows and a load needs. The line stays in the file.
#[derive(Clone, Copy, Default)]
pub struct Head {
    pub created: u64,
    /// Length of the map file, to notice another version of the map.
    pub map_bytes: u64,
    pub player: Player,
    pub noclip: bool,
    pub attempt: Option<Attempt>,
    pub ticks: u32,
    /// What the mover carries between ticks besides the pose, see bridge.h.
    pub carried: Option<Carried>,
    /// Bytes and ticks of the recording up to here, in a file beside this one.
    pub tape: Option<(usize, u32)>,
    /// That file has the second of its two names. A save written over an older
    /// one takes the other name: until it is whole, the older one is.
    pub spare: bool,
    pub(in crate::play) seen: u8,
}

fn floats<const N: usize>(s: &str, limit: f32) -> Option<[f32; N]> {
    let mut out = [0.; N];
    let mut words = s.split(' ');
    for x in &mut out {
        *x = words
            .next()?
            .parse()
            .ok()
            .filter(|x: &f32| x.abs() <= limit)?;
    }
    words.next().is_none().then_some(out)
}
fn row(v: &[f32]) -> String {
    v.iter().map(f32::to_string).collect::<Vec<_>>().join(" ")
}

impl Head {
    /// The lines a save and a recorded run have in common.
    pub fn text(&self) -> String {
        let p = &self.player;
        let flags = [p.grounded, p.ducked, i32::from(self.noclip)].map(|x| u8::from(x != 0));
        let mut out = format!(
            "created {}\npos {}\nvel {}\nangles {}\neye {}\nstate {} {} {}\n",
            self.created,
            row(&p.pos),
            row(&p.vel),
            row(&[p.pitch, p.yaw]),
            p.eye,
            flags[0],
            flags[1],
            flags[2],
        );
        if let Some(run) = &self.attempt {
            let kinds = run.kinds().map(|k| k as u8);
            out.push_str(&format!("run {}\n", run.text()));
            out.push_str(&format!("kind {} {}\n", kinds[0], kinds[1]));
        }
        if let Some(v) = &self.carried {
            out.push_str(&format!("carried {}\n", row(v)));
        }
        if let Some((bytes, ticks)) = self.tape {
            out.push_str(&format!("tape {bytes} {ticks}\n"));
            if self.spare {
                out.push_str("name b\n");
            }
        }
        out
    }

    /// One of those lines. Anything else is left alone: a later version's.
    pub fn line(&mut self, k: &str, v: &str) -> Result<()> {
        let bad = || format!("bad {k}");
        let p = &mut self.player;
        match k {
            "created" => self.created = v.parse()?,
            "pos" => {
                p.pos = floats(v, 1e6).ok_or_else(bad)?;
                self.seen |= 1;
            }
            "vel" => {
                p.vel = floats(v, 1e6).ok_or_else(bad)?;
                self.seen |= 2;
            }
            "angles" => {
                let [pitch, yaw] = floats(v, 360.).ok_or_else(bad)?;
                (p.pitch, p.yaw) = (pitch.clamp(-89., 89.), yaw);
                self.seen |= 4;
            }
            "eye" => [p.eye] = floats(v, 128.).ok_or_else(bad)?,
            "state" => {
                let [ground, duck, noclip] = floats::<3>(v, 1.).ok_or_else(bad)?;
                p.grounded = i32::from(ground != 0.);
                p.ducked = i32::from(duck != 0.);
                self.noclip = noclip != 0.;
                self.seen |= 8;
            }
            "run" => self.attempt = Some(Attempt::parse(v).ok_or_else(bad)?),
            "kind" => {
                let (run, stage) = v.split_once(' ').ok_or_else(bad)?;
                let stage = stage.split(' ').next().unwrap_or("");
                let kinds = Kind::parse(run).zip(Kind::parse(stage));
                let (run, stage) = kinds.ok_or_else(bad)?;
                self.attempt = self.attempt.map(|a| a.of([run, stage]));
            }
            "carried" => self.carried = Some(floats(v, 1e6).ok_or_else(bad)?),
            "tape" => {
                let (bytes, ticks) = v.split_once(' ').ok_or_else(bad)?;
                self.tape = Some((bytes.parse()?, ticks.parse()?));
            }
            "name" => self.spare = v == "b",
            _ => {}
        }
        Ok(())
    }

    /// Whether this is the very moment that was saved: every bit of the pose,
    /// and the timer. What the run is worth may have changed since.
    pub fn same(&self, p: &Player, a: Option<Attempt>) -> bool {
        let numbers = |p: &Player| {
            let [x, y, z] = p.pos;
            let [u, v, w] = p.vel;
            [x, y, z, u, v, w, p.pitch, p.yaw, p.eye].map(f32::to_bits)
        };
        let stands = |p: &Player| [p.grounded, p.ducked].map(|x| x != 0);
        let timer = |a: Option<Attempt>| a.map(|a| a.text());
        numbers(&self.player) == numbers(p)
            && stands(&self.player) == stands(p)
            && timer(self.attempt) == timer(a)
    }

    /// Every line a load cannot do without was there.
    pub fn whole(&self) -> bool {
        self.seen == 15
    }
}

pub fn write(path: &Path, map: &str, h: &Head, line: &Line) -> Result<()> {
    let mut out = format!("{MAGIC}\nmap {map} {}\n{}", h.map_bytes, h.text()).into_bytes();
    let breaks = &line.breaks[line.breaks.len().saturating_sub(BREAKS)..];
    writeln!(
        out,
        "line {} {} {}",
        h.ticks,
        line.points.len(),
        breaks.len()
    )?;
    out.extend(breaks.iter().flat_map(|b| b.to_le_bytes()));
    out.extend(line.points.iter().flatten().flat_map(|x| x.to_le_bytes()));
    Ok(put(path, &out)?)
}
// An atomic rename changes the inode. Include change time in case a removed
// inode was reused. Never let a failed creation claim somebody else's save.
#[derive(Clone, Copy, PartialEq)]
struct Version(u64, u64, i64, i64);

fn version(m: &fs::Metadata) -> Version {
    Version(m.dev(), m.ino(), m.ctime(), m.ctime_nsec())
}

#[derive(Clone, Copy)]
struct Published {
    version: Version,
    slot: Option<bool>, // None for a pose-only save.
}

/// Jobs for one list entry share the last *published* slot, not the last
/// request. Only the writer touches the mutex; the game just clones the handle.
#[derive(Clone, Default)]
pub struct Publication(Arc<Mutex<Option<Published>>>);

impl Publication {
    pub fn current(&self, path: &Path) -> Result<Option<bool>> {
        let disk = match fs::symlink_metadata(path) {
            Ok(m) => Some(version(&m)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let last = *self.0.lock().unwrap();
        check(
            disk == last.map(|p| p.version),
            "save changed on disk; reopen the map",
        )?;
        Ok(last.and_then(|p| p.slot))
    }

    pub fn published(&self, path: &Path, h: &Head) -> Result<()> {
        *self.0.lock().unwrap() = Some(Published {
            version: version(&fs::symlink_metadata(path)?),
            slot: h.tape.map(|_| h.spare),
        });
        Ok(())
    }
}

fn parse(path: &Path, map: Option<&str>, whole: bool) -> Result<(Head, Line, Version)> {
    let info = fs::symlink_metadata(path)?;
    check(
        info.is_file() && info.len() <= HEAD + (BREAKS * 4 + (POINTS + 2) * 12) as u64,
        "not a save file",
    )?;
    let mut file = BufReader::new(fs::File::open(path)?);
    let mut h = Head::default();
    let mut named = false;
    let mut slot = false;
    let mut used = 0;
    let mut text = String::new();
    let mut next = |text: &mut String, file: &mut BufReader<fs::File>| -> Result<()> {
        text.clear();
        let n = file.by_ref().take(HEAD - used).read_line(text)?;
        used += n as u64;
        check(text.ends_with('\n'), "unfinished save")?;
        text.pop();
        Ok(())
    };
    next(&mut text, &mut file)?;
    check(text == MAGIC, "unknown save version")?;
    let (points, breaks) = loop {
        next(&mut text, &mut file)?;
        let (k, v) = text.split_once(' ').ok_or("bad save line")?;
        let bad = || format!("bad {k} in save");
        match k {
            "map" => {
                let (name, bytes) = v.split_once(' ').ok_or_else(bad)?;
                check(
                    map.is_none_or(|map| name.eq_ignore_ascii_case(map)),
                    "save of another map",
                )?;
                h.map_bytes = bytes.parse()?;
                named = true;
            }
            "name" => {
                check(!slot && v == "b", "ambiguous recording name")?;
                slot = true;
                h.line(k, v)?;
            }
            "line" => {
                let n = v
                    .split(' ')
                    .map(str::parse::<u32>)
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                let [ticks, points, breaks] = n[..] else {
                    return Err(bad().into());
                };
                h.ticks = ticks;
                break (points as usize, breaks as usize);
            }
            _ => h.line(k, v)?,
        }
    };
    check(named && h.whole(), "incomplete save")?;
    check(points <= POINTS + 2 && breaks <= BREAKS, "line too long")?;
    let mut line = Line {
        ticks: h.ticks,
        ..Line::default()
    };
    if whole {
        let mut data = vec![0; breaks * 4 + points * 12];
        file.read_exact(&mut data)?;
        let (b, p) = data.split_at(breaks * 4);
        line.breaks = b
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&x| u32::from_le_bytes(x))
            .collect();
        line.points = p
            .as_chunks::<12>()
            .0
            .iter()
            .map(|c| -> V {
                std::array::from_fn(|i| {
                    f32::from_le_bytes([c[i * 4], c[i * 4 + 1], c[i * 4 + 2], c[i * 4 + 3]])
                })
            })
            .collect();
        check(
            line.points.iter().flatten().all(|x| x.abs() <= 1e6)
                && line.breaks.is_sorted()
                && line.breaks.last().is_none_or(|&b| (b as usize) < points),
            "bad line in save",
        )?;
    }
    Ok((h, line, version(&file.get_ref().metadata()?)))
}

pub fn open(path: &Path, map: &str) -> Result<(Head, Publication)> {
    let (h, _, v) = parse(path, Some(map), false)?;
    let last = Some(Published {
        version: v,
        slot: h.tape.map(|_| h.spare),
    });
    Ok((h, Publication(Arc::new(Mutex::new(last)))))
}

/// Cleanup must interpret the header just like loading, including pose-only saves.
pub fn recording(path: &Path) -> Result<Option<bool>> {
    let h = parse(path, None, false)?.0;
    Ok(h.tape.map(|_| h.spare))
}

#[cfg(test)]
pub fn head(path: &Path, map: &str) -> Result<Head> {
    Ok(parse(path, Some(map), false)?.0)
}
pub fn line(path: &Path, map: &str) -> Result<Line> {
    Ok(parse(path, Some(map), true)?.1)
}

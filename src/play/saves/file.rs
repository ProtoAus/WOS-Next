// SPDX-License-Identifier: GPL-2.0-or-later
//! One save, one file: a few text lines, then the line's points as raw floats.
//! A pose, never mover memory. It has to survive restarts and new versions.
use super::{Line, line::POINTS};
use crate::{
    course::{Attempt, Kind},
    pack::*,
    play::Player,
    scene::V,
};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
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
                let kind = |s: Option<&str>| match s {
                    Some("0") => Some(Kind::Clean),
                    Some("1") => Some(Kind::Segmented),
                    Some("2") => Some(Kind::Practice),
                    _ => None,
                };
                let mut words = v.split(' ');
                let kinds = [kind(words.next()), kind(words.next())];
                let [Some(run), Some(stage)] = kinds else {
                    return Err(bad().into());
                };
                self.attempt = self.attempt.map(|a| a.of([run, stage]));
            }
            "carried" => self.carried = Some(floats(v, 1e6).ok_or_else(bad)?),
            "tape" => {
                let (bytes, ticks) = v.split_once(' ').ok_or_else(bad)?;
                self.tape = Some((bytes.parse()?, ticks.parse()?));
            }
            _ => {}
        }
        Ok(())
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
    // Never leave half a save under the real name.
    let tmp = path.with_extension("tmp");
    let done = fs::write(&tmp, out).and_then(|()| fs::rename(&tmp, path));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(done?)
}

fn parse(path: &Path, map: &str, whole: bool) -> Result<(Head, Line)> {
    let info = fs::symlink_metadata(path)?;
    check(
        info.is_file() && info.len() <= HEAD + (BREAKS * 4 + (POINTS + 2) * 12) as u64,
        "not a save file",
    )?;
    let mut file = BufReader::new(fs::File::open(path)?);
    let mut h = Head::default();
    let mut named = false;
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
                check(name.eq_ignore_ascii_case(map), "save of another map")?;
                h.map_bytes = bytes.parse()?;
                named = true;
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
    Ok((h, line))
}

pub fn head(path: &Path, map: &str) -> Result<Head> {
    Ok(parse(path, map, false)?.0)
}
pub fn line(path: &Path, map: &str) -> Result<Line> {
    Ok(parse(path, map, true)?.1)
}

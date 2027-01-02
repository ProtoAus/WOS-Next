// SPDX-License-Identifier: GPL-2.0-or-later
//! Local SurfLab progress, not an input recording. One producer, one reader.
//! No commands, restores, timer edits, player identities or arbitrary UI text.
use crate::{Result, V, check, simulation::Player};
use std::io::{BufRead, Read, Write};

pub const BOARD: u8 = 1;
pub const GROUND: u8 = 2;
pub const CUT: u8 = 4;
pub const JUMP: u8 = 8;
pub const DUCK: u8 = 16;
/// One Quick, or one older Deep pass.
pub const MAX_STEPS: u32 = 10_000_000;
/// A planned Deep search with its fallback. Minutes, not a frame budget.
pub const DEEP_STEPS: u32 = 1_200_000_000;
pub const ROUNDS: usize = 288;
// A resumed run can span multiple search windows, including its full approach.
pub const LAST: usize = ROUNDS * 16 * 4;
pub const PATHS: usize = 24;
/// Keep accepting older previews, but send and draw fewer alternatives.
pub const PREVIEW_PATHS: usize = 8;
pub const PREVIEW_INTERVAL: std::time::Duration = std::time::Duration::from_millis(125);
pub const TAIL: usize = 96;
const MAGIC: &[u8] = b"@surf8\n";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase {
    Launch,
    Search,
    Verified,
    Partial,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub pos: V,
    pub vel: V,
    pub eye: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub speed: f32,
    pub flags: u8,
}
impl Dot {
    pub fn sample(p: &Player, cut: bool, jump: bool) -> Self {
        Self {
            pos: p.pos,
            vel: p.vel,
            eye: p.eye,
            pitch: p.pitch,
            yaw: p.yaw,
            speed: p.speed(),
            flags: (u8::from(p.boarding != 0) * BOARD)
                | (u8::from(p.grounded != 0) * GROUND)
                | (u8::from(cut) * CUT)
                | (u8::from(jump) * JUMP)
                | (u8::from(p.ducked != 0) * DUCK),
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    pub phase: Phase,
    pub width: u32,
    pub round: u32,
    pub steps: u32,
    pub kept: u32,
    /// Index of the first timed command; samples include the untimed run-up.
    pub zero: usize,
    pub lead: Vec<Dot>,
    /// Selected paths' recent tails, never across teleports.
    pub paths: Vec<Vec<V>>,
    /// A sample of paths eliminated in this round, not necessarily bad moves.
    pub pruned: Vec<Vec<V>>,
}
fn valid(p: V) -> bool {
    p.iter().all(|n| n.abs() <= 1_000_000.)
}
fn number(r: &mut impl Read) -> Result<u32> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}
fn point(r: &mut impl Read) -> Result<V> {
    Ok([
        f32::from_bits(number(r)?),
        f32::from_bits(number(r)?),
        f32::from_bits(number(r)?),
    ])
}
fn put(w: &mut impl Write, p: V) -> Result<()> {
    for n in p {
        w.write_all(&n.to_le_bytes())?;
    }
    Ok(())
}
fn paths(r: &mut impl Read) -> Result<Vec<Vec<V>>> {
    let count = number(r)? as usize;
    check(count <= PATHS, "too many preview paths")?;
    (0..count)
        .map(|_| {
            let n = number(r)? as usize;
            check((2..=TAIL).contains(&n), "bad preview length")?;
            (0..n).map(|_| point(r)).collect()
        })
        .collect()
}
impl Batch {
    pub fn final_line(&self) -> bool {
        matches!(self.phase, Phase::Verified | Phase::Partial)
    }
    pub fn validate(&self) -> Result<()> {
        check(
            (1..=256).contains(&self.width)
                && self.round <= ROUNDS as u32
                && self.kept <= 256
                && self.steps <= DEEP_STEPS,
            "bad preview counters",
        )?;
        check(
            self.lead.len() <= LAST && self.zero < self.lead.len() && self.zero < 200,
            "bad lead length",
        )?;
        check(
            self.lead.iter().all(|p| {
                p.flags < 32
                    && valid(p.pos)
                    && valid(p.vel)
                    && p.yaw.abs() <= 1e6
                    && p.pitch.abs() <= 180.
                    && (0.0..=128.).contains(&p.eye)
                    && (0.0..=100_000.).contains(&p.speed)
            }),
            "bad preview sample",
        )?;
        for group in [&self.paths, &self.pruned] {
            check(
                group.len() <= PATHS
                    && group
                        .iter()
                        .all(|s| (2..=TAIL).contains(&s.len()) && s.iter().all(|&p| valid(p))),
                "bad alternative",
            )?;
        }
        Ok(())
    }
    pub fn write_to(&self, mut w: impl Write) -> Result<()> {
        self.validate()?;
        let mut buf = Vec::with_capacity(48 * 1024);
        buf.extend_from_slice(MAGIC);
        for n in [
            self.phase as u32,
            self.width,
            self.round,
            self.steps,
            self.kept,
            self.zero as u32,
            self.lead.len() as u32,
        ] {
            buf.extend_from_slice(&n.to_le_bytes());
        }
        for d in &self.lead {
            put(&mut buf, d.pos)?;
            put(&mut buf, d.vel)?;
            put(&mut buf, [d.eye, d.pitch, d.yaw])?;
            buf.extend_from_slice(&d.speed.to_le_bytes());
            buf.push(d.flags);
        }
        for group in [&self.paths, &self.pruned] {
            buf.extend_from_slice(&(group.len() as u32).to_le_bytes());
            for path in group {
                buf.extend_from_slice(&(path.len() as u32).to_le_bytes());
                for &p in path {
                    put(&mut buf, p)?;
                }
            }
        }
        w.write_all(&buf)?;
        w.flush()?;
        Ok(())
    }
    /// Ordinary short CLI diagnostics may precede a frame. Reject truncated
    /// frames, oversized fields and nonfinite coordinates before rendering.
    pub fn read_from(r: &mut impl BufRead) -> Result<Option<Self>> {
        let mut line = vec![];
        for _ in 0..256 {
            line.clear();
            if r.by_ref().take(4097).read_until(b'\n', &mut line)? == 0 {
                return Ok(None);
            }
            check(
                line.len() <= 4096 && line.ends_with(b"\n"),
                "bad lab stream",
            )?;
            if line == MAGIC {
                break;
            }
        }
        check(line == MAGIC, "missing lab frame")?;
        let phase = match number(r)? {
            0 => Phase::Launch,
            1 => Phase::Search,
            2 => Phase::Verified,
            3 => Phase::Partial,
            _ => return Err("unknown search phase".into()),
        };
        let (width, round, steps, kept, zero, len) = (
            number(r)?,
            number(r)?,
            number(r)?,
            number(r)?,
            number(r)? as usize,
            number(r)? as usize,
        );
        check(len <= LAST, "oversized lead")?;
        let mut lead = Vec::with_capacity(len);
        for _ in 0..len {
            let pos = point(r)?;
            let vel = point(r)?;
            let [eye, pitch, yaw] = point(r)?;
            let speed = f32::from_bits(number(r)?);
            let mut flags = [0];
            r.read_exact(&mut flags)?;
            lead.push(Dot {
                pos,
                vel,
                eye,
                pitch,
                yaw,
                speed,
                flags: flags[0],
            });
        }
        let b = Self {
            phase,
            width,
            round,
            steps,
            kept,
            zero,
            lead,
            paths: paths(r)?,
            pruned: paths(r)?,
        };
        b.validate()?;
        Ok(Some(b))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Batch {
        Batch {
            phase: Phase::Search,
            width: 24,
            round: 4,
            steps: 12500,
            kept: 23,
            zero: 1,
            lead: vec![
                Dot {
                    pos: [1., 2., 3.],
                    vel: [100., 0., -38.],
                    eye: 64.,
                    pitch: -5.,
                    yaw: 359.,
                    flags: JUMP | DUCK,
                    speed: 100.
                };
                2
            ],
            paths: vec![vec![[9.; 3]; 2]],
            pruned: vec![],
        }
    }
    #[test]
    fn interleaving_and_eof() {
        let b = example();
        let mut data = b"iteration 4\n".to_vec();
        b.write_to(&mut data).unwrap();
        b.write_to(&mut data).unwrap();
        let mut r = data.as_slice();
        assert_eq!(Batch::read_from(&mut r).unwrap().unwrap(), b);
        assert_eq!(Batch::read_from(&mut r).unwrap().unwrap(), b);
        assert!(Batch::read_from(&mut r).unwrap().is_none());
    }
    #[test]
    fn long_line_round_trip_and_limits() {
        let mut b = example();
        b.round = ROUNDS as u32;
        b.lead.resize(LAST, b.lead[1]);
        let mut wire = Vec::new();
        b.write_to(&mut wire).unwrap();
        assert_eq!(Batch::read_from(&mut &wire[..]).unwrap(), Some(b.clone()));
        b.lead.push(b.lead[0]);
        assert!(b.validate().is_err());
        b.lead.pop();
        b.round += 1;
        assert!(b.validate().is_err());
    }
    #[test]
    fn invalid_never_reaches_ui() {
        let mut b = example();
        let mut data = vec![];
        b.write_to(&mut data).unwrap();
        for end in 1..data.len() {
            assert!(Batch::read_from(&mut &data[..end]).is_err());
        }
        data[MAGIC.len() + 24..MAGIC.len() + 28].fill(255);
        assert!(Batch::read_from(&mut data.as_slice()).is_err());
        b.lead[0].pos[2] = f32::NAN;
        assert!(b.write_to(vec![]).is_err());
        b.lead[0].pos[2] = 0.;
        b.lead[1].yaw = f32::NAN;
        assert!(b.validate().is_err());
        b.lead[1].yaw = 0.;
        b.lead[0].eye = -1.;
        assert!(b.validate().is_err());
        b.lead[0].eye = 46.;
        b.zero = b.lead.len();
        assert!(b.validate().is_err());
    }
}

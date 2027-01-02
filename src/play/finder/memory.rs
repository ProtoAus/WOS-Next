// SPDX-License-Identifier: GPL-2.0-or-later
//! Private command tapes, separate from player saves, submissions, ghosts and
//! the preview protocol. The worker receives bytes, never a writable path.
mod store;
use std::io::{Read, Write};
pub(super) use store::{Saved, Slot};
use wosnext::{
    Result, check,
    commands::Input,
    digest,
    labfeed::{Batch, LAST, Phase},
    labmemory::{Line, MAX_LINES, Mode, Session, Stop},
    simulation::{Cmd, Player},
};

pub(super) const PROTOCOL: &str = "WOS_SURFLAB_PIPE_V1";
const MAGIC: &[u8; 8] = b"SLABCMD1";
const MAX_BYTES: usize = 128 + MAX_LINES * (64 + 21 * LAST);

#[derive(Default)]
pub(super) struct Archive {
    pub generation: u32,
    pub lines: Vec<Line>,
}

fn validate(line: &Line) -> Result<()> {
    check(
        line.zero < 200
            && line.zero < line.inputs.len()
            && line.inputs.len() <= LAST
            && (!line.finished || line.zero + 1 < line.inputs.len())
            && (1..=65535).contains(&line.stage)
            && line.gates <= 65535
            && line.pos.into_iter().chain(line.vel).all(|v| v.abs() <= 1e6),
        "Invalid guide metadata.",
    )
}

fn encode(key: [u8; 32], generation: u32, lines: &[Line]) -> Result<Vec<u8>> {
    check(lines.len() <= MAX_LINES, "Too many saved approaches.")?;
    let mut bytes = Vec::from(*MAGIC);
    bytes.extend(key);
    bytes.extend(generation.to_le_bytes());
    bytes.push(lines.len() as u8);
    for (i, line) in lines.iter().enumerate() {
        validate(line)?;
        check(i == 0 || !line.finished, "Expected an unfinished approach.")?;
        for n in [line.inputs.len(), line.zero, line.stage, line.gates] {
            bytes.extend((n as u32).to_le_bytes());
        }
        bytes.push(line.finished as u8);
        for v in line.pos.into_iter().chain(line.vel) {
            bytes.extend(v.to_le_bytes());
        }
        for input in &line.inputs {
            check(!input.restarts(), "A guide must be continuous.")?;
            let mut cmd = Cmd::default();
            let mut p = Player::default();
            input.apply(&mut p, &mut cmd);
            for v in [cmd.forward, cmd.side, cmd.up, p.pitch, p.yaw] {
                bytes.extend(v.to_le_bytes());
            }
            bytes.push((cmd.jump | (cmd.duck << 1) | (cmd.walk << 2)) as u8);
        }
    }
    bytes.extend(digest(&bytes));
    Ok(bytes)
}

fn word(r: &mut &[u8]) -> Result<u32> {
    let mut v = [0; 4];
    r.read_exact(&mut v)?;
    Ok(u32::from_le_bytes(v))
}
fn byte(r: &mut &[u8]) -> Result<u8> {
    let mut b = [0];
    r.read_exact(&mut b)?;
    Ok(b[0])
}
fn point(r: &mut &[u8]) -> Result<[f32; 3]> {
    Ok([
        f32::from_bits(word(r)?),
        f32::from_bits(word(r)?),
        f32::from_bits(word(r)?),
    ])
}
fn decode(key: [u8; 32], bytes: &[u8]) -> Result<Archive> {
    check(
        (77..=MAX_BYTES).contains(&bytes.len()),
        "Invalid guide size.",
    )?;
    let (mut r, sum) = bytes.split_at(bytes.len() - 32);
    check(
        r.starts_with(MAGIC) && r[8..40] == key && digest(r) == sum,
        "Wrong or damaged guide.",
    )?;
    r = &r[40..];
    let generation = word(&mut r)?;
    let count = byte(&mut r)? as usize;
    check(count <= MAX_LINES, "Too many saved approaches.")?;
    let mut lines = Vec::with_capacity(count);
    for i in 0..count {
        let n = word(&mut r)? as usize;
        let zero = word(&mut r)? as usize;
        let stage = word(&mut r)? as usize;
        let gates = word(&mut r)? as usize;
        let status = byte(&mut r)?;
        let pos = point(&mut r)?;
        let vel = point(&mut r)?;
        check(
            status <= u8::from(i == 0) && (1..=LAST).contains(&n) && n * 21 <= r.len(),
            "Bad guide lengths or flags.",
        )?;
        let mut inputs = Vec::with_capacity(n);
        for _ in 0..n {
            let [forward, side, up] = point(&mut r)?;
            let pitch = f32::from_bits(word(&mut r)?);
            let yaw = f32::from_bits(word(&mut r)?);
            let buttons = byte(&mut r)?;
            check(buttons < 8, "Invalid guide buttons.")?;
            inputs.push(Input::capture(
                [pitch, yaw],
                &Cmd {
                    forward,
                    side,
                    up,
                    jump: (buttons & 1).into(),
                    duck: ((buttons >> 1) & 1).into(),
                    walk: (buttons >> 2).into(),
                    ..Default::default()
                },
            )?);
        }
        let line = Line {
            inputs,
            zero,
            finished: status == 1,
            stage,
            gates,
            pos,
            vel,
        };
        validate(&line)?;
        lines.push(line);
    }
    check(r.is_empty(), "Trailing guide commands.")?;
    Ok(Archive { generation, lines })
}

fn read(mut reader: impl Read, key: [u8; 32]) -> Result<Archive> {
    let mut bytes = vec![];
    reader
        .by_ref()
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    decode(key, &bytes)
}

// Only a desktop supervisor enables this extension. Standalone worker callers
// keep their original no-memory behaviour, stdout packets and EOF contract.
pub(crate) fn worker(run: impl FnOnce(&mut Session) -> Result<()>) -> Result<()> {
    let mode = match std::env::var(PROTOCOL).as_deref() {
        Ok("find") => Mode::Fresh,
        Ok("load") => Mode::Watch,
        Ok("resume") => Mode::Resume,
        Ok("follow") => Mode::Fresh,
        _ => return run(&mut Session::default()),
    };
    let mut input = std::io::stdin().lock();
    let follow = std::env::var(PROTOCOL).as_deref() == Ok("follow");
    let scout = if follow {
        Batch::read_from(&mut input)?
            .ok_or("No scouted path.")?
            .lead
    } else {
        vec![]
    };
    let from = read(input, [0; 32])?;
    check(
        (mode == Mode::Fresh && !follow) == from.lines.is_empty(),
        "Wrong guide request.",
    )?;
    let mut memory = Session {
        mode,
        generation: from.generation,
        saved: from.lines,
        scout,
        ..Default::default()
    };
    run(&mut memory)?;
    let mut out = std::io::stdout().lock();
    out.write_all(&[memory.stop as u8])?;
    out.write_all(&memory.resumed.to_le_bytes())?;
    out.write_all(&encode([0; 32], memory.generation, &memory.output)?)?;
    out.flush()?;
    Ok(())
}

impl Archive {
    pub fn send(&self, mut w: impl Write) -> Result<()> {
        w.write_all(&encode([0; 32], self.generation, &self.lines)?)?;
        Ok(())
    }
    pub fn receive(mut r: impl Read, frame: &Batch) -> Result<(Self, Stop, u32)> {
        let mut header = [0; 5];
        r.read_exact(&mut header)?;
        use Stop::*;
        let stop = [
            Unknown, Finish, Exhausted, Stalled, Horizon, Steps, Timeout, Replay, Practice,
        ]
        .get(header[0] as usize)
        .copied()
        .ok_or("Invalid guide outcome.")?;
        let resumed = u32::from_le_bytes(header[1..].try_into()?);
        let result = read(r, [0; 32])?;
        if let Some(line) = result.lines.first() {
            let last = frame.lead.last().ok_or("Empty guide.")?;
            check(
                frame.final_line()
                    && line.zero == frame.zero
                    && line.inputs.len() == frame.lead.len()
                    && line.finished == (frame.phase == Phase::Verified)
                    && line.pos == last.pos
                    && line.vel == last.vel,
                "Guide did not match the final replay.",
            )?;
        } else {
            check(frame.phase == Phase::Partial, "Missing verified commands.")?;
        }
        Ok((result, stop, resumed))
    }
}

#[cfg(test)]
mod tests;

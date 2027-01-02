// SPDX-License-Identifier: GPL-2.0-or-later
//! Local timer input, separate from native course recordings. The build names
//! the files to replay against; neither a map nor a player state is in the tape.
use super::{Cmd, Player};
use crate::pack::{Bytes, Result, check, digest, hash};
use wosnext::commands::{Input, LONGEST_TICKS};

#[cfg(test)]
mod tests;

const FORMAT: &str = "WOSLOC01";
/// The rules a recording was made by: those of every map, those of maps whose
/// speed pads once pushed the wrong way, those of maps with triggers that ask
/// for a player's name, and those of other maps with terrain (build.rs).
const RULES: [&str; 4] = [
    env!("COURSE_ID"),
    env!("PADS_ID"),
    env!("NAMES_ID"),
    env!("TERRAIN_ID"),
];
const HEADER: usize = 192;
const FRAME: usize = 24;
const CHECKSUM: usize = 32;

#[derive(Clone, Debug)]
pub(crate) struct Build {
    pub map: String,
    pub bsp: [u8; 32],
    pub zone: [u8; 32],
    /// `Surf::rules`
    pub level: usize,
}

fn check_map(map: &str) -> Result<()> {
    check(
        (1..=64).contains(&map.len())
            && map
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-')),
        "invalid local map name",
    )
}

impl Build {
    pub fn rules(&self) -> &'static str {
        RULES[self.level]
    }
    fn prefix(&self) -> Vec<u8> {
        [FORMAT, self.rules()].concat().into_bytes()
    }
    fn fields(&self) -> Result<[u8; 128]> {
        check_map(&self.map)?;
        let mut fields = [0; 128];
        fields[..self.map.len()].copy_from_slice(self.map.as_bytes());
        fields[64..96].copy_from_slice(&self.bsp);
        fields[96..].copy_from_slice(&self.zone);
        Ok(fields)
    }

    /// Only the revision and the exact map build, independent of the run.
    /// An invalid map name has no catalogue token.
    pub fn token(&self) -> String {
        let Ok(fields) = self.fields() else {
            return String::new();
        };
        hash(&[&self.prefix()[..], &fields].concat())
    }
}

pub(crate) struct Tape {
    pub build: Build,
    pub origin: (usize, usize),
    pub route: (usize, usize),
    pub elapsed: u32,
    pub parts: u32,
    pub inputs: Vec<Input>,
}

fn code(route: (usize, usize)) -> Result<u16> {
    match route {
        (0, n @ 0..=512) => Ok(n as u16),
        (n @ 1..=512, 0) => Ok(0x8000 + n as u16),
        _ => Err("invalid local route".into()),
    }
}

fn route(code: usize) -> Result<(usize, usize)> {
    match code {
        0..=512 => Ok((0, code)),
        0x8001..=0x8200 => Ok((code - 0x8000, 0)),
        _ => Err("invalid local route".into()),
    }
}

fn validate(count: usize, cap: usize, elapsed: u32, parts: u32) -> Result<()> {
    check(
        (2..=cap).contains(&count) && cap <= LONGEST_TICKS,
        "invalid command count",
    )?;
    check((1..count).contains(&(elapsed as usize)), "invalid clock")?;
    check((1..=999_999_999).contains(&parts), "invalid part count")
}

pub(crate) fn encode(
    build: &Build,
    origin: (usize, usize),
    route: (usize, usize),
    elapsed: u32,
    parts: u32,
    inputs: &[Input],
) -> Result<Vec<u8>> {
    let count = inputs.len();
    validate(count, LONGEST_TICKS, elapsed, parts)?;
    check(!inputs[0].restarts(), "restart on first tick")?;
    let mut bytes = Vec::with_capacity(HEADER + count * FRAME + CHECKSUM);
    bytes.extend_from_slice(&build.prefix());
    bytes.extend_from_slice(&(count as u32).to_le_bytes());
    bytes.extend_from_slice(&elapsed.to_le_bytes());
    bytes.extend_from_slice(&code(origin)?.to_le_bytes());
    bytes.extend_from_slice(&code(route)?.to_le_bytes());
    bytes.extend_from_slice(&build.fields()?);
    bytes.extend_from_slice(&parts.to_le_bytes());
    bytes.resize(HEADER, 0);
    let (mut player, mut cmd) = (Player::default(), Cmd::default());
    for input in inputs {
        input.apply(&mut player, &mut cmd);
        for value in [cmd.forward, cmd.side, cmd.up, player.pitch, player.yaw] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let buttons = cmd.jump | cmd.duck << 1 | cmd.walk << 2 | i32::from(input.restarts()) << 3;
        bytes.extend_from_slice(&buttons.to_le_bytes());
    }
    bytes.extend_from_slice(&digest(&bytes));
    Ok(bytes)
}

fn command(frame: &[u8; FRAME], tick: usize) -> Result<Input> {
    let buttons = frame.u(20)?;
    check(buttons < 16, "unknown command bits")?;
    let cmd = Cmd {
        forward: frame.f(0)?,
        side: frame.f(4)?,
        up: frame.f(8)?,
        jump: (buttons & 1) as i32,
        duck: (buttons >> 1 & 1) as i32,
        walk: (buttons >> 2 & 1) as i32,
        ..Default::default()
    };
    let input = Input::capture([frame.f(12)?, frame.f(16)?], &cmd)?;
    if buttons & 8 != 0 {
        check(tick != 0, "restart on first tick")?;
        Ok(input.after_restart())
    } else {
        Ok(input)
    }
}

pub(crate) fn decode(bytes: &[u8], cap: usize) -> Result<Tape> {
    check(bytes.len() >= HEADER + CHECKSUM, "short local tape")?;
    let rules = bytes.strip_prefix(FORMAT.as_bytes());
    let rules = rules.and_then(|b| RULES.iter().position(|id| b.starts_with(id.as_bytes())));
    let rules = rules.ok_or("wrong local tape format or revision")?;
    let count = bytes.u(24)?;
    let elapsed = bytes.u(28)? as u32;
    let parts = bytes.u(164)? as u32;
    validate(count, cap, elapsed, parts)?;
    let (body, checksum) = bytes.split_at(bytes.len() - CHECKSUM);
    check(body.len() == HEADER + count * FRAME, "wrong command count")?;
    check(body[168..HEADER] == [0; 24], "reserved header bits")?;
    let origin = route(body.h(32)?)?;
    let route = route(body.h(34)?)?;
    let map = std::str::from_utf8(&body[36..100])?.trim_end_matches('\0');
    check_map(map)?;
    check(digest(body) == checksum, "damaged local tape")?;
    let build = Build {
        map: map.to_owned(),
        bsp: body[100..132].try_into()?,
        zone: body[132..164].try_into()?,
        level: rules,
    };
    let mut inputs = Vec::with_capacity(count);
    for (tick, frame) in body[HEADER..].as_chunks::<FRAME>().0.iter().enumerate() {
        inputs.push(command(frame, tick).map_err(|e| format!("tick {tick}: {e}"))?);
    }
    Ok(Tape {
        build,
        origin,
        route,
        elapsed,
        parts,
        inputs,
    })
}

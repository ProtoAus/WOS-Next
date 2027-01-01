// SPDX-License-Identifier: GPL-2.0-or-later
//! Bounded, local-only visual records. The map and course version are part of
//! the header. A truncated or incompatible board is never overwritten.
use super::{Entry, LIMIT, List};
use std::{
    fs::{self, File},
    io::{Cursor, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
use wosnext::{Result, check, commands::Map, digest, labfeed::Batch};
const MAX: u64 = 16 << 20;
fn header(map: &Map) -> Vec<u8> {
    format!(
        "Surf Finder TAS 1\n{}\n{}\n{}\n",
        env!("COURSE_ID"),
        map.name,
        map.hash
    )
    .into_bytes()
}
fn encode(map: &Map, list: &List) -> Result<Vec<u8>> {
    let mut buf = header(map);
    for entry in &list.0 {
        buf.extend_from_slice(&(entry.leg.1 as u32).to_le_bytes());
        buf.extend_from_slice(&entry.at.to_le_bytes());
        entry.frame.write_to(&mut buf)?;
    }
    check(buf.len() + 32 <= MAX as usize, "TAS board too large")?;
    buf.extend_from_slice(&digest(&buf));
    Ok(buf)
}
fn decode(map: &Map, bytes: &[u8]) -> Result<List> {
    let (raw, checksum) = bytes.split_at(bytes.len().saturating_sub(32));
    check(checksum == digest(raw), "Damaged TAS board")?;
    let data = raw
        .strip_prefix(&header(map)[..])
        .ok_or("Wrong map or rules for TAS board")?;
    let mut cursor = Cursor::new(data);
    let mut list = List::default();
    while cursor.position() < data.len() as u64 {
        check(
            list.0.len() < (map.stages as usize + 1) * LIMIT,
            "Too many TAS entries",
        )?;
        let mut leg = [0; 4];
        let mut at = [0; 8];
        cursor.read_exact(&mut leg)?;
        cursor.read_exact(&mut at)?;
        let frame = Batch::read_from(&mut cursor)?.ok_or("Missing TAS replay")?;
        list.insert(Entry::new(
            map,
            (0, u32::from_le_bytes(leg) as usize),
            u64::from_le_bytes(at),
            frame,
        )?)?;
    }
    Ok(list)
}
pub(super) fn load(map: &Map, path: &Path) -> Result<List> {
    let f = match File::options().read(true).custom_flags(0o4000).open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(List::default()),
        other => other?,
    };
    check(f.metadata()?.is_file(), "TAS board must be a file")?;
    let mut bytes = Vec::new();
    f.take(MAX + 1).read_to_end(&mut bytes)?;
    check(bytes.len() <= MAX as usize, "TAS board too large")?;
    decode(map, &bytes)
}
pub(super) fn publish(map: &Map, path: &Path, line: Entry) -> Result<(List, usize)> {
    fs::create_dir_all(path.parent().ok_or("missing directory")?)?;
    let lock = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(path.with_extension("lock"))?;
    lock.try_lock()
        .map_err(|_| "TAS board in use; try again.")?;
    let mut list = load(map, path)?;
    let rank = list.insert(line)?;
    let bytes = encode(map, &list)?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| -> Result<()> {
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result?;
    Ok((list, rank))
}

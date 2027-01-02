// SPDX-License-Identifier: GPL-2.0-or-later
//! One bounded request/response at a time between the directory and its
//! Courtyard workers. No paths, names or commands cross this boundary.
use std::io::{self, Read, Write};
pub const READY: &[u8] = b"courtyard-worker-v1";
pub fn read(r: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut len = [0; 2];
    r.read_exact(&mut len)?;
    let mut bytes = vec![0; u16::from_le_bytes(len) as usize];
    r.read_exact(&mut bytes)?;
    Ok(bytes)
}
pub fn write(w: &mut impl Write, b: &[u8]) -> io::Result<()> {
    let n = u16::try_from(b.len()).map_err(|_| io::Error::other("oversized arena frame"))?;
    w.write_all(&n.to_le_bytes())?;
    w.write_all(b)?;
    w.flush()
}

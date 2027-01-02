// SPDX-License-Identifier: GPL-2.0-or-later
//! Second *player*-initiated directory stream. An old relay grants only one,
//! and an old client never opens this one.
use super::{RecvStream, Result, SendStream};
use crate::arena::{BUILD, Mode};

pub const VERSION: &[u8; 4] = b"WSA3";
#[cfg(feature = "relay")]
pub const INPUT: usize = 64;
pub const UPDATE: usize = 32768;
pub const PENDING: usize = 16;

pub fn bit(mode: Mode) -> u8 {
    1 << mode as u8
}

pub async fn negotiate(tx: &mut SendStream, rx: &mut RecvStream) -> Result<()> {
    tx.write_all(VERSION).await?;
    tx.write_all(&BUILD).await?;
    let mut version = [0; VERSION.len()];
    let mut build = [0; BUILD.len()];
    rx.read_exact(&mut version).await?;
    rx.read_exact(&mut build).await?;
    if &version != VERSION || build != BUILD {
        return Err("unknown arena stream".into());
    }
    Ok(())
}

/// The relay has already read the version to tell its streams apart.
#[cfg(feature = "relay")]
pub async fn answer(tx: &mut SendStream, rx: &mut RecvStream) -> Result<()> {
    tx.write_all(VERSION).await?;
    tx.write_all(&BUILD).await?;
    let mut build = [0; BUILD.len()];
    rx.read_exact(&mut build).await?;
    if build != BUILD {
        return Err("unknown arena stream".into());
    }
    Ok(())
}

// Epoch is the rider's own directory generation in both directions. Zero
// denotes a capability update only. Bound lengths before allocating.
pub async fn read(rx: &mut RecvStream, limit: usize) -> Result<(u32, Vec<u8>)> {
    let mut header = [0; 6];
    rx.read_exact(&mut header).await?;
    let epoch = u32::from_le_bytes(header[..4].try_into()?);
    let n = usize::from(u16::from_le_bytes(header[4..].try_into()?));
    if !(1..=limit).contains(&n) {
        return Err("invalid arena frame".into());
    }
    let mut body = vec![0; n];
    rx.read_exact(&mut body).await?;
    Ok((epoch, body))
}

pub async fn write(tx: &mut SendStream, epoch: u32, body: &[u8]) -> Result<()> {
    let n = u16::try_from(body.len())?;
    let mut header = [0; 6];
    header[..4].copy_from_slice(&epoch.to_le_bytes());
    header[4..].copy_from_slice(&n.to_le_bytes());
    tx.write_all(&header).await?;
    tx.write_all(body).await?;
    Ok(())
}

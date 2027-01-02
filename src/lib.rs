// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared movement and timer. No rendering, desktop paths, user settings or network.
#[cfg(any(feature = "checker", feature = "desktop"))]
pub mod checker;
pub mod commands;
pub mod course;
#[cfg(any(feature = "checker", feature = "desktop"))]
pub mod labfeed;
#[cfg(any(feature = "checker", feature = "desktop"))]
pub mod labmemory;
#[cfg(any(feature = "desktop", feature = "local-checker"))]
pub mod labrank;
#[cfg(any(feature = "checker", feature = "desktop"))]
pub mod labroute;
#[cfg(any(feature = "checker", feature = "desktop"))]
pub mod labsteer;
mod sha256;
pub mod simulation;

/// Only the separate offline desktop is linked to the trial solver.
pub const SURF_TRIAL: bool = cfg!(surf_trial);

#[cfg(feature = "menu-web")]
pub use sha256::read_exact as digest_reader;
pub use sha256::sha256 as digest;
use std::{fs::File, io::Read, path::Path};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub type V = [f32; 3];

pub fn check(b: bool, why: &str) -> Result<()> {
    if b {
        Ok(())
    } else {
        Err(why.to_owned().into())
    }
}

pub fn hash(bytes: &[u8]) -> String {
    digest_hex(digest(bytes))
}

pub fn digest_hex(sum: [u8; 32]) -> String {
    sum.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn bounded(path: impl AsRef<Path>, limit: usize) -> Result<Vec<u8>> {
    let mut v = vec![];
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut v)?;
    check(v.len() <= limit, "oversize file")?;
    Ok(v)
}

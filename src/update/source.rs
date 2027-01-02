// SPDX-License-Identifier: GPL-2.0-or-later
//! The public release page. Nothing about the player or the game is sent.
use super::{
    Result,
    release::{LIMIT, Offer},
};
use crate::maps::install::{Hop, Progress, fetch};
use std::{
    fs::File,
    io::{Read, Seek},
    path::Path,
};

const NOTE: &str = "https://raw.githubusercontent.com/ProtoAus/WOS-Next/updates/latest";
const FILES: &str = "https://github.com/ProtoAus/WOS-Next/releases/download";
/// Where GitHub may send the download on. The checksum decides in the end.
const HOSTS: [&str; 2] = [
    "https://release-assets.githubusercontent.com/",
    "https://objects.githubusercontent.com/",
];
/// A folder and a key instead, compiled into test builds only. The scripts
/// refuse to pack a game that has one.
pub const TEST: Option<(&str, &str)> = match (
    option_env!("WOS_UPDATE_TEST_FOLDER"),
    option_env!("WOS_UPDATE_TEST_KEY"),
) {
    (Some(folder), Some(key)) => Some((folder, key)),
    _ => None,
};

fn load(url: &str, test: &str, limit: usize, progress: &Progress) -> Result<Vec<u8>> {
    let disk = |e: std::io::Error| format!("Cannot store the update: {e}");
    if let Some((folder, _)) = TEST {
        return wosnext::bounded(Path::new(folder).join(test), limit)
            .map_err(|e| format!("Cannot read the test update: {e}"));
    }
    let path = super::install::part()?;
    let mut out = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .map_err(disk)?;
    let result = transfer(url, &mut out, limit, progress).and_then(|()| {
        let mut bytes = vec![];
        out.rewind().map_err(disk)?;
        out.read_to_end(&mut bytes).map_err(disk)?;
        Ok(bytes)
    });
    drop(out);
    let _ = std::fs::remove_file(path);
    result
}
fn transfer(url: &str, out: &mut File, limit: usize, progress: &Progress) -> Result<()> {
    match fetch(url, out, limit, progress)? {
        Hop::Body => Ok(()),
        Hop::Redirect(next) if HOSTS.iter().any(|h| next.starts_with(h)) => {
            out.rewind()
                .and_then(|()| out.set_len(0))
                .map_err(|e| format!("Cannot store the update: {e}"))?;
            match fetch(&next, out, limit, progress)? {
                Hop::Body => Ok(()),
                _ => Err("The download moved".into()),
            }
        }
        Hop::Redirect(_) => Err("The download moved somewhere unknown".into()),
        Hop::Missing => Err("Not published yet".into()),
    }
}

pub fn latest(progress: &Progress) -> Result<Offer> {
    let bytes = load(NOTE, "latest", 4096, progress)?;
    Offer::read(std::str::from_utf8(&bytes).map_err(|_| "The update note is not text")?)
}
pub fn package(offer: &Offer, progress: &Progress) -> Result<Vec<u8>> {
    progress.restart();
    let file = offer.release.file();
    let url = format!("{FILES}/{}/{file}", offer.release.tag);
    let bytes = load(&url, &file, offer.size.min(LIMIT), progress)?;
    if bytes.len() != offer.size || wosnext::hash(&bytes) != offer.sha256 {
        return Err("The download is damaged".into());
    }
    Ok(bytes)
}

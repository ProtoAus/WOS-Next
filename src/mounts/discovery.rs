// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    Index, Source, archive_path, key,
    steam::{GAMES, Libraries},
    wanted,
};
use crate::pack::{Files, Result, check};
use std::{collections::BTreeSet, fmt::Write, path::Path};

#[derive(Default)]
pub(super) struct Status {
    installed: bool,
    packs: usize,
    loose: usize,
    errors: usize,
}

impl Index {
    // The pinned importer only needs two archives, never loose files or the
    // whole Steam index. Its final content digest is still checked by pack.rs.
    pub(super) fn discover(needed: Option<&BTreeSet<String>>) -> Self {
        let libs = Libraries::get();
        let mut index = Self::default();
        let count = if needed.is_some() { 2 } else { GAMES.len() };
        let mut games = Vec::new();
        let mut packs = Vec::new();
        for (id, game) in GAMES.iter().take(count).enumerate() {
            let roots = libs.games(game);
            index.status.push(Status {
                installed: !roots.is_empty(),
                ..Status::default()
            });
            games.push(roots);
            for &name in game.packs {
                packs.push((id, name));
            }
        }
        // Stable priority: Momentum HL2, CS:S, then the other Source packs.
        packs.sort_by_key(|(_, p)| match *p {
            "mount/hl2" => 0,
            "cstrike/cstrike_pak" => 1,
            _ => 2,
        });
        for (id, pack) in packs {
            if needed.is_some() && !matches!(pack, "mount/hl2" | "cstrike/cstrike_pak") {
                continue;
            }
            for dir in &games[id] {
                let root = dir.join(pack);
                if root.parent().is_none_or(Path::is_symlink) {
                    continue;
                }
                let Ok(path) = archive_path(&root, 0x7fff) else {
                    continue;
                };
                if !path.exists() {
                    continue;
                }
                match index.vpk(root, id, needed) {
                    Ok(()) => {
                        index.status[id].packs += 1;
                        break;
                    }
                    Err(_) => {
                        index.status[id].errors += 1;
                        eprintln!(
                            "Steam: {} / {pack}: unreadable or incomplete archive",
                            GAMES[id].title
                        );
                    }
                }
            }
        }
        if needed.is_none() {
            for (id, dirs) in games.iter().enumerate() {
                for suffix in GAMES[id].loose {
                    let Some(root) = dirs
                        .iter()
                        .map(|p| p.join(suffix))
                        .find(|p| p.is_dir() && !p.is_symlink())
                    else {
                        continue;
                    };
                    for folder in ["materials", "models"] {
                        let before = index.entries.len();
                        if index
                            .loose(&root, Path::new(folder), &mut 100_000, 0, id)
                            .is_err()
                        {
                            index.status[id].errors += 1;
                        }
                        index.status[id].loose += index.entries.len() - before;
                    }
                }
            }
        }
        index
    }
}

pub fn import_pinned(needed: &BTreeSet<String>, files: &mut Files) -> Result<()> {
    if needed.is_empty() {
        return Ok(());
    }
    let index = Index::discover(Some(needed));
    for name in needed {
        let data = index.read(name, 32 << 20).map_err(|_| format!(
            "missing or unreadable {name}; check Momentum Mod and Counter-Strike: Source with --mounts"
        ))?;
        files.insert(name.clone(), data);
    }
    Ok(())
}

/// This report is safe in a console log: no local directories or Steam IDs.
pub fn report(asset: &str) -> Result<String> {
    let name = key(asset.trim());
    check(
        name.is_empty()
            || (name.len() <= 512
                && wanted(&name)
                && !name.split('/').any(|part| matches!(part, "" | "." | ".."))
                && !name.chars().any(char::is_control)
                && !name.contains(':')),
        "usage: mounts [materials/...vmt | materials/...vtf | models/...mdl]",
    )?;
    let libs = Libraries::get();
    let index = Index::steam();
    let mut out = format!(
        "Steam: {} libraries, {} indexed assets",
        libs.len(),
        index.entries.len()
    );
    if libs.invalid > 0 {
        write!(out, " ({} invalid library lists)", libs.invalid)?;
    }
    for (game, s) in GAMES.iter().zip(&index.status) {
        let state = if s.errors > 0 {
            "Incomplete"
        } else if s.packs > 0 || s.loose > 0 {
            "Mounted"
        } else if s.installed {
            "No Source 1 content"
        } else {
            "Not installed"
        };
        write!(out, "\n{}: {state}", game.title)?;
        if s.packs > 0 || s.loose > 0 {
            write!(out, " ({} VPKs, {} loose assets)", s.packs, s.loose)?;
        }
    }
    if !name.is_empty() {
        let origin = match index.entries.get(&name) {
            Some(Source::Vpk { pack, .. }) => {
                format!("{} (VPK)", GAMES[index.roots[*pack].1].title)
            }
            Some(Source::Loose(_, id)) => format!("{} (loose)", GAMES[*id].title),
            None => "not found".to_owned(),
        };
        write!(
            out,
            "\nSteam lookup: {name} -> {origin}; embedded map files take priority"
        )?;
    }
    Ok(out)
}

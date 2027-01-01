// SPDX-License-Identifier: GPL-2.0-or-later
//! A distributed binary owns the directory it actually lives in, not the
//! desktop launcher's working directory. Only Cargo builds use checkout paths.
use crate::pack::{Result, check};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

static PORTABLE: OnceLock<bool> = OnceLock::new();

pub fn init(args: &mut [String]) -> Result<()> {
    let exe = env::current_exe()?;
    let dir = exe.parent().ok_or("could not locate the game directory")?;
    // The original developer workspace has an adjacent test corpus and
    // scripts that deliberately supply a temporary working directory. A
    // fresh build, or a package anywhere else, needs neither of these.
    let dev = dir
        .parent()
        .filter(|p| p.ends_with("target"))
        .and_then(Path::parent)
        .is_some_and(|p| {
            p.join("Cargo.toml").is_file()
                && p.join("src/main.rs").is_file()
                && (p.join("maps").is_dir() || p.join("../WOS-Client/ftesurf/maps").is_dir())
        });
    let portable = !dev || dir.join("fonts").is_dir() || dir.join("maps").is_dir();
    if portable {
        // CLI files are relative to the caller, but game data belongs to the exe.
        for i in 1..args.len() {
            if matches!(
                args[i - 1].as_str(),
                "--trace" | "--replay" | "--check-run" | "--views" | "--drops"
            ) || (cfg!(feature = "rooms")
                && matches!(
                    args[i - 1].as_str(),
                    "--room"
                        | "--lan-room"
                        | "--check-lan-room"
                        | "--check-lan-lobby"
                        | "--check-online"
                        | "--set-online"
                        | "--online"
                        | "--lobby"
                        | "--lan-lobby"
                )
                && !args[i].is_empty()
                && !args[i].starts_with('-'))
                || ((args[i - 1] == "--capture-main"
                    || args[i - 1] == "--shadow-dir"
                    || args[i - 1] == "--live-session-dir"
                    || (i >= 2 && args[i - 2] == "--capture-stage"))
                    && !args[i].starts_with('-')
                    && !args[i].is_empty())
                || (args[i - 1] == "--import"
                    && (args[i].contains('/')
                        || (args[i].to_ascii_lowercase().ends_with(".bsp")
                            && Path::new(&args[i]).is_file())))
            {
                args[i] = env::current_dir()?
                    .join(&args[i])
                    .into_os_string()
                    .into_string()
                    .map_err(|_| "input path is not UTF-8")?;
            }
        }
        env::set_current_dir(dir)?;
    }
    PORTABLE
        .set(portable)
        .map_err(|_| "game paths already configured")?;
    Ok(())
}

pub fn portable() -> bool {
    PORTABLE.get().copied().unwrap_or(false)
}

pub fn root() -> &'static str {
    if portable() || Path::new("maps").is_dir() {
        "."
    } else {
        "../WOS-Client/ftesurf"
    }
}

pub fn maps() -> PathBuf {
    Path::new(root()).join("maps")
}

/// A developer checkout may read the adjacent legacy installation. Never
/// write downloads there or create a maps/ that would hide that installation.
pub fn install_maps() -> PathBuf {
    if root() == "." {
        "maps".into()
    } else {
        "cache/maps".into()
    }
}

pub fn course_maps(id: &str) -> PathBuf {
    let base = maps();
    if root() != "."
        && !base.join(format!("zones/local/{id}.json")).exists()
        && (crate::maps::compat::course(id) || !base.join(format!("zones/dl/{id}.json")).exists())
    {
        install_maps()
    } else {
        base
    }
}

pub fn screenshots() -> &'static str {
    if portable() { "screenshots" } else { "shots" }
}

pub fn prepare() -> Result<()> {
    if portable() {
        for folder in [
            "maps",
            "fonts",
            "cfg",
            "saves",
            "runs",
            "cache",
            "screenshots",
            "logs",
        ] {
            fs::create_dir_all(folder)
                .map_err(|e| format!("cannot create {folder}/ next to wosnext: {e}"))?;
            check(
                fs::symlink_metadata(folder)?.is_dir(),
                &format!("expected a local {folder}/ directory, not a symlink"),
            )?;
        }
    }
    Ok(())
}

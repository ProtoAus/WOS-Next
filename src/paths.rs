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
                    && (is_path(&args[i])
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
                directory(&fs::symlink_metadata(folder)?),
                &format!("expected a local {folder}/ directory, not a symlink"),
            )?;
        }
    }
    Ok(())
}

#[cfg(windows)]
mod windows;
#[cfg(unix)]
pub use fs::rename as publish;
#[cfg(windows)]
pub use windows::{directory, links, lock_file, no_follow, publish, recording_temp, version};

#[cfg(unix)]
pub fn lock_file(dir: &Path) -> std::io::Result<fs::File> {
    fs::File::open(dir)
}

#[cfg(unix)]
pub fn directory(meta: &fs::Metadata) -> bool {
    meta.is_dir()
}

// Include change time in case the filesystem reused a deleted file's ID.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Version {
    pub id: (u64, u64),
    changed: (i64, i64),
}

#[cfg(unix)]
fn from_meta(m: fs::Metadata) -> Version {
    use std::os::unix::fs::MetadataExt;
    Version {
        id: (m.dev(), m.ino()),
        changed: (m.ctime(), m.ctime_nsec()),
    }
}

#[cfg(unix)]
pub fn version(file: &fs::File) -> std::io::Result<Version> {
    Ok(from_meta(file.metadata()?))
}

pub fn path_version(path: &Path) -> std::io::Result<Version> {
    #[cfg(unix)]
    {
        Ok(from_meta(path.symlink_metadata()?))
    }
    #[cfg(windows)]
    {
        let mut options = fs::File::options();
        no_follow(&mut options);
        version(&options.read(true).open(path)?)
    }
}

pub fn is_path(text: &str) -> bool {
    text.contains('/') || (cfg!(windows) && text.contains(['\\', ':']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_identity_tracks_hard_links_and_same_size_replacements() {
        let dir = env::temp_dir().join(format!("wos-file-id-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let old = dir.join("save");
        let alias = dir.join("alias");
        let new = dir.join("new");
        fs::write(&old, b"one").unwrap();
        fs::hard_link(&old, &alias).unwrap();
        let original = version(&fs::File::open(&old).unwrap()).unwrap();
        assert_eq!(path_version(&alias).unwrap(), original);
        #[cfg(windows)]
        assert!(recording_temp(&alias).is_err());
        fs::write(&new, b"two").unwrap();
        publish(&new, &old).unwrap();
        assert_ne!(original.id, path_version(&old).unwrap().id);
        assert_eq!(fs::read(&alias).unwrap(), b"one");
        assert_eq!(fs::read(&old).unwrap(), b"two");
        fs::remove_dir_all(dir).unwrap();
    }
}

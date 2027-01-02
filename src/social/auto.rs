// SPDX-License-Identifier: GPL-2.0-or-later
//! Select a trusted profile before parsing a normal game launch. Never read a
//! network destination out of a map, config script, or a server packet.
use crate::pack::{Result, check};
use std::{env, fs, io::Write, path::Path};

const SAVED: &str = "cfg/online.path";

// Whitelist interactive switches rather than silently networking a new tool.
fn interactive(args: &[String]) -> bool {
    let mut map = false;
    let mut it = args.iter().enumerate();
    while let Some((i, arg)) = it.next() {
        match arg.as_str() {
            "--menu-web" | "--gamepad" | "--sound" | "--no-sound" | "--history" | "--no-log"
            | "--no-hud" | "--updated" => (),
            "--map" if !map => {
                if it.next().is_none_or(|(_, m)| {
                    m.is_empty() || m.starts_with('-') || crate::paths::is_path(m)
                }) {
                    return false;
                }
                map = true;
            }
            name if i == 0
                && !name.is_empty()
                && !name.starts_with('-')
                && !crate::paths::is_path(name) =>
            {
                map = true
            }
            _ => return false,
        }
    }
    true
}

fn profile() -> Result<Option<String>> {
    if let Some(path) = env::var_os("WOS_ONLINE").filter(|p| !p.is_empty()) {
        return Ok(Some(
            path.into_string().map_err(|_| "WOS_ONLINE is not UTF-8")?,
        ));
    }
    let path = Path::new(SAVED);
    if path.try_exists()? {
        check(
            path.symlink_metadata()?.is_file(),
            "Invalid saved online preference",
        )?;
        let data = wosnext::bounded(path, 4096)?;
        let path = String::from_utf8(data)?;
        check(
            valid(&path),
            "Invalid saved profile path. Use --forget-online.",
        )?;
        return Ok(Some(path));
    }
    // A distribution may bundle the non-secret guest profile only. Never
    // accidentally consume a private ticket distributed with a game build.
    if Path::new("online/guest").is_file() && !Path::new("online/ticket").try_exists()? {
        return Ok(Some("online".into()));
    }
    Ok(None)
}

fn valid(path: &str) -> bool {
    path.len() <= 4096 && Path::new(path).is_absolute() && !path.chars().any(char::is_control)
}

pub fn remember(dir: &str) -> Result<()> {
    let path = fs::canonicalize(dir)?;
    let text = path
        .to_str()
        .filter(|p| valid(p))
        .ok_or("Invalid profile path")?;
    fs::create_dir_all("cfg")?;
    let temp = format!("{SAVED}.{}.tmp", std::process::id());
    check(
        crate::paths::directory(&fs::symlink_metadata("cfg")?),
        "Invalid config directory",
    )?;
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.write(true).create_new(true).open(&temp)?;
    let result = out
        .write_all(text.as_bytes())
        .and_then(|_| out.sync_all())
        .and_then(|_| {
            drop(out);
            fs::rename(&temp, SAVED)
        });
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    Ok(result?)
}

/// Return whether an explicit, successful join should be remembered on exit.
pub fn configure(args: &mut Vec<String>) -> Result<bool> {
    configure_with(args, profile)
}

fn configure_with(
    args: &mut Vec<String>,
    resolve: impl FnOnce() -> Result<Option<String>>,
) -> Result<bool> {
    let has = |s: &str| args.iter().any(|a| a == s);
    if has("--forget-online") {
        check(args.len() == 1, "use --forget-online by itself")?;
    } else if has("--online") {
        return Ok(!has("--factory"));
    } else if interactive(args) || (args.len() == 1 && has("--check-online")) {
        if let Some(path) = resolve()? {
            check(
                !path.starts_with('-'),
                "use an absolute directory for WOS_ONLINE",
            )?;
            if args.first().is_none_or(|a| a != "--check-online") {
                args.push("--online".into());
            }
            args.push(path);
        } else if has("--check-online") {
            return Err(
                "No default server. Use --set-online PROFILE or install online/guest.".into(),
            );
        }
    }
    Ok(false)
}

pub fn forget() -> Result<()> {
    match fs::remove_file(SAVED) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    println!("Forgot saved server. Use --offline to ignore packaged or environment defaults.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launch_reuses_the_profile_but_never_overrides_explicit_choices() {
        for args in ["", "surf_blue", "--map surf_red", "--menu-web"] {
            let mut args: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
            let n = args.len();
            assert!(!configure_with(&mut args, || Ok(Some("/saved folder".into()))).unwrap());
            assert_eq!(&args[n..], ["--online", "/saved folder"]);
            let (_, scope) = super::super::invitation(&args, false).unwrap().unwrap();
            assert_eq!(scope, surf_rooms::Scope::Internet);
        }
        for args in [
            "--offline",
            "--online other",
            "--set-online other",
            "--lobby other",
            "--factory",
            "--check-online other",
            "--replay test",
        ] {
            let mut args: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
            let original = args.clone();
            configure_with(&mut args, || panic!("must not access a saved profile")).unwrap();
            assert_eq!(args, original);
        }
        let mut args = vec![];
        configure_with(&mut args, || Ok(None)).unwrap();
        assert!(args.is_empty());
    }

    #[test]
    fn implicit_join_is_for_play_only() {
        let launch = |args: &str| {
            interactive(
                &args
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            )
        };
        for args in [
            "",
            "surf_a",
            "--map surf_z --gamepad",
            "--menu-web",
            "bhop_a --sound",
            "surf_a --no-sound --menu-web",
        ] {
            assert!(launch(args), "{args}");
        }
        for args in [
            "--offline",
            "--factory",
            "--lan-lobby Blue",
            "--lobby profile",
            "--online path",
            "--map",
            "--help",
            "--map --shot",
            "--map surf_w --preview",
            "--photo-queue",
            "--classic-menu",
            "surf_z --exec quit",
            "surf_z --no-sound --exec quit",
            "--no-sound --offline",
            "--no-sound --shot",
            "--check-online path",
            "--map name --frames 1",
            "surf_a --practice",
            "--new-tool",
            "--replay test",
            "--room path",
        ] {
            assert!(!launch(args), "{args}");
        }
        #[cfg(windows)]
        for args in [r"--map maps\surf_a.bsp", r"C:\maps\surf_a.bsp", "C:surf_a"] {
            assert!(!launch(args), "{args}");
        }
        assert!(!valid("../borrowed"));
        assert!(!valid("/a\n--exec"));
        #[cfg(unix)]
        assert!(valid("/trusted server/public"));
        #[cfg(windows)]
        assert!(valid(r"C:\trusted server\public"));
    }
}

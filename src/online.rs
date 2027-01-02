// SPDX-License-Identifier: GPL-2.0-or-later
//! Only ordinary interactive play should start public requests unprompted.
//! In particular a tool which takes a map name is not a direct play launch.
pub fn public_menu(args: &[String]) -> bool {
    cfg!(feature = "menu-web") && enabled(args)
}

fn enabled(args: &[String]) -> bool {
    let has = |flag| args.iter().any(|a| a == flag);
    if has("--offline") || has("--classic-menu") {
        return false;
    }
    if has("--menu-web") {
        return true;
    }
    let mut rest = args.iter().map(String::as_str);
    let mut map = false;
    while let Some(arg) = rest.next() {
        match arg {
            "--gamepad" | "--sound" | "--no-sound" | "--history" | "--no-log" | "--no-hud"
            | "--cold-gpu" | "--practice" | "--updated" => (),
            "--load-threads"
            | "--light-cache-mib"
            | "--vtf-cache-mib"
            | "--texture-cache-mib"
            | "--log-kib"
            | "--online"
            | "--map" => {
                if rest.next().is_none_or(|v| v.starts_with('-')) {
                    return false;
                }
            }
            name if !map && !name.starts_with('-') => map = true,
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    fn play(s: &str) -> bool {
        super::enabled(&s.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
    }

    #[test]
    fn public_by_default_only_for_normal_play() {
        for launch in [
            "",
            "--gamepad",
            "surf_example",
            "--map bhop_example --no-sound",
            "--online profile",
            "--map surf_example --updated",
            "surf_example --online profile",
            "--lobby local --menu-web",
        ] {
            assert!(play(launch), "{launch}");
        }
        for launch in [
            "--offline",
            "--offline --menu-web",
            "surf_example --offline",
            "--classic-menu",
            "--lobby local",
            "--lan-lobby local",
            "--room local",
            "--factory",
            "--frames 4",
            "--map example --exec quit",
            "--practice --capture-main rec",
            "--views poses",
            "--replay demo",
            "--photo-queue",
            "--future-tool",
        ] {
            assert!(!play(launch), "{launch}");
        }
    }
}

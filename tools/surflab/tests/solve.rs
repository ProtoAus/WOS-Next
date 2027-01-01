// SPDX-License-Identifier: GPL-2.0-or-later
use std::{env, process::Command};

fn lab() -> Command {
    Command::new(env!("CARGO_BIN_EXE_surflab"))
}

#[test]
fn reject_wrong_map_stage_width_and_trailing_tape_before_map_io() {
    for args in [
        vec!["bogus", "1"],
        vec!["surf_garden", "11"],
        vec!["surf_garden", "0"],
        vec!["surf_garden", "1", "0"],
        vec!["surf_garden", "1", "97"],
        vec!["surf_garden", "1", "example.wosc"],
        vec!["surf_garden", "1", "2", "example.wosc"],
    ] {
        let out = lab()
            .args(["solve", "missing-maps"])
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(out.stdout.is_empty());
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            error.starts_with("surflab: ") && !error.contains("No such file"),
            "{error}"
        );
    }
}

#[test]
#[ignore = "requires SURFLAB_GARDEN_MAPS with pinned Garden BSP and zones, no recording"]
fn garden_from_rest() {
    let maps = env::var_os("SURFLAB_GARDEN_MAPS").unwrap();
    let run = |width: &str| {
        let out = lab()
            .arg("solve")
            .arg(&maps)
            .args(["surf_garden", "1", width])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let line = run("24");
    assert_eq!(line, run("24"));
    assert!(line.contains("VERIFIED FINISH:"), "{line}");
    assert!(!line.contains("exit_forks=0 "));
    assert!(line.contains("chain 2"));
    assert!(line.contains("Ramp contacts:"));
    let narrow = run("1");
    assert!(narrow.contains("PARTIAL:"));
    assert!(!narrow.contains("VERIFIED FINISH:"));
}

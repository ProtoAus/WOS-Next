// SPDX-License-Identifier: GPL-2.0-or-later
//! Run the native verifier in its own process, as in replay.rs.
use std::{env, process::Command};

fn finder() -> Command {
    Command::new(env!("CARGO_BIN_EXE_surf-find"))
}

#[test]
fn invalid_requests_never_print_a_ranking() {
    for args in [
        vec![],
        vec!["maps"],
        vec!["--stage", "0", "maps", "a"],
        vec!["--stage", "255", "maps", "a"],
        vec!["maps", "Cargo.toml"],
        vec!["x"; 34],
    ] {
        let out = finder().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).starts_with("surf-find: "));
    }
}

#[test]
#[ignore = "needs SURFLAB_MAPS, SURFLAB_MAIN and SURFLAB_STAGE for one staged map"]
fn real_main_and_stage_are_ranked_separately() {
    let maps = env::var_os("SURFLAB_MAPS").unwrap();
    let main = env::var_os("SURFLAB_MAIN").unwrap();
    let stage = env::var_os("SURFLAB_STAGE").unwrap();
    let n = surflab::recording::load(stage.as_ref())
        .unwrap()
        .route
        .start();
    let mut cmd = finder();
    cmd.arg("--stage")
        .arg(n.to_string())
        .args([&maps, &stage, &main, &main]);
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, cmd.output().unwrap().stdout);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("No faster stretch than #2"));
    assert!(text.contains("In main: #2,"));
    assert!(text.contains("From rest: #1,"));
    // Even when the final file alone is corrupt, there must be no partial result.
    let late = cmd.arg("Cargo.toml").output().unwrap();
    assert_eq!(late.status.code(), Some(1));
    assert!(late.stdout.is_empty());
    assert!(String::from_utf8_lossy(&late.stderr).contains("recording #4"));
}

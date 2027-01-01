// SPDX-License-Identifier: GPL-2.0-or-later
//! CLI tests deliberately run in separate processes (one native movement world per process).
use std::{env, process::Command};

#[test]
fn malformed_input_never_starts_a_search() {
    let out = Command::new(env!("CARGO_BIN_EXE_surflab"))
        .args(["replan", "missing-maps", "Cargo.toml"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("surflab:"));
}

fn report(mode: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_surflab"))
        .arg(mode)
        .arg(env::var_os("SURFLAB_MAPS").expect("set SURFLAB_MAPS to the maps directory"))
        .arg(env::var_os("SURFLAB_STAGE").expect("set SURFLAB_STAGE to a matching stage tape"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn row<'a>(text: &'a str, name: &str) -> &'a str {
    text.lines()
        .find(|line| line.starts_with(name))
        .expect("missing comparison row")
}

fn count(line: &str, key: &str) -> usize {
    line.split_whitespace()
        .find_map(|s| s.strip_prefix(key))
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
#[ignore = "needs local maps and a clean stage with a pair of observed contacts"]
fn two_decisions_share_the_same_first_approach() {
    let reference = report("horizon");
    let test = report("replan");
    assert_eq!(test, report("replan"));
    assert_eq!(row(&reference, "Horizon "), row(&test, "Horizon "));
    let baseline = row(&test, "Horizon ");
    assert!(count(baseline, "trials=") > 0);
    assert!(count(row(&test, "eligible="), "replan_steps=") > 0);
    for policy in ["SecondShuffle ", "Replan "] {
        for field in ["trials=", "hits=", "next_trials="] {
            assert_eq!(count(baseline, field), count(row(&test, policy), field));
        }
    }
    assert!(test.contains("verified result:"));
}

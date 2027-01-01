// SPDX-License-Identifier: GPL-2.0-or-later
//! Optional regression with pinned local fixtures. Exercise the same CLI and
//! binary event stream as the viewer, in a separate physics process per run.
use std::{env, process::Command};
use wosnext::labfeed::{Batch, Phase};

fn garden(mode: &str, stage: &str, width: Option<&str>) -> Vec<u8> {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_surflab"));
    cli.arg(mode)
        .arg(env::var_os("SURFLAB_GARDEN_MAPS").unwrap())
        .args(["surf_garden", stage]);
    if let Some(w) = width {
        cli.arg(w);
    }
    let out = cli.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}
fn field(s: &str, key: &str) -> usize {
    s.split_once(key)
        .unwrap_or_else(|| panic!("missing {key}: {s}"))
        .1
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn verify_preview(stage: &str, run: &str) {
    let ticks = field(run, "VERIFIED FINISH: ");
    let wire = garden("show", stage, None);
    let mut input = wire.as_slice();
    let mut count = 0;
    let mut terminal = false;
    while let Some(batch) = Batch::read_from(&mut input).unwrap() {
        assert!(!terminal, "unexpected event after terminal");
        count += 1;
        assert!(count <= 195);
        if batch.final_line() {
            assert_eq!(batch.phase, Phase::Verified);
            assert!(batch.paths.is_empty() && batch.pruned.is_empty());
            assert_eq!(batch.steps as usize, field(run, "search_steps="));
            assert_eq!(batch.lead.len() - batch.zero - 1, ticks);
            terminal = true;
        }
    }
    assert!(terminal);
}

#[test]
#[ignore = "requires SURFLAB_GARDEN_MAPS: verified improvement, preview and recovery"]
fn refine_only_shorter_and_resume_real_branches() {
    let fixed = String::from_utf8(garden("solve", "3", Some("24"))).unwrap();
    assert!(!fixed.contains("refinement_trials="));
    let first = field(&fixed, "VERIFIED FINISH: ");
    let run = String::from_utf8(garden("solve", "3", None)).unwrap();
    assert_eq!(run.as_bytes(), garden("solve", "3", None));
    let ticks = field(&run, "VERIFIED FINISH: ");
    assert!(ticks < first);
    assert_eq!(first - ticks, field(&run, "ticks_saved="));
    assert_eq!(field(&run, "recovery_steps="), 0);
    assert!((1..=42_000).contains(&field(&run, "refinement_steps=")));
    verify_preview("3", &run);
    // A recovered finish must not suppress the potentially faster width-56
    // fallback, which was needed to finish stage two in the old solver.
    let fallback = String::from_utf8(garden("solve", "2", Some("56"))).unwrap();
    let resumed = String::from_utf8(garden("solve", "2", None)).unwrap();
    assert!(field(&resumed, "recovered_forks=") > 0);
    assert!(field(&resumed, "recovered_ticks=") > field(&fallback, "VERIFIED FINISH: "));
    assert!((1..=110_000).contains(&field(&resumed, "recovery_steps=")));
    assert!((1..=42_000).contains(&field(&resumed, "refinement_steps=")));
    assert!(resumed.contains("Searching width 56..."));
    verify_preview("2", &resumed);
    assert!(field(&resumed, "VERIFIED FINISH: ") <= field(&fallback, "VERIFIED FINISH: "));
    let recovery = String::from_utf8(garden("solve", "4", None)).unwrap();
    assert!((1..=6).contains(&field(&recovery, "recovered_forks=")));
    assert!((1..=48).contains(&field(&recovery, "recovery_rounds=")));
    assert!((1..=110_000).contains(&field(&recovery, "recovery_steps=")));
    assert!(field(&recovery, "peak_width=") > 24);
    assert!(field(&recovery, "peak_corridors=") > 1);
    assert_ne!(
        recovery.contains("VERIFIED FINISH:"),
        recovery.contains("PARTIAL:")
    );
}

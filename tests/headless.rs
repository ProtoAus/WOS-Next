// SPDX-License-Identifier: GPL-2.0-or-later
//! Exercise the real command-line boundary. No map, rendering or user data.
#![cfg(feature = "checker")]
use std::{fs, process::Command};
use wosnext::{
    commands::{Input, MAPS, MAX_BYTES, Route, Tape},
    simulation::Cmd,
};

#[cfg(feature = "desktop")]
#[test]
fn desktop_does_not_skip_capture_validation_in_diagnostic_modes() {
    let root = std::env::temp_dir().join(format!("wos-capture-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for (args, reason) in [
        ("--maps --capture-stage 4 out.wosc", "expected Anubis stage"),
        (
            "--capture-stage 2 out.wosc --capture-main x.wosc",
            "only one capture route",
        ),
        (
            "--capture-stage 2 out.wosc --materials",
            "cannot combine capture",
        ),
        (
            "--frames 2 --capture-main logs/frame-ms.txt",
            "must end in .wosc",
        ),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_wosnext"))
            .current_dir(&root)
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert!(!out.status.success(), "{args}");
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(message.contains(reason), "{args}: {message}");
    }
    fs::remove_dir(root).unwrap();
}

#[test]
fn job_protocol_distinguishes_rejections_from_missing_maps() {
    let exe = env!("CARGO_BIN_EXE_wos-check");
    let info = Command::new(exe).arg("--job-info").output().unwrap();
    assert!(info.status.success());
    assert_eq!(
        String::from_utf8(info.stdout).unwrap(),
        format!(
            "WOS1 {} surf_anubis,surf_boreas,surf_demise,surf_tensor2,surf_null,surf_garden {MAX_BYTES}\n",
            env!("COURSE_ID")
        )
    );
    let dir = std::env::temp_dir().join(format!("wos-job-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let run = |bytes: &[u8]| {
        let path = dir.join("test.wosc");
        fs::write(&path, bytes).unwrap();
        Command::new(exe)
            .current_dir(&dir)
            .args(["--job", "no-maps"])
            .arg(&path)
            .output()
            .unwrap()
    };
    let bad = run(b"bad tape");
    assert_eq!(bad.status.code(), Some(2));
    assert_eq!(bad.stdout, b"WOS1 rejected format length\n");
    let bytes = Tape {
        map: &MAPS[0],
        route: Route::MAIN,
        from: None,
        inputs: vec![Input::capture([0.; 2], &Cmd::default()).unwrap(); 3],
        elapsed_ticks: 1,
    }
    .encode()
    .unwrap();
    let mut changed = bytes.clone();
    changed[36] ^= 1;
    assert_eq!(run(&changed).stdout, b"WOS1 rejected format damaged\n");
    changed[8] ^= 1;
    assert_eq!(run(&changed).stdout, b"WOS1 rejected format version\n");
    let unavailable = run(&bytes);
    assert_eq!(unavailable.status.code(), Some(1));
    assert!(unavailable.stdout.is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rejects_bad_input_before_map_access() {
    let root = std::env::temp_dir().join(format!("wos-check-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("test.wosc");
    let run = |reason: &str| {
        for mode in [None, Some("--bench"), Some("--trace")] {
            let out = Command::new(env!("CARGO_BIN_EXE_wos-check"))
                .current_dir(&root)
                .args(mode)
                .arg("no-maps")
                .arg(&path)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(1));
            assert!(out.stdout.is_empty());
            let msg = String::from_utf8(out.stderr).unwrap();
            assert!(msg.contains(reason), "{mode:?}: {msg}");
        }
    };
    let mut bytes = Tape {
        map: &MAPS[0],
        route: Route::stage(2).unwrap(),
        from: None,
        inputs: vec![Input::capture([0.; 2], &Cmd::default()).unwrap(); 3],
        elapsed_ticks: 1,
    }
    .encode()
    .unwrap();
    fs::write(&path, &bytes).unwrap();
    run("surf_anubis.json"); // Structurally valid: tries the pinned course.
    bytes[36] ^= 1;
    fs::write(&path, &bytes).unwrap();
    run("damaged recording");
    fs::write(&path, b"not a run").unwrap();
    run("invalid recording length");
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_BYTES as u64 + 1)
        .unwrap();
    run("oversize file");
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    fs::remove_file(path).unwrap();
    fs::remove_dir(root).unwrap();
}

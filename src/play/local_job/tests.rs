// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use wosnext::commands::Input;

#[test]
fn no_client_path_or_native_alias() {
    let root = Path::new("missing");
    for map in [
        "",
        "../map",
        "foo/bar",
        "A",
        " foo",
        "foo.bsp",
        "surf_garden",
    ] {
        let Err(e) = open(root, map) else { panic!() };
        assert!(matches!(
            e.to_string().as_str(),
            "invalid map" | "native course needs native checker"
        ));
    }
}

// A trusted, private BSP with a synthetic one-lane course near its spawn.
// The output is only for the disposable inbox test; never use a player folder.
#[test]
#[ignore = "set WOS_REPLAY_FIXTURE to a private scratch folder with test map + simple local timer"]
fn replay_clock_not_claim() {
    let dir = std::env::var_os("WOS_REPLAY_FIXTURE").unwrap();
    let root = Path::new(&dir);
    let (build, mut g) = open(root, "fixture").unwrap();
    let mut cmd = g.cmd;
    cmd.forward = 450.;
    let mut inputs = vec![];
    for _ in 0..200 {
        let tick = Input::capture([g.player.pitch, g.player.yaw], &cmd).unwrap();
        inputs.push(tick);
        g.step(cmd);
        if g.course.as_ref().unwrap().finished() {
            break;
        }
    }
    let end = g.course.as_ref().unwrap().attempt();
    assert!(end.over(), "{} {:?}", g.course_label, g.player.pos);
    let ticks = (end.clock().unwrap() / f64::from(cmd.dt)) as u32;
    assert!(
        ticks > 1 && (ticks as usize) < inputs.len(),
        "{ticks}/{}: {}",
        inputs.len(),
        g.course_label
    );
    let bytes = local_tape::encode(&build, (0, 0), (0, 0), ticks, 1, &inputs).unwrap();
    let mut tape = local_tape::decode(&bytes, 200).unwrap();
    let rerun = |tape: &Tape| replay(&mut open(root, "fixture").unwrap().1, tape);
    assert!(rerun(&tape).is_ok());
    tape.elapsed -= 1;
    assert!(rerun(&tape).is_err());
    tape.elapsed += 1;
    tape.inputs.push(inputs[0]);
    assert!(rerun(&tape).is_err());
    tape.inputs.pop();
    tape.inputs.pop();
    assert!(rerun(&tape).is_err());
    // Also use the actual desktop recording path and an exact in-memory
    // save branch. The launcher for this test supplies an empty output folder.
    let dir = Path::new("runs/local/fixture");
    assert!(!dir.exists());
    let mut c = crate::console::Console::new("fixture", false);
    c.run("run_record 1; run_send 1; +forward");
    g.open_runs("fixture", true, &mut c);
    g.open_saves("fixture", false, &mut c);
    g.enable_submissions("fixture", build.bsp, Some(build.zone));
    for segmented in [false, true] {
        g.place(0, 1, false).unwrap();
        for _ in 0..30 {
            g.tick(&mut c);
        }
        if segmented {
            g.save_command("savepos", "", false).unwrap();
            g.tick(&mut c);
            g.save_command("loadpos", "", false).unwrap();
        }
        for _ in 0..200 {
            g.tick(&mut c);
            if g.course.as_ref().unwrap().finished() {
                break;
            }
        }
        assert!(g.course.as_ref().unwrap().finished());
    }
    assert!(g.last_times(&mut c));
    let mut parts = vec![];
    for entry in dir.read_dir().unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|s| s == "wosl") {
            let data = std::fs::read(path).unwrap();
            let tape = local_tape::decode(&data, 300).unwrap();
            rerun(&tape).unwrap();
            parts.push(tape.parts);
        }
    }
    parts.sort_unstable();
    assert_eq!(parts, [1, 2]);
}

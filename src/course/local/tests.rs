// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Course, MAX_BYTES, decode};
use crate::course::{Zone, display_tests::step};
use std::fs;

// Synthetic v1 documents. Deliberately use different key order and optional
// metadata than the pinned decoder accepts.
fn region(x: i32, destination: &str) -> String {
    let (l, r) = (x - 20, x + 20);
    format!(
        r#"{{"height":80,"bottom":-1e1,{destination}"points":[[{l},-20],[{r},-20],[{r},20],[{l},20]]}}"#
    )
}

fn segment(x: i32, destination: &str) -> String {
    let first = region(x, destination);
    let other = region(x - 100, destination);
    let a = region(x + 100, "");
    let b = region(x + 200, "");
    format!(
        r#"{{"checkpointsOrdered":true,"checkpointsRequired":true,
        "checkpoints":[{{"regions":[{first},{other}]}},{{"filtername":"test", "regions":[{a},{b}]}}],
        "name":"\ud83c\udf0a", "cancel":[]}}"#
    )
}

const NAMED: &str = r#""teleDestTargetname":"zone\u00201.b-2", "safeHeight":-1,"#;
const POSE: &str = r#""teleDestYaw":-90.5,"teleDestPos":[400,0,0],"#;

fn document(segments: &str) -> String {
    let end = region(800, "");
    format!(
        r#"{{"tracks":{{"main":{{"zones":{{"end":{{"regions":[{end}]}},"segments":[{segments}]}}}}}},
        "formatVersion":1,"globalRegions":{{"meta":[null,true,false]}},"maxVelocity":0}}"#
    )
}

#[test]
fn linear_alternates_arm_and_collect_one_ordered_gate() {
    let text = document(&segment(0, NAMED));
    let mut c = decode(&text).unwrap();
    assert_eq!(c.max_velocity(), 3500.);
    assert_eq!(c.restart_target(0, 1), Some("zone 1.b-2"));
    assert_eq!(c.restart_position(0, 1), None);
    assert_eq!(c.start_outline(0, 1).unwrap().1, [-10., 70.]);
    assert!(c.start_contains(0, 1, [-100., 0., 0.]));
    assert!(!c.start_contains(0, 0, [0.; 3]));
    let mut count = 0;
    c.outlines(|kind, _, _, _| {
        count += usize::from(matches!(kind, Zone::Start | Zone::Checkpoint))
    });
    assert_eq!(count, 4);
    step(&mut c, -100., -200.);
    assert!(c.attempt().running());
    step(&mut c, 700., 800.);
    assert!(!c.finished());
    step(&mut c, 160., 240.);
    assert_eq!(c.display(1.).gates, 1);
    step(&mut c, 700., 800.);
    assert!(c.finished());
    for flag in ["checkpointsRequired", "checkpointsOrdered"] {
        let optional = text.replace(&format!("\"{flag}\":true"), &format!("\"{flag}\":false"));
        assert_eq!(decode(&optional).unwrap().display(1.).gates_total, 0);
    }
}

#[test]
fn stage_poses_and_sparse_bonuses_keep_their_leg_numbers() {
    let text = document(&format!("{},{}", segment(0, NAMED), segment(400, POSE)));
    let bonus = format!(
        r#""bonuses":[{{"defragModifiers":8}},{{"zones":{{"segments":[{}],"end":{{"regions":[{}]}}}}}}],"main""#,
        segment(45000, NAMED),
        region(46000, "")
    );
    let mut c = decode(&text.replace("\"main\"", &bonus)).unwrap();
    assert_eq!(c.legs(), [(0, 0), (0, 1), (0, 2), (2, 0)]);
    assert!(!c.arm(1, 1));
    assert_eq!(c.restart_target(1, 1), None);
    assert_eq!(c.restart_target(0, 2), Some(""));
    assert_eq!(c.restart_position(0, 2), Some(([400., 0., 0.], -90.5)));
    let target = (String::from("zone 1.b-2"), [0.; 3], [0.; 3]);
    assert!(c.validate_targets(&[]).is_err());
    assert!(c.validate_targets(std::slice::from_ref(&target)).is_ok());
    assert!(c.validate_targets(&[target.clone(), target]).is_err());
    step(&mut c, 0., 100.);
    step(&mut c, 100., 300.);
    assert_eq!(c.restart_leg(), (0, 2));
    step(&mut c, 400., 800.);
    assert!(c.finished());
    c.reset();
    step(&mut c, 45000., 45100.);
    assert_eq!(c.restart_leg(), (2, 1));
}

#[test]
fn malformed_or_excessive_documents_fail_closed() {
    let text = document(&segment(400, POSE));
    for (from, to) in [
        ("\"formatVersion\":1", "\"formatVersion\":2"),
        (
            "\"formatVersion\":1",
            r#""formatVersion":1,"format\u0056ersion":1"#,
        ),
        ("[400,0,0]", "[400,0]"),
        ("[400,0,0]", "[1e99,0,0]"),
        ("[400,0,0]", "[400,0,0,]"),
        ("-1e1", "-01"),
        ("-1e1", "1e9999"),
        ("-1e1", "NaN"),
        ("-1e1", "65537"),
        ("\"height\":80", "\"height\":0"),
        ("\"maxVelocity\":0", "\"maxVelocity\":-20"),
        (r#"\ud83c\udf0a"#, r#"\ud83c"#),
        (POSE, ""),
    ] {
        assert!(text.contains(from));
        assert!(decode(&text.replace(from, to)).is_err(), "{to}");
    }
    assert!(decode(&(text.clone() + " trailing")).is_err());
    let deep = format!("{}0{}", "[".repeat(30), "]".repeat(30));
    assert!(decode(&text.replace("null", &deep)).is_err());
    let wide = "0,".repeat(33000) + "0";
    assert!(decode(&text.replace("null", &wide)).is_err());
    let flat = text.replace(
        "[[380,-20],[420,-20],[420,20],[380,20]]",
        "[[0,0],[1,1],[2,2]]",
    );
    assert!(decode(&flat).is_err());
}

#[test]
fn local_precedes_downloads_and_neither_relaxes_a_pin() {
    let maps = std::env::temp_dir().join(format!("wos-local-zones-{}", std::process::id()));
    fs::create_dir(&maps).unwrap();
    let local = maps.join("zones/local/surf_null.json");
    let dl = maps.join("zones/dl/surf_null.json");
    fs::create_dir_all(dl.parent().unwrap()).unwrap();
    let text = document(&segment(0, NAMED));
    fs::write(&dl, &text).unwrap();
    let load = || Course::load_local(&maps, "surf_null");
    assert_eq!(load().unwrap().max_velocity(), 3500.);
    assert!(Course::load(&maps, "surf_null").is_err());
    fs::create_dir_all(local.parent().unwrap()).unwrap();
    fs::write(
        &local,
        text.replace("\"maxVelocity\":0", "\"maxVelocity\":5000"),
    )
    .unwrap();
    assert_eq!(load().unwrap().max_velocity(), 5000.);
    assert!(Course::load(&maps, "surf_null").is_err());
    assert!(Course::load_local(&maps, "../dl/surf_null").is_err());
    fs::write(&local, "{}").unwrap();
    assert!(load().is_err());
    fs::write(&local, text + &" ".repeat(MAX_BYTES)).unwrap();
    assert!(load().is_err());
    fs::remove_dir_all(maps).unwrap();
}

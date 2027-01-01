// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

#[test]
fn map_ids_are_stems_not_host_paths() {
    assert!(valid("df_abc-1"));
    for id in [
        "",
        "../file",
        "A\\B",
        "x;b",
        "foo.bsp",
        "a b",
        &"x".repeat(129),
    ] {
        assert!(!valid(id), "{id:?}");
    }
}

#[test]
fn wide_face_keeps_edge_index_and_displacement_sentinel() {
    let mut wide = vec![0; 72];
    for (at, value) in [
        (8, 120_000_i32),
        (12, 7),
        (16, 40000),
        (20, -1),
        (32, 456),
        (60, 23),
    ] {
        wide[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    let mut malformed = wide.clone();
    malformed[16..20].copy_from_slice(&70000_i32.to_le_bytes());
    assert!(normalize_faces(malformed, true).is_err());
    assert!(normalize_faces(vec![0; 71], true).is_err());
    let face = normalize_faces(wide, true).unwrap();
    assert_eq!(face.len(), 56);
    assert_eq!(face.u(4).unwrap(), 120_000);
    assert_eq!(face.h(8).unwrap(), 7);
    assert_eq!(face.h(10).unwrap(), 40000);
    assert_eq!(face.h(12).unwrap(), 65535);
    assert_eq!(face.u(20).unwrap(), 456);
    assert_eq!(face.u(48).unwrap(), 23);
}

#[test]
fn reviewed_digest_must_belong_to_the_selected_course() {
    let pin = wosnext::commands::BSP_HASH;
    let bytes = std::array::from_fn(|i| u8::from_str_radix(&pin[2 * i..2 * i + 2], 16).unwrap());
    assert!(super::compat::verified("surf_anubis", bytes));
    assert!(!super::compat::verified("surf_boreas", bytes));
    assert!(!super::compat::verified("not_a_course", bytes));
    assert!(!super::compat::verified(
        "surf_anubis",
        wosnext::digest(b"other")
    ));
    assert_eq!(
        wosnext::digest_hex(wosnext::digest(b"test")),
        wosnext::hash(b"test")
    );
}

#[test]
fn cameras_use_eye_positions_and_ignore_nonfinite_origins() {
    let text = br#"{
"classname" "worldspawn"
}
{
"classname" "info_teleport_destination"
"origin" "NaN 2 3"
}
{
"classname" "point_viewcontrol"
"origin" "16 32 96"
"angles" "350 10 0"
"targetname" "start; quit"
}
{
"classname" "info_player_start"
"origin" "6 7 8"
}
"#;
    let files = Files::from([("0".into(), text.to_vec())]);
    let points = viewpoints(&files).unwrap();
    assert_eq!(points.len(), 2);
    assert_eq!(
        points[0],
        ("start; quit".into(), [16., 32., 32.], [-10., 10., 0.])
    );
    assert_eq!(points[1].1, [6., 7., 8.]);
}

#[test]
fn frequent_return_target_bypasses_remote_holding_room() {
    let mut text =
        String::from("{\n\"classname\" \"info_player_start\"\n\"origin\" \"0 0 0\"\n}\n");
    text.push_str("{\n\"classname\" \"info_teleport_destination\"\n\"targetname\" \"tele_start\"\n\"origin\" \"16 32 64\"\n}\n");
    for _ in 0..3 {
        text.push_str("{\n\"classname\" \"trigger_teleport\"\n\"target\" \"Tele_Start\"\n}\n");
    }
    let files = Files::from([("0".into(), text.into_bytes())]);
    assert_eq!(spawn(&files).unwrap().0, [16., 32., 64.]);
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Read-only admission report. A renderer success is not a movement test.
//! No map script, external path, or unreviewed BSP is passed to native code.
use super::catalog;
use crate::pack::{Bytes, Files, Result, bounded, check, entities, field, lump};
use std::{fs, path::Path};
use wosnext::commands::Map;

// Bind each course to the correct bytes even if two trusted BSPs are
// renamed. The mover still verifies its own pins before parsing collision.
fn pin(id: &str) -> Option<&'static str> {
    Map::named(id).map(|m| m.hash)
}
pub fn course(id: &str) -> bool {
    pin(id).is_some()
}
pub(super) fn verified(id: &str, identity: [u8; 32]) -> bool {
    pin(id).is_some_and(|expected| wosnext::digest_hex(identity) == expected)
}

// The current public Null timer adds a bonus and changes the route. Accept
// this particular release for *local* play only. Never silently accept an
// unknown file on a checked course, or change the verifier's zone pin.
pub fn local_revision(dir: &Path, id: &str) -> bool {
    const NULL: &str = "51c7c7a99543c7119a1fcc92adea6e2502538783869e8f74d77a606b46e04310";
    if !id.eq_ignore_ascii_case("surf_null") {
        return false;
    }
    let path = dir.join("zones/local/surf_null.json");
    path.symlink_metadata().is_ok_and(|m| m.is_file())
        && bounded(&path, 16384).is_ok_and(|bytes| wosnext::hash(&bytes) == NULL)
}

fn inspect(id: &str, path: &Path) -> Result<String> {
    check(fs::symlink_metadata(path)?.is_file(), "not a regular map")?;
    let b = bounded(path, 512 << 20)?;
    let source = b.span(0, 4)? == b"VBSP";
    let version = if source { b.u(4)? } else { b.u(0)? };
    if !source && id.eq_ignore_ascii_case("surfcatch_collision") && version == 30 {
        return Ok(format!(
            r#"{{"map":"{id}","version":30,"mode":"free-play","reason":"legacy-clipnodes"}}"#
        ));
    }
    if !source || !matches!(version, 19..=21 | 25) {
        return Ok(format!(
            r#"{{"map":"{id}","version":{version},"mode":"unsupported","reason":"different-format"}}"#
        ));
    }
    let data = lump(&b, b.u(8)?, b.u(12)?)?;
    let mut files = Files::new();
    files.insert(
        "0".into(),
        String::from_utf8_lossy(&data).into_owned().into_bytes(),
    );
    let es = entities(&files)?;
    let mut teleports = 0;
    let mut filtered = 0;
    let mut movers = 0;
    let mut other_triggers = 0;
    let mut outputs = 0;
    let mut scripts = 0;
    for e in &es {
        let cls = field(e, "classname");
        if cls.starts_with("trigger_") && !field(e, "filtername").is_empty() {
            filtered += 1;
        }
        match cls {
            "trigger_teleport" => teleports += 1,
            "trigger_multiple" | "trigger_push" | "trigger_setspeed" => (),
            "func_movelinear" | "func_rotating" | "func_door" | "func_door_rotating"
            | "func_tracktrain" | "func_tanktrain" | "func_train" | "func_plat" => movers += 1,
            name if name.starts_with("trigger_") => other_triggers += 1,
            _ => (),
        }
        for &(key, value) in e {
            if key.starts_with("On") {
                outputs += 1;
                if let Some(input) = value.split([',', '\u{1b}']).nth(1)
                    && (input.eq_ignore_ascii_case("RunScriptCode")
                        || input.eq_ignore_ascii_case("Command"))
                {
                    scripts += 1;
                }
            }
        }
    }
    let canonical = id.to_ascii_lowercase();
    let courses = crate::paths::course_maps(&canonical);
    let zones = courses
        .join(format!("zones/local/{canonical}.json"))
        .is_file()
        || (!course(id) && courses.join(format!("zones/dl/{canonical}.json")).is_file());
    let (mode, reason) = if course(id) {
        if !verified(id, wosnext::digest(&b)) {
            ("incomplete", "unsupported-map-version")
        } else if local_revision(&courses, &canonical) {
            ("local-timer", "unranked-zones")
        } else if !zones {
            ("practice", "untimed")
        } else if crate::course::Course::load(&courses, &canonical)
            .and_then(|course| course.validate_targets(&super::viewpoints(&files)?))
            .is_err()
        {
            ("incomplete", "invalid-course-or-targets")
        } else {
            ("practice", "reviewed-profile")
        }
    } else if zones && crate::course::Course::load_local(&courses, &canonical).is_ok() {
        ("local-timer", "unranked-zones")
    } else {
        ("free-play", "local-brushes")
    };
    Ok(format!(
        r#"{{"map":"{id}","version":{version},"mode":"{mode}","reason":"{reason}","zones_present":{zones},"teleports":{teleports},"filtered_triggers":{filtered},"other_triggers":{other_triggers},"movers":{movers},"outputs":{outputs},"script_or_command_outputs":{scripts}}}"#
    ))
}

pub fn survey(prefix: &str) -> Result<()> {
    for (id, path) in catalog()? {
        if id.starts_with(prefix) {
            match inspect(&id, &path) {
                Ok(line) => println!("{line}"),
                Err(err) => {
                    eprintln!("{id}: {err}");
                    println!(r#"{{"map":"{id}","mode":"error","reason":"inspection-failed"}}"#);
                }
            }
        }
    }
    Ok(())
}

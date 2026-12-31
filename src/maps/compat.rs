// SPDX-License-Identifier: GPL-2.0-or-later
//! Read-only admission report. A renderer success is not a movement test.
//! No map script, external path, or unreviewed BSP is passed to native code.
use super::catalog;
use crate::pack::{BSP_HASH, Bytes, Files, Result, bounded, check, entities, field, hash, lump};
use std::{fs, path::Path};

// Bind each course to the correct bytes even if two trusted BSPs are
// renamed. The mover still verifies its own pins before parsing collision.
fn pin(id: &str) -> Option<&'static str> {
    Some(match id.to_ascii_lowercase().as_str() {
        "surf_anubis" => BSP_HASH,
        "surf_boreas" => "497fca04cab95e076b1c46f30d044d96e76026027062f16005a23ad0804378a0",
        "surf_demise" => "0c84a649c1afabb720dda6eac123fe9a20795207b01594246187e33a9ed1f883",
        "surf_tensor2" => "18ec6f115ad3a9844984e7bafef7c9dfe3d365b55e1aafdd4f9ba8451dd17a5e",
        "surf_null" => "495cfa063488f1584affba8f052f1891f932667aabb0336080478239bf04e567",
        "surf_garden" => "fcde9ad2404cc42bbf6263cd42074f1fc6e11c06bb32000b305a416ce9c6cc9c",
        _ => return None,
    })
}
pub fn course(id: &str) -> bool {
    pin(id).is_some()
}
pub(super) fn verified(id: &str, data: &[u8]) -> bool {
    pin(id).is_some_and(|expected| hash(data) == expected)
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
    let zones = crate::paths::maps()
        .join(format!("zones/local/{canonical}.json"))
        .is_file();
    let (mode, reason) = if course(id) {
        if !verified(id, &b) {
            ("incomplete", "unsupported-map-version")
        } else if !zones {
            ("practice", "untimed")
        } else if crate::course::Course::load(&crate::paths::maps(), &canonical)
            .and_then(|course| course.validate_targets(&super::viewpoints(&files)?))
            .is_err()
        {
            ("incomplete", "invalid-course-or-targets")
        } else {
            ("practice", "reviewed-profile")
        }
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

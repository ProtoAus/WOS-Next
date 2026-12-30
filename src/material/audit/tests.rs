// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::pack::Files;

fn audited() -> Library {
    let mut library = Library::new();
    library.audit = Some(Box::default());
    library
}

#[test]
fn patch_counts_only_active_parameters_once_per_resolved_name() {
    let files = Files::from([
        ("@hdr".into(), vec![]),
        (
            "materials/base.vmt".into(),
            br#"UnlitGeneric {
                $alpha 1
                hdr { $alpha 0.75 $surfaceprop metal }
                ldr?$additive 1
                $alphatestreference 0.25
            }"#
            .to_vec(),
        ),
        (
            "materials/child.vmt".into(),
            b"Patch { include base replace { $alpha 0.5 $alphatest 0 } }".to_vec(),
        ),
    ]);
    let mut lib = audited();
    let id = lib.get(&files, "child").unwrap();
    assert_eq!(lib.get(&files, "Materials/CHILD.vmt").unwrap(), id);
    assert_eq!(lib.materials[id].tint[3], 0.5);
    assert_eq!(lib.materials[id].cutoff, 0.);
    assert_eq!(lib.lookup.len(), 1);
    let report = lib.audit.unwrap();
    assert_eq!(report.shaders, BTreeMap::from([("unlitgeneric".into(), 1)]));
    assert!(report.approximated.is_empty());
    assert_eq!(
        report.queried,
        BTreeMap::from([("$alpha".into(), 1), ("$alphatest".into(), 1)])
    );
    assert_eq!(report.unqueried["$surfaceprop"], 1);
    assert_eq!(report.unqueried["$alphatestreference"], 1);
    assert!(!report.unqueried.contains_key("$additive"));
}

#[test]
fn failed_scripts_and_missing_textures_never_count_as_resolved_or_approximated() {
    let files = Files::from([
        ("materials/invalid.vmt".into(), b"Patch {}".to_vec()),
        (
            "materials/broken.vmt".into(),
            b"Unknown { $model 1 $basetexture absent $surfaceprop glass }".to_vec(),
        ),
    ]);
    let mut lib = audited();
    for path in ["absent", "invalid", "broken", "Materials/BROKEN.vmt"] {
        assert!(lib.get(&files, path).is_err());
    }
    assert!(lib.lookup.is_empty());
    assert!(lib.materials.is_empty());
    let report = lib.audit.unwrap();
    assert_eq!(
        report.failed,
        BTreeSet::from([
            "materials/absent.vmt".into(),
            "materials/invalid.vmt".into(),
            "materials/broken.vmt".into(),
        ])
    );
    assert!(report.shaders.is_empty());
    assert!(report.approximated.is_empty());
    assert!(report.queried.is_empty());
    assert!(report.unqueried.is_empty());
}

#[test]
fn opt_in_preserves_compiled_materials_and_counts_distinct_fallbacks() {
    let files = Files::from([
        (
            "materials/model.vmt".into(),
            b"Custom { $model 1 $additive 1 $color [1 0.5 0] $phong 1 }".to_vec(),
        ),
        (
            "materials/wall.vmt".into(),
            b"Custom { $model 0 $alphatest 1 $alphatestreference 0.75 }".to_vec(),
        ),
    ]);
    let mut plain = Library::new();
    let mut tracked = audited();
    for path in ["model", "wall", "MODEL"] {
        let id = plain.get(&files, path).unwrap();
        assert_eq!(tracked.get(&files, path).unwrap(), id);
    }
    assert!(plain.audit.is_none());
    assert_eq!(plain.lookup, tracked.lookup);
    assert_eq!(plain.materials.len(), 2);
    assert_eq!(tracked.materials.len(), plain.materials.len());
    assert_eq!(tracked.materials[0].mode, 2);
    assert_eq!(tracked.materials[1].mode, 0);
    for (a, b) in plain.materials.iter().zip(&tracked.materials) {
        macro_rules! same {
            ($left:expr, $right:expr; $($field:ident),+) => {
                $(assert_eq!($left.$field, $right.$field);)+
            };
        }
        same!(a, b;
            diffuse, normal, frames, mode, alpha, point, second, tint, cutoff, scroll, additive
        );
        same!(a.surface, b.surface;
            normal2, blend, probe, mask, detail, sequence, fps, params, reflection, emission,
            detail_params, phong, phase
        );
    }
    let report = tracked.audit.unwrap();
    assert_eq!(report.shaders, BTreeMap::from([("custom".into(), 2)]));
    assert_eq!(report.approximated, report.shaders);
    assert_eq!(report.queried["$model"], 2);
    assert_eq!(report.queried["$additive"], 1);
    assert!(report.failed.is_empty());
}

#[test]
fn json_escapes_dynamic_names_without_splitting_lines() {
    let mut out = String::new();
    counts(
        &mut out,
        "unqueried",
        &BTreeMap::from([("$a\"\\\n\r\t\0\u{1f}雪".into(), 2), ("$z".into(), 1)]),
    );
    assert_eq!(
        out,
        r#","unqueried":{"$a\"\\\u000a\u000d\u0009\u0000\u001f雪":2,"$z":1}"#
    );
}

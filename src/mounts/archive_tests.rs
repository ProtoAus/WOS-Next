// SPDX-License-Identifier: GPL-2.0-or-later
//! Differential oracle: normalize the complete VPK key exactly as before.
use super::{archive_key, key};

fn check(buf: &mut String, folder: &str, file: &str, ext: &str) {
    let expected = key(&format!("{folder}/{file}.{ext}"));
    assert_eq!(
        archive_key(buf, folder, file, ext),
        expected.as_str(),
        "folder={folder:?} file={file:?} ext={ext:?}"
    );
}

#[test]
fn vpk_key_matches_whole_path_normalization_at_component_boundaries() {
    // The single space is the root/extension sentinel in some archives.
    // Include whitespace inside components as well as at either end,
    // odd slash runs (one replace pass), and non-ASCII case distinctions.
    let parts = [
        "",
        " ",
        "\t",
        "\r\n",
        "\u{2003}MiX\u{00a0}",
        "materials",
        "MODELs/",
        "/",
        "//",
        "///",
        "////",
        "\\",
        "/\\",
        "a\\B///C/",
        "//AB",
        "A/B",
        "..",
        ".",
        ".dX90.VtX",
        "VTf ",
        "\u{fffd}",
        "\u{fffd}FOO\u{fffd}",
        "ÄΣİAß",
        "水🦆",
    ];
    let mut buf = String::from("stale/previous/key.vmt");
    for folder in parts {
        for file in parts {
            for ext in parts {
                check(&mut buf, folder, file, ext);
            }
        }
    }
}

#[test]
fn vpk_key_reuse_across_short_long_and_irregular_names() {
    let mut buf = String::with_capacity(128);
    for n in [1, 127, 128, 129, 511, 512, 3, 512, 1] {
        let name = "X".repeat(n);
        let path = "é".repeat(n / 2);
        check(&mut buf, &name, &path, &name);
        check(&mut buf, "", "A", " ");
        check(&mut buf, "models\\", &name, "DX90.VTX");
        check(&mut buf, &path, "//A\u{fffd}", "VMT");
        check(&mut buf, " materials/Wall", "Ceiling", "VTF\t");
        check(&mut buf, "", "", "");
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::{io::Write, os::unix::fs::symlink};

fn fixture() -> Offer {
    Offer::from_row(
        &"dl surf_example surf m 8 2 2026-10-11 0 0 8 - 1 1 1"
            .split_whitespace()
            .collect::<Vec<_>>(),
    )
    .unwrap()
}
fn bytes() -> Vec<u8> {
    let mut data = vec![0; 1400];
    data[..8].copy_from_slice(b"VBSP\x14\0\0\0");
    data
}
fn redirect(data: &[u8]) -> String {
    format!(
        "https://maps.proto.bar/objects/maps/{}.bsp",
        wosnext::hash(data)
    )
}
fn fake(url: &str, file: &mut File, limit: usize, _: &Progress) -> Result<Option<String>> {
    assert_eq!(limit, 2048);
    if url.starts_with(SERVICE) {
        assert_eq!(url, "https://play.proto.bar/maps/surf_example.bsp");
        file.write_all(b"<html>302</html>").unwrap();
        return Ok(Some(redirect(&bytes())));
    }
    assert_eq!(url, redirect(&bytes()));
    file.write_all(&bytes()).unwrap();
    Ok(None)
}
#[test]
fn strict_download_offers_and_redirects() {
    let line = "dl surf_a surf km 2 40 2026-10-11 1 1 0 - 1 1 1 0";
    let parse = |s: &str| Offer::from_row(&s.split_ascii_whitespace().collect::<Vec<_>>());
    assert!(parse(line).is_some());
    for text in [
        "../a",
        "surf_a/../a",
        "-bad",
        "%2f",
        "a;b",
        "a\\b",
        "a.json",
        "a?b",
        "a#b",
        "a&b",
        "ø",
    ] {
        assert!(parse(&line.replace("surf_a", text)).is_none());
    }
    for text in ["0", "-1", "1", "524289", "9999999999999999999999999999999"] {
        assert!(parse(&line.replace("40", text)).is_none());
    }
    for text in ["1 0 1 0", "1 1 0 0", "1 1 1 2", "1 1", "1 1 1 0 0"] {
        assert!(parse(&line.replace("1 1 1 0", text)).is_none());
    }
    let url = redirect(&bytes());
    for changed in [
        url.replace("https:", "http:"),
        url.replace(".bar/", ".bar.bad/"),
        url.replace(".bar/", ".bar@elsewhere/"),
        url.replace("/maps/", "/zones/"),
        format!("{url}.gz"),
        format!("{url}#"),
        format!("{url}?test"),
        url.replace(".bsp", "0.bsp"),
    ] {
        assert!(object_digest(&changed, "maps", "bsp").is_err());
    }
}
#[test]
fn install_only_matching_build_and_reuse_verified_copy() {
    let dir = Stage::create(&std::env::temp_dir()).unwrap();
    let root = &dir.0;
    let path = root.join("surf_example.bsp");
    let sum = wosnext::digest(&bytes());
    let offer = fixture();
    let p = Progress::default();
    assert!(
        offer
            .install(root, root, None, &[[0; 32]], &p, fake)
            .is_err()
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    offer
        .install(root, root, None, &[[0; 32], sum], &p, fake)
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), bytes());
    offer
        .install(root, root, Some(&path), &[sum], &p, |_, _, _, _| {
            panic!("redownloaded")
        })
        .unwrap();
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    fs::write(&path, b"user map").unwrap();
    assert!(offer.install(root, root, None, &[], &p, fake).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"user map");
    fs::remove_file(&path).unwrap();
    symlink("elsewhere", &path).unwrap();
    assert!(offer.install(root, root, None, &[], &p, fake).is_err());
    assert!(path.is_symlink() && !root.join("elsewhere").exists());
}
#[test]
fn fail_closed_on_unpinned_origin_wrong_content_truncation_and_cancellation() {
    let dir = Stage::create(&std::env::temp_dir()).unwrap();
    let root = &dir.0;
    for case in 0..7 {
        let p = Progress::default();
        let result = fixture().install(root, root, None, &[], &p, |url, file, limit, state| {
            if case == 0 {
                file.write_all(&bytes()).unwrap();
                return Ok(None);
            }
            if case == 1 {
                return Err("network error".into());
            }
            if url.starts_with(SERVICE) {
                return fake(url, file, limit, state);
            }
            let mut data = bytes();
            match case {
                2 => data[100] ^= 1,
                3 => data.truncate(1000),
                4 => state.stop.store(true, Relaxed),
                5 => return Ok(Some(redirect(&data))),
                6 => data[..4].copy_from_slice(b"HTML"),
                _ => unreachable!(),
            }
            file.write_all(&data).unwrap();
            Ok(None)
        });
        assert!(result.is_err(), "{case}");
        assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    }
}
#[test]
fn pinned_mismatch_rejected_before_second_request() {
    let dir = Stage::create(&std::env::temp_dir()).unwrap();
    let mut offer = fixture();
    offer.stem = "surf_anubis".into();
    assert!(
        offer
            .install(
                &dir.0,
                &dir.0,
                None,
                &[],
                &Progress::default(),
                |url, _, _, _| {
                    assert!(url.starts_with(SERVICE));
                    Ok(Some(redirect(&bytes())))
                }
            )
            .unwrap_err()
            .contains("differs")
    );
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
}

/// Explicit manual smoke only. A private scratch directory is deleted on exit.
#[test]
#[ignore = "public WOS service: downloads a real timed map and timer"]
fn hosted_anubis_install_and_reuse() {
    let dir = Stage::create(&std::env::temp_dir()).unwrap();
    let root = &dir.0;
    let raw = crate::menu_web::catalogue().unwrap();
    let text = std::str::from_utf8(&raw).unwrap();
    let offer = text
        .lines()
        .find(|l| l.starts_with("dl surf_anubis "))
        .and_then(|l| Offer::from_row(&l.split_ascii_whitespace().collect::<Vec<_>>()))
        .unwrap();
    offer
        .install(root, root, None, &[], &Progress::default(), https::get)
        .unwrap();
    let path = root.join("surf_anubis.bsp");
    let timer = root.join("zones/local/surf_anubis.json");
    let course = Course::load(root, "surf_anubis").unwrap();
    assert!(course.legs().contains(&(0, 0)));
    offer
        .install(
            root,
            root,
            Some(&path),
            &[],
            &Progress::default(),
            |_, _, _, _| panic!("cache miss"),
        )
        .unwrap();
    // Re-create the direct origin fallback from verified test files, never
    // a live service fault. The timer must validate before the BSP is shown.
    let origin = Stage::create(root).unwrap();
    for bad in [true, false] {
        let result = offer.install(
            &origin.0,
            &origin.0,
            None,
            &[],
            &Progress::default(),
            |url, out, _, _| {
                if url.ends_with(".json") && bad {
                    out.write_all(b"{}").unwrap();
                } else {
                    let source = if url.ends_with(".json") {
                        &timer
                    } else {
                        &path
                    };
                    std::io::copy(&mut File::open(source).unwrap(), out).unwrap();
                }
                Ok(None)
            },
        );
        assert_eq!(result.is_ok(), !bad);
        assert_eq!(origin.0.join("surf_anubis.bsp").exists(), !bad);
    }
}

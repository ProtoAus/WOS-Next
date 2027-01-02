// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::{symlink as symlink_dir, symlink as symlink_file};
#[cfg(windows)]
use std::os::windows::fs::{symlink_dir, symlink_file};

fn fixture() -> Offer {
    Offer::from_row(
        &"dl surf_example surf m 8 2 2026-10-11 0 0 8 - 0 1 1"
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
fn fake(url: &str, file: &mut File, limit: usize, _: &Progress) -> Result<Hop> {
    assert_eq!(limit, 2048);
    if url.starts_with(SERVICE) {
        assert_eq!(url, "https://play.proto.bar/maps/surf_example.bsp");
        file.write_all(b"<html>302</html>").unwrap();
        return Ok(Hop::Redirect(redirect(&bytes())));
    }
    assert_eq!(url, redirect(&bytes()));
    file.write_all(&bytes()).unwrap();
    Ok(Hop::Body)
}
#[test]
fn strict_download_offers_and_redirects() {
    let line = "dl surf_a surf km 2 40 2026-10-11 1 1 0 - 1 1 1 0";
    let parse = |s: &str| Offer::from_row(&s.split_ascii_whitespace().collect::<Vec<_>>());
    assert!(parse(line).is_some());
    #[cfg(windows)]
    for device in ["NUL", "con", "aUx", "prn", "com1", "lpt9"] {
        assert!(parse(&line.replace("surf_a", device)).is_none());
    }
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
    symlink_file("elsewhere", &path).unwrap();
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
                return Ok(Hop::Body);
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
                5 => return Ok(Hop::Redirect(redirect(&data))),
                6 => data[..4].copy_from_slice(b"HTML"),
                _ => unreachable!(),
            }
            file.write_all(&data).unwrap();
            Ok(Hop::Body)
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
                    Ok(Hop::Redirect(redirect(&bytes())))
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
                Ok(Hop::Body)
            },
        );
        assert_eq!(result.is_ok(), !bad);
        assert_eq!(origin.0.join("surf_anubis.bsp").exists(), !bad);
    }
}

// A synthetic single-segment v1 document. No game files or network required.
const TIMER: &[u8] = br#"{
    "dataTimestamp":1,"formatVersion":1,"tracks":{"main":{"zones":{
    "segments":[{"limitStartGroundSpeed":false,"checkpointsRequired":false,
    "checkpointsOrdered":false,"checkpoints":[{"regions":[{
    "points":[[0,0],[128,0],[128,128],[0,128]],"bottom":0,"height":128,
    "teleDestTargetname":"start","safeHeight":32}]}]}],"end":{"regions":[{
    "points":[[500,0],[600,0],[600,128],[500,128]],"bottom":0,"height":128}]}},
    "stagesEndAtStageStarts":false,"bhopEnabled":true}},"globalRegions":{}}
"#;
fn timer_redirect(data: &[u8]) -> String {
    format!(
        "https://maps.proto.bar/objects/zones/{}.json",
        wosnext::hash(data)
    )
}
fn zoned() -> Offer {
    Offer::from_row(
        &"dl Jump_CSS bhop - 1 2 2026-10-11 0 0 0 jump 1 1 1 1"
            .split_whitespace()
            .collect::<Vec<_>>(),
    )
    .unwrap()
}
fn hosted(url: &str, file: &mut File, limit: usize, p: &Progress) -> Result<Hop> {
    if url.ends_with(".bsp") {
        if url.starts_with(SERVICE) {
            assert_eq!(url, "https://play.proto.bar/maps/Jump_CSS.bsp");
            assert!(matches!(limit, 1024 | 2048));
            return Ok(Hop::Redirect(redirect(&bytes())));
        }
        assert_eq!(url, redirect(&bytes()));
        assert_eq!(limit, 2048);
        file.write_all(&bytes()).unwrap();
    } else {
        assert_eq!(limit, ZONE_LIMIT);
        assert_eq!(p.percent.load(Relaxed), 101);
        if url.starts_with(SERVICE) {
            assert_eq!(
                url,
                "https://play.proto.bar/ftesurf/maps/zones/local/Jump_CSS.json"
            );
            file.write_all(b"redirect").unwrap();
            return Ok(Hop::Redirect(timer_redirect(TIMER)));
        }
        assert_eq!(url, timer_redirect(TIMER));
        file.write_all(TIMER).unwrap();
    }
    Ok(Hop::Body)
}
#[test]
fn bhop_variant_installs_exact_timer_and_repairs_only_a_matching_bsp() {
    let dir = Stage::create(&std::env::temp_dir()).unwrap();
    let root = &dir.0;
    let bsp = root.join("jump_css.bsp");
    let timer = root.join("zones/local/jump_css.json");
    let p = Progress::default();
    let offer = zoned();
    offer.install(root, root, None, &[], &p, hosted).unwrap();
    assert_eq!(fs::read(&bsp).unwrap(), bytes());
    assert_eq!(fs::read(&timer).unwrap(), TIMER);
    fs::remove_file(&timer).unwrap();
    let ino = paths::path_version(&bsp).unwrap().id;
    let mut changed = bytes();
    changed[100] ^= 1;
    fs::write(&bsp, &changed).unwrap();
    let error = offer
        .install(root, root, Some(&bsp), &[], &p, |url, file, limit, p| {
            assert_eq!(limit, 1024);
            hosted(url, file, limit, p)
        })
        .unwrap_err();
    assert!(error.contains("another map build"));
    assert!(!timer.exists());
    assert_eq!(fs::read(&bsp).unwrap(), changed);
    fs::write(&bsp, bytes()).unwrap();
    let mut requests = 0;
    offer
        .install(root, root, Some(&bsp), &[], &p, |url, file, limit, p| {
            assert_ne!(url, redirect(&bytes()));
            requests += 1;
            hosted(url, file, limit, p)
        })
        .unwrap();
    assert_eq!(requests, 3);
    assert_eq!(fs::read(&timer).unwrap(), TIMER);
    assert_eq!(paths::path_version(&bsp).unwrap().id, ino);
    fs::write(&timer, b"my timer").unwrap();
    offer
        .install(root, root, Some(&bsp), &[], &p, |_, _, _, _| {
            panic!("existing files")
        })
        .unwrap();
    assert_eq!(fs::read(&timer).unwrap(), b"my timer");
}
#[test]
fn missing_gateway_timer_allows_free_play_but_bad_objects_do_not_publish() {
    for case in 0..9 {
        let dir = Stage::create(&std::env::temp_dir()).unwrap();
        let root = &dir.0;
        let result = zoned().install(
            root,
            root,
            None,
            &[],
            &Progress::default(),
            |url, file, limit, p| {
                if url.ends_with(".json") {
                    if url.starts_with(SERVICE) {
                        match case {
                            0 => return Ok(Hop::Missing),
                            1 => return Ok(Hop::Body),
                            2 => return Ok(Hop::Redirect(redirect(TIMER))),
                            8 => return Ok(Hop::Redirect(timer_redirect(b"{}"))),
                            _ => (),
                        }
                    } else {
                        match case {
                            3 => return Ok(Hop::Missing),
                            4 => return Ok(Hop::Redirect(timer_redirect(TIMER))),
                            5 | 8 => {
                                file.write_all(b"{}").unwrap();
                                return Ok(Hop::Body);
                            }
                            6 => p.stop.store(true, Relaxed),
                            7 => return Err("interrupted".into()),
                            _ => unreachable!(),
                        }
                    }
                }
                hosted(url, file, limit, p)
            },
        );
        assert_eq!(result.is_ok(), case == 0, "case {case}: {result:?}");
        assert_eq!(root.join("jump_css.bsp").exists(), case == 0);
        assert!(!root.join("zones").exists());
    }
}
#[test]
fn publish_preserves_racing_files_and_rejects_redirected_zone_directory() {
    let dir = Stage::create(&std::env::temp_dir()).unwrap();
    let root = &dir.0;
    let bsp = root.join("jump_css.bsp");
    let timer = root.join("zones/local/jump_css.json");
    let p = Progress::default();
    assert!(
        zoned()
            .install(root, root, None, &[], &p, |url, file, limit, p| {
                if url == timer_redirect(TIMER) {
                    fs::write(&bsp, b"my bsp").unwrap();
                }
                hosted(url, file, limit, p)
            })
            .is_err()
    );
    assert_eq!(fs::read(&bsp).unwrap(), b"my bsp");
    assert!(!timer.exists());
    fs::remove_file(&bsp).unwrap();
    fs::remove_dir(root.join("zones/local")).unwrap();
    let other = Stage::create(root).unwrap();
    symlink_dir(&other.0, root.join("zones/local")).unwrap();
    assert!(zoned().install(root, root, None, &[], &p, hosted).is_err());
    assert!(!bsp.exists());
    assert_eq!(fs::read_dir(&other.0).unwrap().count(), 0);
}
#[test]
fn changed_local_bsp_during_repair_never_gets_the_original_timer() {
    let dir = Stage::create(&std::env::temp_dir()).unwrap();
    let root = &dir.0;
    let bsp = root.join("Jump_CSS.bsp");
    fs::write(&bsp, bytes()).unwrap();
    let error = zoned()
        .install(
            root,
            root,
            Some(&bsp),
            &[],
            &Progress::default(),
            |url, file, limit, p| {
                if url == timer_redirect(TIMER) {
                    // Windows can defer deletion until the last handle closes.
                    // Move the still-open original away before reusing its name.
                    #[cfg(windows)]
                    fs::rename(&bsp, root.join("original.bsp")).unwrap();
                    #[cfg(unix)]
                    fs::remove_file(&bsp).unwrap();
                    fs::write(&bsp, b"manual replacement").unwrap();
                }
                hosted(url, file, limit, p)
            },
        )
        .unwrap_err();
    assert!(error.contains("Local map changed"));
    assert!(!root.join("zones/local/jump_css.json").exists());
    assert_eq!(fs::read(&bsp).unwrap(), b"manual replacement");
}
#[test]
fn valid_object_digest_or_direct_origin_cannot_substitute_for_a_pinned_timer() {
    let mut offer = fixture();
    offer.stem = "surf_anubis".into();
    for direct in [true, false] {
        let dir = Stage::create(&std::env::temp_dir()).unwrap();
        let error = offer
            .stage_timer(
                &dir,
                "surf_anubis",
                true,
                &Progress::default(),
                &mut |url, file, _, _| {
                    if !direct && url.starts_with(SERVICE) {
                        return Ok(Hop::Redirect(timer_redirect(TIMER)));
                    }
                    file.write_all(TIMER).unwrap();
                    Ok(Hop::Body)
                },
            )
            .unwrap_err();
        assert!(error.contains("does not match this engine"));
    }
}

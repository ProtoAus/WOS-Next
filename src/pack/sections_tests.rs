// SPDX-License-Identifier: GPL-2.0-or-later
//! Synthetic Valve headers and payloads, deliberately independent of game data.
use super::{Section, game_lump, lump, sections};
const SIZE: usize = 1 << 18;
fn compressed() -> Vec<u8> {
    // Python: lzma.compress(b'x' * 262144, format=lzma.FORMAT_RAW,
    // filters=[dict(id=lzma.FILTER_LZMA1, dict_size=1<<20)]).hex()
    let hex = concat!(
        "003c6ffbbffea3b15ee5f83fb2aa2655f868704170150f8dfd1e4c1b8a42b719",
        "f4691871ae66238a8a4d2fa30dd97fa6e38c231153e05918c5758ae277f8b694",
        "7f0c6ac0de744964e2e95c53b204d8f7440cab5f0d6d46e9e5c37688b79657ac",
        "b64de1691d6fabfcf5e0fdfffff61e4000"
    );
    let mut bytes = b"LZMA".to_vec();
    bytes.extend((SIZE as u32).to_le_bytes());
    bytes.extend(((hex.len() / 2) as u32).to_le_bytes());
    bytes.extend([0x5d, 0, 0, 0x10, 0]);
    bytes.extend(
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()),
    );
    bytes
}

fn insert(map: &mut Vec<u8>, id: usize, data: &[u8]) {
    let p = 8 + id * 16;
    let at = map.len() as u32;
    map[p..p + 4].copy_from_slice(&at.to_le_bytes());
    map[p + 4..p + 8].copy_from_slice(&(data.len() as u32).to_le_bytes());
    map[p + 8..p + 12].copy_from_slice(&(100 + id as u32).to_le_bytes());
    // Leave directory expansion size zero: only the LZMA header advertises it.
    map.extend(data);
}

fn game_map(payload: &[u8], flags: u16, decoded: usize) -> (Vec<u8>, usize) {
    let mut map = vec![0u8; 8 + 64 * 16 + 4];
    map[..4].copy_from_slice(b"VBSP");
    map[4..8].copy_from_slice(&20u32.to_le_bytes());
    let header = map.len() + 4;
    let mut game = 1u32.to_le_bytes().to_vec();
    game.extend(b"prps");
    game.extend(flags.to_le_bytes());
    game.extend(10u16.to_le_bytes());
    game.extend(((header + 16) as u32).to_le_bytes());
    game.extend((decoded as u32).to_le_bytes());
    game.extend(payload);
    insert(&mut map, 35, &game);
    (map, header)
}

#[test]
fn compressed_game_lump_at_eof_uses_physical_bounds_and_checks_decoded_size() {
    let mut bytes = compressed();
    let (map, h) = game_map(&bytes, 1, SIZE);
    assert_eq!(game_lump(&map, &map[h..h + 16]).unwrap(), vec![b'x'; SIZE]);
    let (map, h) = game_map(&bytes, 1, SIZE - 1);
    assert!(game_lump(&map, &map[h..h + 16]).is_err());

    let last = bytes.pop().unwrap();
    let (mut map, h) = game_map(&bytes, 1, SIZE);
    map.push(last); // The stream is complete in the file, but not in lump 35.
    assert!(game_lump(&map, &map[h..h + 16]).is_err());
}

#[test]
fn raw_game_lump_must_stay_inside_its_parent() {
    let data = b"static props";
    let (mut map, h) = game_map(data, 0, data.len());
    assert_eq!(game_lump(&map, &map[h..h + 16]).unwrap(), data);
    map.push(0);
    for offset in [h - 5, h + 17] {
        map[h + 8..h + 12].copy_from_slice(&(offset as u32).to_le_bytes());
        assert!(game_lump(&map, &map[h..h + 16]).is_err());
    }
}

#[test]
fn mixed_sections_preserve_order_and_hdr_version_and_fallback() {
    let mut map = vec![0u8; 8 + 64 * 16];
    insert(&mut map, 53, b"hdr");
    insert(&mut map, 8, b"ldr");
    insert(&mut map, 7, b"base faces");
    insert(&mut map, 0, &[]);
    for id in [1, 2, 3, 5] {
        insert(&mut map, id, &compressed());
    }
    let order = [5, 0, 2, 7, 8, 1, 3];
    for hdr in [false, true] {
        let output = sections(&map, &order, hdr).unwrap().collect::<Vec<_>>();
        assert_eq!(output.len(), order.len());
        for (id, (actual, version, bytes)) in order.into_iter().zip(output) {
            assert_eq!(id, actual);
            assert_eq!(version, if hdr && id == 8 { 153 } else { 100 + id });
            match id {
                0 => assert!(bytes.is_empty()),
                7 => assert_eq!(bytes, b"base faces"), // fallback: lump 58 empty
                8 => assert_eq!(bytes, if hdr { b"hdr" } else { b"ldr" }),
                _ => assert_eq!(bytes, vec![b'x'; SIZE]),
            }
        }
    }
}

#[test]
fn overlap_excludes_low_worker_counts_raw_data_and_large_input_files() {
    let bytes = vec![0; 4 << 20];
    let mut section = Section::parse(8, 0, &bytes).unwrap();
    let slot = |s: &Section<'_>, workers, size| {
        super::overlap_slot(std::slice::from_ref(s), workers, size)
    };
    assert_eq!(slot(&section, 4, bytes.len()), None);
    section.decoded = Some(8 << 20);
    for n in [1, 2] {
        assert_eq!(slot(&section, n, bytes.len()), None);
    }
    assert_eq!(slot(&section, 3, 64 << 20), Some(0));
    assert_eq!(slot(&section, 4, (64 << 20) + 1), None);
    section.id = 40;
    assert_eq!(slot(&section, 4, bytes.len()), None);
}

#[test]
fn overlapped_light_keeps_directory_order_and_reserves_the_full_decoded_size() {
    for hdr in [false, true] {
        let mut map = vec![0u8; 8 + 64 * 16];
        insert(&mut map, 7, b"faces");
        insert(&mut map, 8, &compressed());
        insert(&mut map, 53, &compressed());
        insert(&mut map, 40, b"assets");
        let ids = [7, 8, 40];
        let plan = super::plan_sections(&map, &ids, hdr).unwrap();
        let (files, done) = super::overlap_light(plan, 1, 3, |parts, reserved| {
            assert_eq!(reserved, SIZE);
            assert_eq!(parts[1].1, if hdr { 153 } else { 108 });
            assert!(parts[1].2.is_empty());
            assert!(parts.iter().map(|s| s.0).eq(ids));
            Ok(parts
                .into_iter()
                .map(|(id, _, bytes)| (id.to_string(), bytes))
                .collect())
        })
        .unwrap();
        assert!(done);
        assert_eq!(files["7"], b"faces");
        assert_eq!(files["40"], b"assets");
        assert_eq!(files["8"], vec![b'x'; SIZE]);
    }
}

#[test]
fn overlapped_light_never_publishes_partial_or_invalid_sections() {
    for corrupt in [true, false] {
        let mut map = vec![0u8; 8 + 64 * 16];
        let mut light = compressed();
        if corrupt {
            light[12] = 0xff;
        }
        insert(&mut map, 8, &light);
        let plan = super::plan_sections(&map, &[8], false).unwrap();
        let err = super::overlap_light(plan, 0, 4, |_, _| Err("fixture assembly error".into()))
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            if corrupt {
                "invalid LZMA lump"
            } else {
                "fixture assembly error"
            }
        );
    }
}

#[test]
fn small_light_uses_the_regular_path_and_still_enforces_preflight() {
    let mut map = vec![0u8; 8 + 64 * 16];
    insert(&mut map, 8, &compressed());
    let (_, done) = super::source_sections(&map, &[8], false, |parts, reserved| {
        assert_eq!(reserved, 0);
        assert_eq!(parts[0].2, vec![b'x'; SIZE]);
        Ok(super::Files::new())
    })
    .unwrap();
    assert!(!done);
    map.pop();
    assert!(
        super::source_sections(&map, &[8], false, |_, _| panic!(
            "ignored truncated section"
        ))
        .is_err()
    );
    assert!(super::configure_light_cache(257).is_err());
    super::configure_light_cache(0).unwrap();
}

#[test]
fn concurrent_sections_are_disjoint_and_report_a_decoder_error() {
    // Exercise real parallel expansion without touching the process-global
    // configuration other tests share. A subsequent clean run must still work.
    let valid = compressed();
    let mut invalid = valid.clone();
    invalid[12] = 0xff;
    for workers in [1, 4] {
        for corrupt in [true, false] {
            let mut jobs = (0..6)
                .map(|i| {
                    Section::parse(i, 0, if i == 2 && corrupt { &invalid } else { &valid }).unwrap()
                })
                .collect::<Vec<_>>();
            let status = crate::loading::batches(workers, jobs.iter_mut(), Section::expand);
            assert_eq!(status.is_err(), corrupt);
            if !corrupt {
                jobs[0].output[0] = b'!';
                for job in &jobs[1..] {
                    assert_eq!(job.output, vec![b'x'; SIZE]);
                }
            }
        }
    }
}

#[test]
fn size_header_cannot_borrow_from_the_next_record_or_bypass_expansion_budget() {
    let bytes = compressed();
    assert_eq!(lump(&bytes, 0, bytes.len()).unwrap(), vec![b'x'; SIZE]);
    for end in [4, 8, 12, 16, bytes.len() - 1] {
        assert!(lump(&bytes, 0, end).is_err());
    }
    assert!(lump(&bytes, bytes.len(), 1).is_err());
    let mut huge = bytes.clone();
    huge[4..8].copy_from_slice(&((384u32 << 20) + 1).to_le_bytes());
    assert!(Section::parse(1, 0, &huge).is_err());
    let mut map = vec![0u8; 8 + 64 * 16];
    huge[4..8].copy_from_slice(&(384u32 << 20).to_le_bytes());
    // Invalid dictionary too, so any accidental decode must not be mistaken for
    // correct *preflight* rejection. Never decode this synthetic oversized plan.
    huge[12] = 0xff;
    for id in 0..5 {
        insert(&mut map, id, &huge);
    }
    let Err(e) = sections(&map, &[0, 1, 2, 3, 4], false) else {
        panic!("accepted oversize plan")
    };
    assert_eq!(e.to_string(), "map expansion budget");
}

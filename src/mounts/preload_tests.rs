// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

// In-memory BSP pak with stored members and independent central directory
// offsets. No real assets, host file names, Steam state or mount discovery.
const SIZE: usize = 640 << 10;
const NAMES: [&str; 5] = [
    "materials/a.vtf",
    "materials/b.vtf",
    "materials/unused.vtf",
    "materials/existing.vtf",
    "materials/not_texture.vmt",
];
fn fixture() -> (Files, BTreeSet<String>) {
    let mut body = vec![];
    let mut table = vec![];
    for (i, name) in NAMES.iter().enumerate() {
        let at = body.len() as u32;
        let mut local = [0u8; 30];
        local[..4].copy_from_slice(b"PK\x03\x04");
        local[18..22].copy_from_slice(&(SIZE as u32).to_le_bytes());
        local[22..26].copy_from_slice(&(SIZE as u32).to_le_bytes());
        local[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
        body.extend(local);
        body.extend(name.as_bytes());
        body.resize(body.len() + SIZE, 41 + i as u8);
        let mut record = [0u8; 46];
        record[..4].copy_from_slice(b"PK\x01\x02");
        record[20..30].copy_from_slice(&local[18..28]);
        record[42..46].copy_from_slice(&at.to_le_bytes());
        table.extend(record);
        table.extend(name.as_bytes());
    }
    let mut end = [0u8; 22];
    end[..4].copy_from_slice(b"PK\x05\x06");
    end[8] = NAMES.len() as u8;
    end[10] = end[8];
    end[12..16].copy_from_slice(&(table.len() as u32).to_le_bytes());
    end[16..20].copy_from_slice(&(body.len() as u32).to_le_bytes());
    body.extend(table);
    body.extend(end);
    let mut files = Files::new();
    crate::pack::index_zip(&mut files, body).unwrap();
    files.insert(NAMES[3].into(), vec![7, 8]);
    let request = [
        NAMES[0],
        NAMES[1],
        NAMES[3],
        NAMES[4],
        "materials/missing.vtf",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    (files, request)
}

#[test]
fn requested_embedded_placeholders_only_and_no_mutation() {
    let (files, request) = fixture();
    let before = files.clone();
    for workers in [2, 4, 8] {
        let result = preload(&files, &request, SIZE * 2, workers);
        assert_eq!(result.len(), 2);
        for (i, &name) in NAMES[..2].iter().enumerate() {
            assert!(result[name] == vec![41 + i as u8; SIZE]);
        }
    }
    assert!(files == before);
}

#[test]
fn no_speculative_work_for_serial_small_or_over_budget() {
    let (files, request) = fixture();
    for workers in [0, 1] {
        assert!(preload(&files, &request, SIZE * 8, workers).is_empty());
    }
    assert!(preload(&files, &request, SIZE * 2 - 1, 4).is_empty());
    assert!(preload(&files, &BTreeSet::from([NAMES[0].into()]), SIZE * 2, 4).is_empty());
}

#[test]
fn bad_offset_does_not_poison_siblings_or_drop_their_placeholder() {
    let (mut files, mut request) = fixture();
    request.insert(NAMES[2].into());
    let p = files[&format!("@asset/{}", NAMES[1])].as_slice();
    let i = u32::from_le_bytes(p.try_into().unwrap()) as usize + 42;
    files.get_mut("@pak").unwrap()[i..i + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let result = preload(&files, &request, SIZE * 8, 4);
    assert_eq!(result.len(), 2);
    assert!(result[NAMES[0]] == vec![41; SIZE]);
    assert!(result[NAMES[2]] == vec![43; SIZE]);
    assert!(!result.contains_key(NAMES[1]));
    assert!(files[NAMES[1]].is_empty());
}

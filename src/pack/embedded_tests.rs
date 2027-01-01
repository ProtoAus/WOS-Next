// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

const SIZE: usize = 64 << 10;
const NAME: &str = "materials/x.vtf";

// Synthetic ZIP method 14 record. Raw LZMA1 of 65536 'x' bytes, 1 MiB
// dictionary. Replacing the third stream byte (6f -> ef) yields 'y'.
fn fixture() -> Files {
    let raw = concat!(
        "003c6ffbbffea3b15ee5f83fb2aa2655f868704170150f8dfd1e4c1b8a42b719",
        "f4691871ae66238a8a4d2fa30dd97fa6e38c231153e05918c5758ae277f8b694",
        "7f0c6ac0de7449645ca3cde7a3ffff0c1c0000"
    );
    let mut z = vec![0; 76];
    z[10] = 14;
    z[20] = (9 + raw.len() / 2) as u8;
    z[24..28].copy_from_slice(&(SIZE as u32).to_le_bytes());
    z[42] = 46;
    z[46..50].copy_from_slice(b"PK\x03\x04");
    z.extend([9, 4, 5, 0, 0x5d, 0, 0, 0x10, 0]);
    z.extend(
        (0..raw.len())
            .step_by(2)
            .map(|p| u8::from_str_radix(&raw[p..p + 2], 16).unwrap()),
    );
    Files::from([
        ("@pak".into(), z),
        (format!("@asset/{NAME}"), vec![0; 4]),
        ("@asset/materials/y.vtf".into(), vec![0; 4]),
        ("@asset/models/a.vvd".into(), vec![0; 4]),
    ])
}

#[test]
fn embedded_hits_use_the_decoder_input_not_the_path_or_previous_output() {
    let cache = VtfCache::new(2 << 20);
    let mut f = fixture();
    let read = |f: &Files, name: &str| unpack_with(f, name, Some(&cache)).unwrap();
    assert_eq!(unpack_with(&f, NAME, None).unwrap(), vec![b'x'; SIZE]);
    read(&f, NAME).fill(0);
    assert_eq!(read(&f, "materials/y.vtf"), vec![b'x'; SIZE]);
    f.get_mut("@pak").unwrap()[87] = 0xef;
    assert_eq!(read(&f, NAME), vec![b'y'; SIZE]);
    assert_eq!(read(&f, "models/a.vvd"), vec![b'y'; SIZE]);
    assert_eq!(cache.totals().unwrap().0, 1);
    assert_eq!(read(&f, NAME), vec![b'y'; SIZE]);
    assert_eq!(cache.totals().unwrap().0, 2);
}

#[test]
fn warm_entries_never_bypass_member_or_decoder_validation() {
    let cache = VtfCache::new(1 << 20);
    let files = fixture();
    unpack_with(&files, NAME, Some(&cache)).unwrap();
    for (at, value) in [(10, 8), (20, 255), (24, 1), (46, 0), (78, 0), (80, 255)] {
        let mut f = files.clone();
        f.get_mut("@pak").unwrap()[at] = value;
        let err = |c| unpack_with(&f, NAME, c).unwrap_err().to_string();
        assert_eq!(err(None), err(Some(&cache)));
    }
    assert_eq!(cache.totals().unwrap().0, 0);
    assert!(configure_vtf_cache(257).is_err());
    assert!(configure_vtf_cache(0).is_ok());
}

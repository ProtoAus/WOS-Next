// SPDX-License-Identifier: GPL-2.0-or-later
//! Synthetic binary PCF data. No game files or renderer needed.
use super::parse;

// The count widens one version before the indices. In v4+ only scalar
// strings and element names move into the dictionary, not array strings.
fn fixture(version: u8, extra_type: u8, payload: &[u8]) -> Vec<u8> {
    const WORDS: [&str; 9] = [
        "Root", "cloud", "Layer", "mist", "children", "material", "fx/drop", "rate", "extra",
    ];
    let mut data = format!("<!-- dmx encoding binary {version} format pcf 2 -->\n\0").into_bytes();
    let index = |i: usize| (i as u32).to_le_bytes()[..if version >= 5 { 4 } else { 2 }].to_vec();
    let name = |i: usize| {
        if version >= 4 {
            index(i)
        } else {
            format!("{}\0", WORDS[i]).into_bytes()
        }
    };
    if version >= 4 {
        data.extend((WORDS.len() as i32).to_le_bytes());
    } else {
        data.extend(index(WORDS.len()));
    }
    for word in WORDS {
        data.extend(word.as_bytes());
        data.push(0);
    }
    data.extend(2_i32.to_le_bytes());
    for i in [0, 2] {
        data.extend(index(i));
        data.extend(name(i + 1));
        data.extend([i as u8; 16]);
    }
    data.extend(1_i32.to_le_bytes());
    data.extend(index(4));
    data.push(15); // array of references, pointing forward to element 1
    data.extend(1_i32.to_le_bytes());
    data.extend(1_i32.to_le_bytes());
    data.extend(3_i32.to_le_bytes());
    data.extend(index(8));
    data.push(extra_type);
    data.extend(payload);
    data.extend(index(5));
    data.push(5);
    data.extend(name(6));
    data.extend(index(7));
    data.push(3);
    data.extend(12.5_f32.to_le_bytes());
    data
}

#[test]
fn binary_versions_preserve_names_forward_links_and_attribute_alignment() {
    for version in 2..=5 {
        let data = fixture(version, 19, b"\x02\0\0\0one\0two\0");
        let elements = parse(&data).unwrap();
        assert_eq!(elements.len(), 2);
        assert_eq!((elements[0].kind, elements[0].name), ("Root", "cloud"));
        assert_eq!(elements[0].ids("children"), &[1]);
        let child = &elements[1];
        assert_eq!((child.kind, child.name), ("Layer", "mist"));
        assert_eq!(child.text("material"), "fx/drop");
        assert_eq!(child.num("rate", -1.), 12.5);
        assert_eq!(child.num("absent", -1.), -1.);
    }
}

#[test]
fn binary_pcf_requires_exact_eof_and_checked_indices() {
    let mut data = fixture(5, 1, &0_i32.to_le_bytes());
    assert!(parse(&data).is_ok());
    for end in 0..data.len() {
        assert!(parse(&data[..end]).is_err(), "accepted prefix {end}");
    }
    data.push(0);
    assert!(parse(&data).is_err());
    data.pop();
    // Last two attributes: string index, then key + type + f32.
    let at = data.len() - 13;
    data[at..at + 4].copy_from_slice(&9_i32.to_le_bytes());
    assert!(parse(&data).is_err());
    assert!(parse(&fixture(4, 1, &2_i32.to_le_bytes())).is_err());
    assert!(parse(&fixture(4, 15, b"\x01\0\0\0\x02\0\0\0")).is_err());
    let mut external = (-2_i32).to_le_bytes().to_vec();
    external.extend(b"00000000-0000-0000-0000-000000000001\0");
    assert!(parse(&fixture(3, 1, &external)).is_err());
}

#[test]
fn binary_pcf_rejects_nonfinite_numbers_and_invalid_array_lengths() {
    for n in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(parse(&fixture(2, 3, &n.to_le_bytes())).is_err());
        let mut vector = [0; 12];
        vector[8..].copy_from_slice(&n.to_le_bytes());
        assert!(parse(&fixture(5, 10, &vector)).is_err());
    }
    for count in [-1_i32, i32::MAX] {
        assert!(parse(&fixture(5, 15, &count.to_le_bytes())).is_err());
    }
    assert!(parse(&fixture(4, 29, &[])).is_err());
}

#[test]
fn binary_pcf_null_links_are_not_external_and_header_selects_dialect() {
    let null = (-1_i32).to_le_bytes();
    let mut data = fixture(4, 1, &null);
    assert!(parse(&data).unwrap()[1].ids("extra").is_empty());
    let at = data.windows(3).position(|s| s == b"pcf").unwrap();
    data[at..at + 3].copy_from_slice(b"foo");
    assert!(parse(&data).is_err());
    for version in [1, 6] {
        assert!(parse(&fixture(version, 1, &null)).is_err());
    }
}

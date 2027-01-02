// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use wosnext::commands;

fn build() -> Build {
    Build {
        map: "test-a_2".into(),
        bsp: [0x13; 32],
        zone: [0xa6; 32],
        level: 0,
    }
}

fn inputs() -> [Input; 3] {
    let cmd = Cmd {
        forward: -26.375,
        side: 32_000.,
        up: -450.,
        jump: 1,
        walk: 1,
        ..Default::default()
    };
    let first = Input::capture([-89., -0.], &cmd).unwrap();
    let next = Input::capture(
        [12.25, -360.],
        &Cmd {
            duck: 1,
            ..Default::default()
        },
    )
    .unwrap();
    [first, next.after_restart(), first]
}

fn sample() -> Vec<u8> {
    encode(&build(), (0, 1), (0, 512), 2, 4, &inputs()).unwrap()
}

#[test]
fn wire_layout_build_token_and_native_command_bytes() -> Result<()> {
    let bytes = sample();
    assert_eq!(bytes.len(), 224 + 24 * 3);
    assert_eq!(&bytes[..8], b"WOSLOC01");
    assert_eq!(&bytes[8..24], env!("COURSE_ID").as_bytes());
    assert_eq!(&bytes[24..36], &[3, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 2]);
    assert_eq!(&bytes[36..44], b"test-a_2");
    assert_eq!(bytes[44..100], [0; 56]);
    assert_eq!(bytes[100..132], build().bsp);
    assert_eq!(bytes[132..164], build().zone);
    assert_eq!(bytes[164..168], 4u32.to_le_bytes());
    assert_eq!(bytes[168..192], [0; 24]);
    assert_eq!(bytes[264..], digest(&bytes[..264]));
    assert_eq!(
        build().token(),
        hash(&[&bytes[..24], &bytes[36..164]].concat())
    );

    let native = commands::Tape {
        map: &commands::MAPS[0],
        route: commands::Route::MAIN,
        from: Some(commands::Route::MAIN),
        inputs: inputs().to_vec(),
        elapsed_ticks: 2,
    }
    .encode()?;
    assert_eq!(bytes[192..264], native[36..108]);
    assert!(decode(&native, 3).is_err());
    assert!(commands::Tape::decode(&bytes).is_err());
    let tape = decode(&bytes, 3)?;
    assert_eq!(tape.build.token(), build().token());
    assert_eq!((tape.origin, tape.route), ((0, 1), (0, 512)));
    assert_eq!((tape.elapsed, tape.parts), (2, 4));
    assert_eq!(tape.inputs, inputs());
    assert_eq!(
        bytes,
        encode(
            &tape.build,
            tape.origin,
            tape.route,
            tape.elapsed,
            tape.parts,
            &tape.inputs
        )?
    );
    Ok(())
}

#[test]
fn maps_with_newer_rules_have_names_of_their_own() -> Result<()> {
    let builds = [0, 1, 2, 3].map(|level| Build { level, ..build() });
    let builds = builds.map(|b| (b.token(), b));
    let names: std::collections::BTreeSet<_> = builds.iter().map(|b| &b.0).collect();
    assert_eq!(names.len(), builds.len());
    for (token, build) in builds.clone() {
        let bytes = encode(&build, (0, 1), (0, 512), 2, 4, &inputs())?;
        assert_eq!(&bytes[8..24], build.rules().as_bytes());
        // The sender and the server work the token out from the file alone.
        assert_eq!(token, hash(&[&bytes[..24], &bytes[36..164]].concat()));
        let back = decode(&bytes, 3)?;
        assert_eq!((back.build.level, back.build.token()), (build.level, token));
    }
    let mut other = sample();
    other[8] ^= 1;
    assert!(decode(&other, 3).is_err());
    Ok(())
}

#[test]
fn main_stages_and_bonuses_at_the_limits() -> Result<()> {
    for (origin, route, codes) in [
        ((0, 0), (0, 0), [0, 0, 0, 0]),
        ((0, 0), (0, 1), [0, 0, 1, 0]),
        ((1, 0), (1, 0), [1, 128, 1, 128]),
        ((512, 0), (512, 0), [0, 130, 0, 130]),
    ] {
        for (map, parts) in [("z".into(), 1), ("0".repeat(64), 999_999_999)] {
            let build = Build { map, ..build() };
            let bytes = encode(&build, origin, route, 1, parts, &inputs()[..2])?;
            assert_eq!(bytes[32..36], codes);
            let tape = decode(&bytes, LONGEST_TICKS)?;
            assert_eq!(tape.build.map, build.map);
            assert_eq!(
                (tape.origin, tape.route, tape.parts),
                (origin, route, parts)
            );
        }
    }
    Ok(())
}

#[test]
fn invalid_recording_data_cannot_be_encoded() {
    let main = (0, 0);
    for map in ["", "A", "../x", "x\0", "a b", "é", &"x".repeat(65)] {
        let build = Build {
            map: map.into(),
            ..build()
        };
        assert!(build.token().is_empty());
        assert!(encode(&build, main, main, 1, 1, &inputs()).is_err());
    }
    for leg in [(1, 1), (513, 0), (0, 513), (usize::MAX, 0)] {
        assert!(encode(&build(), main, leg, 1, 1, &inputs()).is_err());
        assert!(encode(&build(), leg, main, 1, 1, &inputs()).is_err());
    }
    let inputs = inputs();
    for slice in [&inputs[..0], &inputs[..1], &inputs[1..]] {
        assert!(encode(&build(), main, main, 1, 1, slice).is_err());
    }
    for (elapsed, parts) in [(0, 1), (3, 1), (1, 0), (1, 1_000_000_000)] {
        assert!(encode(&build(), main, main, elapsed, parts, &inputs).is_err());
    }
    assert!(validate(LONGEST_TICKS + 1, LONGEST_TICKS, 1, 1).is_err());
}

#[test]
fn exact_length_limit_and_checksum() {
    let mut bytes = sample();
    for n in 0..bytes.len() {
        assert!(decode(&bytes[..n], 3).is_err());
    }
    for cap in [0, 1, 2, LONGEST_TICKS + 1, usize::MAX] {
        assert!(decode(&bytes, cap).is_err());
    }
    bytes.push(0);
    assert!(decode(&bytes, 4).is_err());
    bytes.pop();
    bytes[100] ^= 1;
    assert!(decode(&bytes, 3).is_err());
}

#[test]
fn valid_checksum_does_not_authorize_malformed_headers_or_frames() {
    for (offset, word) in [
        (0, 0),
        (8, 0),
        (24, 1),
        (24, 2),
        (24, u32::MAX),
        (28, 0),
        (28, 3),
        (32, 513),
        (32, 0x8000),
        (32, 0x8201 << 16),
        (32, 0xffff << 16),
        (36, b'A' as u32),
        (36, b'/' as u32),
        (36, 0xff),
        (36, 0),
        (96, b'x' as u32),
        (164, 0),
        (164, 1_000_000_000),
        (168, 1),
        (188, 1 << 31),
        (192, 32_001f32.to_bits()),
        (196, f32::NAN.to_bits()),
        (200, 0.5f32.to_bits()),
        (204, (-90f32).to_bits()),
        (208, 361f32.to_bits()),
        (212, 8),
        (236, 16),
        (236, 256),
        (260, 1 << 31),
    ] {
        let mut bytes = sample();
        bytes[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
        let (body, checksum) = bytes.split_at_mut(264);
        checksum.copy_from_slice(&digest(body));
        assert!(
            decode(&bytes, LONGEST_TICKS).is_err(),
            "at {offset}: {word}"
        );
    }
}

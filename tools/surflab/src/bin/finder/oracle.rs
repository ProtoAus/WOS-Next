// SPDX-License-Identifier: GPL-2.0-or-later
//! Optional differential test. No maps, recordings, player state or paths on the wire.
use super::line;
use std::{
    env,
    io::Write,
    process::{Command, Stdio},
};

#[test]
#[ignore = "set SURFLAB_GOOSE_ORACLE to the compiled tests/finder.goose"]
fn goose_checks_each_stretch() {
    let mut input = Vec::new();
    let mut expected = Vec::new();
    let mut case = |a: &[u32], b: &[u32]| {
        input.extend((a.len() as u32).to_le_bytes());
        for (&x, &y) in a.iter().zip(b) {
            input.extend(x.to_le_bytes());
            input.extend(y.to_le_bytes());
        }
        expected.push(line::find(a, b).map_or([0; 3], |l| [l.first as u32, l.end as u32, l.gain]));
    };
    case(&[u32::MAX], &[1]);
    case(&[1], &[u32::MAX]);
    case(&[3, 6, 9], &[3, 5, 8]);
    case(&[2, 10, 13], &[8, 11, 16]);
    case(&[2, 3, 5], &[1, 3, 4]);
    let mut seed = 1234u32;
    for n in [1, 2, 3, 8, 10, 32, 64, 127, 254] {
        let mut ends = || {
            let mut elapsed = 0;
            (0..n)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    elapsed += 1 + (seed >> 24);
                    elapsed
                })
                .collect::<Vec<u32>>()
        };
        for _ in 0..64 {
            let a = ends();
            let b = ends();
            case(&a, &a);
            case(&a, &b);
            case(&b, &a);
        }
    }
    let path = env::var_os("SURFLAB_GOOSE_ORACLE").expect("set SURFLAB_GOOSE_ORACLE");
    let mut child = Command::new(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&input).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout.len(), expected.len() * 12);
    for (i, bytes) in result.stdout.as_chunks::<12>().0.iter().enumerate() {
        let got = std::array::from_fn(|j| {
            u32::from_le_bytes(bytes[4 * j..4 * j + 4].try_into().unwrap())
        });
        assert_eq!(expected[i], got, "case {i}");
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

pub(super) fn sample(n: usize, finished: bool) -> Line {
    let input = Input::capture(
        [-21., -170.5],
        &Cmd {
            forward: 450.,
            side: -17.,
            jump: 1,
            duck: 1,
            walk: 1,
            ..Default::default()
        },
    )
    .unwrap();
    Line::new(
        vec![input; n],
        1,
        finished,
        7,
        0,
        Player {
            pos: [1., -10., 300.],
            vel: [-231., 4., 55.],
            ..Default::default()
        },
    )
}

#[test]
fn private_tapes_are_route_bound_and_strictly_bounded() {
    let lines = vec![sample(123, true), sample(32, false)];
    let bytes = encode([1; 32], 9, &lines).unwrap();
    let parsed = decode([1; 32], &bytes).unwrap();
    assert_eq!(parsed.generation, 9);
    assert_eq!(parsed.lines, lines);
    assert!(decode([2; 32], &bytes).is_err());
    for n in [0, 39, 76, bytes.len() - 1] {
        assert!(decode([1; 32], &bytes[..n]).is_err());
    }
    for (index, value) in [(44, 255), (48, 255), (61, 7), (89, 127), (106, 8)] {
        let mut b = bytes[..bytes.len() - 32].to_vec();
        b[index] = value;
        b.extend(digest(&b));
        assert!(decode([1; 32], &b).is_err(), "offset {index}");
    }
    let mut bad = sample(20, true);
    bad.inputs[4] = bad.inputs[4].after_restart();
    assert!(encode([1; 32], 1, &[bad]).is_err());
    assert!(encode([1; 32], 1, &[sample(LAST + 1, false)]).is_err());
}

#[test]
fn terminal_must_agree_with_the_displayed_line() {
    let line = sample(7, true);
    let mut b = super::super::tests::line();
    b.lead.resize(7, b.lead[0]);
    b.zero = 1;
    let mut wire = vec![Stop::Finish as u8, 1, 0, 0, 0];
    wire.extend(encode([0; 32], 0, std::slice::from_ref(&line)).unwrap());
    assert!(Archive::receive(wire.as_slice(), &b).is_err());
    b.lead[6].pos = line.pos;
    b.lead[6].vel = line.vel;
    let (a, stop, resumed) = Archive::receive(wire.as_slice(), &b).unwrap();
    assert_eq!(a.lines[0], line);
    assert_eq!(stop, Stop::Finish);
    assert_eq!(resumed, 1);
    b.phase = Phase::Partial;
    assert!(Archive::receive(wire.as_slice(), &b).is_err());
}

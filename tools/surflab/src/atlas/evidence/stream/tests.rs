// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::atlas::tests::rectangle;

fn chart() -> Chart {
    Chart {
        atlas: Atlas::new((0..4).map(|i| rectangle(0., 200. * i as f64, i)).collect()),
        graph: vec![],
        gates: vec![],
    }
}
// Exercise the real plane matcher as well as the streaming transitions. A dot
// is air, ? an unlabeled boarding tick, x simultaneous boarding and ground.
fn feed(s: &mut Stream<'_>, text: &str) -> Vec<(usize, usize)> {
    let mut entries = vec![];
    for ch in text.bytes() {
        let (tick, tp) = s.last.map_or((0, 0), |(t, tp)| (t + 1, tp));
        if ch == b'!' {
            s.break_continuity();
        }
        let p = Player {
            boarding: i32::from(matches!(ch, b'A'..=b'D' | b'?' | b'x')),
            grounded: i32::from(matches!(ch, b'x' | b'_')),
            teleports: tp + i32::from(ch == b'@'),
            pos: [46., 40. + 200. * f32::from(ch.saturating_sub(b'A')), -40.],
            vel: [100. + tick as f32, 0., 0.],
            ..Player::default()
        };
        let n = if ch == b'?' { [0.; 3] } else { [0.8, 0., 0.6] };
        if let Some(entry) = s.push(tick, &p, n).unwrap() {
            entries.push((tick, entry));
        }
    }
    entries
}
fn flights(text: &str) -> Vec<Flight> {
    let c = chart();
    let mut s = c.attempt_audit();
    feed(&mut s, text);
    s.finish().unwrap()
}
#[test]
fn confirmation_does_not_move_the_boundary_or_wait_for_release() {
    let c = chart();
    let mut s = c.attempt_audit();
    assert_eq!(feed(&mut s, "AAAAAAAA...BBBBBBB"), [(7, 0)]);
    assert!(s.flights.is_empty());
    assert_eq!(feed(&mut s, "BBBB"), [(18, 1)]);
    let rows = s.finish().unwrap();
    assert_eq!(rows.len(), 1);
    let f = rows[0];
    assert_eq!(
        (f.source_board, f.launch.tick, f.landing.tick, f.air()),
        (0, 8, 11, 3)
    );
    assert_eq!(
        (f.launch.player.speed(), f.landing.player.speed()),
        (108., 111.)
    );
}
#[test]
fn exact_ride_and_air_thresholds() {
    for a in 6..=9 {
        for air in 1..=5 {
            for b in 6..=9 {
                let rows = flights(&format!(
                    "{}{}{}",
                    "A".repeat(a),
                    ".".repeat(air),
                    "B".repeat(b)
                ));
                assert_eq!(rows.len(), usize::from(a >= 8 && b >= 8 && air >= 3));
            }
        }
    }
}
#[test]
fn never_extend_across_a_broken_bridge() {
    for hazard in [
        "..._...",
        "...@...",
        "...!...",
        "...?...",
        "...C...",
        "...CCCCCCC...",
    ] {
        assert!(
            flights(&format!("AAAAAAAA{hazard}BBBBBBBB")).is_empty(),
            "{hazard}"
        );
    }
    for ride in ["AAAAAAAx", "AAAxAAAAAAAAA", "????????"] {
        assert!(flights(&format!("{ride}...BBBBBBBB")).is_empty());
        assert!(flights(&format!("AAAAAAAA...{ride}")).is_empty());
    }
    assert!(flights("AAAAAAAA...AAAAAAAA").is_empty());
}
#[test]
fn curve_is_one_ride_not_a_fictional_air_link() {
    let rows = flights("AAAAAAAA...BBBBCCCC...DDDDDDDD");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].edge(), (0, 1));
    assert_eq!(rows[1].edge(), (2, 3));
    assert_eq!(rows[1].source_board, rows[0].landing.tick);
    assert_eq!(rows[1].depth, 2);
    assert!(flights("AAAABBBB...BBBBBBBB").is_empty());
}
#[test]
fn repeated_node_does_not_connect_independent_flights() {
    for gap in ["..._...", "...@...", "...!...", "...C...", "...", ".."] {
        let rows = flights(&format!("AAAAAAAA...BBBBBBBB{gap}BBBBBBBB...CCCCCCCC"));
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].depth, rows[1].depth), (1, 1));
    }
    assert_eq!(flights("BBBBBBBB...CCCCCCCC")[0].depth, 1);
}
#[test]
fn fail_closed_on_gaps_reordering_overflow_and_nonfinite_state() {
    for (a, b) in [(9, 9), (9, 8), (9, 11), (usize::MAX, 0)] {
        let c = chart();
        let mut s = c.attempt_audit();
        let p = Player::default();
        s.push(a, &p, [0.; 3]).unwrap();
        assert!(s.push(b, &p, [0.; 3]).is_err());
        assert!(s.finish().is_err());
    }
    let c = chart();
    let mut s = c.attempt_audit();
    assert!(s.push(0, &Player::default(), [f32::NAN; 3]).is_err());
    assert!(s.finish().is_err());
}

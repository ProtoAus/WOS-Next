// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::atlas::tests::rectangle;

fn fixture(n: usize) -> Atlas {
    // Keep the original side indices even for omitted faces. Avoid constructing
    // the unrelated quadratic atlas graph in the maximum-capacity test.
    let faces = (0..n)
        .map(|i| {
            let mut f = rectangle(0., 0., i);
            let start = [i % 17, i % 13, i % 11].map(|k| (k as f64 - 6.) * 1024.);
            f.lo = start;
            f.hi = start.map(|x| x + 512.);
            if i % 29 == 0 {
                f.area = 4096.;
            }
            if i % 31 == 1 && n < 4096 {
                f.area = 4096f64.next_down();
            }
            f
        })
        .collect();
    Atlas {
        faces,
        owner: vec![],
        patches: vec![],
    }
}

fn queries() -> Vec<[f64; 3]> {
    let mut positions = vec![[0.; 3], [f64::MAX; 3], [-f64::MAX; 3]];
    for axis in 0..3 {
        for step in -137..=137 {
            let x = f64::from(step) * 512.;
            for value in [x.next_down(), x, x.next_up()] {
                let mut p = [0.; 3];
                p[axis] = value;
                positions.push(p);
            }
        }
    }
    positions
}

fn selected(forecast: &Forecast<'_>, pos: [f64; 3]) -> Vec<usize> {
    let mut sides = Vec::new();
    forecast.nearby(pos, |f| sides.push(f.side));
    sides
}

#[test]
fn closed_boxes_preserve_linear_scan_order_and_exact_edges() {
    for n in [0, 1, 63, 64, 65, 137, 4096] {
        let mut atlas = fixture(n);
        if let Some(f) = atlas.faces.last_mut() {
            f.lo = [-65535.75; 3];
            f.hi = [65535.75; 3];
        }
        let forecast = Forecast::new(&atlas);
        for p in queries() {
            let linear: Vec<_> = atlas
                .faces
                .iter()
                .filter(|f| {
                    f.area >= 4096.
                        && (0..3).all(|i| p[i] >= f.lo[i] - 4096. && p[i] <= f.hi[i] + 4096.)
                })
                .map(|f| f.side)
                .collect();
            assert_eq!(selected(&forecast, p), linear, "n={n}, pos={p:?}");
        }
    }
}

#[test]
fn boarding_and_an_unreachable_face_keep_their_scores() {
    let atlas = Atlas::new(vec![rectangle(0., 0., 1)]);
    let forecast = Forecast::new(&atlas);
    let mut p = Player {
        pos: [56., 40., 100.],
        ..Player::default()
    };
    assert!(forecast.penalty(p) < 850.);
    p.pos = [1e6; 3];
    assert_eq!(forecast.penalty(p), 850.);
    p.boarding = 1;
    assert_eq!(forecast.penalty(p), 0.);
    p.grounded = 1;
    assert_eq!(forecast.penalty(p), 850.);
}

#[test]
#[ignore = "optional: set SURFLAB_LANDING_ORACLE to the built tests/landing.goose executable"]
fn goose_landing_oracle() {
    use std::{
        env,
        io::Write,
        process::{Command, Stdio},
    };
    let atlas = fixture(193);
    let forecast = Forecast::new(&atlas);
    let positions = queries();
    let mut bytes = Vec::new();
    for count in [atlas.faces.len(), positions.len()] {
        bytes.extend((count as u32).to_le_bytes());
    }
    for f in &atlas.faces {
        for x in f.lo.into_iter().chain(f.hi).chain([f.area]) {
            bytes.extend(x.to_le_bytes());
        }
    }
    for x in positions.iter().flatten() {
        bytes.extend(x.to_le_bytes());
    }
    let mut child = Command::new(env::var_os("SURFLAB_LANDING_ORACLE").unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&bytes).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), positions.len() * atlas.faces.len());
    for (p, mask) in positions
        .into_iter()
        .zip(output.stdout.chunks_exact(atlas.faces.len()))
    {
        let sides: Vec<_> = mask
            .iter()
            .enumerate()
            .filter_map(|(i, &v)| (v == 1).then_some(i))
            .collect();
        assert_eq!(selected(&forecast, p), sides, "pos={p:?}");
    }
}

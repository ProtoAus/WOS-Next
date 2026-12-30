// SPDX-License-Identifier: GPL-2.0-or-later
// Standalone synthetic fixture. No game content or graphics device needed.
use super::*;

// A 1/8-unit slab, z=[34.875, 35). Leaf zero is air both above and below.
fn slab(wide: bool, contents: u32) -> Files {
    let (node, leaf) = if wide { (48, 56) } else { (32, 32) };
    let mut planes = vec![0; 40];
    let mut nodes = vec![0; 2 * node];
    let mut leaves = vec![0; 2 * leaf];
    for (i, z, front, back) in [(0, 35f32, -1i32, 1i32), (1, 34.875, -2, -1)] {
        let p = &mut planes[i * 20..];
        p[8..12].copy_from_slice(&1f32.to_le_bytes());
        p[12..16].copy_from_slice(&z.to_le_bytes());
        p[16..20].copy_from_slice(&2u32.to_le_bytes());
        let n = &mut nodes[i * node..];
        n[..4].copy_from_slice(&(i as u32).to_le_bytes());
        n[4..8].copy_from_slice(&front.to_le_bytes());
        n[8..12].copy_from_slice(&back.to_le_bytes());
    }
    leaves[leaf..leaf + 4].copy_from_slice(&contents.to_le_bytes());
    Files::from([
        ("1".into(), planes),
        ("5".into(), nodes),
        ("10".into(), leaves),
        ("@version".into(), vec![if wide { 25 } else { 20 }]),
    ])
}

#[test]
fn rain_sees_a_thin_roof_both_ways_and_reserves_half_a_streak() {
    for wide in [false, true] {
        for contents in [1, 0x20] {
            let f = slab(wide, contents);
            for (z, vx, vz, expected) in [
                (80., 0., -80., 42. / 80.),
                (0., 0., 80., 31.875 / 80.),
                (80., 60., -80., 45. / 80. - 3. / 100.),
                (34.9, 0., -80., 0.),
                (36., 0., -80., 0.),
                (80., 0., -10., 1.),
            ] {
                let t = cutoff(&f, [0., 0., z], [vx, 0., vz], 1., [6., 0., 0., 0.]);
                assert!((t - expected).abs() < 1e-5, "{wide} {z} {vx} {vz}: {t}");
            }
        }
    }
}

#[test]
fn rain_reserve_walks_over_shorter_chords_and_fails_closed_on_truncation() {
    let f = slab(false, 1);
    // z(t)=51-64*t². Impact t=4/8; preceding chord lengths 1,3,5,7.
    // A 24-unit streak needs 12 units reserved: exactly two full chords.
    let t = cutoff(&f, [0., 0., 51.], [0.; 3], 1., [24., 128., 0., 0.]);
    assert!((t - 0.25).abs() < 1e-5, "{t}");
    for k in ["1", "5", "10", "cycle"] {
        let mut bad = f.clone();
        if k == "cycle" {
            bad.get_mut("5").unwrap()[4..8].fill(0);
        } else {
            bad.get_mut(k).unwrap().truncate(3);
        }
        let t = cutoff(&bad, [0., 0., 80.], [0., 0., -80.], 1., [6., 0., 0., 0.]);
        assert_eq!(t, 0., "{k}");
    }
}

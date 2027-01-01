// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
mod sound;

fn box_map(wide: bool) -> Files {
    let mut f = Files::new();
    let mut model = vec![0; 48];
    model[36..40].copy_from_slice(&(-1i32).to_le_bytes());
    f.insert("14".into(), model);
    f.insert("5".into(), vec![]);
    let mut leaf = vec![0; 32];
    leaf[26] = 1;
    f.insert("10".into(), leaf);
    f.insert("17".into(), vec![0; if wide { 4 } else { 2 }]);
    let stride = if wide { 16 } else { 8 };
    if wide {
        f.insert("@wide17".into(), vec![1]);
        f.insert("@wide19".into(), vec![1]);
    }
    let mut planes = vec![0; 140];
    let mut sides = vec![0; 7 * stride];
    // Last side is a degenerate bevel; it cannot replace the real X bounds.
    for (i, (axis, sign, d)) in [
        (0, 1., 32.),
        (0, -1., 32.),
        (1, 1., 40.),
        (1, -1., 40.),
        (2, 1., 16.),
        (2, -1., 16.),
        (0, 1., -128.),
    ]
    .into_iter()
    .enumerate()
    {
        let p = &mut planes[20 * i..];
        p[4 * axis..4 * axis + 4].copy_from_slice(&(sign as f32).to_le_bytes());
        p[12..16].copy_from_slice(&(d as f32).to_le_bytes());
        sides[i * stride] = i as u8;
    }
    sides[6 * stride + if wide { 12 } else { 6 }] = 1;
    f.insert("1".into(), planes);
    f.insert("19".into(), sides);
    let mut brush = vec![0; 12];
    brush[4] = 7;
    brush[8] = 2; // CONTENTS_WINDOW is player-solid.
    f.insert("18".into(), brush);
    f
}

#[test]
fn translated_solid_and_trigger_have_distinct_swept_hulls() {
    for wide in [false, true] {
        let f = box_map(wide);
        let sounds = Footings::default();
        let mut b = Builder::new(&f, &sounds).unwrap();
        for i in 0..8 {
            b.model(0, [i as f32 * 256., 0., 0.], None).unwrap();
        }
        b.model(0, [128., 0., 0.], Some(9)).unwrap();
        let h = b.finish().unwrap();
        let fall = h.trace([256., 0., 32.], [256., 0., 0.], 62.);
        assert!(!fall.stuck && (fall.time - 0.49902344).abs() < 0.00001);
        assert_eq!(fall.normal, [0., 0., 1.]);
        assert!(h.trace([0., 0., -70.], [0., 0., -68.], 62.).stuck);
        assert!(!h.trace([0., 0., -70.], [0., 0., -68.], 45.).stuck);
        assert_eq!(h.trace([128., 0., 32.], [128., 0., 0.], 62.).time, 1.);
        let mut events = vec![3];
        h.events([128., 0., 0.], 62., &mut events);
        assert_eq!(events, vec![9]);
        h.events([256., 0., 0.], 62., &mut events);
        assert!(events.is_empty());
    }
}

#[test]
fn contradictory_axial_sides_are_empty_not_player_sized_obstacles() {
    for wide in [false, true] {
        let mut f = box_map(wide);
        f.get_mut("1").unwrap()[12..16].copy_from_slice(&(-36f32).to_le_bytes());
        let sounds = Footings::default();
        let mut b = Builder::new(&f, &sounds).unwrap();
        b.model(0, ZERO, None).unwrap();
        assert!(b.hulls.solids.is_empty() && b.hulls.planes.is_empty());
        // All-empty maps still fail the world guard.
        assert!(b.finish().is_err());
    }
}

#[test]
fn moving_out_of_a_brush_is_not_an_all_solid_trace() {
    let f = box_map(false);
    let sounds = Footings::default();
    let mut builder = Builder::new(&f, &sounds).unwrap();
    builder.model(0, ZERO, None).unwrap();
    let h = builder.finish().unwrap();
    let stuck = h.trace(ZERO, ZERO, STAND);
    assert!(stuck.stuck && stuck.all_solid && stuck.time == 0.);
    let out = h.trace(ZERO, [0., 0., 50.], STAND);
    assert!(out.stuck && !out.all_solid && out.time == 1.);
    // The origin enters the horizontal slab at t=.5, but only enters the
    // x slab at t=.6. Epsilon backoff would make x appear to enter first.
    let hit = h.trace([48.03, 0., 17.], [47.98, 0., 15.], STAND);
    assert_eq!(hit.normal, [1., 0., 0.]);
    assert_eq!(hit.distance, 32.);
    assert!(hit.contact > 0.59 && hit.time == 0.);
}

#[test]
fn contents_are_translated_and_nonsolid_volumes_do_not_block_walking() {
    for (bits, expected) in [(0x20_u32, WATER), (0x10, SLIME), (0x20000000, LADDER)] {
        let mut f = box_map(false);
        let sounds = Footings::default();
        let mut hulls = Builder::new(&f, &sounds).unwrap();
        hulls.model(0, [256., 0., 0.], None).unwrap();
        let mut h = hulls.finish().unwrap();
        assert_eq!(h.contents([256., 0., 0.]), SOLID);
        f.get_mut("18").unwrap()[8..12].copy_from_slice(&bits.to_le_bytes());
        let mut volume = Builder::new(&f, &sounds).unwrap();
        volume.model(0, ZERO, None).unwrap();
        // Add a separate solid to the same builder so the map can be admitted.
        let mut solid = h.solids.pop().unwrap();
        let offset = volume.hulls.planes.len();
        solid.start += offset;
        solid.end += offset;
        volume.hulls.planes.extend(h.planes);
        volume.hulls.sounds.extend(h.sounds);
        volume.hulls.solids.push(solid);
        let world = volume.finish().unwrap();
        assert_eq!(world.contents(ZERO), expected);
        assert_eq!(world.contents([0., 0., 17.]), 0);
        let from = [49., 0., 0.];
        let to = [47., 0., 0.];
        assert_eq!(world.trace(from, to, STAND).time, 1.);
        let hit = world.sweep(from, to, [-16., -16., 0.], [16., 16., STAND], true);
        assert_eq!(hit.time < 1., expected == LADDER);
    }
}

#[test]
fn malformed_collision_data_cannot_reach_the_mover() {
    for bad in [
        "cycle",
        "invalid ref",
        "non-finite",
        "short sides",
        "plane index",
    ] {
        let mut f = box_map(false);
        match bad {
            "cycle" => {
                f.insert("5".into(), vec![0; 32]);
                f.get_mut("14").unwrap()[36..40].fill(0);
            }
            "invalid ref" => f.get_mut("17").unwrap()[0] = 255,
            "non-finite" => {
                f.get_mut("1").unwrap()[12..16].copy_from_slice(&f32::NAN.to_le_bytes())
            }
            "short sides" => f.get_mut("19").unwrap().truncate(55),
            _ => f.get_mut("19").unwrap()[0] = 255,
        }
        assert!(
            Builder::new(&f, &Footings::default())
                .and_then(|mut b| b.model(0, [0.; 3], None))
                .is_err(),
            "{bad}"
        );
    }
}

#[test]
fn a_solid_on_a_train_blocks_where_the_train_is_now() {
    let f = box_map(false);
    let sounds = Footings::default();
    let mut b = Builder::new(&f, &sounds).unwrap();
    b.model(0, [0.; 3], None).unwrap();
    let mut h = b.finish().unwrap();
    let door = vec![("model", "*0"), ("origin", "256 0 0")];
    h.add_rider(&f, &door, 5, &sounds).unwrap();
    let fall = |h: &Hulls, x: f32| h.trace([x, 0., 32.], [x, 0., 0.], 62.);
    let still = fall(&h, 0.);
    let first = fall(&h, 256.);
    assert!((first.time - still.time).abs() < 1e-5 && first.normal == still.normal);
    // Another train changes nothing. Its own takes it eight units up.
    h.ride([(4, [900., 0., 0.]), (5, [256., 0., 8.])].into_iter());
    assert_eq!(fall(&h, 256.).time, 1.);
    let moved = fall(&h, 512.);
    assert!((moved.time - (still.time - 0.25)).abs() < 1e-4);
    assert!((moved.distance - (still.distance + 8.)).abs() < 1e-3);
    assert_eq!(fall(&h, 0.).time, still.time);
    let inside = h.trace([512., 0., 8.], [512., 0., 8.], 62.);
    assert!(inside.stuck);
}

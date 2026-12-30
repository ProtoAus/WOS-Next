// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn world_light(kind: u32, power: f32) -> [u8; 88] {
    // VBSP v0 worldlight. Face +X; the shading vector points TO the lamp.
    let mut b = [0; 88];
    b[40..44].copy_from_slice(&kind.to_le_bytes());
    for (offset, value) in [
        (24, 1f32),
        (48, 0.8),
        (52, 0.4),
        (56, power),
        (60, 5.),
        (64, 2.),
        (68, -1.),
        (72, 1.),
    ] {
        b[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    b
}

#[test]
fn authored_point_uses_signed_attenuation_and_inclusive_reach() {
    let record = world_light(1, 2.);
    let light = Lamp::read(&record, true).unwrap().unwrap();
    assert_eq!(light.factor([0.; 3], 0.), 0.);
    assert_eq!(light.factor([1e-6, 0., 0.], 1e-12), 0.);
    assert_eq!(light.factor([2., 0., 0.], 4.), 1. / 4.); // 2 - 2 + 4
    assert_eq!(light.factor([3., 4., 0.], 25.), 1. / 22.); // 2 - 5 + 25
    assert_eq!(light.factor([3., 4., 1.], 26.), 0.);
    // Without authored lighting metadata the same bytes mean legacy 1/d².
    let legacy = Lamp::read(&record, false).unwrap().unwrap();
    assert_eq!(legacy.factor([6., 0., 0.], 36.), 1. / 36.);
}

#[test]
fn authored_spot_uses_emitter_direction_and_shaped_penumbra() {
    for (exponent, edge) in [(2., 0.25), (1., 0.5), (0., 0.5)] {
        let record = world_light(2, exponent);
        let spot = Lamp::read(&record, true).unwrap().unwrap();
        assert_eq!(spot.factor([-5., 0., 0.], 25.), 1. / 22.);
        assert_eq!(spot.factor([5., 0., 0.], 25.), 0.);
        assert_eq!(spot.factor([-1., 4., 0.], 17.), 0.);
        // cos(theta) = 3/5, halfway from 0.4 to 0.8. P3040 ModelLamp_ConeFactor
        // treats zero as linear, NOT as a uniformly bright cone.
        let got = spot.factor([-3., 4., 0.], 25.);
        assert!(
            (got - edge / 22.).abs() < 1e-7,
            "exponent={exponent}, share={got}"
        );
    }
}

#[test]
fn authored_cone_with_no_width_uses_unscaled_cosine_difference() {
    // ModelLamp_ConeFactor: no division if inner <= outer. This is
    // neither a hard step nor a reason to turn the lamp off entirely.
    for inner in [0.4f32, 0.2] {
        let mut record = world_light(2, 1.);
        record[48..52].copy_from_slice(&inner.to_le_bytes());
        let spot = Lamp::read(&record, true).unwrap().unwrap();
        let share = spot.factor([-3., 4., 0.], 25.);
        assert!((share - 0.2 / 22.).abs() < 1e-7); // cosine 0.6, outer 0.4
    }
}

// Synthetic standard-width BSP. Only x > 3 AND y < -2 is solid.
// A line with both endpoints in air can still cross that quadrant.
fn lamp_corner() -> Files {
    let mut planes = vec![0; 40];
    let mut nodes = vec![0; 64];
    let mut leaves = vec![0; 96];
    for (i, d, front, back) in [(0usize, 3f32, 1i32, -1i32), (1, -2., -3, -2)] {
        let plane = &mut planes[i * 20..];
        plane[i * 4..i * 4 + 4].copy_from_slice(&1f32.to_le_bytes());
        plane[12..16].copy_from_slice(&d.to_le_bytes());
        plane[16..20].copy_from_slice(&(i as i32).to_le_bytes());
        let node = &mut nodes[i * 32..];
        node[..4].copy_from_slice(&(i as i32).to_le_bytes());
        node[4..8].copy_from_slice(&front.to_le_bytes());
        node[8..12].copy_from_slice(&back.to_le_bytes());
    }
    leaves[32..36].copy_from_slice(&1i32.to_le_bytes());
    Files::from([
        ("1".into(), planes),
        ("5".into(), nodes),
        ("10".into(), leaves),
    ])
}

#[test]
fn explicit_light_origin_overrides_transformed_mdl_illumination_position() {
    // x >= 0 selects leaf 1, the other side is leaf 2. Leaf 0 is reserved.
    let mut plane = vec![0; 20];
    plane[..4].copy_from_slice(&1f32.to_le_bytes());
    let mut node = vec![0; 32];
    node[4..8].copy_from_slice(&(-2i32).to_le_bytes());
    node[8..12].copy_from_slice(&(-3i32).to_le_bytes());
    let mut leaves = vec![0; 96];
    leaves[36..38].copy_from_slice(&7i16.to_le_bytes());
    leaves[68..70].copy_from_slice(&9i16.to_le_bytes());
    let mut samples = vec![0; 56];
    samples[..24].copy_from_slice(&[255, 0, 0, 0].repeat(6));
    samples[28..52].copy_from_slice(&[0, 255, 0, 0].repeat(6));
    let mut mdl = vec![0; 104];
    // The last eye coordinate at 88 is NOT the first illumination coordinate.
    for (dst, value) in mdl[88..]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip([51f32, 2., -3., 4.])
    {
        dst.copy_from_slice(&value.to_le_bytes());
    }
    let files = Files::from([
        ("1".into(), plane),
        ("5".into(), node),
        ("10".into(), leaves),
        ("52".into(), vec![0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 0]),
        ("56".into(), samples),
        ("probe.mdl".into(), mdl),
    ]);
    let mut inst = Instance {
        name: "probe.mdl".into(),
        pos: [-7., 10., 20.],
        angles: [0., 90., 0.],
        scale: [2., 3., 4.],
        light_origin: None,
        clusters: vec![],
        train: None,
    };
    // (4, -9, 16) -> (9, 4, 16) by yaw, then translate into leaf 1.
    let explicit = [-5., 8., 3.];
    for (origin, expected, channel, cluster) in [
        (None, [2., 14., 36.], 0, 7),
        (Some(explicit), explicit, 1, 9),
    ] {
        inst.light_origin = origin;
        let (point, cube, id) = illumination(&files, &inst, false).unwrap();
        assert_eq!(id, cluster);
        for (got, want) in point.into_iter().zip(expected) {
            assert!((got - want).abs() < 1e-5, "{point:?} != {expected:?}");
        }
        let mut colour = [0.; 3];
        colour[channel] = 1.;
        for face in cube {
            for (got, want) in face.into_iter().zip(colour) {
                assert!((got - want).abs() < 1e-5);
            }
        }
    }
}

#[test]
fn lamp_traces_clip_to_each_nested_split_in_both_directions() {
    let f = lamp_corner();
    for (a, b, clear) in [
        // At x=3 the first ray is already in front of y=-2; the second
        // reaches that plane only later. Checking the entire line on
        // both children incorrectly rejects the first ray too.
        ([-5., -6., 1.], [7., 6., 1.], true),
        ([-1., -10., 1.], [11., 2., 1.], false),
        ([6., 5., 2.], [5., -6., 3.], false),
        ([0., -8., 5.], [0., -4., 5.], true),
        ([6., -8., 5.], [6., -4., 5.], false),
    ] {
        assert_eq!(clear_lamp_path(&f, a, b), clear, "{a:?} -> {b:?}");
        assert_eq!(clear_lamp_path(&f, b, a), clear, "{b:?} -> {a:?}");
    }
}

#[test]
fn lamp_traces_fail_closed_on_incomplete_or_cyclic_paths() {
    let a = [9., 7., 0.];
    let b = [5., 3., 2.];
    assert!(clear_lamp_path(&lamp_corner(), a, b));
    for key in ["5", "1", "10"] {
        let mut f = lamp_corner();
        f.remove(key);
        assert!(!clear_lamp_path(&f, a, b), "absent lump {key}");
    }
    let mut f = lamp_corner();
    f.get_mut("5").unwrap().truncate(32);
    assert!(!clear_lamp_path(&f, a, b));
    let mut f = lamp_corner();
    // Both points stay on the front side of both planes: 0 -> 1 -> 0.
    f.get_mut("5").unwrap()[36..40].copy_from_slice(&0i32.to_le_bytes());
    assert!(!clear_lamp_path(&f, a, b));
}

#[test]
fn lamp_ambient_encoding_is_opt_in_and_never_marks_a_baked_job() {
    let inst = Instance {
        name: "lamp-test.mdl".into(),
        light_origin: None,
        pos: [0.; 3],
        angles: [0.; 3],
        scale: [1.; 3],
        clusters: vec![],
        train: None,
    };
    let meshes = [Mesh {
        material: 0,
        verts: vec![Vertex {
            colour: [0., 0., 1.],
            ..Vertex::default()
        }],
        indices: vec![],
        mesh_id: 0,
        bake_order: vec![],
    }];
    let vis = Pvs::default();
    let linear = [0.25, 0.5, 1.];
    // IEC sRGB values for 1/4, 1/2 and full scale. No lamp, sun or VHV.
    let encoded = [0.537_098_7, 0.735_357, 1.];
    for (versioned, ambient) in [(false, true), (false, false), (true, true)] {
        let mut files = lamp_corner();
        if versioned {
            files.insert("@version".into(), vec![20]);
        }
        if ambient {
            files.insert("56".into(), vec![0; 28]);
        }
        let lighting = Lighting {
            files: &files,
            vis: &vis,
            static_count: 0,
            sun: None,
            lights: &[],
        };
        let mut jobs = [Placement {
            id: 0,
            instance: &inst,
            meshes: &meshes,
            vertices: 1,
            cube: [linear; 6],
            probe: inst.pos,
            cluster: -1,
            baked: false,
        }];
        let mut out = [Vertex::default()];
        lighting.expand(&mut jobs, &mut out, 1).unwrap();
        let pinned = ambient && !versioned;
        assert!(!jobs[0].baked);
        assert_eq!(out[0].light[0] == -3., pinned);
        let want = if pinned { encoded } else { linear };
        for (got, expected) in out[0].colour.into_iter().zip(want) {
            assert!((got - expected).abs() < 1e-5, "{got} != {expected}");
        }
    }
}

#[test]
fn ambient_uses_byte_positions_and_inverse_square_in_a_flat_leaf() {
    // Leaf 1, sample indices 1..=2. X spans [-2, 4]; both other axes are flat.
    let mut leaves = vec![0; 64];
    leaves[40..42].copy_from_slice(&(-2i16).to_le_bytes());
    leaves[46..48].copy_from_slice(&4i16.to_le_bytes());
    let mut samples = vec![0; 28];
    for (rgb, x) in [([255, 0, 0, 0], 85), ([0, 255, 0, 0], 255)] {
        samples.extend(rgb.repeat(6));
        samples.extend([x, 133, 33, 0]);
    }
    let f = Files::from([
        ("@lightver".into(), vec![0]),
        ("10".into(), leaves),
        ("52".into(), vec![0, 0, 0, 0, 2, 0, 1, 0]),
        ("56".into(), samples),
    ]);
    // Samples at x=0,4. At x=1 the distance ratio is 1:3, so the
    // weight ratio is 9:1. A hit on the second must erase the first.
    for (x, red) in [(4., 0.), (1., 0.9), (0., 1.), (3., 0.1)] {
        for face in ambient(&f, 1, [x, 0., 0.]).unwrap() {
            for (got, want) in face.into_iter().zip([red, 1. - red, 0.]) {
                assert!((got - want).abs() < 1e-5, "x={x}, face={face:?}");
            }
        }
    }
}

#[test]
fn dynamic_lamps_keep_earlier_ties_and_fold_displaced_light_at_the_probe() {
    let mut f = lamp_corner();
    f.insert("@lightver".into(), vec![0]);
    f.insert("56".into(), vec![0; 28]);
    let lamp = |channel: usize, power: f32, z: f32| {
        let mut data = world_light(1, 1.);
        data[8..12].copy_from_slice(&z.to_le_bytes());
        data[12 + channel * 4..16 + channel * 4].copy_from_slice(&power.to_le_bytes());
        Lamp::read(&data, true).unwrap().unwrap()
    };
    // Last green displaces the later of two equal lights. The lamp at
    // z=6 is close to the vertex but outside the probe's reach of five.
    let lights = [
        lamp(0, 0.25, 4.),
        lamp(2, 0.25, 4.),
        lamp(1, 0.5, 4.),
        lamp(1, 0.5, 4.),
        lamp(1, 0.5, 4.),
        lamp(0, 4., 6.),
    ];
    let inst = Instance {
        name: "test.mdl".into(),
        pos: [0., 0., 2.],
        angles: [0.; 3],
        scale: [1.; 3],
        light_origin: None,
        clusters: vec![],
        train: None,
    };
    let vert = |z| Vertex {
        pos: [0., 0., z],
        colour: [0., 0., 1.],
        ..Vertex::default()
    };
    let meshes = [Mesh {
        material: 0,
        verts: vec![vert(0.), vert(-4.)],
        indices: vec![],
        mesh_id: 0,
        bake_order: vec![],
    }];
    let mut jobs = [Placement {
        id: 7,
        instance: &inst,
        meshes: &meshes,
        vertices: 2,
        cube: [[0.; 3]; 6],
        probe: [0.; 3],
        cluster: -1,
        baked: false,
    }];
    let mut out = [Vertex::default(); 2];
    Lighting {
        files: &f,
        vis: &Pvs::default(),
        static_count: 1,
        sun: None,
        lights: &lights,
    }
    .expand(&mut jobs, &mut out, 1)
    .unwrap();
    // Divisor 2-d+d²: d=2,6 for the four directly evaluated lights, d=4
    // for the blue ambient contribution. Even at d=6 selected lamps reach
    // the vertex. Only the probe determines eligibility.
    for (v, divisor) in out.iter().zip([4., 32.]) {
        assert_eq!(v.light[0], -3.);
        for (got, linear) in
            v.colour
                .into_iter()
                .zip([0.25f32 / divisor, 1.5 / divisor, 0.25 / 14.])
        {
            let want = 1.055 * linear.powf(1. / 2.4) - 0.055;
            assert!((got - want).abs() < 1e-5, "{got} != {want}");
        }
    }
}

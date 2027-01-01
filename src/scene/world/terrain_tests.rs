// SPDX-License-Identifier: GPL-2.0-or-later
// Geometry-only Source fixture. No materials, GPU, model decoder or map files.
fn terrain_quad(power: u8, flags: u32, contents: u32) -> crate::pack::Files {
    let mut f = crate::pack::Files::new();
    let n = 1usize << power;
    for (key, bytes) in [
        ("7", 56),
        ("14", 48),
        ("26", 176),
        ("33", 20 * (1 + (n + 1).pow(2))),
    ] {
        f.insert(key.into(), vec![0; bytes]);
    }
    f.insert(
        "3".into(),
        [0_f32, 0., 0., 0., 32., 0., 64., 32., 0., 64., 0., 0.]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect(),
    );
    // Reverse the storage direction of the second edge, not its winding.
    f.insert(
        "12".into(),
        [0_u16, 1, 2, 1, 2, 3, 3, 0]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect(),
    );
    f.insert(
        "13".into(),
        [0_i32, -1, 2, 3]
            .into_iter()
            .flat_map(i32::to_le_bytes)
            .collect(),
    );
    f.get_mut("14").unwrap()[44] = 1;
    f.get_mut("7").unwrap()[8] = 4;
    let d = f.get_mut("26").unwrap();
    d[..4].copy_from_slice(&64_f32.to_le_bytes());
    d[4..8].copy_from_slice(&32_f32.to_le_bytes()); // start at corner 2
    d[12] = 1; // unused leading displacement vertex
    d[20] = power;
    d[24..28].copy_from_slice(&flags.to_le_bytes());
    d[32..36].copy_from_slice(&contents.to_le_bytes());
    f
}

#[test]
fn terrain_rotates_the_grid_and_uses_the_rendered_diagonals() {
    let mut f = terrain_quad(1, 0, 1);
    let verts = f.get_mut("33").unwrap();
    // Top edge midpoint displaced horizontally; centre displaced vertically.
    for (sample, axis, distance) in [(1, 0, 5_f32), (4, 2, 17_f32)] {
        let p = &mut verts[20 * (1 + sample)..];
        p[4 * axis..4 * axis + 4].copy_from_slice(&1_f32.to_le_bytes());
        p[12..16].copy_from_slice(&distance.to_le_bytes());
    }
    let mut tris = Vec::new();
    crate::scene::terrain(&f, 1, |t, _, _| tris.push(t)).unwrap();
    // A power-1 grid is a fan: exactly one triangle per perimeter edge.
    // Check its topology independently of emission order and face winding.
    let rim = [
        [64., 32., 0.],
        [37., 32., 0.],
        [0., 32., 0.],
        [0., 16., 0.],
        [0., 0., 0.],
        [32., 0., 0.],
        [64., 0., 0.],
        [64., 16., 0.],
    ];
    assert_eq!(tris.len(), 8);
    for i in 0..8 {
        let wanted = [rim[i], rim[(i + 1) % 8], [32., 16., 17.]];
        assert!(
            tris.iter().any(|t| wanted.iter().all(|p| t.contains(p))),
            "{wanted:?}"
        );
    }
}

#[test]
fn terrain_passes_the_face_texinfo_and_dominant_blend_layer() {
    let mut f = terrain_quad(1, 0, 1);
    f.get_mut("7").unwrap()[10..12].copy_from_slice(&301_u16.to_le_bytes());
    for vert in f.get_mut("33").unwrap()[20..]
        .as_chunks_mut::<20>()
        .0
        .iter_mut()
        .take(4)
    {
        vert[16..20].copy_from_slice(&255f32.to_le_bytes());
    }
    let mut layers = [0; 2];
    crate::scene::terrain(&f, 1, |_, info, second| {
        assert_eq!(info, 301);
        layers[second as usize] += 1;
    })
    .unwrap();
    assert_eq!(layers, [5, 3]);
}

#[test]
fn terrain_hull_flags_are_not_legacy_min_tess_or_ray_flags() {
    // minTess bit 31 opts into flags. Bit 2 blocks hulls; bits 1 and 3
    // disable physics objects and rays, not the player's movement hull.
    for (flags, contents, mask, expected) in [
        (4, 1, 1, 32),
        (0x8000_000a, 1, 1, 32),
        (0x8000_0004, 1, 1, 0),
        (0x8000_000e, 1, 1, 0),
        (0, 0x20, 1, 0),
        (0, 0x10000, 0x10001, 32),
    ] {
        let mut count = 0;
        crate::scene::terrain(&terrain_quad(2, flags, contents), mask, |_, _, _| {
            count += 1
        })
        .unwrap();
        assert_eq!(
            count, expected,
            "flags {flags:#x}, contents {contents:#x}, mask {mask:#x}"
        );
    }
}

#[test]
fn terrain_grid_power_limits_and_short_vertex_lump() {
    for power in 1..=5 {
        let mut count = 0usize;
        crate::scene::terrain(&terrain_quad(power, 0, 1), 1, |_, _, _| count += 1).unwrap();
        assert_eq!(count, 2usize << (2 * power));
    }
    for bad in [0, 6, 255] {
        let mut f = terrain_quad(1, 0, 1);
        f.get_mut("26").unwrap()[20] = bad;
        let _ = crate::scene::terrain(&f, 1, |_, _, _| {
            panic!("invalid power {bad} generated a contact")
        });
    }
    let mut f = terrain_quad(2, 0, 1);
    f.get_mut("33").unwrap().truncate(25 * 20); // firstVert=1 leaves only 24/25
    assert!(crate::scene::terrain(&f, 1, |_, _, _| {}).is_err());
}

// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

#[test]
fn grid_uses_its_own_luxel_axes_in_a_non_square_atlas() {
    let patch = LightPatch {
        origin: [0.125, 0.5],
        span: [0.25, 0.125],
        extent: [32., 8.],
    };
    assert_eq!(patch.uv([0., 0.]), patch.origin);
    assert_eq!(patch.uv([1., 0.]), [0.375, 0.5]);
    assert_eq!(patch.uv([0., 1.]), [0.125, 0.625]);
    assert_eq!(patch.uv([1., 1.]), [0.375, 0.625]);
    // Ordinary faces still use their projected coordinates in local luxels.
    assert_eq!(patch.projected([8., 4.]), patch.uv([0.25, 0.5]));
    assert_eq!(patch.projected([-0.01, 8.1]), patch.uv([0., 1.]));
}

#[test]
fn displacement_follows_rotated_start_not_the_planar_projection() {
    // One power-2 quad. Its baked 7x3 samples start at corner 2, while the
    // texinfo light axes are zero. Lift the centre off the base plane.
    let mut f = Files::new();
    for (key, bytes) in [
        ("2", 32),
        ("4", 0),
        ("6", 72),
        ("7", 56),
        ("8", 7 * 3 * 4),
        ("10", 32),
        ("14", 48),
        ("15", 0),
        ("16", 2),
        ("26", 176),
        ("33", 25 * 20),
        ("44", 4),
        ("props", 12),
    ] {
        f.insert(key.into(), vec![0; bytes]);
    }
    f.insert("0".into(), b"{\n\"classname\" \"worldspawn\"\n}\n".to_vec());
    f.insert("43".into(), b"tools/toolswhite\0".to_vec());
    f.insert(
        "3".into(),
        [0_f32, 0., 0., 0., 32., 0., 64., 32., 0., 64., 0., 0.]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect(),
    );
    f.insert(
        "12".into(),
        [0_u16, 1, 1, 2, 2, 3, 3, 0]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect(),
    );
    f.insert(
        "13".into(),
        [0_u32, 1, 2, 3]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect(),
    );
    f.get_mut("14").unwrap()[44] = 1;
    f.get_mut("10").unwrap()[22] = 1;
    let face = f.get_mut("7").unwrap();
    face[8] = 4;
    face[36] = 6;
    face[40] = 2;
    let disp = f.get_mut("26").unwrap();
    disp[..4].copy_from_slice(&64_f32.to_le_bytes());
    disp[4..8].copy_from_slice(&32_f32.to_le_bytes());
    disp[20] = 2;
    let centre = &mut f.get_mut("33").unwrap()[12 * 20..];
    centre[8..12].copy_from_slice(&1_f32.to_le_bytes());
    centre[12..16].copy_from_slice(&17_f32.to_le_bytes());
    let scene = Scene::load(&f).unwrap();
    assert_eq!(scene.displacements, 1);
    let atlas = &scene.lib.textures[scene.atlas as usize];
    for (idx, pos, x, y) in [
        (0, [64., 32., 0.], 1.5, 2.5),
        (4, [0., 32., 0.], 7.5, 2.5),
        (12, [32., 16., 17.], 4.5, 3.5),
        (20, [64., 0., 0.], 1.5, 4.5),
        (24, [0.; 3], 7.5, 4.5),
    ] {
        let v = scene.vertices[idx];
        assert_eq!(v.pos, pos);
        assert!((v.light[0] * atlas.w as f32 - x).abs() < 1e-5);
        assert!((v.light[1] * atlas.h as f32 - y).abs() < 1e-5);
    }
}

#[test]
fn packed_patches_include_both_ends_and_repeat_their_gutter() {
    for n in 1..=257 {
        for stride in [1, 2, 4, 8, 16] {
            let packed = reduced(n, stride);
            let source = |i| source_sample(i, n, packed);
            assert_eq!(source(0), 0);
            assert_eq!(source(1), 0);
            assert_eq!(source(packed), n - 1);
            assert_eq!(source(packed + 1), n - 1);
            for i in 1..packed {
                assert!((1..=stride).contains(&(source(i + 1) - source(i))));
            }
        }
    }
}

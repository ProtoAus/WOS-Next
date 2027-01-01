// SPDX-License-Identifier: GPL-2.0-or-later
//! Synthetic loader oracles; no game installation, GPU, map or cache files.
use super::*;

fn atlas_input(w: usize, h: usize) -> Files {
    let mut faces = vec![0u8; 2 * 56];
    let mut info = vec![0u8; 2 * 72];
    info[72 + 64..72 + 68].copy_from_slice(&0x800u32.to_le_bytes());
    // An asymmetric, full-height patch and its directional neighbour.
    // A worker stripe cannot own the whole patch. Check all six exterior
    // rows (top/last sample, both guards and sentinel rows) independently.
    let mut light = Vec::new();
    for (i, width) in [w, 7].into_iter().enumerate() {
        let f = &mut faces[i * 56..];
        f[10] = i as u8;
        f[20..24].copy_from_slice(&(light.len() as u32).to_le_bytes());
        f[36..40].copy_from_slice(&((width - 1) as u32).to_le_bytes());
        f[40..44].copy_from_slice(&((h - 1) as u32).to_le_bytes());
        for y in 0..h {
            for x in 0..width {
                light.extend_from_slice(&[
                    if x % 2 == 0 { 255 } else { 0 },
                    if y % 3 == 0 { 255 } else { 0 },
                    255,
                    0,
                ]);
            }
        }
        if i == 1 {
            // All light in the second directional page, independent of RGB.
            for level in [0, 255, 0] {
                for _ in 0..width * h {
                    light.extend_from_slice(&[level, level, level, 0]);
                }
            }
        }
    }
    Files::from([("6".into(), info), ("7".into(), faces), ("8".into(), light)])
}

fn pixel(page: &Texture, x: usize, y: usize) -> &[u8] {
    let i = 4 * (y * page.w as usize + x);
    &page.levels[0][i..i + 3]
}

fn packed(page: &Texture, x: usize, y: usize) -> [u32; 4] {
    let i = 4 * (y * page.w as usize + x);
    let p = u32::from_le_bytes(page.levels[0][i..i + 4].try_into().unwrap());
    [p & 1023, (p >> 10) & 1023, (p >> 20) & 1023, p >> 30]
}

#[test]
fn ldr_atlas_keeps_channel_order_and_dilates_full_precision_edges() {
    let mut f = atlas_input(2, 2);
    // Flat patch; vary the channels independently at all four corners.
    f.get_mut("8").unwrap()[..16]
        .copy_from_slice(&[255, 0, 0, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 0, 0, 0]);
    f.insert("@hdr".into(), vec![1]);
    let (hdr, directions, patches) = lightmap(&f, 1).unwrap();
    // Equal-height patches are packed widest first. The 7x2 directional
    // neighbour and its two pads precede the 2x2 flat patch.
    assert_eq!(patches[0].unwrap().origin[0] * ATLAS as f32, 10.5);
    assert_eq!(pixel(&hdr, 0, 0), &[128; 3]);
    assert_eq!(pixel(&hdr, 10, 2), &[128, 0, 0]);
    assert_eq!(pixel(&hdr, 11, 2), &[0, 128, 0]);
    assert_eq!(pixel(&hdr, 10, 3), &[0, 0, 128]);
    assert_eq!(pixel(&hdr, 11, 3), &[0; 3]);
    assert_ne!(hdr.fmt, 100);
    f.remove("@hdr").unwrap();
    for workers in [1, 4] {
        let (ldr, direction, _) = lightmap(&f, workers).unwrap();
        assert_eq!(ldr.fmt, 100);
        assert_eq!(ldr.levels[0].len(), hdr.levels[0].len());
        assert_eq!(direction.fmt, directions.fmt);
        assert!(direction.levels == directions.levels);
        for x in [0, 3, 6, 8, ATLAS - 1] {
            assert_eq!(packed(&ldr, x, 0), [512, 512, 512, 3]);
        }
        let samples = [[528, 0, 0, 3], [0, 528, 0, 3], [0, 0, 528, 3], [0, 0, 0, 3]];
        for y in 1..=4 {
            for x in 0..=3 {
                let i = usize::from(x >= 2) + 2 * usize::from(y >= 3);
                assert_eq!(
                    packed(&ldr, x + 9, y),
                    samples[i],
                    "guard or pixel at {x},{y}"
                );
            }
            // Second face uses directional pages. Copy all four bytes, not
            // just the red byte or the uncorrected flat light.
            for x in 0..=8 {
                assert_eq!(
                    packed(&ldr, x, y),
                    packed(&ldr, x.clamp(1, 7), y.clamp(2, 3))
                );
                assert_eq!(packed(&ldr, x, y)[3], 3);
            }
        }
    }
}

#[test]
fn identical_flat_luxels_do_not_alias_directional_neighbours() {
    // Each 1x1 face has the same white sample. A flat face also has the
    // exact same trailing bytes as a bumped face with three black pages.
    let bake = |hdr: bool, cases: &[(bool, usize)]| {
        let mut f = atlas_input(1, 1);
        let mut faces = vec![0; cases.len() * 56];
        let mut light = vec![0; cases.len() * 16];
        for (i, &(bump, page)) in cases.iter().enumerate() {
            let face = &mut faces[56 * i..];
            face[10] = u8::from(bump);
            face[20..24].copy_from_slice(&((16 * i) as u32).to_le_bytes());
            let block = &mut light[16 * i..];
            block[..3].fill(255);
            if page != 0 {
                block[4 * page..4 * page + 3].fill(255);
            }
        }
        f.insert("7".into(), faces);
        f.insert("8".into(), light);
        if hdr {
            f.insert("@hdr".into(), vec![1]);
        }
        let (colour, direction, patches) = lightmap(&f, 1).unwrap();
        patches
            .into_iter()
            .map(|p| {
                let [u, v] = p.unwrap().origin;
                let x = (u * colour.w as f32) as usize;
                let y = (v * colour.h as f32) as usize;
                let i = 4 * (y * colour.w as usize + x);
                let texel = |t: &Texture| <[u8; 4]>::try_from(&t.levels[0][i..i + 4]).unwrap();
                (texel(&colour), texel(&direction))
            })
            .collect::<Vec<_>>()
    };
    let cases = [(false, 0), (true, 0), (true, 1), (true, 2), (true, 3)];
    for hdr in [false, true] {
        let isolated = cases.map(|case| bake(hdr, &[case])[0]);
        assert_eq!(isolated[0].0 == isolated[1].0, hdr);
        assert_eq!(&isolated[0].1[..3], &[85; 3]);
        for (i, (_, weights)) in isolated[2..].iter().enumerate() {
            let mut expected = [0; 3];
            expected[i] = 255;
            assert_eq!(&weights[..3], &expected);
        }
        // Same stripe, in both orders, including a repeated sample at the seam.
        let mut neighbours = cases.to_vec();
        neighbours.extend(cases.into_iter().rev());
        let mut expected = isolated.to_vec();
        expected.extend(isolated.into_iter().rev());
        assert_eq!(bake(hdr, &neighbours), expected, "hdr={hdr}");
    }
}

#[test]
fn reduced_lightmap_stripes_match_single_worker_through_the_last_guard() {
    // The wide patch forces 2:1 reduction. With eight workers, two-line
    // stripes split guard rows and leave the bottom guard in a job of its own.
    let mut f = atlas_input(4096, 67);
    for hdr in [false, true] {
        if hdr {
            f.insert("@hdr".into(), vec![1]);
        }
        let (flat, dir, patches) = lightmap(&f, 1).unwrap();
        assert_eq!(patches[0].unwrap().span[0], 2048. / ATLAS as f32);
        assert_eq!(flat.h, 37);
        let (parallel, normals, _) = lightmap(&f, 8).unwrap();
        assert!(parallel.levels == flat.levels);
        assert!(normals.levels == dir.levels);
    }
}

#[test]
fn parallel_atlas_preserves_every_byte_stripe_guard_and_uv() {
    let (w, h) = (1024, 521);
    let mut f = atlas_input(w, h);
    for hdr in [false, true] {
        if hdr {
            f.insert("@hdr".into(), vec![1]);
        }
        let (flat, dir, patches) = lightmap(&f, 1).unwrap();
        let (other, normals, parallel) = lightmap(&f, 4).unwrap();
        for (one, many) in [(&flat, &other), (&dir, &normals)] {
            assert_eq!((one.w, one.h, one.fmt), (many.w, many.h, many.fmt));
            assert_eq!(one.levels.len(), 1);
            // Avoid printing megabytes of bytes on a regression.
            assert!(one.levels == many.levels, "atlas data diverged");
        }
        assert_eq!(flat.h, (h + 3) as u32);
        assert_eq!(patches.len(), 2);
        assert_eq!(parallel.len(), 2);
        for (a, b) in patches.iter().zip(parallel) {
            let (a, b) = (a.unwrap(), b.unwrap());
            assert_eq!((a.origin, a.span, a.extent), (b.origin, b.span, b.extent));
        }
        if hdr {
            assert_eq!(pixel(&flat, 0, 0), &[128; 3]);
        } else {
            assert_eq!(packed(&flat, 0, 0), [512, 512, 512, 3]);
        }
        let p = patches[0].unwrap();
        assert_eq!(p.extent, [(w - 1) as f32, (h - 1) as f32]);
        assert_eq!(p.origin, [1.5 / flat.w as f32, 2.5 / flat.h as f32]);
        for y in 1..=h + 2 {
            let v = y.clamp(2, h + 1) - 2;
            for x in [0, 1, 2, 3, w - 1, w, w + 1] {
                let u = x.clamp(1, w) - 1;
                if hdr {
                    assert_eq!(
                        pixel(&flat, x, y),
                        &[
                            if u % 2 == 0 { 128 } else { 0 },
                            if v % 3 == 0 { 128 } else { 0 },
                            128
                        ]
                    );
                } else {
                    assert_eq!(
                        packed(&flat, x, y),
                        [
                            if u % 2 == 0 { 528 } else { 0 },
                            if v % 3 == 0 { 528 } else { 0 },
                            528,
                            3
                        ]
                    );
                }
                assert_eq!(pixel(&dir, x, y), &[85; 3]);
            }
            for x in [w + 2, w + 3, w + 8, w + 10] {
                assert_eq!(pixel(&dir, x, y), &[0, 255, 0]);
            }
        }
    }
}

#[test]
fn reject_bad_atlas_extents_and_truncated_direction_pages() {
    for workers in [1, 4] {
        let mut f = atlas_input(9, 3);
        f.get_mut("7").unwrap()[36..40].copy_from_slice(&16384u32.to_le_bytes());
        assert!(lightmap(&f, workers).is_err());
        let mut f = atlas_input(9, 3);
        f.get_mut("8").unwrap().pop();
        assert!(lightmap(&f, workers).is_err());
    }
}

fn triangle(scene: &mut Scene, material: usize, x: f32, cluster: i32, prop: bool) {
    let start = scene.indices.len();
    scene.indices.extend(start as u32..start as u32 + 3);
    scene.groups.push(Group {
        material,
        prop,
        sky_layer: false,
        clusters: vec![cluster],
        start,
        end: start + 3,
    });
    scene.bounds.push(frustum::Bound::from_box(
        [x - 1., 100., -1.],
        [x + 1., 100., 1.],
    ));
}

#[test]
fn cached_visibility_reorders_blends_without_losing_opaque_or_reviving_hidden_groups() {
    let mut s = Scene::menu();
    s.vis = Pvs::decode(&visibility_lump(2), 1).unwrap();
    s.cluster = 0;
    s.lib.materials = vec![
        Material::default(),
        Material {
            alpha: true,
            ..Default::default()
        },
        Material {
            additive: true,
            ..Default::default()
        },
    ];
    triangle(&mut s, 1, -12., 0, false);
    triangle(&mut s, 0, 0., 0, false);
    triangle(&mut s, 2, 12., 0, false);
    triangle(&mut s, 1, 24., 1, false); // hidden by PVS even on a cache hit
    // Both eyes fit one padded frustum. Keep the PVS locked but not blend order.
    let files = Files::new();
    for (x, changed, far, near) in [
        (-30., true, 6, 0),
        (-30., false, 6, 0),
        (-20., false, 6, 0),
        (30., true, 0, 6),
        (25., false, 0, 6),
        (-30., true, 6, 0),
    ] {
        let eye = [x, 0., 0.];
        let camera = Frustum::new(
            eye,
            [0., 1., 0.],
            [1., 0., 0.],
            [0., 0., 1.],
            1.,
            1.6,
            1920.,
        );
        assert_eq!(
            s.update(&files, eye, true, Layers::ALL, Some(camera))
                .unwrap(),
            changed,
            "x={x}"
        );
        assert_eq!(
            s.visible,
            [3, 4, 5, far, far + 1, far + 2, near, near + 1, near + 2]
        );
        let draws: Vec<_> = s
            .draws
            .iter()
            .map(|d| (d.first, d.count, d.alpha))
            .collect();
        let (a, b) = if x < 0. { (2, 1) } else { (1, 2) };
        assert_eq!(draws, [(0, 3, 0), (3, 3, a), (6, 3, b)]);
    }
}

#[test]
fn proximity_rebinds_only_the_texture_even_inside_one_visibility_cell() {
    let mut s = Scene::menu();
    s.cluster = 0;
    s.vis = Pvs::decode(&visibility_lump(1), 1).unwrap();
    let mut m = Material {
        mode: 14,
        alpha: true,
        diffuse: 6,
        ..Default::default()
    };
    m.surface.sequence = 4;
    m.surface.emission = [0.1, 0., 0., 3.];
    s.lib.materials = vec![m];
    triangle(&mut s, 0, 0., 0, false);
    let files = Files::new();
    for (distance, dirty, frame) in [
        (48., true, 3),
        (36., false, 3),
        (20., false, 2),
        (13., false, 1),
        (1., false, 0),
        (10., false, 1),
    ] {
        let eye = [0., 100. - distance, 0.];
        let camera = Frustum::new(
            eye,
            [0., 1., 0.],
            [1., 0., 0.],
            [0., 0., 1.],
            1.,
            1.6,
            1920.,
        );
        assert_eq!(
            s.update(&files, eye, true, Layers::ALL, Some(camera))
                .unwrap(),
            dirty
        );
        assert_eq!(s.visible, [0, 1, 2]);
        assert_eq!(s.draws.len(), 1);
        assert_eq!(s.draws[0].base, 6 + frame);
        assert_eq!(s.draws[0].second, 6 + frame);
    }
}

#[test]
fn void_suppresses_both_fogs_for_this_view_only() {
    let mut s = Scene::menu();
    s.atmosphere.world_fog = [0.3, 0.4, 0.5, 0.6];
    s.atmosphere.sky_fog = [0.7, 0.8, 0.9, 0.2];
    for cluster in [0, -1, 2] {
        s.cluster = cluster;
        let env = s.atmosphere_for_view([1., 0., 0.]);
        let (world, sky) = if cluster == -1 { (0., 0.) } else { (0.6, 0.2) };
        assert_eq!(env.world_fog, [0.3, 0.4, 0.5, world]);
        assert_eq!(env.sky_fog, [0.7, 0.8, 0.9, sky]);
    }
}

#[test]
fn face_culling_is_per_draw_and_honours_nocull() {
    let files = Files::from([
        (
            "materials/plain.vmt".into(),
            b"LightmappedGeneric { }".to_vec(),
        ),
        (
            "materials/both.vmt".into(),
            b"LightmappedGeneric { $nocull 1 }".to_vec(),
        ),
        // A pool has another face for the view from below, in the same place.
        ("materials/pool.vmt".into(), b"Water { }".to_vec()),
    ]);
    let mut s = Scene::menu();
    let plain = s.lib.get(&files, "plain").unwrap();
    let both = s.lib.get(&files, "both").unwrap();
    let pool = s.lib.get(&files, "pool").unwrap();
    triangle(&mut s, plain, 0., 0, false);
    triangle(&mut s, plain, 1., 0, true); // a model: the same rule
    triangle(&mut s, both, 2., 0, false);
    triangle(&mut s, pool, 3., 0, false);
    s.cluster = 0;
    let layers = Layers {
        particles: false,
        ..Layers::ALL
    };
    assert!(s.update(&files, [0.; 3], true, layers, None).unwrap());
    let flags: Vec<_> = s
        .draws
        .iter()
        .map(|d| (d.surface.params[0] as u32 >> 22) & 3)
        .collect();
    assert_eq!(flags, [2, 1, 2]); // bit 23: cull, bit 22: authored $nocull
    assert_eq!(s.draws[0].count, 6);
    assert_eq!(
        s.lib.materials[plain].surface.params[0] as u32 & (1 << 23),
        0
    );
}

#[test]
fn ice_models_keep_depth_and_come_before_what_blends_over_them() {
    let files = Files::from([
        ("materials/ice.vmt".into(), b"Refract { $model 1 }".to_vec()),
        (
            "materials/ramp.vmt".into(),
            b"VertexLitGeneric { $translucent 1 }".to_vec(),
        ),
    ]);
    let mut s = Scene::menu();
    let ice = s.lib.get(&files, "ice").unwrap();
    let ramp = s.lib.get(&files, "ramp").unwrap();
    // The middle of a long ramp can be farther away or nearer than the ice.
    for eye in [-30., 30.] {
        s.groups.clear();
        s.bounds.clear();
        s.indices.clear();
        triangle(&mut s, ramp, -12., 0, true);
        triangle(&mut s, ice, 0., 0, false); // a pane of the map
        triangle(&mut s, ice, 12., 0, true);
        s.cluster = 0;
        s.layers.particles = !s.layers.particles; // forget the last list
        let layers = Layers {
            particles: !s.layers.particles,
            ..Layers::ALL
        };
        assert!(s.update(&files, [eye, 0., 0.], true, layers, None).unwrap());
        let kinds: Vec<_> = s.draws.iter().map(|d| (d.mode, d.alpha)).collect();
        assert_eq!(kinds[0], (4, 3)); // the model, with depth
        assert_eq!(kinds.len(), 3);
        assert!(kinds.contains(&(4, 1)), "{kinds:?}");
        assert!(
            kinds.contains(&(s.lib.materials[ramp].mode, 1)),
            "{kinds:?}"
        );
        // The rest stays sorted from far to near.
        assert_eq!(
            s.visible[3..6],
            if eye < 0. { [3, 4, 5] } else { [0, 1, 2] }
        );
    }
}

fn visibility_lump(n: usize) -> Vec<u8> {
    // Every row sets only its own cluster. Rows have different lengths,
    // span 255-byte zero runs, and include a partial final byte.
    let mut v = vec![0; 4 + n * 8];
    v[..4].copy_from_slice(&(n as u32).to_le_bytes());
    for i in 0..n {
        let offset = v.len() as u32;
        v[4 + 8 * i..8 + 8 * i].copy_from_slice(&offset.to_le_bytes());
        let zeros = |out: &mut Vec<u8>, mut count: usize| {
            while count > 0 {
                let run = count.min(255);
                out.extend_from_slice(&[0, run as u8]);
                count -= run;
            }
        };
        zeros(&mut v, i / 8);
        v.push(1 << (i % 8));
        zeros(&mut v, n.div_ceil(8) - 1 - i / 8);
    }
    v
}

#[test]
fn candidates_match_the_full_scan_across_words_and_cluster_changes() {
    let mut s = Scene::menu();
    for id in 0..131 {
        triangle(&mut s, 0, id as f32, id % 3, false);
    }
    // Exercise the sign bit, a blank word, a group in multiple leaves, a
    // disabled span and always-visible geometry in the partial final word.
    s.groups[63].clusters = vec![2, 0];
    for g in &mut s.groups[64..128] {
        g.clusters = vec![1];
    }
    s.groups[128].end = s.groups[128].start;
    s.groups[129].clusters.clear();
    s.groups[130].clusters = vec![-1];
    for vis in [Pvs::default(), Pvs::decode(&visibility_lump(3), 1).unwrap()] {
        let mut candidates = selection::Candidates::default();
        for eye in [0, 0, 1, 2, -1, -2, 0, 3, i32::MAX, 1, i32::MIN, 2] {
            let reference = s.groups.iter().enumerate().filter_map(|(id, g)| {
                (g.start != g.end && g.clusters.iter().any(|&c| seen(&vis, eye, c))).then_some(id)
            });
            candidates.select(&s.groups, &vis, eye);
            assert!(candidates.groups().eq(reference), "eye {eye}");
        }
    }
}

#[test]
fn camera_turns_and_layer_changes_keep_testing_the_same_row() {
    let mut s = Scene::menu();
    s.vis = Pvs::decode(&visibility_lump(2), 1).unwrap();
    s.lib.materials.push(Material::default());
    triangle(&mut s, 0, -800., 0, false);
    triangle(&mut s, 0, 800., 0, true);
    triangle(&mut s, 0, 850., 1, false);
    let mut node = vec![0; 32];
    node[4..8].copy_from_slice(&(-1_i32).to_le_bytes());
    node[8..12].copy_from_slice(&(-2_i32).to_le_bytes());
    let mut plane = vec![0; 20];
    plane[4..8].copy_from_slice(&1_f32.to_le_bytes());
    let mut leaves = vec![0; 64];
    leaves[36] = 1;
    let files = Files::from([
        ("1".into(), plane),
        ("5".into(), node),
        ("10".into(), leaves),
    ]);
    for (side, facing, lock, props, expected) in [
        (1., -1., false, true, &[0, 1, 2][..]),
        (1., 1., false, true, &[3, 4, 5]),
        (1., 1., false, false, &[]),
        (-1., 1., true, true, &[3, 4, 5]),
        (-1., 1., false, true, &[6, 7, 8]),
        (1., 1., false, true, &[3, 4, 5]),
    ] {
        let eye = [0., side, 0.];
        let camera = Frustum::new(
            eye,
            [facing, 0., 0.],
            [0., -facing, 0.],
            [0., 0., 1.],
            1.,
            1.6,
            1920.,
        );
        let layers = Layers {
            props,
            ..Layers::ALL
        };
        assert!(s.update(&files, eye, lock, layers, Some(camera)).unwrap());
        assert_eq!(s.visible, expected);
    }
}

#[test]
fn pvs_parallel_identity_rle_and_fallback() {
    let n = 4099;
    let bytes = visibility_lump(n);
    let a = Pvs::decode(&bytes, 1).unwrap();
    let b = Pvs::decode(&bytes, 4).unwrap();
    assert_eq!(a.len(), n);
    assert!(a.data == b.data);
    for i in 0..n as i32 {
        assert!(seen(&b, i, i));
        assert!(!seen(&b, i, (i + 1) % n as i32));
    }
    assert!(seen(&b, -1, 42) && seen(&b, 23, n as i32));
    for workers in [1, 4] {
        for bytes in [&[][..], &32769u32.to_le_bytes()] {
            let empty = Pvs::decode(bytes, workers).unwrap();
            assert_eq!(empty.len(), 0);
            assert!(seen(&empty, 3, 5));
        }
        let mut truncated = bytes.clone();
        truncated.pop();
        assert!(Pvs::decode(&truncated, workers).is_err());
        let mut bad = visibility_lump(17);
        bad[4 + 17 * 8 + 2] = 0; // zero run length
        assert!(Pvs::decode(&bad, workers).is_err());
        let mut header = visibility_lump(1);
        header[4..8].copy_from_slice(&0u32.to_le_bytes());
        assert!(Pvs::decode(&header, workers).is_err());
        bad[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Pvs::decode(&bad, workers).is_err());
    }
}

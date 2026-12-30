// SPDX-License-Identifier: GPL-2.0-or-later
//! Synthetic Source entity data, no mounted assets or GPU required.
use super::*;

fn empty() -> (Scene, Files) {
    let scene = Scene {
        lib: Library::new(),
        atmosphere: Atmosphere::default(),
        turning: None,
        glows: Default::default(),
        lights: Default::default(),
        crowd: Default::default(),
        atlas: 0,
        vertices: vec![],
        indices: vec![],
        groups: vec![],
        bounds: vec![],
        frustum: None,
        emit: vec![],
        vis: Pvs::default(),
        cluster: -2,
        draws: vec![],
        transparent: vec![],
        opaque_end: (0, 0),
        opaque_dirty: true,
        sorted_eye: [0.; 3],
        visible: vec![],
        effects: vec![],
        sprite_count: 0,
        zones: Default::default(),
        trails: Default::default(),
        layers: Layers::ALL,
        mirrors: Default::default(),
        tree: Default::default(),
        rooms: vec![],
        props_drawn: 0,
        skipped_props: 0,
        displacements: 0,
        sky: 0,
        missing: Default::default(),
    };
    let mut node = vec![0; 32];
    node[4..12].fill(255); // either child points at leaf zero
    let files = Files::from([
        ("1".into(), vec![0; 20]),
        ("5".into(), node),
        ("10".into(), vec![0; 32]),
    ]);
    (scene, files)
}

fn stack() -> Entity<'static> {
    vec![
        ("classname", "env_smokestack"),
        ("origin", "3 -2 1"),
        ("Speed", "20"),
        ("jetlength", "30"),
        ("rate", "8"),
        ("SpreadSpeed", "0"),
        ("WindSpeed", "11"),
        ("WindAngle", "90"),
        ("rendercolor", "10 80 255"),
        ("renderamt", "64"),
    ]
}

#[test]
fn emitter_seed_count_velocity_visibility_and_batching() {
    let (mut scene, files) = empty();
    let mut off = stack();
    off.push(("initialstate", "0"));
    let fire = vec![
        ("classname", "env_fire"),
        ("origin", "30 12 10"),
        ("spawnflags", "6"), // lit, smokeless
    ];
    let mut disabled = fire.clone();
    disabled.push(("startdisabled", "1"));
    scene
        .emitters(&files, &[stack(), off, stack(), disabled, fire])
        .unwrap();
    assert_eq!(scene.groups.len(), 3);
    assert_eq!(scene.groups[0].material, scene.groups[1].material);
    assert_ne!(scene.groups[1].material, scene.groups[2].material);
    let smoke = scene.lib.materials[scene.groups[0].material];
    assert!(!smoke.additive && smoke.alpha);
    assert_eq!(smoke.surface.reflection[0], 64. / 255.);
    assert_eq!(
        &smoke.surface.detail_params[..3],
        &[10. / 255., 80. / 255., 1.]
    );
    assert!(scene.lib.materials[scene.groups[2].material].additive);
    assert_eq!(scene.groups[2].start, 2 * 12 * 6);
    for vertex in &scene.vertices[..2 * 12 * 4] {
        assert_eq!(vertex.pos, [3., -2., 1.]);
        assert_eq!(vertex.light[1], 1.5);
        assert!(vertex.colour[0].abs() < 0.00001);
        assert_eq!(&vertex.colour[1..], &[11., 20.]);
    }
    let texture = &scene.lib.textures[smoke.diffuse as usize];
    let mut side = texture.w as usize;
    for data in &texture.levels {
        assert_eq!(data.len(), side * side * 4);
        side /= 2;
    }
    assert_eq!(side, 0);
    scene.bounds = frustum::Bound::all(&scene, 1).unwrap();
    scene
        .update(&files, [0.; 3], false, Layers::ALL, None)
        .unwrap();
    assert_eq!(scene.sprite_count, 40);
    assert_eq!(scene.draws.len(), 2);
    let hidden = Layers {
        particles: false,
        ..Layers::ALL
    };
    scene.update(&files, [0.; 3], false, hidden, None).unwrap();
    assert_eq!(scene.sprite_count, 0);
    assert!(scene.draws.is_empty() && scene.visible.is_empty());
}

#[test]
fn smoke_is_separate_from_glow_and_does_not_perturb_other_seeds() {
    let render = |flags| {
        let (mut scene, files) = empty();
        let fire = vec![
            ("classname", "env_fire"),
            ("origin", "1 0 0"),
            ("spawnflags", flags),
            ("firesize", "64"),
        ];
        scene.emitters(&files, &[fire, stack()]).unwrap();
        scene
    };
    let bright = render("6");
    let smoky = render("4");
    assert_eq!(render("1").emit.len(), 1); // Infinite Duration is not Start On
    assert_eq!(bright.emit.len(), 2);
    assert_eq!(smoky.emit.len(), 3);
    assert_eq!(bright.lib.textures.len(), smoky.lib.textures.len());
    for (a, b) in bright.vertices.iter().zip(&smoky.vertices) {
        assert_eq!(
            (a.pos, a.light, a.colour, a.normal),
            (b.pos, b.light, b.colour, b.normal)
        );
    }
    let plume = &smoky.emit[2];
    let mat = smoky.lib.materials[plume.material];
    assert!(plume.origin[2] > 0. && plume.velocity[2] > 0.);
    assert!(mat.alpha && !mat.additive);
    assert_eq!(mat.surface.params[2], SMOKE);
    assert!(mat.surface.emission[0] < mat.surface.emission[1]);
    assert!(smoky.vertices.len() > bright.vertices.len());
}

#[test]
fn tiny_or_nan_fire_never_uploads_invalid_particle_lifetimes() {
    // Smallest positive f32: nonzero, but dividing by 64 rounds to zero.
    assert_eq!("1e-45".parse::<f32>().unwrap().to_bits(), 1);
    for size in ["1e-45", "1e-44", "NaN", "64"] {
        let (mut scene, files) = empty();
        let fire = vec![
            ("classname", "env_fire"),
            ("origin", "3 -2 1"),
            ("spawnflags", "4"),
            ("firesize", size),
        ];
        let result = scene.emitters(&files, &[fire]);
        if size == "64" {
            result.unwrap();
            assert!(!scene.vertices.is_empty());
        } else if result.is_err() {
            assert!(scene.vertices.is_empty() && scene.indices.is_empty());
        }
        // Inspect the actual shader inputs, including randomized ember speeds.
        for v in &scene.vertices {
            assert!(v.light[1] > 0. && v.light[1].is_finite(), "size={size}");
            assert!(v.colour.into_iter().all(f32::is_finite), "size={size}");
            assert!(v.pos.into_iter().all(f32::is_finite), "size={size}");
        }
    }
}

#[test]
fn invalid_or_excessive_emission_cannot_grow_geometry() {
    let (mut scene, files) = empty();
    let mut stack = stack();
    stack.iter_mut().find(|e| e.0 == "rate").unwrap().1 = "-1";
    scene.emitters(&files, &[stack.clone()]).unwrap();
    assert!(scene.vertices.is_empty() && scene.lib.materials.is_empty());
    stack.iter_mut().find(|e| e.0 == "rate").unwrap().1 = "4000";
    assert!(scene.emitters(&files, &vec![stack; 65]).is_err());
    assert!(scene.vertices.is_empty() && scene.indices.is_empty());
}

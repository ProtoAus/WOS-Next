// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU only. Reference each group directly, never via the cached bounds.
use super::*;

fn compare(scene: &Scene) {
    let reference: Vec<_> = scene
        .groups
        .iter()
        .map(|g| Bound::build(scene, g))
        .collect();
    for workers in [1, 4] {
        let got = Bound::all(scene, workers).unwrap();
        assert_eq!(got.len(), reference.len());
        for (i, (a, b)) in got.iter().zip(&reference).enumerate() {
            assert_eq!(
                a.centre.map(f32::to_bits),
                b.centre.map(f32::to_bits),
                "centre for group {i}, workers={workers}"
            );
            assert_eq!(
                a.radius.to_bits(),
                b.radius.to_bits(),
                "radius for group {i}, workers={workers}"
            );
        }
    }
}

#[test]
#[ignore = "requires the pinned local Anubis files; run under the game queue"]
fn anubis_bounds_match_each_scalar_group() {
    let files = crate::maps::open("surf_anubis").unwrap();
    let mut scene = Scene::load(&files).unwrap();
    assert!(scene.groups.len() > 1000);
    assert!(scene.groups.iter().any(|g| g.prop));
    assert!(scene.groups.iter().any(|g| !g.prop));
    compare(&scene);
    // Geometry and material indices stay fixed; previous sorted/cached results
    // would now have the wrong order. Also exercise a non-even chunk tail.
    scene.groups.reverse();
    scene.groups.truncate(scene.groups.len() / 4 * 4 - 1);
    compare(&scene);
}

#[test]
fn interleaved_static_empty_sky_sprite_and_weather_bounds() {
    let mut scene = Scene {
        lib: Library::default(),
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
        cluster: -1,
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
    compare(&scene);
    for mode in [0, 6, 12] {
        let mut m = Material {
            mode,
            ..Default::default()
        };
        m.surface.emission = [1., 3., -2., 0.];
        m.surface.params[1] = 80.;
        scene.lib.materials.push(m);
    }
    for i in 0..8195 {
        let x = (i - 4097) as f32;
        let first = scene.vertices.len() as u32;
        let start = scene.indices.len();
        let kind = i % 5;
        if kind != 1 {
            for pos in [[x, -2., 8.], [x + 6., 6., 8.], [x, 0., 8.]] {
                scene.vertices.push(Vertex {
                    pos,
                    light: [12., 5.],
                    colour: [8., -3., 2.],
                    normal: [0, 0, 127, i8::from(kind == 3)],
                    ..Default::default()
                });
            }
            scene.indices.extend([first + 2, first, first + 1]);
        }
        scene.groups.push(Group {
            material: match kind {
                2 => 1,
                4 => 2,
                _ => 0,
            },
            prop: false,
            sky_layer: false,
            clusters: vec![],
            start,
            end: scene.indices.len(),
        });
    }
    compare(&scene);
    let bounds = Bound::all(&scene, 4).unwrap();
    assert_eq!(bounds[0].centre, [-4094., 2., 8.]);
    assert_eq!(bounds[0].radius, 5.);
    assert_eq!(bounds[1].radius, f32::INFINITY);
    assert_eq!(bounds[2].radius, f32::INFINITY);
    assert_eq!(bounds[3].radius, 11.5); // 5 + half diagonal of 12 by 5
    assert!(bounds[4].radius > 500. && bounds[4].centre[2] < -400.);

    // Exercise the fallback for a bad seed and both later extrema inputs.
    for offset in 0..3 {
        let index = scene.indices[scene.groups[0].start + offset] as usize;
        let saved = scene.vertices[index].pos;
        for axis in 0..3 {
            scene.vertices[index].pos[axis] = f32::from_bits(0x7fc00080);
            compare(&scene);
            scene.vertices[index].pos = saved;
        }
    }
}

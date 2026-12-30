// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn beam(diffuse: u32) -> Scene {
    let mut s = Scene::menu();
    s.vertices.clear();
    s.lib.textures = (0..=diffuse)
        .map(|_| crate::material::Texture {
            w: 32,
            h: 64,
            fmt: 0,
            levels: vec![],
        })
        .collect();
    s.lib.materials.push(Material {
        diffuse,
        ..Default::default()
    });
    let mut surface = Surface::default();
    surface.params[1] = -1000.; // rises
    let system = System {
        path: String::new(),
        kind: Kind::Rope,
        surface,
        radius_curve: [1.; 4],
        life: [3.; 2],
        count: 24,
        rate: 8.,
        burst: false,
        origin: Default::default(),
        offset: Default::default(),
        local: Default::default(),
        drift: [0.; 3],
        jitter: 0.,
        shell: [0.; 2],
        bias: [1.; 3],
        radial: [0.; 2],
        texel: 64.,
        approximate: false,
    };
    let job = Job {
        system: 0,
        material: s.lib.materials.len() - 1,
        origin: [0.; 3],
        angles: [0.; 3],
        seed: 0,
        count: 23,
        output: vec![],
    };
    s.ribbon(&system, &job);
    s
}

#[test]
fn the_picture_runs_along_the_whole_ribbon() {
    let s = beam(1);
    assert_eq!(s.vertices.len(), 23 * 4);
    for v in &s.vertices {
        // One texel for 64 units, 64 rows: one picture for 4096 units.
        assert!((v.uv[1] - v.pos[2] / 4096.).abs() < 1e-5);
    }
    let top = s.vertices.iter().map(|v| v.pos[2]).fold(0., f32::max);
    assert!((top - 4500.).abs() < 0.1);
    // Neighbours share both the place and the row of the picture.
    for (a, b) in s.vertices.chunks(4).zip(s.vertices.chunks(4).skip(1)) {
        let end = a.iter().map(|v| v.uv[1]).fold(0., f32::max);
        let start = b.iter().map(|v| v.uv[1]).fold(f32::MAX, f32::min);
        assert_eq!(end, start);
    }
}

#[test]
fn a_ribbon_without_a_picture_keeps_its_plain_segments() {
    let s = beam(0);
    assert!(s.vertices.iter().all(|v| v.uv[1] == 0. || v.uv[1] == 1.));
}

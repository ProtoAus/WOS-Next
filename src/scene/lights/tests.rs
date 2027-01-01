// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

impl Lights {
    /// What shaders/lights.glsl looks at for a pixel at this place.
    fn at(&self, p: V) -> Vec<u32> {
        // SAFETY: written by sort_into_cells.
        let head = unsafe { self.grid.as_ptr().cast::<Head>().read_unaligned() };
        let mut out: Vec<_> = (head.loose..head.loose + head.count).collect();
        let list = |at: u32| {
            let first = (at >> 8) as usize;
            &self.lists[first..first + (at & 255) as usize]
        };
        let q: V = from_fn(|i| (p[i] - head.low[i]) * head.scale);
        if (0..3).all(|i| q[i] >= 0. && q[i] < head.size[i] as f32) {
            let b = q.map(|x| x as u32);
            let block = (b[2] * head.size[1] + b[1]) * head.size[0] + b[0];
            let at = size_of::<Head>() / 4 + 2 * block as usize;
            out.extend(list(self.grid[at]));
            let cells = self.grid[at + 1] as usize;
            if cells != 0 {
                let c = q.map(|x| (x.fract() * CELLS as f32) as usize);
                out.extend(list(
                    self.grid[cells + (c[2] * CELLS + c[1]) * CELLS + c[0]],
                ));
            }
        }
        out
    }
}
fn scattered(n: u32) -> impl Iterator<Item = [f32; 4]> {
    let mut seed = 7u32;
    (0..n).map(move |_| {
        from_fn(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32
        })
    })
}

#[test]
fn every_lamp_that_reaches_a_place_is_listed_there() {
    let mut lights = Lights::default();
    for [x, y, z, r] in scattered(400) {
        lights.lamps.push(Lamp {
            pos: [x * 30000. - 9000., y * 20000., z * 9000. - 8000.],
            // Some reach across blocks, most across a few cells.
            range: 40. + 9000. * r.powi(6),
            ..Default::default()
        });
    }
    lights.sort_into_cells(398).unwrap();
    let mut listed = 0;
    let mut lit = 0;
    for [x, y, z, _] in scattered(4000) {
        let p = [x * 40000. - 14000., y * 30000. - 5000., z * 14000. - 10000.];
        let here = lights.at(p);
        listed += here.len();
        for (id, l) in lights.lamps.iter().enumerate() {
            let d = add(p, scale(l.pos, -1.));
            if dot(d, d) < l.range * l.range {
                lit += 1;
                assert!(here.contains(&(id as u32)), "lamp {id} is missing at {p:?}");
            }
        }
    }
    assert!(
        lit > 1000 && listed < 4 * lit + 2 * 4000,
        "{listed} for {lit}"
    );
}

#[test]
fn loose_mask_uses_current_camera_and_sphere_not_just_centre() {
    let view = |sign| {
        Frustum::new(
            [0.; 3],
            [sign, 0., 0.],
            [0., -sign, 0.],
            [0., 0., 1.],
            1.,
            1.,
            1024.,
        )
    };
    let lit = Lamp {
        pos: [100., 0., 0.],
        range: 20.,
        ..Default::default()
    };
    let mut lights = Lights {
        lamps: vec![lit; 1 + LOOSE],
        ..Default::default()
    };
    lights.sort_into_cells(1).unwrap();
    // The grid is already on the device. The static prefix isn't in the mask.
    lights.grid.clear();
    lights.lamps[0].range = 0.;
    lights.lamps[1].range = 0.;
    lights.lamps[2].pos = [100., 120., 0.]; // part of its sphere still reaches the left edge
    lights.lamps[17].pos = [100., 150., 0.];
    lights.lamps[32].pos = [-100., 0., 0.];
    assert_eq!(lights.excluded(&view(1.)), 0x8001_0001);
    assert_eq!(lights.excluded(&view(-1.)), 0x7fff_ffff);
    assert!(lights.changed.is_empty());
    lights.set(32, lit);
    assert_eq!(lights.excluded(&view(1.)), 0x0001_0001);
    assert_eq!(lights.changed, 32..33);
}

#[test]
fn moving_lights_follow_the_pixel_not_the_cached_draw_list() {
    let view = Frustum::new(
        [0.; 3],
        [1., 0., 0.],
        [0., -1., 0.],
        [0., 0., 1.],
        1.,
        1.,
        1024.,
    );
    let mut lights = Lights {
        lamps: vec![Lamp::default(); 1 + LOOSE],
        ..Default::default()
    };
    // A static prefix, disabled holes, all four corners, and bit 31.
    lights.sort_into_cells(1).unwrap();
    lights.grid.clear();
    for (i, y, z) in [
        (1, 90., 90.),
        (2, -90., 90.),
        (17, 90., -90.),
        (32, -90., -90.),
    ] {
        lights.lamps[i] = Lamp {
            pos: [100., y, z],
            range: 4.,
            ..Default::default()
        };
    }
    let tiles = lights.tiles(&view, [1024; 2]);
    assert_eq!(tiles.columns[0] & tiles.rows[0], 1);
    assert_eq!(tiles.columns[15] & tiles.rows[0], 2);
    assert_eq!(tiles.columns[0] & tiles.rows[11], 1 << 16);
    assert_eq!(tiles.columns[15] & tiles.rows[11], 1 << 31);
    assert_eq!(tiles.columns[8] & tiles.rows[6], 0);
    assert!(lights.changed.is_empty());
    lights.set(32, lights.lamps[1]);
    let tiles = lights.tiles(&view, [1024; 2]);
    assert_eq!(tiles.columns[0] & tiles.rows[0], 0x8000_0001);
    assert_eq!(lights.changed, 32..33);
    // Skip indexing for a short list and for lamps covering every tile.
    lights.lamps[2].range = 0.;
    let short = lights.tiles(&view, [1024; 2]);
    assert_eq!(short.scale, [0.; 2]);
    assert_eq!(!short.excluded, 0x8001_0001);
    for lamp in &mut lights.lamps[1..] {
        lamp.range = 1000.;
    }
    let full = lights.tiles(&view, [1024; 2]);
    assert_eq!(full.scale, [0.; 2]);
    assert_eq!(full.excluded, 0);
}

#[test]
fn aligned_lamps_do_not_light_every_depth_of_a_tile() {
    let view = Frustum::new(
        [0.; 3],
        [1., 0., 0.],
        [0., -1., 0.],
        [0., 0., 1.],
        1.,
        1.,
        1024.,
    );
    let mut lights = Lights::default();
    for z in [20., 256., 1024., 4096., 32000.] {
        lights.lamps.push(Lamp {
            pos: [z, 0., 0.],
            range: 8.,
            ..Default::default()
        });
    }
    let tiles = lights.tiles(&view, [1024; 2]);
    let centre = tiles.columns[8] & tiles.rows[6];
    assert_eq!(centre, 0b11111);
    for (i, lamp) in lights.lamps.iter().enumerate() {
        // Both sides of a boundary must survive, including the outer slices.
        for z in [lamp.pos[0] - 7., lamp.pos[0] + 7.] {
            assert_eq!(centre & tiles.depths[slice(z)], 1 << i);
        }
    }
    assert_eq!(centre & tiles.depths[slice(2048.)], 0);
}

#[test]
fn both_sides_of_every_depth_boundary_keep_the_lamp() {
    let eye = [12_000., -8_000., 32_000.];
    let view = Frustum::new(
        eye,
        [0., 0., -1.],
        [0., -1., 0.],
        [1., 0., 0.],
        1.,
        1.,
        720.,
    );
    let mut lights = Lights::default();
    // Slot 0 reaches through the eye; the other 31 straddle the 31 edges.
    lights.lamps.push(Lamp {
        pos: add(eye, [0., 0., 1.]),
        range: 8.,
        ..Default::default()
    });
    let edges = (1..32).map(|i| f32::from_bits((113 * 4 + i) << 21));
    for w in edges.clone() {
        lights.lamps.push(Lamp {
            pos: add(eye, [0., 0., -1. / w]),
            range: 2.,
            ..Default::default()
        });
    }
    let tiles = lights.tiles(&view, [720; 2]);
    assert_ne!(tiles.depths[31] & 1, 0);
    for (i, w) in (1..32).zip(edges) {
        for inv in [w.next_down(), w, w.next_up()] {
            let bin = ((inv.to_bits() >> 21) - 113 * 4) as usize;
            assert_ne!(tiles.depths[bin] & (1 << i), 0);
        }
    }
}

#[test]
fn tiled_lamps_cover_every_lit_point_on_a_camera_ray() {
    let eye = [4100., -60., 800.];
    let (forward, right, up) = ([0., 0.8, -0.6], [1., 0., 0.], [0., 0.6, 0.8]);
    for (size, tx) in [([1279, 719], 1.2), ([900, 1600], 0.33), ([3840, 2160], 3.5)] {
        let [w, h] = size.map(|p| p as f32);
        let view = Frustum::new(eye, forward, right, up, tx, w / h, w);
        let point = |x: f32, y: f32, z: f32| {
            let ray = add(
                forward,
                add(
                    scale(right, (2. * x - 1.) * tx),
                    scale(up, (1. - 2. * y) * tx * h / w),
                ),
            );
            add(eye, scale(ray, z))
        };
        let mut lights = Lights::default();
        for [x, y, z, r] in scattered(LOOSE as u32) {
            lights.lamps.push(Lamp {
                pos: point(x, y, 2. + 2000. * z),
                range: 15. + 450. * r,
                ..Default::default()
            });
        }
        // Even a centre behind the eye can illuminate a visible point.
        lights.lamps[0].pos = point(0.5, 0.5, -2.);
        let tiles = lights.tiles(&view, size);
        let mut hits = 0;
        for [x, y, z, _] in scattered(4096) {
            let depth = 1. + 2500. * z;
            let p = point(x, y, depth);
            let bits = tiles.columns[(x * w * tiles.scale[0]) as usize]
                & tiles.rows[(y * h * tiles.scale[1]) as usize]
                & tiles.depths[slice(depth)];
            for (i, lamp) in lights.lamps.iter().enumerate() {
                let d = add(p, scale(lamp.pos, -1.));
                if dot(d, d) < lamp.range * lamp.range {
                    hits += 1;
                    assert_ne!(bits & (1 << i), 0, "missing {i} at {x},{y} in {size:?}");
                }
            }
        }
        assert!(hits > 100);
    }
}

#[test]
fn only_changed_lamps_are_sent_again() {
    let mut lights = Lights {
        lamps: vec![Lamp::default(); 5],
        carried: vec![4],
        ..Default::default()
    };
    lights.carry([1., 2., 30.]);
    assert_eq!(
        (lights.lamps[4].pos, lights.changed.clone()),
        ([1., 2., 14.], 4..5)
    );
    lights.changed = 0..0;
    lights.carry([1., 2., 30.]);
    assert!(lights.changed.is_empty());
    lights.set(
        1,
        Lamp {
            range: 9.,
            ..Default::default()
        },
    );
    lights.set(
        3,
        Lamp {
            range: 9.,
            ..Default::default()
        },
    );
    assert_eq!(lights.changed, 1..4);
}

#[test]
fn a_lamp_without_a_distance_ends_where_nobody_sees_it() {
    let lamp = |fall: V, r: f32| 256. / (fall[0] + r * (fall[1] + r * fall[2]));
    for fall in [[0., 0., 0.01], [1., 0.5, 0.], [2., 0.1, 0.002]] {
        let r = vanishes([1., 0.5, 0.2], fall);
        assert!((lamp(fall, r) - 1.).abs() < 0.01, "{fall:?} ends at {r}");
    }
    assert_eq!(vanishes([1.; 3], [1., 0., 0.]), 0.);
}

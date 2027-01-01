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
    lights.lamps[2].pos = [100., 120., 0.]; // part of its sphere still reaches the right edge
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

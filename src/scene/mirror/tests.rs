// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU only: the mirrored camera, which water it serves, and when it redraws.
use super::*;

pub(super) const SIZE: [u32; 2] = [1600, 1000];

fn quad(s: &mut Scene, material: usize, [x, y]: [f32; 2], half: f32, z: f32) {
    let first = s.vertices.len() as u32;
    let start = s.indices.len();
    for (i, j) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
        s.vertices.push(Vertex {
            pos: [x + i * half, y + j * half, z],
            normal: [0, 0, 127, 0],
            ..Default::default()
        });
    }
    // Source winding: clockwise from above.
    s.indices.extend([0, 2, 1, 0, 3, 2].map(|i| first + i));
    s.groups.push(Group {
        material,
        prop: false,
        sky_layer: false,
        clusters: vec![0],
        start,
        end: s.indices.len(),
    });
}
/// A small high pool, a large low one, and a roof over both.
pub(super) fn level() -> Scene {
    let mut s = Scene::empty(Library::new(), 0, Pvs::default(), Atmosphere::default());
    let base = s.lib.materials.len();
    for mode in [0, 3] {
        let mut m = Material {
            mode,
            alpha: mode == 3,
            ..Default::default()
        };
        m.surface.params[0] = (1 << 18) as f32;
        s.lib.materials.push(m);
    }
    quad(&mut s, base, [512., 0.], 900., 400.);
    quad(&mut s, base + 1, [512., 0.], 400., 0.);
    quad(&mut s, base + 1, [512., 300.], 40., 200.);
    s.bounds = Bound::all(&s, 1).unwrap();
    s.find_water();
    s.transparent = vec![(1, 0.), (2, 0.)];
    s
}
pub(super) fn eye(at: V) -> Frustum {
    let c = std::f32::consts::FRAC_1_SQRT_2;
    let (forward, up) = ([c, 0., -c], [c, 0., c]);
    Frustum::new(at, forward, [0., -1., 0.], up, 1., 1.6, SIZE[0] as f32)
}
fn place(f: &Frustum, p: V) -> V {
    let (at, forward, right, up, tx) = f.axes();
    let v = add(p, scale(at, -1.));
    let d = dot(v, forward);
    [
        dot(v, right) / (d * tx),
        dot(v, up) / (d * tx / f.aspect()),
        d,
    ]
}

#[test]
fn a_point_appears_where_its_reflection_does() {
    let view = eye([0., 0., 300.]);
    let mirrored = view.mirrored([0., 0., 1.], 20., 1.);
    for p in [[500., 90., 70.], [300., -200., 20.], [450., 10., 160.]] {
        let below = [p[0], p[1], 40. - p[2]];
        let (a, b) = (place(&view, below), place(&mirrored, p));
        // Left and right change places, so faces keep their winding.
        for (x, y) in [(a[0], -b[0]), (a[1], b[1]), (a[2] / 100., b[2] / 100.)] {
            assert!((x - y).abs() < 1e-3, "{a:?} {b:?}");
        }
    }
}
#[test]
fn the_near_plane_lies_on_the_water() {
    let mut s = level();
    let m = s.mirror(&eye([0., 0., 300.]), SIZE, 0., false);
    let near = m.view[4];
    let at = [m.view[0][0], m.view[0][1], m.view[0][2]];
    // Depth over distance, as in world.vert.
    let depth = |p: V| {
        let v = add(p, scale(at, -1.));
        dot(v, [near[0], near[1], near[2]]) + near[3]
    };
    // A few pixels of what is below stay in the picture: here 4.5 units.
    assert!(depth([500., 0., -SINK - 4.]) > 0.);
    assert!(depth([500., 0., -SINK - 5.]) < 0.);
    // Next to the eye, almost nothing.
    assert!(depth([10., 0., -SINK - 3.]) < 0.);
    assert!(depth([500., 0., -20.]) < 0.);
    assert!(depth([500., 0., 300.]) > 0.);
}
#[test]
fn the_largest_water_in_view_wins() {
    let mut s = level();
    assert_eq!(s.mirrors.pools.len(), 2);
    let (pool, r) = s.choose_pool(&eye([0., 0., 300.]), false).unwrap();
    assert_eq!(s.mirrors.pools[pool].dist, 0.);
    assert!(r[0] < r[2] && r[1] < r[3]);
    // From below, or looking away, there is nothing to mirror.
    assert!(s.choose_pool(&eye([0., 0., -50.]), false).is_none());
    assert!(s.choose_pool(&eye([4000., 0., 300.]), false).is_none());
}
#[test]
fn water_for_cubemaps_only_waits_for_the_setting() {
    let mut s = level();
    for m in &mut s.lib.materials {
        m.surface.params[0] = 0.;
    }
    s.find_water();
    let view = eye([0., 0., 300.]);
    assert_eq!(s.mirror(&view, SIZE, 0., false).redraw, 0);
    let m = s.mirror(&view, SIZE, 0., true);
    assert_eq!((m.redraw, m.look.eye[3]), (1, 2.));
}
#[test]
fn the_picture_shows_the_roof_but_no_water() {
    let mut s = level();
    let m = s.mirror(&eye([0., 0., 300.]), SIZE, 0., false);
    assert_eq!((m.count, m.indices, m.redraw, m.upload), (1, 6, 1, 1));
    assert_eq!(s.mirrors.draws[0].mode, 0);
    assert!(s.mirror_capacity() >= m.indices as usize);
}
#[test]
fn reflection_membership_follows_the_pool_not_the_eye() {
    let mut s = level();
    // The low pool sees cluster 0 and 1, the high pool just cluster 1.
    // Both should see the unclustered roof, never the water or the floor.
    s.groups[0].clusters = vec![-1];
    let material = s.groups[0].material;
    for (z, cluster) in [(350., 0), (80., 1), (350., 1), (-300., 0)] {
        quad(&mut s, material, [512., 0.], 30., z);
        s.groups.last_mut().unwrap().clusters = vec![cluster];
    }
    s.groups[5].prop = true;
    s.bounds = Bound::all(&s, 1).unwrap();
    s.find_water();
    s.mirrors.pools[0].seen = vec![0b11];
    s.mirrors.pools[1].seen = vec![0b10];
    // Force a collision in both directions.
    s.mirrors.candidates = vec![PoolMask::default()];
    s.cluster = 0;
    let mut draw = |pool: usize, props, x, expected: &[usize]| {
        s.layers.props = props;
        let level = &s.mirrors.pools[pool];
        let view = eye([x, 0., 500.]).mirrored(level.normal, level.dist, OVERSCAN);
        s.fill_mirror(pool, view, 800., false);
        let indices: Vec<_> = expected
            .iter()
            .flat_map(|&id| {
                let g = &s.groups[id];
                &s.indices[g.start..g.end]
            })
            .copied()
            .collect();
        assert_eq!(s.mirrors.visible, indices);
    };
    draw(0, false, 0., &[0, 3, 4]);
    draw(0, true, 0., &[0, 3, 4, 5]);
    draw(0, true, 3000., &[]); // same water, looking away from the whole scene
    draw(1, true, 0., &[0, 5]);
    draw(0, true, 0., &[0, 3, 4, 5]);
}

#[test]
fn masks_are_lazy_and_survive_only_while_the_scene_is_the_same() {
    let mut s = level();
    assert!(s.mirrors.candidates.is_empty());
    assert_eq!(s.reflection_slot(0), 0);
    assert_eq!(s.mirrors.candidates[1].pool, None);
    assert_eq!(s.reflection_slot(1), 1);
    s.forget_mirror(); // device lost, not a different level
    assert_eq!(s.mirrors.candidates[0].pool, Some(0));
    assert_eq!(s.mirrors.candidates[1].pool, Some(1));
    s.find_water();
    assert!(s.mirrors.candidates.is_empty());
}

#[test]
fn a_picture_is_kept_until_it_is_old_or_far_off() {
    let mut s = level();
    let drawn = |s: &mut Scene, at: V, every: f32| s.mirror(&eye(at), SIZE, every, false).redraw;
    assert_eq!(drawn(&mut s, [0., 0., 300.], 60.), 1);
    assert_eq!(drawn(&mut s, [10., 0., 300.], 60.), 0);
    assert_eq!(drawn(&mut s, [10., 0., 300.], 0.), 1);
    assert_eq!(drawn(&mut s, [10. + MOVE, 9., 300.], 60.), 1);
    s.forget_mirror();
    let m = s.mirror(&eye([80., 9., 300.]), SIZE, 60., false);
    // The new device has neither the picture nor the list.
    assert_eq!((m.redraw, m.upload), (1, 1));
}
#[test]
fn faces_that_pass_the_eye_keep_tight_bounds() {
    let view = eye([0., 0., 100.]);
    // One corner far behind the eye, the others in front on the right.
    let r = on_screen(
        &[[200., -60., 0.], [300., -60., 0.], [-900., -900., 0.]],
        &view,
    );
    let r = r.unwrap();
    assert!(r[0] > 0. && r[2] == 1., "{r:?}");
    assert!(
        on_screen(
            &[[-9., 0., 0.], [-90., 9., 0.], [-90., -9., 0.]],
            &eye([500., 0., 50.])
        )
        .is_none()
    );
}

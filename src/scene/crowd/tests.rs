// SPDX-License-Identifier: GPL-2.0-or-later
use super::{levels::ERRORS, *};

type Net = (Vec<Vertex>, Vec<u32>);
fn sub(a: V, b: V) -> V {
    add(a, scale(b, -1.))
}
fn vertex(pos: V, normal: V, uv: [f32; 2]) -> Vertex {
    Vertex {
        pos,
        uv,
        normal: pack_normal(normal),
        ..Default::default()
    }
}
/// A sheet of n by n squares, spanned by two edges.
fn sheet((verts, indices): &mut Net, corner: V, x: V, y: V, n: u32) {
    let first = verts.len() as u32;
    for j in 0..=n {
        for i in 0..=n {
            let [s, t] = [i, j].map(|k| k as f32 / n as f32);
            let pos = add(corner, add(scale(x, s), scale(y, t)));
            verts.push(vertex(pos, cross(x, y), [s, 2. * t]));
        }
    }
    for j in 0..n {
        for i in 0..n {
            let a = first + j * (n + 1) + i;
            indices.extend([a, a + 1, a + n + 2, a, a + n + 2, a + n + 1]);
        }
    }
}
fn cube(size: f32, n: u32) -> Net {
    let mut net = Net::default();
    let axis = |i: usize| -> V { from_fn(|k| if k == i { size } else { 0. }) };
    for i in 0..3 {
        let (x, y, z) = (axis(i), axis((i + 1) % 3), axis((i + 2) % 3));
        sheet(&mut net, [0.; 3], y, x, n);
        sheet(&mut net, z, x, y, n);
    }
    net
}
fn ball(radius: f32, n: u32) -> Net {
    let (mut verts, indices) = cube(2., n);
    for v in &mut verts {
        let out = add(v.pos, [-1.; 3]);
        let out = scale(out, dot(out, out).sqrt().recip());
        *v = vertex(scale(out, radius), out, [0.; 2]);
    }
    (verts, indices)
}
fn levels((verts, indices): &Net) -> Vec<Vec<u32>> {
    let mut out = vec![vec![]; ERRORS.len()];
    for part in super::levels::parts(verts, indices) {
        for (all, some) in out.iter_mut().zip(part.levels()) {
            all.extend(some);
        }
    }
    out
}
fn corners<'a>(verts: &'a [Vertex], indices: &'a [u32]) -> impl Iterator<Item = [V; 3]> + 'a {
    let tris = indices.as_chunks::<3>().0.iter();
    tris.map(|t| t.map(|i| verts[i as usize].pos))
}
fn area(verts: &[Vertex], indices: &[u32]) -> f32 {
    corners(verts, indices)
        .map(|[a, b, c]| {
            let n = cross(sub(b, a), sub(c, a));
            dot(n, n).sqrt() * 0.5
        })
        .sum()
}
/// Every edge goes there and back once: no hole and no crack.
fn closed(verts: &[Vertex], indices: &[u32]) -> bool {
    let mut edges = BTreeMap::new();
    for t in corners(verts, indices) {
        let t = t.map(|p| p.map(|x| (x + 0.).to_bits()));
        for k in 0..3 {
            *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
        }
    }
    edges
        .iter()
        .all(|(&(a, b), &n)| n == 1 && edges.get(&(b, a)) == Some(&1))
}

#[test]
fn what_is_flat_needs_only_its_outline() {
    let mut net = Net::default();
    sheet(&mut net, [3., 5., 7.], [64., 0., 16.], [0., 96., 0.], 8);
    let all = levels(&net);
    assert_eq!(all[0].len(), 6);
    assert!((area(&net.0, &all[0]) - area(&net.0, &net.1)).abs() < 0.1);
    // A box keeps its six sides.
    let net = cube(64., 4);
    let all = levels(&net);
    assert_eq!(all[0].len(), 36);
    for list in &all {
        assert!(closed(&net.0, list) && area(&net.0, list) > 6. * 64. * 64. - 1.);
    }
}

#[test]
fn a_picture_that_turns_round_in_the_middle_of_a_wall_stays() {
    let mut net = Net::default();
    sheet(&mut net, [0.; 3], [64., 0., 0.], [0., 64., 0.], 4);
    for v in &mut net.0 {
        v.uv[0] = 0.5 - (v.uv[0] - 0.5).abs();
    }
    // Two halves with two triangles each, down to the size of a square.
    let all = levels(&net);
    assert_eq!((all[0].len(), all[1].len()), (12, 12));
    let middle = |list: &[u32]| list.iter().any(|&i| net.0[i as usize].uv[0] == 0.5);
    assert!(middle(&all[0]) && middle(&all[1]));
}

/// A town of square towers with hard edges, in one colour all over.
fn town(n: i32, size: V) -> Net {
    let mut net = Net::default();
    let tall = |x: i32, y: i32| 1 + (x * x * 7 + y * y * 13 + x * y * 5) % 5;
    let full = |[x, y, z]: [i32; 3]| {
        (0..n).contains(&x) && (0..n).contains(&y) && (0..tall(x, y)).contains(&z)
    };
    let axis = |i: usize| -> V { from_fn(|k| if k == i { size[i] } else { 0. }) };
    for k in 0..n * n * 5 {
        let cell = [k % n, k / n % n, k / n / n];
        for i in (0..3).filter(|_| full(cell)) {
            let (x, y) = (axis((i + 1) % 3), axis((i + 2) % 3));
            let mut next = [cell; 2];
            next[0][i] -= 1;
            next[1][i] += 1;
            let low: V = from_fn(|k| cell[k] as f32 * size[k]);
            if !full(next[0]) {
                sheet(&mut net, low, y, x, 1);
            }
            if !full(next[1]) {
                sheet(&mut net, add(low, axis(i)), x, y, 1);
            }
        }
    }
    net.0.iter_mut().for_each(|v| v.uv = [0.; 2]);
    net
}
#[test]
fn a_side_keeps_its_light_when_it_gets_simpler() {
    for size in [[8., 8., 1.], [32., 32., 2.], [16., 16., 4.], [3., 3., 12.]] {
        let net = town(8, size);
        for (list, error) in levels(&net).iter().zip(ERRORS) {
            for t in list.as_chunks::<3>().0 {
                let v = t.map(|i| &net.0[i as usize]);
                let (x, y) = (sub(v[1].pos, v[0].pos), sub(v[2].pos, v[0].pos));
                let n = cross(x, y);
                let double = dot(n, n).sqrt();
                let long = [x, y, sub(x, y)].map(|e| dot(e, e).sqrt());
                let wide = double / long.into_iter().fold(0., f32::max);
                for v in v {
                    let own = from_fn(|i| f32::from(v.normal[i]) / 127.);
                    let turn = sub(own, scale(n, 1. / double));
                    let wrong = wide * dot(turn, turn).sqrt();
                    assert!(wrong < 3.5 * error, "{size:?}, error {error}: {wrong}");
                }
            }
        }
    }
}

#[test]
fn no_level_is_further_from_the_whole_than_it_may_be() {
    let net = ball(100., 24);
    let all = levels(&net);
    let mut last = usize::MAX;
    for (list, error) in all.iter().zip(ERRORS) {
        assert!(closed(&net.0, list), "error {error}");
        assert!(list.len() <= last);
        last = list.len();
        // How deep a flat face lies below the ball, at its middle.
        for t in corners(&net.0, list) {
            let middle = scale(add(add(t[0], t[1]), t[2]), 1. / 3.);
            let sag = 100. - dot(middle, middle).sqrt();
            assert!(sag <= error.max(0.3) * 1.5, "{sag} at {error}");
        }
    }
    assert!(all[3].len() * 10 < net.1.len(), "{}", all[3].len());
}

#[test]
fn both_sides_of_a_sheet_and_loose_bits_get_simpler_too() {
    let (x, y) = ([64., 0., 0.], [0., 64., 0.]);
    let mut net = Net::default();
    sheet(&mut net, [0.; 3], x, y, 4);
    sheet(&mut net, [0.; 3], y, x, 4);
    assert_eq!(levels(&net)[0].len(), 12);
    // A thing of less than a unit is gone where a unit may be missing.
    let mut net = cube(64., 1);
    sheet(&mut net, [200., 0., 0.], [0.5, 0., 0.], [0., 0.5, 0.], 1);
    let counts: Vec<_> = levels(&net).iter().map(Vec::len).collect();
    assert_eq!(counts, [42, 42, 36, 36, 36]);
}

#[test]
fn far_copies_are_drawn_after_near_ones_and_with_fewer_triangles() {
    let mut s = Scene::menu();
    s.lib.materials.push(Material::default());
    let (verts, indices) = ball(100., 24);
    s.vertices.extend(verts);
    let at = |x: f32| Place::new([x, 0., 0.], [0.; 3], [1.; 3]);
    // The last one is behind the viewer.
    let copies = vec![at(60000.), at(400.), at(9000.), at(500.), at(-5000.)];
    let material = s.lib.materials.len() - 1;
    let meshes = vec![(material, indices, 1)];
    s.crowd.add(&meshes, ([0.; 3], 100.), copies);
    s.crowd.finish(&s.vertices).unwrap();
    let (x, y, z) = ([1., 0., 0.], [0., -1., 0.], [0., 0., 1.]);
    s.frustum = Some(frustum::Frustum::new([0.; 3], x, y, z, 1., 1.6, 1920.));
    s.gather([0.; 3], true);
    assert_eq!(s.crowd.picks, [1, 3, 2, 0]);
    let herds = &s.crowd.herds;
    assert_eq!(
        herds.iter().map(|h| h.copies).collect::<Vec<_>>(),
        [2, 1, 1]
    );
    assert_eq!(herds.iter().map(|h| h.from).collect::<Vec<_>>(), [0, 2, 3]);
    assert!(herds.is_sorted_by(|a, b| a.draw.count > b.draw.count));
    // Complete fog hides the farthest. Thin fog hides nothing, and neither
    // does fog that the material does not take.
    s.cluster = 0;
    s.atmosphere.world_range = [1000., 1. / 7000., 0., 0.];
    s.atmosphere.world_fog[3] = 0.9;
    s.gather([0.; 3], true);
    assert_eq!(s.crowd.picks, [1, 3, 2, 0]);
    s.atmosphere.world_fog[3] = 1.;
    s.gather([0.; 3], true);
    assert_eq!(s.crowd.picks, [1, 3]);
    s.lib.materials[material].surface.params[0] = NO_FOG as f32;
    s.gather([0.; 3], true);
    assert_eq!(s.crowd.picks, [1, 3, 2, 0]);
    s.gather([0.; 3], false);
    assert!(s.crowd.picks.is_empty() && s.crowd.herds.is_empty());
}

#[test]
fn a_train_takes_its_copies_along_and_only_those_are_sent_again() {
    let mut crowd = Crowd::default();
    let (verts, indices) = cube(8., 1);
    let meshes = vec![(0, indices, 0)];
    let at = |x: f32| Place::new([x, 0., 0.], [0.; 3], [1.; 3]);
    crowd.add_rider(3, meshes.clone(), at(5.));
    crowd.add(&meshes, ([4.; 3], 7.), vec![at(1.), at(2.)]);
    crowd.finish(&verts).unwrap();
    assert_eq!(crowd.places, [at(1.), at(2.), at(5.)]);
    crowd.follow([(3, [0.; 3])].into_iter());
    assert!(crowd.changed.is_empty());
    crowd.follow([(2, [9.; 3]), (3, [10., 0., 0.])].into_iter());
    assert_eq!((crowd.places[2], crowd.changed.clone()), (at(15.), 2..3));
}

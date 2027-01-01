// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::rider::rig::sample;

// Independent reference: read the original index stream, transform all
// detailed vertices like the renderer and intersect planes in pose space.
struct Face {
    bone: usize,
    vertices: [V; 3],
    normal: V,
}
fn faces(pose: &Pose) -> Vec<Face> {
    let mut vertices = Vec::new();
    let end = 16 + 12 * 2864;
    for vertex in ASSET[16..end].as_chunks::<12>().0 {
        let value = |i| i16::from_le_bytes([vertex[i], vertex[i + 1]]);
        let p = [0, 2, 4].map(|k| value(k) as f32 / 512.);
        let bone = value(6) as usize;
        vertices.push((bone, pose[bone].transform(p).map(f64::from)));
    }
    ASSET[end..end + 3948 * 2]
        .as_chunks::<6>()
        .0
        .iter()
        .map(|face| {
            let [(bone, a), (_, b), (_, c)] =
                [0, 2, 4].map(|i| vertices[u16::from_le_bytes([face[i], face[i + 1]]) as usize]);
            Face {
                bone,
                vertices: [a, b, c],
                normal: cross(sub(b, a), sub(c, a)),
            }
        })
        .collect()
}

fn brute(faces: &[Face], origin: [f32; 3], dir: [f32; 3]) -> Option<(usize, f64)> {
    let o = origin.map(f64::from);
    let d = dir.map(f64::from);
    let length = dot(d, d).sqrt();
    let mut best = None;
    'face: for face in faces {
        let v = face.vertices;
        let n = face.normal;
        let t = dot(n, sub(v[0], o)) / dot(n, d);
        if !(t >= 0. && t.is_finite() && best.is_none_or(|(_, b)| t < b)) {
            continue;
        }
        let p = along(o, d, t);
        for i in 0..3 {
            if dot(cross(sub(v[(i + 1) % 3], v[i]), sub(p, v[i])), n) < 0. {
                continue 'face;
            }
        }
        best = Some((face.bone, t));
    }
    best.map(|(bone, t)| (bone, t * length))
}

#[test]
fn precise_matches_transformed_mesh_across_keys_and_transitions() {
    let mut seed = 237u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed as f32 / u32::MAX as f32 * 2. - 1.
    };
    let mut count = [0; 17];
    let mut misses = 0;
    for key in 0..35 {
        let next = match key {
            6 | 15 | 21 | 27 | 33 => key - 5,
            7 => 34,
            _ => (key + 1) % 35,
        };
        for blend in [0., 0.37] {
            let pose = sample([key as f32, next as f32, blend]);
            let faces = faces(&pose);
            for i in 0..48 {
                let target = if i < 34 {
                    pose[i % 17].pos()
                } else {
                    [0., 0., 34.]
                };
                let spread = if i < 34 { 2. } else { 30. };
                let offset = [random() * 125., random() * 125., random() * 80.];
                let origin = std::array::from_fn(|k| target[k] + offset[k]);
                let dir = offset.map(|x| random() * spread - x);
                let expected = brute(&faces, origin, dir);
                let actual = trace(&pose, origin, dir, 512., true);
                assert_eq!(
                    actual.map(|h| h.bone),
                    expected.map(|(j, _)| j),
                    "key {key}, blend {blend}, ray {i}: {actual:?} vs {expected:?}"
                );
                if let (Some(h), Some((j, t))) = (actual, expected) {
                    count[j] += 1;
                    // Reference vertices were rounded to f32 *after* posing.
                    assert!((h.distance as f64 - t).abs() < 0.001, "{h:?} vs {t}");
                    let n = h.normal.map(f64::from);
                    assert!((dot(n, n) - 1.).abs() < 0.00001);
                    assert!(dot(n, dir.map(f64::from)) <= 0.00001);
                } else {
                    misses += 1;
                }
            }
        }
    }
    assert!(misses > 100);
    for (bone, hits) in count.into_iter().enumerate() {
        assert_eq!(hits > 0, proxy(bone).is_some(), "bone {bone}");
    }
}

fn isolated(bone: usize) -> Pose {
    let mut pose = [Joint::new([0., 0., 0., 1.], [200., 200., 200.]); 17];
    pose[bone] = Joint::default();
    pose
}

#[test]
fn capsule_side_poles_seam_inside_and_grazing() {
    let pose = isolated(11);
    for (o, d, t) in [
        ([-10., 0., -3.], [2., 0., 0.], 6.8),
        ([0., 0., 10.], [0., 0., -1.], 5.65),
        ([0., 0., -20.], [0., 0., 0.5], 10.),
        ([0., 0., 0.], [0., 0., 2.], 4.35),
        ([0., 0., -3.], [1., 0., 0.], 3.2),
        ([-32000., 0., 0.], [1., 0., 0.], 31996.8),
    ] {
        let hit = trace(&pose, o, d, 40000., false).unwrap();
        assert_eq!(hit.bone, 11);
        assert!((hit.distance - t).abs() < 0.0001, "{hit:?} vs {t}");
        assert!(dot(hit.normal.map(f64::from), d.map(f64::from)) <= 0.);
    }
    let ray = Ray {
        o: [-5., 2., 1.],
        d: [1., 0., 0.],
    };
    assert_eq!(ray.capsule(0., -1., 1., 2., 5.), Some((5., [0., 2., 0.])));
    assert!(ray.capsule(0., -1., 1., 1.999, 5.).is_none());
}

#[test]
fn inclusive_range_parallel_slabs_and_thin_corner() {
    let pose = isolated(10);
    let down = [0., 0., -1.];
    for (precise, height) in [(false, 6.), (true, 3225. / 512.)] {
        let d = 10. - height;
        let o = [0., 0., 10.];
        assert_eq!(trace(&pose, o, down, d, precise).unwrap().distance, d);
        assert!(trace(&pose, o, down, d - 0.001, precise).is_none());
    }
    // Helmet bevel: the oriented proxy and the detailed surface differ.
    let o = [5.8, 5.8, 10.];
    assert!(trace(&pose, o, down, 20., false).is_some());
    assert!(trace(&pose, o, down, 20., true).is_none());
}

#[test]
fn box_and_mesh_respect_occlusion_inside_and_nearest_bone() {
    let mut pose = isolated(10);
    for precise in [false, true] {
        let d = [-1., 0., 0.];
        let o = [20., 0., 0.];
        let h = trace(&pose, o, d, 30., precise).unwrap();
        assert_eq!(h.bone, 10);
        assert!(trace(&pose, o, d, h.distance - 0.01, precise).is_none());
        let exit = trace(&pose, [0.; 3], d, 10., precise).unwrap();
        assert!(exit.distance > 4. && exit.normal[0] > 0.8);
        assert!(trace(&pose, [0.; 3], d, 2., precise).is_none());
        assert!(trace(&pose, [20., 8., 0.], d, 30., precise).is_none());
        pose[16] = Joint::new([0., 0., 0., 1.], [11., 0., 2.]);
        assert_eq!(trace(&pose, o, d, 30., precise).unwrap().bone, 16);
        pose[13] = pose[16];
        assert_eq!(trace(&pose, o, d, 30., precise).unwrap().bone, 13);
        pose[13] = pose[8];
        pose[16] = pose[8];
    }
}

#[test]
fn detailed_surface_outside_capsule_and_shared_edge() {
    let pose = isolated(11);
    let o = [10., 3.6, 0.];
    let d = [-1., 0., 0.];
    assert!(trace(&pose, o, d, 20., false).is_none());
    assert_eq!(trace(&pose, o, d, 20., true).unwrap().bone, 11);
    let part = &mesh()[11];
    // Aim perpendicularly at the exact midpoint of a quantized edge.
    let tri = &part.triangles[0];
    let p = along(tri.a, tri.ab, 0.5);
    let n = cross(tri.ab, tri.ac);
    let n = n.map(|x| x / dot(n, n).sqrt());
    let ray = Ray {
        o: along(p, n, -0.01),
        d: n,
    };
    let (t, _) = part.trace(ray, 0.02).unwrap();
    assert!((t - 0.01).abs() < 1e-8);
}

#[test]
fn invalid_queries_and_poses_are_rejected() {
    let extreme = trace(
        &isolated(11),
        [f32::MAX, 0., 0.],
        [-1., 0., 0.],
        f32::MAX,
        false,
    );
    assert!(extreme.is_none_or(|hit| hit.normal.into_iter().all(f32::is_finite)));
    let mut pose = isolated(7);
    let o = [20., 0., 5.];
    let d = [-1., 0., 0.];
    for precise in [false, true] {
        assert!(trace(&pose, o, d, 50., precise).is_some());
        assert!(trace(&pose, o, [0.; 3], 50., precise).is_none());
        for invalid in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            assert!(trace(&pose, [invalid, 0., 0.], d, 50., precise).is_none());
            assert!(trace(&pose, o, [-1., invalid, 0.], 50., precise).is_none());
        }
        for limit in [f32::NAN, f32::INFINITY, 0., -1.] {
            assert!(trace(&pose, o, d, limit, precise).is_none());
        }
        pose[16].p[0] = f32::NAN;
        assert!(trace(&pose, o, d, 50., precise).is_none());
        pose[16] = pose[8];
        pose[16].q = [0.; 4];
        assert!(trace(&pose, o, d, 50., precise).is_none());
        pose[16] = pose[8];
    }
}

#[test]
fn debug_wires_cover_only_visible_parts() {
    let mut seen = [false; 17];
    lines(&sample([7., 34., 0.4]), |bone, a, b| {
        assert_ne!(a, b);
        assert!(a.into_iter().chain(b).all(f32::is_finite));
        seen[bone] = true;
    });
    for (bone, part) in mesh().iter().enumerate() {
        assert_eq!(seen[bone], !part.triangles.is_empty());
    }
}

#[test]
#[ignore = "run --release --ignored --nocapture --test-threads=1 for CPU timings"]
fn trace_31_targets() {
    use std::hint::black_box;
    use std::time::Instant;
    // One ray through 31 pre-sampled riders. No root culling, world tests or
    // best-distance sharing: measure only these part queries, warm cache.
    let poses: [Pose; 31] = std::array::from_fn(|i| sample([i as f32, i as f32 + 1., 0.35]));
    for aligned in [false, true] {
        let mut times = [Vec::new(), Vec::new()];
        let mut hits = [0; 2];
        for pass in 0..1100 {
            let offset = (pass % 15) as f32 - 7.;
            for mode in [pass % 2, 1 - pass % 2] {
                let start = Instant::now();
                let mut count = 0;
                for (i, pose) in poses.iter().enumerate() {
                    let y = offset + if aligned { 0. } else { (i as f32 - 15.) * 3. };
                    let origin = [100. + i as f32 * 50., y, 44.];
                    let hit = trace(black_box(pose), origin, [-1., 0., 0.], 2000., mode != 0);
                    count += usize::from(black_box(hit).is_some());
                }
                let elapsed = start.elapsed();
                if pass >= 100 {
                    times[mode].push(elapsed);
                    hits[mode] += count;
                }
            }
        }
        for (mode, mut times) in times.into_iter().enumerate() {
            times.sort_unstable();
            eprintln!(
                "31 targets aligned={aligned} precise={} hits={}/31000 p50={:?} p95={:?} p99={:?} max={:?}",
                mode != 0,
                hits[mode],
                times[499],
                times[949],
                times[989],
                times[999]
            );
        }
    }
}

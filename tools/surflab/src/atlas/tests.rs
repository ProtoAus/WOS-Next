// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
pub(super) fn rectangle(x: f64, y: f64, side: usize) -> Face {
    let plane = Plane {
        n: [0.8, 0., 0.6],
        d: 0.,
    };
    let bounds = [
        Plane {
            n: [1., 0., 0.],
            d: x + 80.,
        },
        Plane {
            n: [-1., 0., 0.],
            d: -x,
        },
        Plane {
            n: [0., 1., 0.],
            d: y + 80.,
        },
        Plane {
            n: [0., -1., 0.],
            d: -y,
        },
    ];
    Face::clip(plane, bounds.into_iter(), side).unwrap()
}
#[test]
fn bounded_directed_search_handles_cycles_and_disjoint_nodes() {
    let graph = [vec![1, 2], vec![0, 3], vec![3], vec![], vec![]]
        .into_iter()
        .map(|surface| Links {
            surface,
            near: vec![],
            random: vec![],
            count: 0,
        })
        .collect();
    let chart = Chart {
        atlas: Atlas::new(vec![]),
        graph,
        gates: vec![],
    };
    assert_eq!(chart.path(0, 3).unwrap(), Some(vec![0, 1, 3]));
    assert_eq!(chart.path(2, 2).unwrap(), Some(vec![2]));
    assert_eq!(chart.path(3, 0).unwrap(), None);
    assert_eq!(chart.path(0, 4).unwrap(), None);
    assert!(chart.path(0, 5).is_err());
}
#[test]
fn clips_plane_and_rejects_infinite_extensions() {
    let a = rectangle(0., 0., 1);
    assert!((a.area - 80. * 80. / 0.6).abs() < 1e-3);
    assert!((a.plane.support() - 12.8).abs() < 1e-6);
    let p = [46., 40., -40.];
    assert!(a.contact_error(p).unwrap() < 1e-4);
    assert!(a.contact_error([46., 500., -40.]).is_none());
    assert!(a.contact_error([46., 40., -29.]).is_none());
    assert!(a.contact_error([46., -11., -40.]).is_some()); // square hull overlaps at the edge
    assert!(Face::clip(a.plane, std::iter::empty(), 5).is_none());
}
#[test]
fn rejects_undersides_walkable_surfaces_and_tiny_slivers() {
    for n in [[0.8, 0., -0.6], [1., 0., 0.], [0., 0., 1.], [0., 0., 0.7]] {
        assert!(!Plane { n, d: 0. }.slope());
    }
    let plane = Plane {
        n: [0.8, 0., 0.6],
        d: 0.,
    };
    let bounds = [
        Plane {
            n: [1., 0., 0.],
            d: 0.2,
        },
        Plane {
            n: [-1., 0., 0.],
            d: 0.,
        },
        Plane {
            n: [0., 1., 0.],
            d: 0.2,
        },
        Plane {
            n: [0., -1., 0.],
            d: 0.,
        },
    ];
    assert!(Face::clip(plane, bounds.into_iter(), 8).is_none());
}
#[test]
fn merge_shared_edge_but_keep_corner_and_disjoint_faces() {
    let a = Atlas::new(vec![
        rectangle(0., 0., 0),
        rectangle(80., 0., 1),
        rectangle(160., 80., 2),
        rectangle(0., 400., 3),
    ]);
    assert_eq!(a.patches.len(), 3);
    assert_eq!(a.owner, [0, 0, 1, 2]);
    assert_eq!(Atlas::new(vec![]).inventory().len(), 0);
    assert!(
        Atlas::new(vec![rectangle(0., 0., 0)])
            .links(0)
            .surface
            .is_empty()
    );
}
#[test]
fn no_self_or_long_range_edges_and_exact_degree_bound() {
    let a = Atlas::new(
        (0..15)
            .map(|i| rectangle(0., if i == 14 { 20000. } else { 200. * i as f64 }, i))
            .collect(),
    );
    let links = a.links(0);
    assert_eq!(links.count, 13);
    assert_eq!(links.near, (1..=8).collect::<Vec<_>>());
    assert_eq!(links.surface, links.near);
    for row in [links.random, links.near, links.surface] {
        assert_eq!(row.len(), 8);
        assert!(row.iter().all(|&i| i > 0 && i < 14));
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! A synthetic room: six walls, with or without the sky for a ceiling.
use super::*;

const LOW: V = [-100., -200., 0.];
const HIGH: V = [300., 200., 128.];

fn room(sky: bool) -> Files {
    let (mut planes, mut nodes) = (vec![], vec![]);
    for i in 0..6 {
        let (k, high) = (i % 3, i < 3);
        let mut n = [0f32; 4];
        n[k] = 1.;
        n[3] = if high { HIGH[k] } else { LOW[k] };
        planes.extend(n.iter().flat_map(|v| v.to_le_bytes()));
        planes.extend([0; 4]);
        // Leaf 1 is solid, leaf 0 the room.
        let next = if i == 5 { !0 } else { i as i32 + 1 };
        let (front, back) = if high { (!1, next) } else { (next, !1) };
        for v in [i as i32, front, back] {
            nodes.extend(v.to_le_bytes());
        }
        nodes.extend([0; 20]);
    }
    let mut leaves = vec![0; 64];
    leaves[22] = 1; // one face
    leaves[32] = 1; // solid
    let mut points = vec![];
    for (x, y) in [
        (LOW[0], LOW[1]),
        (HIGH[0], LOW[1]),
        (HIGH[0], HIGH[1]),
        (LOW[0], HIGH[1]),
    ] {
        points.extend([x, y, HIGH[2]].iter().flat_map(|v| v.to_le_bytes()));
    }
    let mut face = vec![0; 56];
    face[8] = 4;
    let mut info = vec![0; 72];
    info[64] = if sky { 4 } else { 0 };
    let edges = [0u16, 1, 1, 2, 2, 3, 3, 0]
        .iter()
        .flat_map(|v| v.to_le_bytes());
    Files::from([
        ("1".into(), planes),
        ("3".into(), points),
        ("5".into(), nodes),
        ("6".into(), info),
        ("7".into(), face),
        ("10".into(), leaves),
        ("12".into(), edges.collect()),
        (
            "13".into(),
            (0..4i32).flat_map(|v| v.to_le_bytes()).collect(),
        ),
        ("16".into(), vec![0; 2]),
    ])
}
fn fit(f: &Files, at: V) -> Option<Room> {
    let tree = Tree::read(f).unwrap();
    Level::read(f, &tree).unwrap().room(at)
}

#[test]
fn a_plain_room_is_found_exactly() {
    let r = fit(&room(false), [40., -30., 50.]).unwrap();
    for k in 0..3 {
        assert!((r[0][k] - LOW[k]).abs() < 0.1, "{r:?}");
        assert!((r[1][k] - HIGH[k]).abs() < 0.1, "{r:?}");
    }
    assert_eq!((r[0][3], r[2]), (1., [40., -30., 50., 0.]));
}
#[test]
fn the_sky_is_no_ceiling() {
    let r = fit(&room(true), [40., -30., 50.]).unwrap();
    assert_eq!(r[1][2], FAR);
    assert!((r[0][2] - LOW[2]).abs() < 0.1);
    // A ray to the sky keeps its direction.
    let up = unit([0.1, 0.1, 1.]);
    let to = add(leave(&r, [0., 0., 1.], up), [-40., 30., -50.]);
    assert!(dot(unit(to), up) > 0.99, "{to:?}");
}
#[test]
fn a_cubemap_inside_a_wall_has_no_room() {
    assert!(fit(&room(false), [40., -30., 500.]).is_none());
}
#[test]
fn rooms_are_stored_by_texture() {
    let f = room(false);
    let mut s = Scene::empty(Library::new(), 0, Pvs::default(), Atmosphere::default());
    s.tree = Tree::read(&f).unwrap();
    for (name, id) in [("c40_-30_50", 7), ("c40_-30_500", 3), ("cubemapdefault", 9)] {
        s.lib
            .probes
            .insert(format!("materials/maps/x/{name}.vtf"), id);
    }
    s.find_rooms(&f, 2).unwrap();
    assert_eq!(s.rooms.len(), 8);
    let used: Vec<_> = (0..8).filter(|&i| s.rooms[i][0][3] > 0.).collect();
    assert_eq!(used, [7]);
}
#[test]
fn even_directions() {
    let sum = (0..LINES).fold([0.; 3], |s, i| add(s, spread(i, LINES)));
    assert!(dot(sum, sum) < 1., "{sum:?}");
}

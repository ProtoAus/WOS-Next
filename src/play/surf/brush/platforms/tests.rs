// SPDX-License-Identifier: GPL-2.0-or-later
// Synthetic world space, no map files, renderer or native assets.
use super::{Bounds, Hulls, Plane, Solid};
use crate::pack::Entity;
use crate::play::surf::{Event, spawn};
use crate::scene::V;

mod movement;
#[cfg(feature = "box3d")]
mod wreck;

type Tri = [V; 3];
type BoxSpec = (V, V, Option<usize>);

// Only this adapter needs access to the collision representation. Assertions
// below use the player's actual sweep and spawn decisions, not plane counts,
// tree ordering, internal bounds or the order of the ledge search.
fn world(triangles: &[Tri], boxes: &[BoxSpec]) -> Hulls {
    let mut world = Hulls::default();
    for triggers in [false, true] {
        let first = world.solids.len();
        for &(lo, hi, event) in boxes {
            if event.is_some() != triggers {
                continue;
            }
            let start = world.planes.len();
            for axis in 0..3 {
                for sign in [-1., 1.] {
                    let mut normal = [0.; 3];
                    normal[axis] = sign;
                    let dist = if sign < 0. { -lo[axis] } else { hi[axis] };
                    world.planes.push(Plane { normal, dist });
                    world.sounds.push(Default::default());
                }
            }
            world.solids.push(Solid {
                bounds: Bounds { lo, hi },
                start,
                end: start + 6,
                event,
                contents: super::SOLID,
                terrain: false,
            });
        }
        let count = world.solids.len() - first;
        if count != 0 {
            world.build(first, count);
        }
        if !triggers {
            world.event_root = world.nodes.len();
        }
    }
    let mut mesh = Hulls::default();
    for &tri in triangles {
        mesh.floor_triangle(tri, Default::default());
    }
    if !mesh.solids.is_empty() {
        mesh.build(0, mesh.solids.len());
        mesh.event_root = mesh.nodes.len();
        world.platforms = Some(Box::new(mesh));
    }
    world
}

fn deck(x: f32, z: f32) -> [Tri; 2] {
    let a = [x - 96., -96., z];
    let b = [x + 96., -96., z];
    let c = [x + 96., 96., z];
    let d = [x - 96., 96., z];
    [[a, b, c], [a, d, c]] // opposite winding, shared diagonal
}

fn start(origin: &str) -> Entity<'_> {
    vec![
        ("classname", "info_player_start"),
        ("origin", origin),
        ("angles", "-20 127 0"),
    ]
}

fn clear(h: &Hulls, a: V, b: V) {
    let hit = h.trace(a, b, 72.);
    assert!(!hit.stuck && hit.time == 1., "blocked {a:?} -> {b:?}");
}

#[test]
fn walk_across_either_winding_and_the_seam_without_invisible_walls() {
    let h = world(&deck(0., 12.), &[]);
    for x in [-60., 0., 60.] {
        for height in [54., 72.] {
            let hit = h.trace([x, 0., 44.], [x, 0., -20.], height);
            assert!(!hit.stuck && (hit.time - 0.5).abs() < 0.001);
            assert_eq!(hit.normal, [0., 0., 1.]);
        }
    }
    clear(&h, [-150., 0., 12.04], [150., 0., 12.04]);
    clear(&h, [150., 0., 12.], [-150., 0., 12.]);
    clear(&h, [0., 0., -8.], [0., 0., 30.]);
    clear(&h, [0., 0., -8.], [0., 0., -30.]);
    clear(&h, [0., 0., -8.], [0., 0., -8.]);
}

#[test]
fn land_only_where_the_swept_footprint_reaches_the_triangle() {
    let h = world(&[[[0., 0., 0.], [128., 0., 0.], [0., 128., 0.]]], &[]);
    // At (79,79) the near corner (63,63) reaches x+y <= 128. At
    // (81,81) the entire 32x32 player box misses even though inside the AABB.
    for p in [[79., 79.], [-15., 32.]] {
        let t = h.trace([p[0], p[1], 50.], [p[0], p[1], -50.], 72.);
        assert!(!t.stuck && (t.time - 0.5).abs() < 0.001);
    }
    clear(&h, [81., 81., 50.], [81., 81., -50.]);
    clear(&h, [-17., 32., 50.], [-17., 32., -50.]);
    // Neither endpoint overlaps. The feet pass through the interior at t=1/2.
    let hit = h.trace([-96., 32., 128.], [160., 32., -128.], 72.);
    assert!(!hit.stuck && (hit.time - 0.5).abs() < 0.001);
    // Crossing the same XY path *after* descending past the top is a miss.
    clear(&h, [-96., 32., 4.], [160., 32., -128.]);
}

#[test]
fn slope_uses_the_uphill_foot_corner_and_returns_an_upward_unit_normal() {
    // z = x / 2. At x=0 the highest supporting point under the feet is
    // x=16, z=8. A point ray instead of a player hull would land at z=0.
    let [a, b, c] = [[-128., -128., -64.], [128., -128., 64.], [0., 128., 0.]];
    for tri in [[a, b, c], [c, b, a]] {
        let h = world(&[tri], &[]);
        let hit = h.trace([0., 0., 32.], [0., 0., -32.], 72.);
        assert!(!hit.stuck && (32. - 64. * hit.time - 8.).abs() < 0.05);
        let [x, y, z] = hit.normal;
        assert!((x + 0.447214).abs() < 0.0001 && y.abs() < 0.0001);
        assert!((z - 0.894427).abs() < 0.0001);
        clear(&h, [0., 0., 0.], [0., 0., 50.]);
    }
}

#[test]
fn invalid_and_vertical_faces_do_not_mask_a_good_floor() {
    let mut tris = deck(0., 0.).to_vec();
    tris.extend([
        [[0., 0., 20.]; 3],
        [[0., 0., 10.], [10., 10., 10.], [20., 20., 10.]],
        [[0., -64., 0.], [0., 64., 0.], [0., 0., 128.]],
        [[-64., -64., 8.], [64., -64., 8.], [0., 64., f32::NAN]],
        [[-64., -64., 8.], [64., -64., 8.], [0., 64., f32::INFINITY]],
    ]);
    let h = world(&tris, &[]);
    clear(&h, [-40., 0., 16.], [40., 0., 16.]);
    let hit = h.trace([0., 0., 40.], [0., 0., -40.], 72.);
    assert!(!hit.stuck && (hit.time - 0.5).abs() < 0.001);
    assert_eq!(hit.normal, [0., 0., 1.]);
}

#[test]
fn nearest_of_stacked_mesh_and_world_brush_wins_in_either_order() {
    let mut tris: Vec<_> = [0., 32., -32., -64., -96.]
        .into_iter()
        .flat_map(|z| deck(0., z))
        .collect();
    for _ in 0..2 {
        for (top, expected) in [(16., 32.), (48., 48.)] {
            let h = world(&tris, &[([-64., -64., top - 8.], [64., 64., top], None)]);
            let hit = h.trace([0., 0., 96.], [0., 0., -160.], 72.);
            assert!(!hit.stuck && (96. - 256. * hit.time - expected).abs() < 0.05);
            assert_eq!(hit.normal, [0., 0., 1.]);
        }
        tris.reverse();
    }
}

#[test]
fn prefer_supported_authored_pose_over_air_or_a_steep_surf_ramp() {
    let starts = [start("0 0 80"), start("512 0 42")];
    let mut tris = deck(512., 0.).to_vec();
    for _ in 0..2 {
        let h = world(&tris, &[]);
        let p = spawn::choose(&h, &starts, &[], false).unwrap();
        assert_eq!(p.pos, [512., 0., 42.]); // do not snap a valid authored pose
        assert_eq!((p.pitch, p.yaw), (-20., 127.));
        tris.push([[-128., -128., -256.], [128., -128., 256.], [0., 128., 0.]]);
    }
}

#[test]
fn quarter_footprints_on_brush_and_mesh_edges_are_not_full_width() {
    let floor = ([-96., -96., -16.], [96., 96., 0.], None);
    for h in [world(&deck(0., 0.), &[]), world(&[], &[floor])] {
        for axis in [0, 1] {
            for sign in [-1., 1.] {
                let mut a = [0., 0., 2.];
                a[axis] = sign * 104.;
                let b = [a[0], a[1], -2.];
                let quarter = |direction: f32| {
                    let (mut lo, mut hi) = ([-16., -16., 0.], [0., 0., 62.]);
                    if direction > 0. {
                        lo[axis] = 0.;
                        hi[axis] = 16.;
                    }
                    h.sweep(a, b, lo, hi, false)
                };
                assert_eq!(quarter(sign).time, 1.);
                let contact = quarter(-sign);
                assert!(contact.time < 0.5 && contact.normal == [0., 0., 1.]);
            }
        }
    }
}

#[test]
fn teleport_underfoot_and_insufficient_headroom_disqualify_a_start() {
    let tris: Vec<_> = [0., 320., 640.]
        .into_iter()
        .flat_map(|x| deck(x, 0.))
        .collect();
    let h = world(
        &tris,
        &[
            ([-24., -24., -2.], [24., 24., 3.], Some(0)),
            ([280., -40., 65.], [360., 40., 108.], None),
        ],
    );
    let starts = [start("0 0 48"), start("320 0 1"), start("640 0 8")];
    let teleport = Event::Teleport {
        dest: Default::default(),
        mode: 0,
        speed: 0.,
        snap: false,
        turn: false,
        landmark: None,
    };
    let p = spawn::choose(&h, &starts, &[(123, teleport).into()], false).unwrap();
    assert_eq!(p.pos, [640., 0., 8.]);
    // A push volume isn't a teleport. The first spot is valid in that case.
    let p = spawn::choose(
        &h,
        &starts,
        &[(123, Event::Push([0., 0., 1.])).into()],
        false,
    )
    .unwrap();
    assert_eq!(p.pos, [0., 0., 48.]);
}

#[test]
fn deep_shaft_prefers_a_reachable_ledge_but_never_crosses_a_wall_to_get_there() {
    let starts = [start("0 0 24")];
    let ledge = deck(192., -512.);
    let h = world(&ledge, &[]);
    let p = spawn::choose(&h, &starts, &[], false).unwrap();
    assert!((p.pos[2] + 512.).abs() < 0.05 && (80. ..=304.).contains(&p.pos[0]));
    assert!(!h.trace(p.pos, p.pos, 72.).stuck);
    let blocked = world(&ledge, &[([32., -4096., -800.], [48., 4096., 256.], None)]);
    let p = spawn::choose(&blocked, &starts, &[], false).unwrap();
    assert_eq!(p.pos, [0., 0., 24.]); // intentional air start, not a teleport
}

#[test]
fn legacy_origin_adjustment_and_failure_when_there_is_no_clear_pose() {
    let starts = [start("bad pose"), start("0 0 44")];
    let h = world(&deck(0., 0.), &[]);
    assert_eq!(
        spawn::choose(&h, &starts, &[], true).unwrap().pos,
        [0., 0., 8.]
    );
    assert_eq!(
        spawn::choose(&h, &starts, &[], false).unwrap().pos,
        [0., 0., 44.]
    );
    let sealed = world(&[], &[([-64., -64., -256.], [64., 64., 256.], None)]);
    assert!(spawn::choose(&sealed, &starts, &[], false).is_err());
    assert!(spawn::choose(&h, &[], &[], false).is_err());
}
#[test]
fn strata_main_route_beats_the_respawn_room_only_when_safe() {
    let mut room = start("0 0 8");
    room.push(("targetname", "dest_respawn_main"));
    let destination = |name, origin| {
        vec![
            ("classname", "info_teleport_destination"),
            ("targetname", name),
            ("origin", origin),
            ("angles", "12 243 0"),
        ]
    };
    let bonus = destination("dest_start_bonus", "-512 0 16");
    let main = destination("dest_start_main", "512 0 24");
    // The room and bonus always have floors. Neither arbitrary destinations
    // nor an unsafe main route should displace the valid authored start.
    let base = [([-96., -96., -32.], [96., 96., 0.], None)];
    let bonus_floor = deck(-512., 0.);
    let floors: Vec<_> = bonus_floor.into_iter().chain(deck(512., 0.)).collect();
    let supported = world(&floors, &base);
    let void = world(&bonus_floor, &base);
    let sealed = world(
        &floors,
        &[base[0], ([448., -64., 0.], [576., 64., 192.], None)],
    );
    let loopback = world(
        &floors,
        &[base[0], ([480., -32., -2.], [544., 32., 3.], Some(0))],
    );
    let events = [(
        17,
        Event::Teleport {
            dest: Default::default(),
            mode: 0,
            speed: 0.,
            snap: false,
            turn: false,
            landmark: None,
        },
    )
        .into()];
    let mut ents = [room, bonus, main];
    for _ in 0..2 {
        let p = spawn::choose(&supported, &ents, &[], false).unwrap();
        assert_eq!((p.pos, p.pitch, p.yaw), ([512., 0., 24.], 12., 243.));
        for (label, h) in [
            ("void", &void),
            ("solid", &sealed),
            ("teleport at feet", &loopback),
        ] {
            let p = spawn::choose(h, &ents, &events, false).unwrap();
            assert_eq!(
                (p.pos, p.pitch, p.yaw),
                ([0., 0., 8.], -20., 127.),
                "{label}"
            );
        }
        ents.reverse();
    }
}

fn slabs(tris: &[[V; 3]]) -> Hulls {
    let mut h = Hulls::default();
    for t in tris {
        h.slab(*t, Default::default());
    }
    h.build(0, tris.len());
    h.event_root = h.nodes.len();
    h
}

#[test]
fn slabs_stop_a_rider_at_a_wall_but_not_beside_it() {
    // A wall in the plane y = 0, 200 wide and 200 high, solid towards +y.
    let (a, b) = ([-100., 0., 0.], [100., 0., 0.]);
    let (c, d) = ([100., 0., 200.], [-100., 0., 200.]);
    let h = slabs(&[[a, c, b], [a, d, c]]);
    let hull = ([-16., -16., 0.], [16., 16., 72.]);
    let ride = |x: f32, z: f32| h.sweep([x, -60., z], [x, 60., z], hull.0, hull.1, false);
    let hit = ride(20., 40.);
    assert!((hit.time - 44. / 120.).abs() < 0.01 && hit.normal[1] < -0.99);
    assert!(ride(120., 40.).time >= 1. && ride(20., 205.).time >= 1.);
}

#[test]
fn nobody_stands_on_the_air_in_front_of_an_overhang() {
    // The ridge in surf_demise that a scout hopped off, 5 units beside it.
    let ridge = [[-192., -5775., 12704.], [64., -5749., 12668.]];
    let h = slabs(&[
        [ridge[0], ridge[1], [64., -5663., 12430.]],
        [ridge[0], [65., -5701., 12900.], ridge[1]],
    ]);
    let (lo, hi) = ([-16., -16., 0.], [16., 16., 72.]);
    let fall = |y: f32| h.sweep([-11.6, y, 12700.], [-11.6, y, 12600.], lo, hi, false);
    assert!(fall(-5778.1).time >= 1., "{:?}", fall(-5778.1).normal);
    assert!(fall(-5760.).time < 1.);
}

#[test]
fn a_rider_stays_on_a_ramp_across_the_seam_of_two_slabs() {
    // Neighbours on a terrain ramp in surf_demise, ridden from left to right.
    let crease = [[-9663.2, -3897., 13102.9], [-9408., -4131.7, 12802.2]];
    let before = [crease[0], crease[1], [-9663.9, -4109.5, 12817.2]];
    let after = [crease[0], [-9407.4, -3946.9, 13090.1], crease[1]];
    let (lo, hi) = ([-16., -16., 0.], [16., 16., 72.]);
    let h = slabs(&[before, after]);
    let d = h.planes[0].expanded(Bounds { lo, hi });
    let n = h.planes[0].normal;
    assert!(n[2] > 0.5);
    for i in 0..200 {
        // Contacts leave a rider up to EPS off a surface, to either side.
        let (y, gap) = (
            -3935. - (i % 40) as f32 * 2.,
            (i / 40) as f32 * 0.0075 - 0.03,
        );
        let at = |x: f32| [x, y, (d + gap - n[0] * x - n[1] * y) / n[2]];
        assert!(
            h.sweep(at(-9700.), at(-9500.), lo, hi, false).time < 1.,
            "{y} {gap}"
        );
    }
}

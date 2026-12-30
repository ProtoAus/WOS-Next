// SPDX-License-Identifier: GPL-2.0-or-later
//! Synthetic legacy collision lumps; no map, assets or active mover needed.
use super::{Clip, Files, Hit, V, ZERO};

// Children are [front, back]. Solid slab -2 <= x < 2, empty on either side.
// For the world, standing/crouching centre planes at +36/+18 both mean feet z=0.
fn fixture() -> Files {
    let mut planes = Vec::new();
    let mut nodes = Vec::new();
    for (i, (axis, dist, front, back)) in [
        (2_usize, 36_f32, -1_i16, -2_i16),
        (2, 18., -1, -2),
        (0, -2., 3, -1),
        (0, 2., -1, -2),
    ]
    .into_iter()
    .enumerate()
    {
        let mut plane = [0u8; 20];
        plane[axis * 4..axis * 4 + 4].copy_from_slice(&1_f32.to_le_bytes());
        plane[12..16].copy_from_slice(&dist.to_le_bytes());
        planes.extend(plane);
        nodes.extend((i as u32).to_le_bytes());
        nodes.extend(front.to_le_bytes());
        nodes.extend(back.to_le_bytes());
    }
    let roots = [0_i32, 1, 2, 2]
        .into_iter()
        .flat_map(i32::to_le_bytes)
        .collect();
    Files::from([
        ("1".into(), planes),
        ("@clipnodes".into(), nodes),
        ("@cliproots".into(), roots),
    ])
}

fn sweep(clip: &Clip, a: V, b: V, height: f32) -> Hit {
    clip.trace(a, b, height, Hit::default())
}

#[test]
fn both_hulls_put_the_floor_at_the_feet() {
    let clip = Clip::read(&fixture(), &[]).unwrap();
    for height in [72., 54., super::super::STAND, super::super::DUCK] {
        let hit = sweep(&clip, [0., 0., 4.], [0., 0., -4.], height);
        assert!(!hit.stuck);
        assert_eq!(hit.normal, [0., 0., 1.]);
        assert_eq!(hit.time, (4. - 1. / 32.) / 8.);
        assert!(sweep(&clip, [0., 0., -1.], ZERO, height).stuck);
        // No entity references model *1 yet: the slab is not a world solid.
        assert_eq!(sweep(&clip, [-8., 0., 4.], [8., 0., 4.], height).time, 1.);
    }
}

#[test]
fn endpoint_floor_and_solid_partition_are_not_clear() {
    let mut clip = Clip::read(&fixture(), &[]).unwrap();
    let contact = sweep(&clip, [0., 0., 2.], ZERO, 62.);
    assert_eq!(contact.time, 1.);
    assert_eq!(contact.normal, [0., 0., 1.]);
    assert_ne!(contact.contents, 0);
    clip.nodes[0].children = [-2, -2];
    let stuck = sweep(&clip, [0., 0., 2.], [0., 0., -2.], 62.);
    assert!(stuck.stuck && stuck.all_solid && stuck.time == 0.);
    assert_eq!(stuck.normal, ZERO);
}

#[test]
fn wall_between_clear_endpoints_beats_later_world_hit() {
    let wall = vec![("classname", "func_wall"), ("model", "*1")];
    let clip = Clip::read(&fixture(), &[wall]).unwrap();
    for sign in [-1., 1.] {
        // Wall at 6/16, then world floor at 12/16. Reverse traversal must
        // preserve the entry normal through the nested front-side split.
        for end_z in [12., -4.] {
            let hit = sweep(&clip, [8. * sign, 0., 12.], [-8. * sign, 0., end_z], 72.);
            assert!(!hit.stuck);
            assert_eq!(hit.normal, [sign, 0., 0.]);
            assert_eq!(hit.time, (6. - 1. / 32.) / 16.);
        }
    }
    let p = [0., 0., 4.];
    assert!(sweep(&clip, p, p, 54.).stuck);
}

#[test]
fn rejects_cycle_and_invalid_child_before_tracing() {
    for child in [0_i16, 4] {
        let mut files = fixture();
        files.get_mut("@clipnodes").unwrap()[4..6].copy_from_slice(&child.to_le_bytes());
        assert!(Clip::read(&files, &[]).is_err());
    }
}

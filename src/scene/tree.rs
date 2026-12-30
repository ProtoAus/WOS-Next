// SPDX-License-Identifier: GPL-2.0-or-later
//! Straight lines through the solid parts of the level. Props, terrain and
//! moving brushes are not in the tree, so they never block a line.
use super::*;

struct Node {
    normal: V,
    dist: f32,
    next: [i32; 2],
}
#[derive(Default)]
pub(super) struct Tree {
    nodes: Vec<Node>,
    solid: Vec<bool>,
}
pub(super) struct Stop {
    pub at: f32,
    // The open leaf in front of the wall.
    pub leaf: usize,
    // Either side of the wall may be its front.
    pub normal: V,
}
impl Tree {
    pub fn read(f: &Files) -> Result<Self> {
        let wide = wide(f);
        let (Some(planes), Some(rows), Some(leaves)) = (f.get("1"), f.get("5"), f.get("10")) else {
            return Ok(Self::default());
        };
        let mut nodes = vec![];
        for row in rows.chunks_exact(if wide { 48 } else { 32 }) {
            let q = row.u(0)? * 20;
            nodes.push(Node {
                normal: planes.vec3(q)?,
                dist: planes.f(q + 12)?,
                next: [row.i(4)?, row.i(8)?],
            });
        }
        let mut solid = vec![];
        for row in leaves.chunks_exact(if wide { 56 } else { 32 }) {
            solid.push(row.i(0)? & 1 != 0);
        }
        // Checked once here, not at every step of every line.
        check(
            nodes.iter().flat_map(|n| n.next).all(|i| {
                if i < 0 {
                    ((!i) as usize) < solid.len()
                } else {
                    (i as usize) < nodes.len()
                }
            }),
            "bad BSP tree",
        )?;
        Ok(Self { nodes, solid })
    }
    /// The first wall between two points. None as well from inside a wall.
    pub fn stop(&self, a: V, b: V) -> Option<Stop> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut open = None;
        // Far halves still to visit, with the part of the line inside them.
        let mut later = vec![];
        let (mut n, mut from, mut to) = (0i32, 0f32, 1f32);
        let mut normal = [0.; 3];
        for _ in 0..65536 {
            if n >= 0 {
                let node = &self.nodes[n as usize];
                let x = dot(node.normal, a) - node.dist;
                let y = dot(node.normal, b) - node.dist;
                let (s, e) = (x + (y - x) * from, x + (y - x) * to);
                let side = usize::from(s < 0.);
                if (s < 0.) == (e < 0.) {
                    n = node.next[side];
                } else {
                    let mid = (x / (x - y)).clamp(from, to);
                    later.push((node.next[1 - side], mid, to, node.normal));
                    n = node.next[side];
                    to = mid;
                }
                continue;
            }
            let leaf = (!n) as usize;
            if !self.solid[leaf] {
                open = Some(leaf);
            } else {
                return open.map(|leaf| Stop {
                    at: from,
                    leaf,
                    normal,
                });
            }
            (n, from, to, normal) = later.pop()?;
        }
        None
    }
}
#[cfg(test)]
#[test]
fn stops_at_the_first_wall() {
    // Open for 0 < x < 64, solid on both sides.
    let mut planes = vec![];
    let mut nodes = vec![];
    for (d, front, back) in [(64f32, !1i32, 1i32), (0., !0, !1)] {
        for v in [1f32, 0., 0., d] {
            planes.extend(v.to_le_bytes());
        }
        planes.extend([0; 4]);
        nodes.extend((nodes.len() as i32 / 32).to_le_bytes());
        nodes.extend(front.to_le_bytes());
        nodes.extend(back.to_le_bytes());
        nodes.extend([0; 20]);
    }
    let mut leaves = vec![0; 64];
    leaves[32] = 1;
    let f = Files::from([
        ("1".into(), planes),
        ("5".into(), nodes),
        ("10".into(), leaves),
    ]);
    let t = Tree::read(&f).unwrap();
    let hit = t.stop([32., 0., 0.], [96., 8., 0.]).unwrap();
    assert_eq!((hit.at, hit.leaf, hit.normal), (0.5, 0, [1., 0., 0.]));
    assert_eq!(t.stop([48., 0., 0.], [-16., 0., 0.]).unwrap().at, 0.75);
    assert!(t.stop([1., 0., 0.], [63., 9., 9.]).is_none());
    assert!(t.stop([80., 0., 0.], [32., 0., 0.]).is_none());
    assert!(Tree::default().stop([0.; 3], [9.; 3]).is_none());
}

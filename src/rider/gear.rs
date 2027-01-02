// SPDX-License-Identifier: GPL-2.0-or-later
//! Sockets in model space, after IK. Nothing in the wire format can name a
//! file or supply a transform. Equipment is not part of the body hit surface.
use super::rig::{self, Joint, Pose};
use std::sync::OnceLock;

type V = [f32; 3];
#[derive(Clone, Copy)]
pub struct Socket {
    pub name: &'static str,
    pub bone: usize,
    pub offset: V,
}
impl Socket {
    pub fn on(self, pose: &Pose) -> Joint {
        let parent = pose[self.bone];
        Joint::new(parent.q, parent.transform(self.offset))
    }
}
macro_rules! sockets {
    ($($name:literal:$bone:literal=>$offset:expr),+$(,)?)=>{&[$(Socket{name:$name,bone:$bone,offset:$offset}),+]};
}
pub const SOCKETS: &[Socket] = sockets![
    "Back":7=>[-5.9,0.,9.], "Chest":7=>[6.,0.,10.],
    "Crown":10=>[0.,0.,6.2], "Visor":10=>[6.8,0.,0.],
    "L shoulder":7=>[0.,8.,15.7], "R shoulder":7=>[0.,-8.,15.7],
    "L wrist":12=>[0.,2.8,-9.], "R wrist":15=>[0.,-2.8,-9.],
    "L grip":13=>[0.645,0.,-2.5], "R grip":16=>[0.645,0.,-2.5],
    "L hip":0=>[0.,8.,0.], "R hip":0=>[0.,-8.,0.],
    "L heel":3=>[-3.,0.,-2.], "R heel":6=>[-3.,0.,-2.],
];
pub const TIP: V = [20., 0., 3.6];

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Vertex {
    pub(super) point: [i16; 4],
    pub(super) surface: [i8; 4],
}
const _: () = assert!(size_of::<Vertex>() == 12);

// Static geometry, with optional arena ranges following the ordinary gear.
// No per-frame vertex construction. Winding follows WOR1 (clockwise front).
pub fn vertices() -> &'static [Vertex] {
    &meshes().0
}
pub(super) fn equipment_triangles() -> usize {
    meshes().1
}
fn meshes() -> &'static (Vec<Vertex>, usize) {
    static DATA: OnceLock<(Vec<Vertex>, usize)> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut out = Vec::new();
        let mut panel = |joint, material, center: V, size: V| {
            for axis in 0..3 {
                for sign in [-1., 1.] {
                    let mut surface = [0, 0, 0, material];
                    surface[axis] = (sign * 127.) as i8;
                    for (a, b) in [
                        (-1., -1.),
                        (-1., 1.),
                        (1., 1.),
                        (1., 1.),
                        (1., -1.),
                        (-1., -1.),
                    ] {
                        let mut point = [0, 0, 0, joint];
                        for (i, d) in [sign, a, b * sign].into_iter().enumerate() {
                            let k = (axis + i) % 3;
                            point[k] = ((center[k] + d * size[k] * 0.5) * 512.).round() as i16;
                        }
                        out.push(Vertex { point, surface });
                    }
                }
            }
        };
        // Pulse: a cosmetic survey tool. Both sockets are on its underside.
        panel(17, 5, [6., 0., 3.6], [20., 3.2, 3.5]);
        panel(17, 3, [4., 0., 4.2], [13., 3.9, 2.6]);
        panel(17, 1, [16., 0., 3.6], [7.5, 2.7, 2.7]);
        panel(17, 16, [19.7, 0., 3.6], [0.6, 2.2, 2.2]);
        for side in [-1., 1.] {
            panel(17, 16, [3.6, side * 1.96, 4.1], [9., 0.18, 0.55]);
            panel(18, 3, [-2.1, side * 3.8, 0.], [4.8, 5.1, 12.]);
            panel(18, 1, [-2.2, side * 3.8, -5.8], [4.9, 5.3, 2.]);
            panel(18, 16, [-4.55, side * 3.8, 0.], [0.32, 1.1, 8.]);
        }
        panel(18, 5, [-1., 0., 0.], [3.7, 13., 10.]);
        for x in [0., 12.] {
            panel(17, 1, [x, 0., 0.], [2.1, 1.9, 6.]);
        }
        let triangles = out.len() / 3;
        #[cfg(feature = "rooms")]
        super::arena::meshes(&mut out);
        (out, triangles)
    })
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Palette {
    pub body: Pose,
    pub grip: Joint,
    pub pack: Joint,
}
impl Palette {
    pub fn new(body: Pose, gear: u8) -> Self {
        let grip = if gear & 1 != 0 {
            rig::grip(&body)
        } else {
            Joint::default()
        };
        let pack = SOCKETS[0].on(&body);
        Self { body, grip, pack }
    }
}
const _: () = assert!(size_of::<Palette>() == 19 * 32);

#[test]
fn sockets_track_links_and_keep_unique_names() {
    for (i, s) in SOCKETS.iter().enumerate() {
        assert!(SOCKETS[..i].iter().all(|p| p.name != s.name));
        for k in 0..35 {
            let pose = rig::sample([k as f32, 0., 0.]);
            let at = pose[s.bone].inverse().transform(s.on(&pose).pos());
            assert!((0..3).all(|i| (at[i] - s.offset[i]).abs() < 0.001));
        }
    }
    assert!(vertices().len().is_multiple_of(3));
}

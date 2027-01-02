// SPDX-License-Identifier: GPL-2.0-or-later
//! Two rigid meshes, one pose for rendering, inspection, sockets and FX.
//! No gameplay state or network-controlled resource lookups live here.
use crate::console::Console;
#[cfg(feature = "rooms")]
pub mod arena;
mod breakup;
mod camera;
mod crash;
pub use camera::{Controls as Chase, Guide, Local};
mod oil;
pub use skid::Fleck;
#[cfg(feature = "box3d")]
mod doll;
#[cfg(all(test, feature = "box3d"))]
pub(crate) static SOLVER_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub mod gear;
pub mod hit;
mod playback;
mod rig;
pub(crate) use rig::stride::{RUN, SLIDE};
mod skid;
mod terrain;
pub use crash::{Crashes, Debris};
pub use playback::Studio;
pub use skid::Skid;
#[cfg(feature = "rooms")]
mod world;
use crate::scene::V;
#[cfg(feature = "rooms")]
pub use world::Actors;

#[cfg(not(feature = "rooms"))]
pub const ASSET: &[u8; 62472] = include_bytes!(concat!(env!("OUT_DIR"), "/rider.bin"));
#[cfg(feature = "rooms")]
pub const ASSET: &[u8; 62472] = include_bytes!(concat!(env!("WOS_SHADER_DIR"), "/rider.bin"));
pub const PAGE: usize = 5;
pub const VARS: [&str; 2] = ["rider_shell", "rider_trim"];
pub const FINISHES: [(&str, u32); 16] = [
    ("Carbon", 0x49566b),
    ("Titanium", 0x818d9e),
    ("Ceramic", 0xe3e8e6),
    ("Sand", 0xc0ad92),
    ("Cobalt", 0x325cda),
    ("Ice", 0x8cc7ff),
    ("Lagoon", 0x30d9ef),
    ("Jade", 0x28bc98),
    ("Pine", 0x247363),
    ("Lime", 0xb8ed4a),
    ("Solar", 0xffc345),
    ("Ember", 0xff6b36),
    ("Crimson", 0xd93a51),
    ("Rose", 0xff82b2),
    ("Iris", 0xa08aff),
    ("Plum", 0x794783),
];
pub const STANCES: [&str; 8] = [
    "Stand", "Run", "Carve", "Crouch", "Walk", "Strafe", "Sneak", "Cheer",
];
pub const PARTS: [&str; 17] = [
    "Hip",
    "L thigh",
    "L shin",
    "L boot",
    "R thigh",
    "R shin",
    "R boot",
    "Chest",
    "Spine",
    "Neck",
    "Helmet",
    "L arm",
    "L forearm",
    "L hand",
    "R arm",
    "R forearm",
    "R hand",
];
pub const SURFACES: [&str; 5] = ["Flat", "Steps", "Ramp L", "Ramp R", "Air"];
pub const MODES: [&str; 4] = ["Model", "Sockets", "Capsules", "Surface"];
#[derive(Default, Clone, Copy)]
pub struct Controls {
    pub lab: bool,
    pub paused: bool,
    pub closed: bool,
    pub pitch: i8,
    pub surface: usize,
    pub mode: usize,
    pub crash: u32,
}
#[derive(Clone, Copy)]
pub struct Request {
    pub rect: [f32; 4],
    pub screen: [f32; 2],
    pub yaw: f32,
    pub stance: usize,
    pub paint: [u32; 2],
    pub gear: u8,
    pub controls: Controls,
    pub now: f32,
    pub physics: bool,
    pub breakage: bool,
    pub particles: bool,
}
pub struct Preview {
    pub instance: Instance,
    pub palette: gear::Palette,
    pub gear: u8,
    pub rect: [f32; 4],
    pub center: [f32; 2],
    pub mode: usize,
    pub lab: bool,
    pub crash: Option<&'static str>,
    pub flash: Option<breakup::Flash>,
    pub cue: Option<bool>,
    pub sample: terrain::Guide,
    pub unit: f32,
    pub marks: u32,
}
impl Preview {
    pub fn project(&self, [x, y, z]: V) -> [f32; 2] {
        let [u, v] = self.center;
        let (s, c) = (self.instance.motion[3], self.instance.origin[3]);
        // Match the slight elevation of rider.vert, including its depth shear.
        [
            u - (s * x + c * y) * self.unit,
            v + (34. - z - (c * x - s * y) * 0.135) * self.unit,
        ]
    }
    pub fn ray(&self, at: [f32; 2]) -> (V, V) {
        let [u, v] = self.center;
        let y = (u - at[0]) / self.unit;
        let z = 34. + (v - at[1]) / self.unit;
        let (s, c) = (self.instance.motion[3], self.instance.origin[3]);
        (
            [-84. * c + y * s, 84. * s + y * c, z + 84. * 0.135],
            [c, -s, -0.135],
        )
    }
}
#[derive(Default)]
pub struct Batch {
    pub instances: Vec<Instance>,
    pub palettes: Vec<gear::Palette>,
    pub equipped: u32,
}
impl Batch {
    pub fn clear(&mut self) {
        self.instances.clear();
        self.palettes.clear();
        self.equipped = 0;
    }
    // Stable palette index in the instance. Only shuffle 48-byte instances:
    // [equipped near][bare near][far]. At most three body/gear draws.
    // Arena partitions its two prop ranges after the final body is queued.
    pub fn push(&mut self, mut instance: Instance, body: rig::Pose, gear: u8) {
        let index = self.palettes.len();
        instance.pose(index, gear);
        self.palettes.push(gear::Palette::new(body, gear));
        let end = self.instances.len();
        self.instances.push(instance);
        self.instances.swap(end, index);
        if gear != 0 {
            self.instances.swap(index, self.equipped as usize);
            self.equipped += 1;
        }
    }
    /// Your own two arms: the pose is in camera axes, drawn at `size`.
    #[cfg(feature = "rooms")]
    fn hands(&mut self, arms: rig::Pose, paint: [u32; 2], size: f32) {
        self.push(
            Instance::new([0.; 3], (0., size), [0.; 3], paint, 1.),
            arms,
            0,
        );
        self.parts(HANDS | LEFT | RIGHT);
    }
    /// For the body just pushed, without gear.
    #[cfg(feature = "rooms")]
    fn parts(&mut self, bits: u8) {
        if let Some(last) = self.palettes.len().checked_sub(1) {
            self.instances[last].motion[2] = bits as f32;
        }
    }
}
// Beside the two gear bits (rider.vert): only the arms of this pose, in front
// of all; and a hand of it that is drawn finger by finger instead.
#[cfg(feature = "rooms")]
const HANDS: u8 = 64;
#[cfg(feature = "rooms")]
const LEFT: u8 = 32;
#[cfg(feature = "rooms")]
const RIGHT: u8 = 16;

pub fn paint(c: &Console) -> [u32; 2] {
    VARS.map(|k| c.num(k) as u32)
}
pub fn rgb(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((c >> shift) & 255) as f32 / 255.)
}
#[derive(Clone, Copy, Default, Debug)]
#[repr(C)]
pub struct Instance {
    pub origin: [f32; 4],
    motion: [f32; 4],
    paint: [f32; 4],
}
const _: () = assert!(std::mem::size_of::<Instance>() == 48);

pub fn cost(count: usize, near: u32, equipped: u32) -> (usize, usize) {
    let near = near as usize;
    let far = count - near;
    (
        usize::from(near > 0) + usize::from(far > 0) + usize::from(equipped > 0),
        near * 1316 + far * 192 + equipped as usize * gear::equipment_triangles(),
    )
}

/// Frame the 78-unit motion envelope between the header and the caption.
/// Keep the camera steady through a stride; the floor shadow uses it too.
pub fn preview_frame([x, y, w, h]: [f32; 4], gear: u8, surface: usize) -> ([f32; 2], f32) {
    let width = if gear & 1 != 0 { 78. } else { 63. };
    // Leave additional headroom for steps and the launch arc in the lab.
    let height = match surface {
        1 => 86.,
        4 => 92.,
        _ => 78.,
    };
    let unit = (w / width).min(h * 0.76 / height);
    ([x + w * 0.5, y + h * 0.52], unit)
}
#[cfg(any(test, feature = "rooms"))]
fn cycle(base: u32, t: f32) -> [f32; 3] {
    let at = t.rem_euclid(6.);
    let i = at.floor() as u32 % 6;
    [(base + i) as f32, (base + (i + 1) % 6) as f32, at.fract()]
}
impl Instance {
    fn new(
        [x, y, z]: [f32; 3],
        (s, c): (f32, f32),
        [a, b, mix]: [f32; 3],
        [shell, trim]: [u32; 2],
        alpha: f32,
    ) -> Self {
        // RGB24 is exactly representable as f32. Put red in the least
        // significant byte for GLSL's unpackUnorm4x8.
        let packed = |v: u32| (v.swap_bytes() >> 8) as f32;
        let mut r = Self {
            origin: [x, y, z, c],
            motion: [a, b, mix, s],
            paint: [packed(shell), packed(trim), 0., 0.],
        };
        r.light(alpha, 1.);
        r
    }
    fn pose(&mut self, index: usize, gear: u8) {
        self.motion[..3].copy_from_slice(&[-1., index as f32, gear as f32]);
    }
    pub fn visible(&self) -> bool {
        self.paint[2] as u16 & 255 != 0
    }
    fn light(&mut self, alpha: f32, aperture: f32) {
        let byte = |x: f32| (255. * x.clamp(0., 1.)).round() as u32;
        self.paint[2] = (byte(alpha) | (byte(aperture) << 8)) as f32;
    }
    fn preview([x, y]: [f32; 2], screen: [f32; 2], yaw: f32, scale: f32, paint: [u32; 2]) -> Self {
        let [sw, sh] = screen;
        let mut preview = Self::new(
            [2. * x / sw - 1., 1. - 2. * y / sh, 2. * scale / sw],
            yaw.to_radians().sin_cos(),
            [0.; 3],
            paint,
            1.,
        );
        preview.paint[3] = 2. * scale / sh;
        preview
    }
    #[cfg(feature = "rooms")]
    pub fn world(g: surf_rooms::Ghost) -> Self {
        let p = g.pose;
        let facing = p.yaw.to_radians().sin_cos();
        Self::new(
            p.feet,
            facing,
            gait(g.velocity, facing, p.ducked, g.phase),
            g.paint,
            g.alpha,
        )
    }
}

// Cheap key pairs for distant room riders without a joint palette.
#[cfg(feature = "rooms")]
fn gait([dx, dy, dz]: V, (s, c): (f32, f32), ducked: bool, phase: f32) -> V {
    let speed2 = dx * dx + dy * dy;
    let forward = c * dx + s * dy;
    let side = c * dy - s * dx;
    if speed2 > 345. * 345. || dz.abs() > 105. {
        // Don't cycle the sneak animation at surf speed.
        if ducked {
            [9., 9., 0.]
        } else {
            [7., 34., (dz.abs() / 900.).min(1.)]
        }
    } else if speed2 < 8. * 8. {
        let idle = if ducked { 9. } else { 0. };
        [idle, idle, 0.]
    } else {
        let lateral = side.abs() > forward.abs();
        let start = match (ducked, lateral) {
            (true, true) => 22,
            (true, false) => 10,
            (false, true) => 16,
            _ if speed2 < 145. * 145. => 28,
            _ => 1,
        };
        let direction = if lateral { side } else { forward };
        cycle(start, phase * direction.signum())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pinned_rig_and_indices_are_bounded() {
        let data = ASSET.as_slice();
        assert_eq!(&data[..4], b"WOR1");
        let field = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize;
        let (n, near, total) = (field(4), field(8), field(12));
        assert_eq!((n, near, total), (2864, 3948, 4524));
        assert_eq!(cost(0, 0, 0), (0, 0));
        assert_eq!(cost(1, 1, 0), (1, near / 3));
        assert_eq!(cost(2, 1, 0), (2, total / 3));
        let index = 16 + 12 * n;
        let joints = index + total * 2;
        for v in data[16..index].as_chunks::<12>().0 {
            assert!(u16::from_le_bytes([v[6], v[7]]) < 17 && v[11] < 16);
        }
        for &i in data[index..joints].as_chunks::<2>().0 {
            assert!((u16::from_le_bytes(i) as usize) < n);
        }
        assert_eq!(data.len() - joints, 35 * 17 * 32);
        for j in (joints..data.len()).step_by(32) {
            let values: [f32; 8] = std::array::from_fn(|i| f32::from_bits(field(j + 4 * i) as u32));
            assert!(values.iter().all(|v| v.is_finite()));
            assert!((values[..4].iter().map(|x| x * x).sum::<f32>() - 1.).abs() < 0.001);
        }
    }
    #[test]
    #[cfg(feature = "rooms")]
    fn playback_follows_facing_stance_and_speed() {
        let pose = |yaw, ducked, velocity| {
            Instance::world(surf_rooms::Ghost {
                id: 1,
                segment: 1,
                gear: 0,
                pose: surf_rooms::Pose {
                    yaw,
                    ducked,
                    tick: 1,
                    feet: [0.; 3],
                    pitch: 0.,
                    cut: 0,
                },
                alpha: 1.,
                paint: [0; 2],
                velocity,
                phase: 0.5,
            })
            .motion[0]
        };
        assert_eq!(pose(0., false, [0.; 3]), 0.);
        assert_eq!(pose(0., false, [80., 0., 0.]), 28.);
        assert_eq!(pose(0., false, [230., 0., 0.]), 1.);
        assert_eq!(pose(180., false, [230., 0., 0.]), 6.);
        assert_eq!(pose(0., false, [0., 230., 0.]), 16.);
        assert_eq!(pose(0., false, [0., 360., 0.]), 7.);
        assert_eq!(pose(0., false, [0., 0., -200.]), 7.);
        assert_eq!(pose(0., true, [0.; 3]), 9.);
        assert_eq!(pose(90., true, [0., 60., 0.]), 10.);
        assert_eq!(pose(0., true, [0., 60., 0.]), 22.);
    }
    #[test]
    fn inspection_ray_matches_elevated_preview() {
        for yaw in [0., 33., 87., 160., 311.] {
            let mut studio = Studio::default();
            let mut req = Request {
                now: 0.,
                screen: [1280., 800.],
                rect: [178., 115., 445., 570.],
                stance: 1,
                paint: [0; 2],
                controls: Controls::default(),
                gear: 3,
                yaw,
                physics: false,
                breakage: false,
                particles: true,
            };
            for crash in [0, 1] {
                req.controls.crash = crash;
                req.controls.lab = true;
                let p = studio.show(Some(req)).unwrap();
                for j in &p.palette.body {
                    let xy = p.project(j.pos());
                    let (o, d) = p.ray(xy);
                    let (s, c) = yaw.to_radians().sin_cos();
                    let t = 84. + c * j.p[0] - s * j.p[1];
                    for i in 0..3 {
                        assert!((o[i] + d[i] * t - j.p[i]).abs() < 0.0001);
                    }
                }
                req.now += 0.1;
            }
        }
    }
    fn shell(p: &Preview) -> impl Iterator<Item = V> {
        ASSET[16..16 + 2480 * 12]
            .as_chunks::<12>()
            .0
            .iter()
            .map(|v| {
                let local = std::array::from_fn(|i| {
                    i16::from_le_bytes([v[2 * i], v[2 * i + 1]]) as f32 / 512.
                });
                p.palette.body[v[6] as usize].transform(local)
            })
    }
    #[test]
    fn rider_clears_the_header_and_caption_through_each_motion() {
        for (screen, gear) in [([800., 480.], 0), ([1920., 1080.], 3)] {
            let layout = crate::console::browser::layout::Layout::new(screen, false, false, false);
            let rect = layout.fitting()[0];
            let [_, y, _, h] = rect;
            let top = y + layout.fitting_header() + h * 0.02;
            let bottom = y + h * 0.92;
            for stance in 0..STANCES.len() {
                for surface in [0, 1, 4] {
                    let mut studio = Studio::default();
                    for tick in 0..26 {
                        let p = studio
                            .show(Some(Request {
                                screen,
                                rect,
                                stance,
                                gear,
                                now: tick as f32 * 0.1,
                                yaw: 157. + tick as f32 * 45.,
                                paint: [0; 2],
                                physics: false,
                                breakage: false,
                                particles: true,
                                controls: Controls {
                                    surface,
                                    lab: surface != 0,
                                    ..Default::default()
                                },
                            }))
                            .unwrap();
                        for point in shell(&p) {
                            let v = p.project(point)[1];
                            assert!(
                                (top..bottom).contains(&v),
                                "{screen:?} stance {stance} surface {surface} tick {tick}: {v} outside {top}..{bottom}"
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn ramp_preview_keeps_the_shell_and_contact_marks_in_the_card() {
        for screen in [[800., 480.], [1280., 800.], [3840., 2160.]] {
            let rect = crate::console::browser::layout::Layout::new(screen, false, false, false)
                .fitting()[0];
            let [x, y, w, h] = rect;
            for surface in [2, 3] {
                for (gear, stance) in [(0, 1), (0, 3), (2, 6), (3, 1), (3, 3)] {
                    let mut studio = Studio::default();
                    for tick in 0..24 {
                        let req = Request {
                            screen,
                            rect,
                            now: tick as f32 * 0.1,
                            yaw: 157. + 30. * tick as f32,
                            paint: [0; 2],
                            stance,
                            gear,
                            physics: false,
                            breakage: false,
                            particles: true,
                            controls: Controls {
                                surface,
                                lab: true,
                                ..Default::default()
                            },
                        };
                        let p = studio.show(Some(req)).unwrap();
                        let check = |point| {
                            let [u, v] = p.project(point);
                            assert!(
                                u > x && u < x + w && v > y + h * 0.105 && v < y + h * 0.94,
                                "{screen:?} bank {surface} gear {gear} yaw {} at {u},{v}",
                                req.yaw
                            );
                        };
                        shell(&p).for_each(check);
                        if gear & 1 != 0 {
                            check(p.palette.grip.transform(gear::TIP));
                        }
                        let mut glows = 0;
                        p.sample.skid.unwrap().emit(p.sample.time, |f| {
                            // A streak starts at zero length at time zero.
                            // Only the hot cores count as contact marks.
                            if f.a == f.b && f.alpha > 0.9 && f.radius > 1. {
                                check(f.a);
                                glows += 1;
                            }
                        });
                        let boots = if matches!(stance, 3 | 6) { 2 } else { 1 };
                        assert_eq!(glows, boots + i32::from(gear & 1 == 0));
                    }
                }
            }
        }
    }
    #[test]
    fn colours_are_exact_and_frames_wrap() {
        let p = Instance::new([0.; 3], (1., 0.), [0.; 3], [0x010203, 0xfffe00], 1.);
        assert_eq!(p.paint[..2], [0x030201 as f32, 0x00feff as f32]);
        assert_eq!(cycle(10, -0.25), [15., 10., 0.75]);
    }
}

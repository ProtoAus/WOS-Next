// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{
    maps,
    pack::{Files, Result},
    scene::V,
    video::{Event, View},
};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Camera {
    pub eye: V,
    pub pitch: f32,
    pub yaw: f32,
    pub fov: f32,
}
impl Camera {
    fn new(mut feet: V, angles: V) -> Self {
        feet[2] += 64.;
        Self {
            eye: feet,
            pitch: angles[0].clamp(-89., 89.),
            yaw: angles[1],
            fov: 95.,
        }
    }
    pub fn view(self, t: f32) -> View {
        View {
            eye: self.eye,
            pitch: self.pitch,
            yaw: self.yaw,
            fov: self.fov,
            t,
            specular: true,
            vsync: true,
            world: true,
            props: true,
            particles: true,
            ..View::default()
        }
    }
}
pub(super) struct Rig {
    pub camera: Camera,
    spots: Vec<Camera>,
    spot: usize,
    held: BTreeSet<i32>,
    pub guides: bool,
    pub hidden: bool,
}
impl Rig {
    pub fn load(files: &Files) -> Result<Self> {
        let mut spots = Vec::new();
        if let Ok((pos, angles)) = maps::spawn(files) {
            spots.push(Camera::new(pos, angles));
        }
        for (_, pos, angles) in maps::viewpoints(files)? {
            let camera = Camera::new(pos, angles);
            if spots.last() != Some(&camera) {
                spots.push(camera);
            }
        }
        let camera = spots
            .first()
            .copied()
            .unwrap_or(Camera::new([0.; 3], [0.; 3]));
        Ok(Self {
            camera,
            spots,
            spot: 0,
            held: BTreeSet::new(),
            guides: false,
            hidden: false,
        })
    }
    pub fn pause(&mut self) {
        self.held.clear();
    }
    pub fn event(&mut self, e: &Event) {
        let slow = self.held.contains(&226); // left Alt
        match e.kind {
            2 if e.clicks == 0 => match e.key {
                11 => self.hidden = !self.hidden, // H
                10 => self.guides = !self.guides, // G
                key @ (21 | 8 | 20) if !self.spots.is_empty() => {
                    // R / E / Q
                    let n = self.spots.len();
                    self.spot = match key {
                        21 => 0,
                        8 => (self.spot + 1) % n,
                        _ => (self.spot + n - 1) % n,
                    };
                    self.camera = self.spots[self.spot];
                }
                key => {
                    self.held.insert(key);
                }
            },
            3 => {
                self.held.remove(&e.key);
            }
            5 if e.dx.is_finite() && e.dy.is_finite() => {
                let gain = self.camera.fov / 95. * if slow { 0.012 } else { 0.055 };
                self.camera.pitch = (self.camera.pitch + e.dy * gain).clamp(-89., 89.);
                self.camera.yaw = (self.camera.yaw - e.dx * gain).rem_euclid(360.);
            }
            8 if e.dy.is_finite() => {
                self.camera.fov = (self.camera.fov - e.dy * 3.).clamp(35., 115.)
            }
            9 => self.held.clear(),
            _ => (),
        }
    }
    pub fn advance(&mut self, dt: f32) {
        let down = |key: i32| u8::from(self.held.contains(&key)) as f32;
        let (sp, cp) = self.camera.pitch.to_radians().sin_cos();
        let (sy, cy) = self.camera.yaw.to_radians().sin_cos();
        let speed = if down(226) > 0. {
            // left Alt
            130.
        } else if down(225) > 0. {
            // left Shift
            4400.
        } else {
            1050.
        };
        let f = down(26) - down(22); // W / S
        let side = down(7) - down(4); // D / A
        let up = down(44) - down(224); // Space / left Ctrl
        let v = [
            f * cp * cy + side * sy,
            f * cp * sy - side * cy,
            up - f * sp,
        ];
        let len = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1.);
        for (p, d) in self.camera.eye.iter_mut().zip(v) {
            *p += d / len * dt.min(0.05) * speed;
        }
    }
}

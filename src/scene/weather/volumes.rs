// SPDX-License-Identifier: GPL-2.0-or-later
//! Source brush particles are independent of the optional PCF bakes.
use super::*;
use crate::scene::atmosphere::number;

fn drift(speed: f32, t: f32) -> f32 {
    let dt = t.min(speed.abs() / 50.);
    (speed - 25. * dt * speed.signum()) * dt
}

impl Scene {
    pub(in crate::scene) fn dust(&mut self, f: &Files, entities: &[Entity]) -> Result<()> {
        if !matches!(
            f.get("@level").map(Vec::as_slice),
            Some(b"surf_boreas" | b"surf_demise" | b"surf_tensor2")
        ) {
            return Ok(());
        }
        let mut dice = Dice(0xf903412);
        let mut seeds = 0;
        let mut volumes = 0;
        for e in entities {
            let mode = match field(e, "classname") {
                "func_dustmotes" => 3.,
                "func_dustcloud" => 4.,
                "env_embers"
                    if field(e, "targetname").is_empty()
                        || number(e, "spawnflags", 0.) as i32 & 1 != 0 =>
                {
                    5.
                }
                _ => continue,
            };
            if field(e, "startdisabled") == "1" || seeds >= 32768 {
                continue;
            }
            let Some(index) = field(e, "model")
                .strip_prefix('*')
                .and_then(|k| k.parse::<usize>().ok())
            else {
                continue;
            };
            let brush = f["14"].span(index * 48, 48)?;
            let lo = brush.vec3(0)?;
            let hi = brush.vec3(12)?;
            let half = scale(add(hi, scale(lo, -1.)), 0.5);
            let centre = add(lo, half);
            let val = |key: &str, default: f32| number(e, key, default);
            let ember = mode == 5.;
            let frozen = val("frozen", 0.) != 0.;
            let speed = if frozen {
                0.
            } else if ember {
                val("speed", 4.)
            } else {
                val("speedmax", 13.)
            };
            let life = val("lifetime", 3.);
            let min = val("lifetimemin", life).clamp(0.1, 30.);
            let max = val("lifetimemax", life).clamp(min, 30.);
            let rate = val("spawnrate", val("density", 10.));
            let count = ((rate * (min + max) * 0.5).ceil() as usize)
                .min(4096)
                .min(32768 - seeds);
            if count == 0 {
                continue;
            }
            let colour = scale(
                vec(field(e, if ember { "rendercolor" } else { "color" })).unwrap_or([255.; 3]),
                1. / 255.,
            );
            let size = val("sizemin", 4.);
            let surface = Surface {
                params: [0., 0., mode, val("distmax", 2500.).max(1.)],
                reflection: [
                    val("alpha", 255.) / 255.,
                    0.,
                    0.,
                    if frozen { 1. } else { 0. },
                ],
                emission: [size, val("sizemax", size), 0., 0.],
                detail_params: [colour[0], colour[1], colour[2], 1.],
                ..Default::default()
            };
            let id = self.lib.materials.len();
            self.lib.materials.push(Material {
                mode: 12,
                alpha: true,
                additive: ember,
                surface,
                ..Default::default()
            });
            let start = self.indices.len();
            let angles = vec(field(e, "angles")).unwrap_or_default();
            for i in 0..count {
                let pos = add(centre, dice.box_offset(half));
                let t = min + (max - min) * dice.next();
                let mut v = dice.box_offset([speed; 3]);
                if mode == 3. {
                    for axis in &mut v[..2] {
                        *axis = drift(*axis, t) / t;
                    }
                    if !frozen {
                        v[2] -= val("fallspeed", 0.);
                    }
                } else if ember {
                    v = world::rotate([speed, v[1] * 0.3, v[2] * 0.3], angles);
                }
                let cycle = [(i as f32 + dice.next()) / count as f32, t];
                let first = self.vertices.len() as u32;
                let normal = [(dice.next() * 127.) as i8, 0, 127, 0];
                for uv in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
                    self.vertices.push(Vertex {
                        pos,
                        uv,
                        light: cycle,
                        colour: v,
                        normal,
                    });
                }
                self.indices.extend([0, 1, 2, 0, 2, 3].map(|n| first + n));
            }
            // The visible end of a large volume may not share the centre's
            // cluster. Bound the whole swept volume instead of a centre PVS.
            self.groups.push(Group {
                start,
                end: self.indices.len(),
                material: id,
                prop: false,
                sky_layer: false,
                clusters: vec![-1],
            });
            volumes += 1;
            seeds += count;
        }
        eprintln!("brush particles: {volumes} volumes, {seeds} seeds");
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn sideways_drag_stops_without_reversing() {
    assert!((drift(10., 0.1) - 0.75).abs() < 0.0001);
    assert_eq!(drift(-10., 1.), -1.);
    assert_eq!(drift(10., 3.), 1.);
}

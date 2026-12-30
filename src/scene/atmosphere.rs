// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

// Same order as the atmosphere block in gpu.c. Fog is evaluated at the
// actual surface, not by blurring/re-reading a full-resolution depth target.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Atmosphere {
    pub sun: [f32; 4],
    pub sky_to_local: [f32; 4],
    pub world_fog: [f32; 4],
    pub world_range: [f32; 4],
    pub sky_fog: [f32; 4],
    pub sky_range: [f32; 4],
}
pub(super) fn number(e: &Entity, k: &str, default: f32) -> f32 {
    field(e, k)
        .parse::<f32>()
        .ok()
        .filter(|x| x.is_finite() && x.abs() <= 1e7)
        .unwrap_or(default)
}
fn fog(e: &Entity) -> ([f32; 4], [f32; 4]) {
    let start = number(e, "fogstart", 0.);
    let end = number(e, "fogend", 0.);
    if end <= start || number(e, "fogenable", 0.) == 0. {
        return ([0.; 4], [0.; 4]);
    }
    let [r, g, b] = vec(field(e, "fogcolor"))
        .unwrap_or_default()
        .map(|v| (v / 255.).clamp(0., 1.));
    (
        [r, g, b, number(e, "fogmaxdensity", 1.).clamp(0., 1.)],
        [start, (end - start).max(1.).recip(), 0., 0.],
    )
}
impl Atmosphere {
    pub(super) fn read(entities: &[Entity]) -> Self {
        let mut env = Self {
            sky_to_local: [0., 0., 0., 1.],
            ..Default::default()
        };
        if let Some(e) = entities
            .iter()
            .find(|e| {
                field(e, "classname") == "env_fog_controller"
                    && field(e, "startDisabled") != "1"
                    && (number(e, "spawnflags", 0.) as u32 & 1) != 0
            })
            .or_else(|| {
                entities
                    .iter()
                    .find(|e| field(e, "classname") == "env_fog_controller")
            })
        {
            (env.world_fog, env.world_range) = fog(e);
        }
        if let Some(e) = entities
            .iter()
            .find(|e| field(e, "classname") == "sky_camera")
        {
            let [x, y, z] = vec(field(e, "origin")).unwrap_or_default();
            env.sky_to_local = [x, y, z, number(e, "scale", 16.).clamp(1., 512.).recip()];
            (env.sky_fog, env.sky_range) = fog(e);
        }
        if let Some(e) = entities
            .iter()
            .find(|e| field(e, "classname") == "light_environment")
        {
            let angles = vec(field(e, "angles")).unwrap_or_default();
            let (sp, cp) = number(e, "pitch", angles[0]).to_radians().sin_cos();
            let (sy, cy) = angles[1].to_radians().sin_cos();
            env.sun = [-cp * cy, -cp * sy, -sp, 1.];
        }
        env
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

// Encoded in Texture::fmt only at the upload boundary. Six sets of mipmaps,
// in VTF face order, are sent to one hardware-filtered cube sampler.
pub const CUBE: u32 = 1 << 31;

// First seven fields are sampler IDs and animation state. Remaining vectors
// are copied to the fragment uniforms by gpu.c. Keep in sync with Surface.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Surface {
    pub normal2: u32,
    pub blend: u32,
    pub probe: u32,
    pub mask: u32,
    pub detail: u32,
    pub sequence: u32,
    pub fps: f32,
    pub params: [f32; 4],
    pub reflection: [f32; 4],
    pub emission: [f32; 4],
    pub detail_params: [f32; 4],
    pub phong: [f32; 4],
    pub phase: [f32; 4],
}
impl Library {
    pub(crate) fn probe(&mut self, files: &Files, path: &str) -> Result<u32> {
        if let Some(&id) = self.probes.get(path) {
            return Ok(id);
        }
        let data = files.get(path).ok_or("missing cube")?;
        check(
            data.h(16)? == data.h(18)? && data.h(16)? <= 2048 && data.u(20)? & 0x4000 != 0,
            "invalid cube",
        )?;
        check(self.textures.len() < 8192 - 4, "texture table full")?;
        let budget = ((1024 << 20) - self.bytes) / 6;
        let mut cube = Texture::vtf(data, false, false, budget, Some(0))?
            .pop()
            .ok_or("empty probe")?;
        cube.fmt |= CUBE;
        for face in 1..6 {
            let side = Texture::vtf(data, false, false, budget, Some(face))?
                .pop()
                .ok_or("empty probe face")?;
            cube.levels.extend(side.levels);
        }
        let id = self.textures.len() as u32;
        self.bytes += cube.levels.iter().map(Vec::len).sum::<usize>();
        self.textures.push(cube);
        self.probes.insert(path.to_owned(), id);
        Ok(id)
    }
    pub(super) fn surface(
        &mut self,
        files: &Files,
        v: &Vmt,
        mode: u32,
        normal: u32,
        sequence: u32,
        fps: f32,
    ) -> Surface {
        let mut layer = |key: &str, default| {
            v.texture(key)
                .filter(|p| files.contains_key(p))
                .and_then(|p| self.image(files, p, false, false).ok())
                .map_or(default, |x| x.0)
        };
        let normal2 = if mode == 7 {
            layer("$bumpmap2", normal)
        } else {
            normal
        };
        let blend = if mode == 7 {
            layer("$blendmodulatetexture", 0)
        } else {
            0
        };
        let mask = layer("$envmapmask", 0);
        let detail = layer("$detail", 0);
        let placeholder = files.get("@level").is_some_and(|l| l == b"surf_tensor2")
            && matches!(
                v.param("$envmap"),
                Some("maps/surf_tensor2/c0_0_0" | "maps/surf_tensor2/cubemapdefault")
            );
        let probe = if mode != 6
            && !placeholder
            && let Some(p) = v.sky_cube()
            && files.contains_key(&p)
        {
            self.probe(files, &p).unwrap_or_else(|e| {
                eprintln!("{p}: cube omitted: {e}");
                0
            })
        } else {
            0
        };
        // Water and Refract don't use emission; Water doesn't use Phong.
        // Reuse those uniform slots for their own VMT colours.
        let [r, g, b] = if mode == 3 {
            v.colour("$reflecttint", [1.; 3])
        } else {
            v.colour("$envmaptint", [1.; 3])
        };
        let [er, eg, eb] = if matches!(mode, 3 | 4) {
            v.colour("$refracttint", [1.; 3])
        } else {
            v.colour("$selfillumtint", [1.; 3])
        };
        let [pr, pg, pb] = if mode == 3 {
            v.colour("srgb?$fogcolor", v.colour("$fogcolor", [0.; 3]))
        } else {
            v.colour("$phongtint", [1.; 3])
        };
        let mut bits = 0u32;
        for (i, active) in [
            normal != 1 || normal2 != 1,
            blend != 0,
            probe != 0,
            mask != 0,
            v.flag("$basealphaenvmapmask"),
            v.flag("$normalmapalphaenvmapmask"),
            v.flag("$selfillum"),
            v.flag("$nofog"),
            detail != 0,
            v.flag("$phong"),
            v.flag("$additive"),
            v.flag("$basealphaphongmask"),
            mode == 7 && v.second().is_some(),
            normal2 != normal,
            v.flag("$vertexalpha"),
            v.flag("$ssbump"),
            // A literal env_cubemap is selected at the mesh/instance location,
            // not globally like a patched $envmap with an explicit filename.
            placeholder
                || (files.contains_key("@level") && v.param("$envmap") == Some("env_cubemap")),
        ]
        .into_iter()
        .enumerate()
        {
            bits |= (active as u32) << i;
        }
        let water = mode == 3;
        if water && v.param("$reflecttexture").is_some() {
            bits |= 1 << 18;
        }
        if water && v.flag("$nofresnel") {
            bits |= 1 << 19;
        }
        // Face selection and blend math are independent. Two-sided panes
        // still use straight alpha; an additive glow is not a glass pane.
        if v.flag("$nocull") {
            bits |= 1 << 22;
        }
        if mode == 0 && v.flag("$translucent") && !v.flag("$additive") {
            bits |= 1 << 20;
        }
        let fog_scale = if water && v.value("$fogenable", 1.) != 0. {
            let start = v.value("$fogstart", 0.).clamp(-65536., 65536.);
            let end = v.value("$fogend", 1024.).clamp(-65536., 65536.);
            (end - start).max(1.).recip()
        } else {
            0.
        };
        let mut surface = Surface {
            normal2,
            blend,
            probe,
            mask,
            detail,
            sequence,
            fps,
            params: [
                bits as f32,
                v.value("$seamless_scale", 0.).clamp(-10., 10.),
                v.value("$envmapsaturation", 1.),
                v.value("$envmapcontrast", 0.),
            ],
            reflection: [r, g, b, v.value("$refractamount", 0.02).clamp(0., 1.)],
            emission: [er, eg, eb, v.value("$phongexponent", 16.).clamp(1., 512.)],
            detail_params: [
                v.value("$detailscale", 4.),
                v.value("$detailblendfactor", 1.).clamp(0., 1.),
                v.value("$detailblendmode", 0.),
                v.normal_fps(),
            ],
            phong: [pr, pg, pb, v.value("$phongboost", 1.).clamp(0., 32.)],
            phase: [
                v.value("$fresnelreflection", 1.),
                v.value("$reflectamount", 0.4).clamp(0., 2.),
                fog_scale,
                (water && v.value("$abovewater", 1.) == 0.) as u8 as f32,
            ],
        };
        // These shaders never draw a detail layer. Keep w for the normal clock.
        if matches!(mode, 3 | 4) {
            surface.detail_params[2] = v.value("$bluramount", 0.).clamp(0., 1.);
        }
        if water {
            surface.phong[3] = v.value("$reflectblendfactor", 1.).clamp(0., 1.);
            surface.detail_params[0] = v.value("$cheapwaterstartdistance", 0.).clamp(0., 65536.);
            surface.detail_params[1] = v.value("$cheapwaterenddistance", 0.).clamp(0., 65536.);
            surface.params[1] = v
                .param("$scale")
                .and_then(|s| {
                    s.trim_matches(['[', ']', '{', '}'])
                        .split_whitespace()
                        .next()
                })
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|scale| *scale > 0. && *scale <= 1024.)
                .unwrap_or(1.);
        }
        surface
    }
}

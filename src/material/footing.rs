// SPDX-License-Identifier: GPL-2.0-or-later
//! Resolve collision sounds once, from the same VMT snapshot and patch rules
//! as the renderer. No paths, texture lookups or scripts survive on a contact.
use super::{Vmt, material_path, read_vmt};
use crate::pack::{Bytes, Files, Result};
use std::collections::BTreeMap;

// Stable sound_submit family codes shared with audio.c. Never movement flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub(crate) enum Footing {
    #[default]
    Concrete = 0,
    Metal,
    Grate,
    Duct,
    Chain,
    Wood,
    Panel,
    Dirt,
    Grass,
    Gravel,
    Mud,
    Sand,
    Snow,
    Tile,
    Slosh,
    Wade,
    Ladder,
    Silent = 255,
}

impl Footing {
    // Source surface properties and common derived materials. In particular,
    // don't infer a sound from a filename (custom maps regularly rename them).
    fn property(value: &str) -> Self {
        use Footing::*;
        match value.trim().to_ascii_lowercase().as_str() {
            "metal"
            | "solidmetal"
            | "metal_bouncy"
            | "slipperymetal"
            | "metalpanel"
            | "metal_box"
            | "metal_barrel"
            | "floating_metal_barrel"
            | "computer"
            | "canister"
            | "metalvehicle"
            | "combine_metal"
            | "metal_seafloorcar"
            | "roller"
            | "paintcan"
            | "popcan"
            | "crowbar" => Metal,
            "metalgrate" | "metal_grate" | "grate" => Grate,
            "metalvent" | "vent" | "duct" => Duct,
            "chainlink" | "chain" => Chain,
            "wood" | "wood_lowdensity" | "wood_solid" | "wood_box" | "wood_plank"
            | "wood_furniture" | "wood_crate" | "woodladder" | "foliage" => Wood,
            "wood_panel" | "woodpanel" => Panel,
            "dirt" | "carpet" | "floatingstandable" => Dirt,
            "grass" | "hay" => Grass,
            "gravel" => Gravel,
            "mud" | "slime" | "slipperyslime" => Mud,
            "sand" | "antlionsand" | "quicksand" => Sand,
            "snow" => Snow,
            "tile" | "ceiling_tile" => Tile,
            "water" | "slosh" => Slosh,
            "wade" => Wade,
            "ladder" => Ladder,
            "default_silent" => Silent,
            _ => Concrete,
        }
    }

    // studiohdr_t::surfacepropindex is relative to the model header.
    pub(crate) fn model(files: &Files, name: &str) -> Self {
        let read = || -> Option<Self> {
            let mdl = files.get(name)?;
            let offset = mdl.u(308).ok()?;
            if !mdl.starts_with(b"IDST") || offset < 312 {
                return None;
            }
            Some(Self::property(short_string(mdl, offset, 128)?))
        };
        read().unwrap_or_default()
    }
}

fn short_string(data: &[u8], offset: usize, limit: usize) -> Option<&str> {
    let tail = data.get(offset..)?;
    tail[..tail.len().min(limit)].z(0).ok()
}

/// Texinfo -> primary and secondary surface. Only needed while assembling
/// collision; moving brush instances share this table with the world.
#[derive(Default)]
pub(crate) struct Footings(Vec<[Footing; 2]>);
impl Footings {
    pub(crate) fn get(&self, texinfo: usize, secondary: bool) -> Footing {
        self.0
            .get(texinfo)
            .map(|pair| pair[secondary as usize])
            .unwrap_or_default()
    }

    pub(crate) fn compile(f: &Files) -> Self {
        let (Some(info), Some(data), Some(strings), Some(offsets)) =
            (f.get("6"), f.get("2"), f.get("43"), f.get("44"))
        else {
            return Self::default();
        };
        // Cosmetic metadata must never reject an otherwise playable map.
        // Bound duplicate/hostile names and repeated includes as well as counts.
        let hdr = f.contains_key("@hdr");
        let mut budget = 16usize << 20;
        let mut names = BTreeMap::new();
        let mut materials = Vec::new();
        for row in data.as_chunks::<32>().0.iter().take(1 << 17) {
            let pair = (|| -> Option<_> {
                let offset = offsets.u(row.u(12).ok()?.checked_mul(4)?).ok()?;
                let name = short_string(strings, offset, 1025)?;
                if let Some(pair) = names.get(name) {
                    return Some(*pair);
                }
                let mut path = material_path(name, ".vmt");
                if !f.contains_key(&path)
                    && let Some(parent) = f.get(&format!("@bottom/{path}"))
                {
                    path = std::str::from_utf8(parent).ok()?.to_owned();
                }
                let vmt = read_vmt(&path, |file| -> Result<_> {
                    let Some(bytes) = f.get(file) else {
                        return Ok(None);
                    };
                    budget = budget
                        .checked_sub(bytes.len())
                        .ok_or("sound material budget")?;
                    Vmt::parse(bytes, hdr).map(Some)
                });
                let pair = vmt
                    .map(|v| {
                        let primary = v
                            .param("$surfaceprop")
                            .map(Footing::property)
                            .unwrap_or_default();
                        let secondary = v
                            .param("$surfaceprop2")
                            .map(Footing::property)
                            .unwrap_or(primary);
                        [primary, secondary]
                    })
                    .unwrap_or_default();
                names.insert(name, pair);
                Some(pair)
            })();
            materials.push(pair.unwrap_or_default());
        }
        Self(
            info.as_chunks::<72>()
                .0
                .iter()
                .take(1 << 20)
                .map(|row| {
                    row.u(68)
                        .ok()
                        .and_then(|id| materials.get(id))
                        .copied()
                        .unwrap_or_default()
                })
                .collect(),
        )
    }
}

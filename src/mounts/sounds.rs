// SPDX-License-Identifier: GPL-2.0-or-later
//! A separate, temporary VPK index: no map overrides, music, sound scripts or
//! general WAV search, and no need to mount every texture to open the menu.
use super::{
    Index,
    steam::{GAMES, Libraries},
};
use std::path::PathBuf;

// Clip order is shared with audio.c. These are the only audio members read.
const STEP_DIR: &str = "sound/player/footsteps/";
const FAMILIES: [&str; 17] = [
    "concrete",
    "metal",
    "metalgrate",
    "duct",
    "chainlink",
    "wood",
    "woodpanel",
    "dirt",
    "grass",
    "gravel",
    "mud",
    "sand",
    "snow",
    "tile",
    "slosh",
    "wade",
    "ladder",
];
const EFFECTS: [&str; 8] = [
    "sound/physics/concrete/concrete_impact_soft1.wav",
    "sound/physics/metal/metal_solid_impact_soft1.wav",
    "sound/physics/wood/wood_plank_impact_soft1.wav",
    "sound/physics/concrete/concrete_scrape_smooth_loop1.wav",
    "sound/physics/metal/metal_box_scrape_smooth_loop1.wav",
    "sound/physics/wood/wood_plank_scrape_smooth_loop1.wav",
    "sound/ambient/wind/wind_tunnel1.wav",
    "sound/ambient/levels/canals/windmill_wind_loop1.wav",
];
pub(crate) const STEPS: usize = FAMILIES.len() * 4;
pub(crate) const SCRAPE: usize = STEPS + 3;
pub(crate) const STRAFE: usize = SCRAPE + 3;
pub(crate) const COUNT: usize = STEPS + EFFECTS.len();
pub(crate) const AIR: usize = COUNT - 1;

fn paths() -> [String; COUNT] {
    std::array::from_fn(|i| {
        if i < STEPS {
            format!("{STEP_DIR}{}{}.wav", FAMILIES[i / 4], i % 4 + 1)
        } else {
            EFFECTS[i - STEPS].to_owned()
        }
    })
}

fn effect_index(root: PathBuf, game: usize, paths: &[String; COUNT]) -> Option<Index> {
    if root.parent()?.is_symlink() {
        return None;
    }
    let mut index = Index::default();
    index
        .vpk_selected(root, game, |name| {
            if name.starts_with(STEP_DIR) {
                paths[..STEPS].iter().any(|path| path == name)
            } else {
                EFFECTS.contains(&name)
            }
        })
        .ok()?;
    Some(index)
}

pub(crate) fn load(mut decode: impl FnMut(usize, &[u8]) -> Option<Vec<f32>>) -> [Vec<f32>; COUNT] {
    let paths = paths();
    let mut bank = std::array::from_fn(|_| Vec::new());
    // CS:S ships both its own effects and a companion HL2 sound archive.
    // Identify each installation by its existing Source 1 mount, not an OS path.
    for (mount, archive) in [
        ("cstrike/cstrike_pak", "cstrike/cstrike_pak"),
        ("cstrike/cstrike_pak", "hl2/hl2_sound_misc"),
        ("mount/hl2", "mount/hl2"),
        ("hl2/hl2_misc", "hl2/hl2_sound_misc"),
        ("csgo/pak01", "csgo/pak01"),
    ] {
        let Some((id, game)) = GAMES
            .iter()
            .enumerate()
            .find(|(_, g)| g.packs.contains(&mount))
        else {
            continue;
        };
        for dir in Libraries::get().games(game) {
            let Some(index) = effect_index(dir.join(archive), id, &paths) else {
                continue;
            };
            for (i, path) in paths.iter().enumerate() {
                if bank[i].is_empty()
                    && let Ok(bytes) = index.read(path, 1 << 20)
                    && let Some(clip) = decode(i, &bytes)
                {
                    bank[i] = clip;
                }
            }
            if bank.iter().all(|clip| !clip.is_empty()) {
                return bank;
            }
        }
    }
    bank
}

#[test]
fn vpk_audio_selection_is_exact_bounded_and_separate_from_rendering() {
    use std::{env, fs, process};
    let paths = paths();
    let dir = env::temp_dir().join(format!("wosnext-effects-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    let root = dir.join("test");
    let file = dir.join("test_dir.vpk");
    // Synthetic VPK v1: preload two bytes, then read the rest inline. A
    // broken non-allowlisted WAV must not even trigger chunk validation.
    let mut tree = b"wav\0Sound/Player/Footsteps\0".to_vec();
    for (name, size) in [
        ("Concrete1", 2u32),
        ("Ladder4", 2),
        ("metal5", u32::MAX),
        ("concrete1_extra", u32::MAX),
    ] {
        tree.extend(name.as_bytes());
        tree.push(0);
        tree.extend(0u32.to_le_bytes());
        tree.extend(2u16.to_le_bytes());
        tree.extend(0x7fffu16.to_le_bytes());
        tree.extend(0u32.to_le_bytes());
        tree.extend(size.to_le_bytes());
        tree.extend(0xffffu16.to_le_bytes());
        tree.extend(b"ab");
    }
    tree.extend([0; 3]);
    let mut vpk = 0x55aa1234u32.to_le_bytes().to_vec();
    vpk.extend(1u32.to_le_bytes());
    vpk.extend((tree.len() as u32).to_le_bytes());
    vpk.extend(tree);
    vpk.extend(b"cd");
    fs::write(&file, &vpk).unwrap();
    let index = effect_index(root.clone(), 0, &paths).unwrap();
    assert_eq!(index.entries.len(), 2);
    assert_eq!(index.read(&paths[STEPS - 1], 4).unwrap(), b"abcd");
    assert_eq!(index.read(&paths[0], 4).unwrap(), b"abcd");
    assert!(index.read(&paths[0], 3).is_err());
    assert!(!super::wanted(&paths[0]));
    fs::write(&file, &vpk[..vpk.len() - 1]).unwrap();
    assert!(effect_index(root, 0, &paths).is_none());
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

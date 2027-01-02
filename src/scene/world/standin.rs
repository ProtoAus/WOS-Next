// SPDX-License-Identifier: GPL-2.0-or-later
//! What is drawn for a material this computer does not have. Most maps borrow
//! from Counter-Strike: Source, and not everybody owns that. The name says
//! what it is, so a wall still looks like a wall: plain concrete, brick,
//! wood, grass or sky, lit like the rest of the map.
use crate::material::Texture;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::scene) enum Kind {
    Plain,
    Concrete,
    Brick,
    Tile,
    Wood,
    Metal,
    Grass,
    Sand,
    Snow,
    Water,
    /// Seen through.
    Glass,
    /// Better not there than a box: stickers, leaves, chain links.
    Nothing,
}
use Kind::*;

/// First match wins. What is see-through comes first: a wrong solid wall in
/// front of a ramp is worse than a wrong colour.
const WORDS: [(Kind, &[&str]); 11] = [
    (
        Nothing,
        &[
            "decal",
            "overlay",
            "foliage",
            "ivy",
            "leaves",
            "bush",
            "fence",
            "grate",
            "chainlink",
            "sprite",
            "light_glow",
            "vine",
            "cable",
        ],
    ),
    (Glass, &["glass", "window"]),
    (Water, &["water", "liquid"]),
    (Snow, &["snow", "ice"]),
    (Grass, &["grass", "forest", "moss"]),
    (Sand, &["sand", "dirt", "dust", "gravel", "mud", "ground"]),
    (Brick, &["brick"]),
    (Tile, &["tile", "marble", "ceiling", "carpet"]),
    (Wood, &["wood", "plank", "crate", "door"]),
    (
        Metal,
        &["metal", "steel", "pipe", "duct", "citadel", "combine"],
    ),
    (
        Concrete,
        &[
            "concrete", "cement", "plaster", "stone", "stucco", "rock", "wall", "floor", "roof",
        ],
    ),
];

/// The last words of a path say the most: de_dust/tilefloor01 is a tile.
pub(super) fn kind(name: &str) -> Kind {
    let name = name.to_ascii_lowercase().replace('\\', "/");
    let mut parts = name.rsplit('/');
    let leaf = parts.next().unwrap_or_default();
    let folder = parts.next().unwrap_or_default();
    let find = |text: &str| {
        WORDS
            .iter()
            .find(|(_, words)| words.iter().any(|w| text.contains(w)))
            .map(|(kind, _)| *kind)
    };
    find(leaf).or_else(|| find(folder)).unwrap_or(Plain)
}

/// Two walls side by side stay two walls.
pub(super) fn shade(name: &str) -> f32 {
    let hash = name.bytes().fold(2_166_136_261_u32, |h, b| {
        (h ^ u32::from(b.to_ascii_lowercase())).wrapping_mul(16_777_619)
    });
    0.88 + (hash >> 8 & 255) as f32 / 255. * 0.2
}

const SIZE: u32 = 128;

fn noise(x: u32, y: u32, cell: u32) -> f32 {
    let n = SIZE / cell;
    let at = |x: u32, y: u32| {
        let mut h = (x % n).wrapping_mul(374_761_393) ^ (y % n).wrapping_mul(668_265_263) ^ cell;
        h = (h ^ h >> 13).wrapping_mul(1_274_126_177);
        ((h ^ h >> 16) & 255) as f32 / 255.
    };
    let (i, j) = (x / cell, y / cell);
    let soft = |v: u32| {
        let t = (v % cell) as f32 / cell as f32;
        t * t * (3. - 2. * t)
    };
    let (u, v) = (soft(x), soft(y));
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    mix(
        mix(at(i, j), at(i + 1, j), u),
        mix(at(i, j + 1), at(i + 1, j + 1), u),
        v,
    )
}

/// Distance into a joint of a wall of blocks, 1 on the joint.
fn joint(x: u32, y: u32, w: u32, h: u32, shifted: bool) -> bool {
    let row = y / h;
    let x = if shifted && row % 2 == 1 {
        x + w / 2
    } else {
        x
    };
    x % w < 2 || y % h < 2
}

fn texel(kind: Kind, x: u32, y: u32) -> [f32; 3] {
    let rough = noise(x, y, 32) * 0.5 + noise(x, y, 8) * 0.3 + noise(x, y, 2) * 0.2 - 0.5;
    let (base, grain) = match kind {
        Concrete => ([142., 140., 134.], 34.),
        Brick => ([134., 88., 70.], 40.),
        Tile => ([158., 152., 140.], 22.),
        Wood => ([132., 98., 64.], 18.),
        Metal => ([112., 120., 128.], 20.),
        Grass => ([88., 112., 58.], 46.),
        Sand => ([168., 144., 104.], 34.),
        Snow => ([214., 222., 230.], 16.),
        Water => ([44., 86., 104.], 26.),
        Glass => ([170., 196., 206.], 6.),
        Plain | Nothing => ([134., 138., 144.], 20.),
    };
    let mut v = rough * grain;
    match kind {
        Brick if joint(x, y, 32, 16, true) => return [150. + v, 142. + v, 132. + v],
        Tile if joint(x, y, 64, 64, false) => v -= 34.,
        Concrete if joint(x, y, SIZE, SIZE, false) => v -= 18.,
        Metal if joint(x, y, 64, SIZE, false) => v -= 26.,
        Wood => {
            v += (noise(x / 8 * 8, y, 4) - 0.5) * 12.;
            if y % 32 < 2 {
                v -= 40.;
            }
            v += (y / 32) as f32 * 5. - 8.;
        }
        _ => (),
    }
    base.map(|c| c + v)
}

fn bytes(colour: [f32; 3], alpha: u8) -> [u8; 4] {
    let [r, g, b] = colour.map(|c| c.round().clamp(0., 255.) as u8);
    [r, g, b, alpha]
}

/// With smaller copies, or a far floor glitters.
fn with_levels(mut size: u32, top: Vec<u8>) -> Texture {
    let mut t = Texture::rgba(size, size, top);
    while size > 1 {
        let last = t.levels.last().unwrap();
        let half = size / 2;
        let mut next = Vec::with_capacity((half * half * 4) as usize);
        for y in 0..half {
            for x in 0..half {
                for c in 0..4 {
                    let at = |dx, dy| {
                        u32::from(last[(((y * 2 + dy) * size + x * 2 + dx) * 4 + c) as usize])
                    };
                    next.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                }
            }
        }
        t.levels.push(next);
        size = half;
    }
    t
}

pub(super) fn texture(kind: Kind) -> Texture {
    if kind == Nothing {
        return Texture::rgba(1, 1, vec![0; 4]);
    }
    let data = (0..SIZE * SIZE).flat_map(|i| bytes(texel(kind, i % SIZE, i / SIZE), 255));
    with_levels(SIZE, data.collect())
}

/// One side of a plain evening sky. `ray` leads from the eye to a texel.
pub(super) fn sky(ray: impl Fn(f32, f32) -> [f32; 3]) -> Texture {
    const N: u32 = 64;
    let data = (0..N * N).flat_map(|i| {
        let at = |v: u32| (v as f32 + 0.5) / N as f32;
        let [x, y, z] = ray(at(i % N), at(i / N));
        let up = z / (x * x + y * y + z * z).sqrt();
        let t = up.max(0.).powf(0.55);
        let (low, high) = ([176., 192., 204.], [58., 96., 146.]);
        let ground = (-up).clamp(0., 1.).sqrt() * 0.45;
        bytes(
            std::array::from_fn(|c| (low[c] + (high[c] - low[c]) * t) * (1. - ground)),
            255,
        )
    });
    Texture::rgba(N, N, data.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_of_real_maps_say_what_they_are() {
        for (name, wanted) in [
            ("brick/brickwall014b", Brick),
            ("concrete/concretefloor023a", Concrete),
            ("maps/surf_ace/concrete/concretewall011c_0_0_64", Concrete),
            ("de_dust/tilefloor01", Tile),
            ("cs_havana/ground01grass", Grass),
            ("metal/metalgrate013a", Nothing),
            ("dev/dev_water3", Water),
            ("glass/glasswindow007a", Glass),
            ("wood/infwoodfloor007a", Wood),
            ("DECALS\\decalindustrialnumber01a", Nothing),
            ("metal/metalwall048a", Metal),
            ("props/blackboard", Plain),
            ("", Plain),
        ] {
            assert_eq!(kind(name), wanted, "{name}");
        }
    }
    #[test]
    fn stand_ins_are_quiet_and_complete() {
        for kind in [
            Plain, Concrete, Brick, Tile, Wood, Metal, Grass, Sand, Snow, Water, Glass,
        ] {
            let t = texture(kind);
            assert_eq!(t.levels.len(), 8);
            assert_eq!(t.levels.last().unwrap().len(), 4);
            for (i, level) in t.levels.iter().enumerate() {
                let side = (SIZE >> i) as usize;
                assert_eq!(level.len(), side * side * 4);
            }
            // No loud colour anywhere, least of all the old pink.
            for p in t.levels[0].chunks_exact(4) {
                let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
                assert!(g + 12 >= r.min(b) && p[3] == 255, "{kind:?} {p:?}");
            }
        }
        assert_eq!(texture(Nothing).levels[0], [0; 4]);
        let (a, b) = (shade("brick/a"), shade("brick/b"));
        assert!(a != b && (0.88..=1.08).contains(&a) && (0.88..=1.08).contains(&b));
    }
    #[test]
    fn the_sky_has_no_seam_at_the_horizon() {
        let side = |sx: f32| sky(move |u, v| [sx, 2. * u - 1., 1. - 2. * v]);
        assert_eq!(side(1.).levels[0], side(-1.).levels[0]);
    }
}

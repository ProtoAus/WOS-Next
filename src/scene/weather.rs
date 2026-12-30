// SPDX-License-Identifier: GPL-2.0-or-later
//! Prefer embedded, data-only PCFs. Retain the original optional WOS bakes as
//! a fallback for maps distributed without their particle library.
mod dmx;
mod pcf;
mod seeds;
mod volumes;
use super::*;
pub(crate) use pcf::prepare_particles;

// Only the legacy reader accepts raw VTF names from an external bake.
pub(crate) fn particle_materials(f: &Files) -> &'static [&'static str] {
    match f.get("@level").map(Vec::as_slice) {
        Some(b"surf_tensor2") => &[
            "watersource/particles/splashbottom",
            "watersource/particles/water_splash_02",
            "particle/rain",
            "particle/particle_glow_01",
        ],
        Some(b"surf_boreas") => &[
            "effects/tesla_glow",
            "particle/particle_glow_03",
            "particle/particle_glow_04",
        ],
        _ => &[],
    }
}
use std::collections::BTreeMap;

type Block<'a> = BTreeMap<&'a str, Vec<&'a str>>;
fn blocks<'a>(text: &'a str, level: &str) -> BTreeMap<&'a str, Block<'a>> {
    let prefix = format!("{level}_");
    let mut out = BTreeMap::new();
    let mut current = None;
    for line in text.lines() {
        let mut words = line.split("//").next().unwrap().split_ascii_whitespace();
        match words.next() {
            Some("r_part") => current = words.next().and_then(|k| k.strip_prefix(&prefix)),
            Some("}") => current = None,
            Some("{") | None => (),
            Some(key) => {
                if let Some(name) = current {
                    out.entry(name)
                        .or_insert_with(Block::new)
                        .insert(key, words.take(4).collect());
                }
            }
        }
    }
    out
}
fn num(row: &[&str], i: usize, default: f32) -> f32 {
    row.get(i)
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|n| n.abs() <= 100000.)
        .unwrap_or(default)
}
fn triple(row: &[&str], i: usize) -> V {
    from_fn(|k| num(row, i + k, 0.))
}
#[cfg(test)]
#[test]
fn reads_only_this_levels_named_bakes() {
    let defs = blocks(
        "exec other.cfg\nr_part snow_a\n{\ngravity 30 // comment\n}\nr_part rain_a\n{\ngravity 90\n}",
        "snow",
    );
    assert_eq!(defs.len(), 1);
    assert_eq!(defs["a"]["gravity"], ["30"]);
    for invalid in ["NaN", "inf", "100001", "not-a-number"] {
        assert_eq!(num(&[invalid], 0, 5.), 5.);
    }
}
struct Dice(u32);
impl Dice {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / 16777216.
    }
    fn signed(&mut self) -> f32 {
        self.next() * 2. - 1.
    }
    fn direction(&mut self) -> V {
        let z = self.signed();
        let (s, c) = (self.next() * std::f32::consts::TAU).sin_cos();
        let r = (1. - z * z).sqrt();
        [s * r, c * r, z]
    }
    fn box_offset(&mut self, v: V) -> V {
        v.map(|x| x * self.signed())
    }
}
// Coarse kill-on-contact for the rain sheets only. Bake the cutoff once,
// not a collision query per particle every rendered frame. A BSP leaf is
// an approximation; it does not account for props or thin detail brushes.
fn rain_limit(f: &Files, p: V, v: V, g: f32, life: f32) -> f32 {
    for step in 0..=96 {
        let t = step as f32 * 0.04;
        if t >= life {
            return 1.;
        }
        let mut q = add(p, scale(v, t));
        q[2] -= 0.5 * g * t * t;
        let contents = leaf(f, q).and_then(|l| f["10"].u(l * 32)).unwrap_or(1);
        if contents & 0x21 != 0 {
            return t / life;
        }
    }
    (3.84 / life).min(1.)
}
impl Scene {
    pub(super) fn weather(&mut self, f: &Files, entities: &[Entity]) -> Result<()> {
        if self.embedded_particles(f, entities)? {
            return Ok(());
        }
        let level = match f.get("@level").map(Vec::as_slice) {
            Some(b"surf_boreas") => "surf_boreas",
            Some(b"surf_tensor2") => "surf_tensor2",
            _ => return Ok(()),
        };
        let base = crate::paths::root();
        let index = format!("{base}/data/mapparticles.txt");
        // This optional sidecar is not part of the BSP or the Linux download.
        if !std::path::Path::new(&index).try_exists()? {
            return Ok(());
        }
        let index = String::from_utf8(bounded(index, 4 << 20)?)?;
        let cfg = String::from_utf8(bounded(format!("{base}/particles/{level}.cfg"), 256 << 10)?)?;
        let styles = blocks(&cfg, level);
        let rows = index
            .lines()
            .filter(|s| s.starts_with("psys "))
            .map(|s| s.split_ascii_whitespace().take(26).collect::<Vec<_>>())
            .filter(|r| r.len() == 26 && r[1] == level)
            .take(128)
            .collect::<Vec<_>>();
        let mut ids = BTreeMap::new();
        let mut dice = Dice(0x6a41a55);
        let mut budget = 32768usize;
        let mut batches = 0;
        let mut textured = 0;
        for e in entities.iter().filter(|e| {
            field(e, "classname") == "info_particle_system" && field(e, "start_active") == "1"
        }) {
            let Ok(origin) = vec(field(e, "origin")) else {
                continue;
            };
            let angles = vec(field(e, "angles")).unwrap_or_default();
            let effect = field(e, "effect_name");
            for row in rows.iter().filter(|r| {
                if r[17] == "-" {
                    r[2] == effect
                } else {
                    r[17] == effect
                }
            }) {
                let Some(style) = styles.get(row[2]) else {
                    continue;
                };
                let values = |key: &str| style.get(key).map(Vec::as_slice).unwrap_or_default();
                let value = |key: &str| num(values(key), 0, 0.);
                let token =
                    |key: &str| values(key).first().copied().unwrap_or("").trim_matches('"');
                let path = token("texture").trim_start_matches("materials/");
                let streak = token("type") == "texturedspark";
                let rain = streak && path == "particle/rain";
                let gravity = value("gravity");
                let id = *ids.entry(row[2]).or_insert_with(|| {
                    let texture = if particle_materials(f).contains(&path) {
                        self.lib.particle_image(f, path).unwrap_or_else(|error| {
                            eprintln!("particle {path}: {error}");
                            0
                        })
                    } else {
                        0
                    };
                    if texture != 0 {
                        textured += 1;
                    }
                    let colour = |key: &str| {
                        let [r, g, b] = scale(triple(values(key), 0), 1. / 255.);
                        [r, g, b, 1.]
                    };
                    // p_script quads have corner radius scale/4; convert
                    // that to side length for the unit edge in particles.vert.
                    let side = std::f32::consts::SQRT_2 * 0.25;
                    let size = value("scale");
                    let surface = Surface {
                        params: [
                            0.,
                            gravity,
                            if streak {
                                if texture != 0 { 6. } else { 1. }
                            } else if texture != 0 {
                                2.
                            } else {
                                0.
                            },
                            num(row, 9, 6000.),
                        ],
                        reflection: [value("alpha"), value("alpharand"), value("alphadelta"), 0.],
                        emission: [
                            size * side,
                            num(values("scale"), 1, size) * side,
                            value("scaledelta") * side,
                            (value("rotationstart") - 45.).to_radians(),
                        ],
                        detail_params: colour("rgb"),
                        phong: colour("rgbrand"),
                        ..Default::default()
                    };
                    let id = self.lib.materials.len();
                    self.lib.materials.push(Material {
                        mode: 12,
                        diffuse: texture,
                        surface,
                        alpha: true,
                        additive: token("blend") == "adda",
                        ..Default::default()
                    });
                    id
                });
                let centre = add(origin, triple(row, 10));
                let velocity = add(world::rotate(triple(row, 4), angles), triple(row, 13));
                let a = triple(row, 19);
                let b = triple(row, 22);
                let d0 = value("die").clamp(0.01, 32.);
                let d1 = num(values("die"), 1, d0).clamp(d0, 32.);
                // Rain usually strikes the ground in less than a second.
                // Its ten-second authored timeout is a cap, not a spawn
                // interval. Reserve two seconds of lanes, recycle at impact.
                let window = if rain { 2. } else { (d0 + d1) * 0.5 };
                let count = ((num(row, 3, 0.) * window).ceil() as usize)
                    .min(num(row, 7, 0.) as usize)
                    .min(2048)
                    .min(budget);
                budget -= count;
                let start = self.indices.len();
                for i in 0..count {
                    let mut v = add(velocity, scale(dice.direction(), num(row, 16, 0.)));
                    let offset = match row[18] {
                        "1" => dice.box_offset(a),
                        "2" => {
                            let mut dir = dice.direction();
                            for k in 0..3 {
                                dir[k] *= b[k];
                            }
                            v = add(v, scale(dir, num(row, 25, 0.)));
                            scale(dir, a[0] + (a[1] - a[0]) * dice.next())
                        }
                        "4" => {
                            let mut p = world::rotate(add(b, dice.box_offset(a)), angles);
                            let r = num(row, 25, 0.);
                            if r > 0. {
                                p = add(p, scale(dice.direction(), r * dice.next().cbrt()));
                            }
                            p
                        }
                        _ => {
                            let r = value("spawnorg");
                            dice.box_offset([r, r, num(values("spawnorg"), 1, r)])
                        }
                    };
                    let pos = add(centre, offset);
                    v[2] += dice.signed() * num(values("spawnvel"), 1, 0.);
                    let duration = d0 + (d1 - d0) * dice.next();
                    let life = if rain { window } else { duration };
                    let cutoff = if rain {
                        rain_limit(f, pos, v, gravity, life)
                    } else {
                        1.
                    };
                    if cutoff <= 0. {
                        continue;
                    }
                    let first = self.vertices.len() as u32;
                    let light = [(i as f32 + dice.next()) / count as f32, life];
                    let normal = [dice.next(), dice.next(), cutoff, dice.next()]
                        .map(|v| (v * 127.).round() as i8);
                    for uv in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
                        self.vertices.push(Vertex {
                            pos,
                            uv,
                            light,
                            colour: v,
                            normal,
                        });
                    }
                    self.indices.extend([0, 1, 2, 0, 2, 3].map(|n| first + n));
                }
                if self.indices.len() != start {
                    self.groups.push(Group {
                        start,
                        end: self.indices.len(),
                        material: id,
                        prop: false,
                        sky_layer: false,
                        // A rain sheet or box can span many PVS leaves.
                        clusters: vec![-1],
                    });
                    batches += 1;
                }
            }
        }
        eprintln!(
            "particle bake: {batches} sets before cull, {} styles ({textured} textured), {} seeds",
            ids.len(),
            32768 - budget
        );
        Ok(())
    }
}

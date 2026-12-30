// SPDX-License-Identifier: GPL-2.0-or-later
//! BSP point emitters share the static weather stream. Only system uniforms
//! affect batching; placement, speed and lifetime are properties of each seed.
use super::*;
use atmosphere::number;

#[cfg(test)]
mod tests;

const SMOKE: f32 = 7.;
const FIRE: f32 = 8.;
const FLAMES: usize = 12;
const EMBERS: usize = 4;
const MAX_SEEDS: usize = 32768;

pub(super) struct Emitter {
    origin: V,
    cluster: i32,
    material: usize,
    count: usize,
    life: f32,
    base: f32,
    spread: f32,
    velocity: V,
}

fn random(state: &mut u32) -> f32 {
    *state = state.wrapping_mul(1664525).wrapping_add(1013904223);
    (*state >> 8) as f32 / 16777216.
}

// Advect a small patch of this field through each card. Bake the octaves
// once, rather than evaluating noise per fragment through layers of smoke.
fn turbulence() -> Texture {
    const N: usize = 128;
    let mut state = 0x27125;
    let mut field = vec![0.; N * N];
    for (step, weight) in [(16, 0.48), (8, 0.29), (4, 0.16), (2, 0.07)] {
        let side = N / step;
        let grid: Vec<_> = (0..side * side).map(|_| random(&mut state)).collect();
        let blend = |i: usize| {
            let x = (i % step) as f32 / step as f32;
            x * x * (3. - 2. * x)
        };
        for (i, v) in field.iter_mut().enumerate() {
            let (x, y) = (i % N, i / N);
            // Sample a periodic field so scrolling UVs don't expose a seam.
            let row = |j: usize| {
                let start = (j % side) * side;
                let a = grid[start + x / step];
                let b = grid[start + (x / step + 1) % side];
                a + (b - a) * blend(x)
            };
            let top = row(y / step);
            *v += weight * (top + (row(y / step + 1) - top) * blend(y));
        }
    }
    let mut texture = Texture::rgba(N as u32, N as u32, vec![]);
    texture.levels.clear();
    let mut n = N;
    loop {
        let mut pixels = Vec::with_capacity(n * n * 4);
        for i in 0..n * n {
            let byte = |v: f32| (255. * v).round() as u8;
            pixels.extend([byte(field[i]), byte(field[n * n - 1 - i]), 0, 255]);
        }
        texture.levels.push(pixels);
        if n == 1 {
            break;
        }
        for i in 0..n * n / 4 {
            let k = 2 * i + i / (n / 2) * n;
            field[i] = (field[k] + field[k + 1] + field[k + n] + field[k + n + 1]) * 0.25;
        }
        n /= 2;
    }
    texture
}

impl Scene {
    pub(super) fn emitters(&mut self, f: &Files, entities: &[Entity]) -> Result<()> {
        let mut systems = BTreeMap::new();
        let mut seeds = 0;
        let image = self.lib.textures.len();
        let mut plumes = Vec::new();
        for e in entities {
            let val = |k, d| number(e, k, d);
            let fire = match field(e, "classname") {
                "env_smokestack" if val("InitialState", 1.) != 0. => false,
                "env_fire" if val("spawnflags", 4.) as i32 & 4 != 0 => true,
                _ => continue,
            };
            if val("StartDisabled", 0.) != 0. {
                continue;
            }
            let Ok(origin) = vec(field(e, "origin")) else {
                continue;
            };
            check(origin.iter().all(|v| v.abs() <= 1e7), "emitter origin")?;
            let mut surface = Surface {
                params: [0., 0., if fire { FIRE } else { SMOKE }, 16384.],
                ..Default::default()
            };
            let (count, life, base, spread, velocity) = if fire {
                let height = val("firesize", 64.).clamp(0., 2048.);
                if height < 0.01 {
                    continue;
                }
                // env_fire selects one of four size classes. A large fire
                // has more lift, not a proportionally wider sprite sheet.
                let height = match height {
                    s if s < 36. => 38.,
                    s if s < 72. => 56.,
                    s if s < 108. => 76.,
                    _ => 100.,
                };
                // Bit 2 means smokeless, not disabled. Smoke above the flame
                // needs alpha blending rather than the fire's additive blend.
                if val("spawnflags", 4.) as i32 & 2 == 0 {
                    plumes.push((origin, height));
                }
                let life = (height / 64f32).sqrt() * 0.6;
                surface.emission = [height * 0.84, height * 0.52, 0., 0.];
                surface.detail_params = if val("firetype", 0.) == 1. {
                    [0.15, 0.62, 1., 1.]
                } else {
                    [1., 0.56, 0.22, 1.]
                };
                (
                    FLAMES + EMBERS,
                    life,
                    height * 0.2,
                    height * 0.16 / life,
                    [0., 0., height * 1.05 / life],
                )
            } else {
                let speed = val("Speed", 30.).clamp(0., 4096.);
                let length = val("JetLength", 24.).clamp(0., 16384.);
                let rate = val("Rate", 15.).clamp(0., 4096.);
                let start = val("StartSize", 9.).clamp(0., 2048.);
                let end = val("EndSize", start).clamp(0., 2048.);
                let alpha = val("renderamt", 255.).clamp(0., 255.) / 255.;
                if speed == 0. || length == 0. || rate == 0. || start.max(end) == 0. || alpha == 0.
                {
                    continue;
                }
                let life = (length / speed).clamp(0.01, 32.);
                let count = ((life * rate).ceil() as usize).clamp(1, 512);
                let (s, c) = val("WindAngle", 0.).to_radians().sin_cos();
                let wind = val("WindSpeed", 0.).clamp(-4096., 4096.);
                let [r, g, b] = vec(field(e, "rendercolor"))
                    .unwrap_or([255.; 3])
                    .map(|v| v.clamp(0., 255.) / 255.);
                // Shrinking jets are additive flames/steam. Expanding stacks
                // are smoke, which must occlude rather than add to the scene.
                let jet = end < start;
                let scale = if jet { 1.35 } else { 2. };
                surface.reflection = [alpha, 0., jet as u8 as f32, 0.];
                surface.emission = [start * scale, end * scale, 0., val("roll", 0.).to_radians()];
                surface.detail_params = [r, g, b, 1.];
                surface.phong = [val("twist", 0.).to_radians(), 0., 0., 0.];
                (
                    count,
                    life,
                    val("BaseSpread", 0.).clamp(0., 4096.),
                    val("SpreadSpeed", 0.).clamp(0., 4096.),
                    add(
                        [wind * c, wind * s, 0.],
                        world::rotate([0., 0., speed], vec(field(e, "angles")).unwrap_or_default()),
                    ),
                )
            };
            seeds += count;
            check(seeds <= MAX_SEEDS, "BSP particle seed budget")?;
            let key = (
                fire,
                surface.emission.map(f32::to_bits),
                surface.detail_params.map(f32::to_bits),
                surface.reflection[0].to_bits(),
                surface.phong[0].to_bits(),
            );
            let material = *systems.entry(key).or_insert_with(|| {
                let id = self.lib.materials.len();
                self.lib.materials.push(Material {
                    mode: 12,
                    diffuse: image as u32,
                    alpha: true,
                    additive: fire || surface.reflection[2] > 0.,
                    surface,
                    ..Default::default()
                });
                id
            });
            self.emit.push(Emitter {
                origin,
                cluster: cluster(f, origin)?,
                material,
                count,
                life,
                base,
                spread,
                velocity,
            });
        }
        if seeds == 0 {
            return Ok(());
        }
        // Add smoke after the original seed stream: changing the smokeless
        // flag cannot reshuffle the phase or colour of unrelated systems.
        let mut smoke = BTreeMap::new();
        for (origin, height) in plumes {
            const PUFFS: usize = 6;
            if seeds + PUFFS > MAX_SEEDS {
                break;
            }
            let material = *smoke.entry(height.to_bits()).or_insert_with(|| {
                let id = self.lib.materials.len();
                self.lib.materials.push(Material {
                    mode: 12,
                    diffuse: image as u32,
                    alpha: true,
                    surface: Surface {
                        params: [0., 0., SMOKE, 16384.],
                        emission: [0.48 * height, 1.24 * height, 0., 0.35],
                        reflection: [0.19, 0., 0., 0.],
                        detail_params: [0.22, 0.21, 0.2, 1.],
                        ..Default::default()
                    },
                    ..Default::default()
                });
                id
            });
            self.emit.push(Emitter {
                origin: add(origin, [0., 0., 0.8 * height]),
                cluster: cluster(f, origin)?,
                material,
                count: PUFFS,
                life: 2.,
                base: height * 0.12,
                spread: height * 0.21,
                velocity: [0., 0., height * 0.65],
            });
            seeds += PUFFS;
        }
        check(image < 8191, "GPU texture table full")?;
        self.lib.textures.push(turbulence());
        self.vertices.reserve(seeds * 4);
        self.indices.reserve(seeds * 6);
        let mut state = 0x6a41a55;
        let mut rand = || random(&mut state);
        for e in &self.emit {
            let fire = self.lib.materials[e.material].surface.params[2] == FIRE;
            let start = self.indices.len();
            let phase = rand();
            for i in 0..e.count {
                let ember = fire && i >= FLAMES;
                let (s, c) = (std::f32::consts::TAU * rand()).sin_cos();
                let radius = e.base * rand().sqrt();
                let pos = add(e.origin, [c * radius, s * radius, 0.]);
                let speed = e.spread * rand().sqrt();
                let mut velocity = add(e.velocity, [c * speed, s * speed, 0.]);
                let mut life = e.life;
                if fire {
                    life *= 0.85 + rand() * 0.3;
                    velocity[2] *= if ember { 1.55 } else { 0.8 + 0.3 * rand() };
                }
                let lanes = if ember {
                    EMBERS
                } else if fire {
                    FLAMES
                } else {
                    e.count
                };
                let light = [(phase + (i % lanes) as f32 / lanes as f32).fract(), life];
                let normal = [
                    (127. * rand()) as i8,
                    (127. * rand()) as i8,
                    127,
                    if ember { -127 } else { 0 },
                ];
                let first = self.vertices.len() as u32;
                for uv in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
                    self.vertices.push(Vertex {
                        pos,
                        uv,
                        light,
                        colour: velocity,
                        normal,
                    });
                }
                self.indices.extend([0, 1, 2, 0, 2, 3].map(|n| first + n));
            }
            self.groups.push(Group {
                start,
                end: self.indices.len(),
                material: e.material,
                prop: false,
                sky_layer: false,
                clusters: vec![e.cluster],
            });
        }
        Ok(())
    }
}

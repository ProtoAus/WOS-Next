// SPDX-License-Identifier: GPL-2.0-or-later
//! Static fixtures share the world vertex/index buffers and PVS. Only the
//! camera-facing offset of a light or sprite changes, in the vertex shader.
use super::*;
use atmosphere::number;
use std::collections::BTreeMap;

pub(super) mod decals;

fn norm(v: V) -> V {
    scale(v, dot(v, v).max(1e-12).sqrt().recip())
}
fn colour(e: &Entity) -> V {
    let c = vec(field(e, "rendercolor")).unwrap_or([255.; 3]);
    scale(
        c,
        number(e, "renderamt", 255.).clamp(0., 255.) / (255. * 255.),
    )
}
fn fixed(e: &Entity) -> bool {
    field(e, "parentname").is_empty() && field(e, "StartDisabled") != "1"
}
impl Scene {
    fn fixture(&mut self, material: usize, verts: [Vertex; 4], cluster: i32) {
        let offset = self.vertices.len() as u32;
        let start = self.indices.len();
        self.vertices.extend(verts);
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| offset + i));
        self.groups.push(Group {
            material,
            prop: false,
            sky_layer: false,
            clusters: vec![cluster],
            start,
            end: start + 6,
        });
    }
    fn fx_material(&mut self, mut m: Material, mode: u32, additive: bool) -> usize {
        m.mode = mode;
        m.alpha = true;
        m.additive = additive;
        m.cutoff = 0.;
        let i = self.lib.materials.len();
        self.lib.materials.push(m);
        i
    }
    fn line(&mut self, a: V, b: V, half: f32, mat: usize, cluster: i32) {
        // Crossed strips: stable thickness at grazing angles without CPU-facing geometry.
        let axis = norm(add(b, scale(a, -1.)));
        let side = norm(cross(
            axis,
            if axis[2].abs() < 0.95 {
                [0., 0., 1.]
            } else {
                [1., 0., 0.]
            },
        ));
        for dir in [side, cross(axis, side)] {
            self.fixture(
                mat,
                from_fn(|i| {
                    let pos = add(
                        if i < 2 { a } else { b },
                        scale(dir, if i == 0 || i == 3 { -half } else { half }),
                    );
                    Vertex {
                        pos,
                        uv: [f32::from(i == 1 || i == 2), f32::from(i >= 2)],
                        light: [-2.; 2],
                        colour: [1.; 3],
                        ..Default::default()
                    }
                }),
                cluster,
            );
        }
    }
    pub(super) fn fixtures(&mut self, f: &Files, ents: &[Entity]) -> Result<()> {
        let named: BTreeMap<_, _> = ents
            .iter()
            .filter_map(|e| {
                let name = field(e, "targetname");
                if name.is_empty() {
                    return None;
                }
                Some((name.to_ascii_lowercase(), vec(field(e, "origin")).ok()?))
            })
            .collect();
        let mut mats = BTreeMap::new();
        let mut cards = 0;
        let mut ropes = 0;
        let mut beams = 0;
        let live = !self.lights.lamps.is_empty();
        for e in ents {
            // A glow may ride on a train. Nothing else here moves.
            let train = if live && field(e, "classname") == "env_glow" {
                crowd::train(ents, e)
            } else {
                None
            };
            if !fixed(e) && train.is_none() {
                continue;
            }
            if cards + beams + ropes >= 8192 {
                break;
            }
            let class = field(e, "classname");
            if !matches!(
                class,
                "env_glow"
                    | "env_sprite"
                    | "env_lightglow"
                    | "env_laser"
                    | "move_rope"
                    | "keyframe_rope"
            ) {
                continue;
            }
            let Ok(mut pos) = vec(field(e, "origin")) else {
                continue;
            };
            let cell = cluster(f, pos).unwrap_or(-1);
            match class {
                "env_glow" | "env_sprite" | "env_lightglow" => {
                    if class == "env_sprite"
                        && !field(e, "targetname").is_empty()
                        && number(e, "spawnflags", 0.) as i32 & 1 == 0
                    {
                        continue;
                    }
                    let is_glow = class == "env_lightglow";
                    let mut facing = [0, 0, 0, 127];
                    let outer = if is_glow {
                        number(e, "OuterMaxDist", 0.)
                    } else {
                        0.
                    };
                    let mode = field(e, "rendermode");
                    let front = matches!(mode, "3" | "9");
                    let dim = front && field(e, "renderfx") != "14";
                    let (source, w, h, start, end) = if is_glow {
                        // The entity is typically just inside a fixture. Move
                        // it to the specified offset before depth testing.
                        if let Ok([pitch, yaw, _]) = vec(field(e, "angles")) {
                            let (sy, cy) = yaw.to_radians().sin_cos();
                            let (sp, cp) = pitch.to_radians().sin_cos();
                            let dir = [cy * cp, sy * cp, -sp];
                            if number(e, "spawnflags", 0.) as i32 & 1 != 0 {
                                facing = pack_normal(dir);
                            }
                            pos = add(pos, scale(dir, number(e, "GlowProxySize", 0.)));
                        }
                        // Source uses angular half extents at a distance of 100.
                        facing[3] = 64;
                        let mut glow = None;
                        if f.contains_key("materials/sprites/light_glow02_add_noz.vmt") {
                            glow = self.lib.get(f, "sprites/light_glow02_add_noz").ok();
                        }
                        (
                            glow,
                            2. * number(e, "HorizontalGlowSize", 32.),
                            2. * number(e, "VerticalGlowSize", 32.),
                            number(e, "MinDist", 0.),
                            number(e, "MaxDist", 0.),
                        )
                    } else {
                        let name = key(field(e, "model"));
                        let name = name.trim_end_matches(".vmt");
                        let source = self.lib.get(f, name).ok();
                        let (w, h) = if let Some(i) = source {
                            let tex = &self.lib.textures[self.lib.materials[i].diffuse as usize];
                            (tex.w as f32, tex.h as f32)
                        } else if matches!(name, "sprites/light_glow03" | "sprites/light_glow02") {
                            (64., 64.)
                        } else {
                            continue;
                        };
                        let size = number(e, "scale", 1.);
                        let size = if size <= 0. { 1. } else { size };
                        (source, w * size, h * size, 0., 0.)
                    };
                    if w <= 0. || h <= 0. {
                        continue;
                    }
                    let add = is_glow || matches!(mode, "3" | "5" | "9");
                    let material = *mats
                        .entry((
                            source,
                            start.to_bits(),
                            end.to_bits(),
                            outer.to_bits(),
                            is_glow,
                            front,
                            dim,
                            add,
                        ))
                        .or_insert_with(|| {
                            let mut m = source.map(|id| self.lib.materials[id]).unwrap_or_default();
                            if source.is_none() {
                                m.tint = [1.; 4];
                                m.normal = 1;
                                m.frames = 1;
                            }
                            m.surface.phase = [start, end, outer, if dim { 1. } else { 0. }];
                            // Glow sprites and halos are shown in front of the
                            // world while their lamp is visible (gpu.c, world.vert).
                            // Other sprites are ordinary cards with real depth.
                            let mode = match (is_glow, front) {
                                (true, _) => 11,
                                (_, true) => 10,
                                _ => 15,
                            };
                            self.fx_material(m, mode, add)
                        });
                    let mut colour = colour(e);
                    if front {
                        // These also fade by renderamt in the alpha channel.
                        colour = scale(colour, (number(e, "renderamt", 255.) / 255.).clamp(0., 1.));
                    }
                    if let Some(train) = train {
                        self.glows.list.push((train, self.vertices.len(), pos));
                    }
                    self.fixture(
                        material,
                        [[0., 0.], [1., 0.], [1., 1.], [0., 1.]].map(|uv| Vertex {
                            pos,
                            uv,
                            colour,
                            normal: facing,
                            light: [w.min(2048.), h.min(2048.)],
                        }),
                        cell,
                    );
                    cards += 1;
                }
                "env_laser" => {
                    if number(e, "spawnflags", 0.) as u32 & 1 == 0 {
                        continue;
                    }
                    let Some(&end) = named.get(&field(e, "LaserTarget").to_ascii_lowercase())
                    else {
                        continue;
                    };
                    let [r, g, b] = colour(e);
                    let m = self.fx_material(
                        Material {
                            tint: [r, g, b, 0.6],
                            ..Default::default()
                        },
                        1,
                        true,
                    );
                    self.line(
                        pos,
                        end,
                        number(e, "width", 1.).clamp(0.1, 32.) * 0.5,
                        m,
                        cell,
                    );
                    beams += 1;
                }
                _ => {
                    let Some(&end) = named.get(&field(e, "NextKey").to_ascii_lowercase()) else {
                        continue;
                    };
                    let n = (number(e, "Subdiv", 2.) as usize + 1).clamp(2, 12);
                    let width = number(e, "Width", 1.).clamp(0.1, 8.) * 0.5;
                    let slack = number(e, "Slack", 0.).clamp(0., 1024.);
                    let length = dot(add(end, scale(pos, -1.)), add(end, scale(pos, -1.))).sqrt();
                    let sag = (0.375 * slack * length).sqrt();
                    let m = self.fx_material(
                        Material {
                            tint: [0.065, 0.065, 0.065, 1.],
                            ..Default::default()
                        },
                        1,
                        false,
                    );
                    let mut a = pos;
                    for j in 1..=n {
                        let u = j as f32 / n as f32;
                        let mut b = add(scale(pos, 1. - u), scale(end, u));
                        b[2] -= sag * 4. * u * (1. - u);
                        self.line(a, b, width, m, cell);
                        a = b;
                    }
                    ropes += 1;
                }
            }
        }
        if cards + beams + ropes > 0 {
            eprintln!("fixtures: {cards} sprites/glows, {beams} beams, {ropes} rope spans");
        }
        Ok(())
    }
}

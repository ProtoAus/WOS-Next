// SPDX-License-Identifier: GPL-2.0-or-later
//! All particle seeds, including rain collisions, are computed once on CPU
//! workers. Per-frame rendering uses immutable geometry and the view clock.
use super::{
    pcf::{self, Kind, System},
    *,
};
use std::collections::BTreeSet;

#[cfg(test)]
mod rain_tests;
#[cfg(test)]
mod ribbon_tests;

const MAX_SEEDS: usize = 32768;
const MAX_SYSTEMS: usize = 512;
const CORNERS: [[f32; 2]; 4] = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];

// Trace each chord front to back. Point samples can leap through a thin
// roof in one step; BSP leaf contents cover the solid world, not props.
struct Rain<'a> {
    nodes: &'a [u8],
    planes: &'a [u8],
    leaves: &'a [u8],
    wide: bool,
    remaining: usize,
}
impl Rain<'_> {
    fn hit(&mut self, node: i32, a: V, b: V, depth: usize) -> Result<Option<f32>> {
        check(depth < 128 && self.remaining > 0, "rain trace budget")?;
        self.remaining -= 1;
        if node < 0 {
            let leaf = (!node) as usize * if self.wide { 56 } else { 32 };
            return Ok((self.leaves.u(leaf)? & 0x21 != 0).then_some(0.));
        }
        let n = node as usize * if self.wide { 48 } else { 32 };
        let p = self.nodes.u(n)? * 20;
        let normal = self.planes.vec3(p)?;
        let d = self.planes.f(p + 12)?;
        let start = dot(a, normal) - d;
        let end = dot(b, normal) - d;
        let side = (start < 0.) as usize;
        let first = self.nodes.i(n + 4 + 4 * side)?;
        if side == (end < 0.) as usize {
            return self.hit(first, a, b, depth + 1);
        }
        let t = (start / (start - end)).clamp(0., 1.);
        let mid = add(scale(a, 1. - t), scale(b, t));
        if let Some(fraction) = self.hit(first, a, mid, depth + 1)? {
            return Ok(Some(fraction * t));
        }
        let last = self.nodes.i(n + 8 - 4 * side)?;
        Ok(self
            .hit(last, mid, b, depth + 1)?
            .map(|fraction| t + (1. - t) * fraction))
    }
}
fn cutoff(f: &Files, pos: V, v: V, life: f32, params: [f32; 4]) -> f32 {
    let mut trace = Rain {
        nodes: &f["5"],
        planes: &f["1"],
        leaves: &f["10"],
        wide: wide(f),
        remaining: 768,
    };
    let mut a = pos;
    let mut lengths = [0.; 8];
    for n in 1..=8 {
        let t = n as f32 * life / 8.;
        let mut b = add(pos, scale(v, t));
        b[2] -= 0.5 * params[1] * t * t;
        let delta = add(b, scale(a, -1.));
        let length = dot(delta, delta).sqrt();
        match trace.hit(0, a, b, 0) {
            Ok(None) => (),
            Err(_) => return 0.,
            Ok(Some(q)) => {
                // Keep the leading half of the streak above the hit plane.
                // Travel back along *all* preceding chords. With gravity the
                // last chord can be longer than the preceding ones.
                let mut reserve = params[0] * 0.5;
                lengths[n - 1] = length;
                let mut fraction = q;
                for j in (0..n).rev() {
                    if fraction * lengths[j] > reserve {
                        return (j as f32 + fraction - reserve / lengths[j]) / 8.;
                    }
                    reserve -= fraction * lengths[j];
                    fraction = 1.;
                }
                return 0.;
            }
        }
        lengths[n - 1] = length;
        a = b;
    }
    1.
}
struct Job {
    system: usize,
    material: usize,
    origin: V,
    angles: V,
    seed: u32,
    count: usize,
    output: Vec<Vertex>,
}
fn pick(r: [f32; 2], dice: &mut Dice) -> f32 {
    r[0] + (r[1] - r[0]) * dice.next()
}
impl Job {
    fn bake(&mut self, f: &Files, s: &System) {
        let mut dice = Dice(self.seed);
        for i in 0..self.count {
            let mut dir = dice.direction();
            for (d, k) in dir.iter_mut().zip(s.bias) {
                *d *= k;
            }
            let base = add(self.origin, s.origin.sample(&mut dice));
            let pos = add(
                add(base, world::rotate(s.offset.sample(&mut dice), self.angles)),
                scale(dir, pick(s.shell, &mut dice)),
            );
            let mut v = add(
                s.drift,
                world::rotate(s.local.sample(&mut dice), self.angles),
            );
            v = add(v, scale(dir, pick(s.radial, &mut dice)));
            v = add(v, scale(dice.direction(), s.jitter));
            let (life, visible) = if s.kind == Kind::Rain {
                // Use the authored trail rate (not max_particles/die); an
                // impact makes the rest of that slot's cycle invisible.
                let cycle = (s.count as f32 / s.rate).min(2.);
                (cycle, cutoff(f, pos, v, cycle, s.surface.params))
            } else {
                (pick(s.life, &mut dice), 1.)
            };
            let phase = if s.burst {
                0.
            } else {
                (i as f32 + dice.next()) / self.count as f32
            };
            let mut normal =
                [dice.next(), dice.next(), visible, dice.next()].map(|v| (v * 127.).round() as i8);
            normal[2] = (visible * 127.).floor() as i8;
            if normal[2] != 0 {
                self.output.push(Vertex {
                    pos,
                    colour: v,
                    light: [phase, life],
                    normal,
                    ..Default::default()
                });
            }
        }
    }
}

fn enabled(e: &Entity<'_>) -> bool {
    e.iter().fold(true, |active, (k, v)| {
        if k.eq_ignore_ascii_case("start_active") {
            v.parse::<f32>().unwrap_or(0.) != 0.
        } else if k.eq_ignore_ascii_case("startdisabled") {
            v.parse::<f32>().unwrap_or(0.) == 0.
        } else {
            active
        }
    })
}
impl Scene {
    fn pcf_material(&mut self, f: &Files, s: &System) -> usize {
        let mut surface = s.surface;
        let mut additive = false;
        let mut diffuse = 0;
        match self.lib.get(f, &s.path) {
            Ok(id) => {
                let m = self.lib.materials[id];
                diffuse = m.diffuse;
                additive = m.additive;
            }
            Err(e) => eprintln!("particle image {}: {e}", s.path),
        }
        if diffuse == 0 {
            surface.params[2] = if surface.params[2] == 6. { 1. } else { 0. };
        }
        if s.kind == Kind::Rope {
            surface.emission[0] *= 0.25;
            surface.emission[1] = surface.emission[0];
            surface.params[1] = 0.; // segment endpoints already include gravity
        }
        let id = self.lib.materials.len();
        self.lib.materials.push(Material {
            mode: 12,
            diffuse,
            surface,
            tint: s.radius_curve,
            alpha: true,
            additive,
            ..Default::default()
        });
        id
    }
    fn ribbon(&mut self, s: &System, job: &Job) {
        let origin = add(job.origin, s.origin.mid);
        let n = job.count;
        // One picture runs along the whole ribbon. Started again in every
        // segment, its first and last row show as a line at each joint: the
        // smaller copies used from afar are blurred there.
        let image = self.lib.materials[job.material].diffuse as usize;
        let repeat = (image != 0).then(|| self.lib.textures[image].h as f32 * s.texel);
        for i in 0..n {
            let first = self.vertices.len() as u32;
            for mut uv in CORNERS {
                let age = (i as f32 + uv[1]) / n as f32;
                let rise = -0.5 * s.surface.params[1] * (age * s.life[1]).powi(2);
                let mut pos = origin;
                pos[2] += rise;
                if let Some(repeat) = repeat {
                    uv[1] = rise.abs() / repeat;
                }
                self.vertices.push(Vertex {
                    pos,
                    uv,
                    light: [age, 1.],
                    normal: [0, 0, 127, 0],
                    ..Default::default()
                });
            }
            self.indices.extend([0, 1, 2, 0, 2, 3].map(|j| first + j));
        }
    }
    pub(super) fn embedded_particles(
        &mut self,
        f: &Files,
        entities: &[Entity<'_>],
    ) -> Result<bool> {
        let mut systems = vec![];
        let mut names = vec![];
        let mut links = BTreeMap::<&str, Vec<usize>>::new();
        let mut unsupported = 0;
        for data in f
            .range("@pcf/".to_string()..)
            .take_while(|(k, _)| k.starts_with("@pcf/"))
            .map(|(_, v)| v)
        {
            let doc = dmx::parse(data)?;
            for e in doc
                .iter()
                .filter(|e| e.kind == "DmeParticleSystemDefinition" && !e.name.is_empty())
            {
                if systems.len() >= MAX_SYSTEMS {
                    unsupported += 1;
                    continue;
                }
                let Some(s) = pcf::compile(&doc, e) else {
                    unsupported += 1;
                    continue;
                };
                let name = e.name;
                links.entry(name).or_default().push(systems.len());
                names.push(name);
                systems.push(s);
            }
            // A child is activated by its parent's entity, not by every
            // entity using that library. A single hop, as in the WOS bake.
            for parent in doc
                .iter()
                .filter(|e| e.kind == "DmeParticleSystemDefinition")
            {
                for &link in parent.ids("children").iter().take(32) {
                    if let Some(&id) = doc[link].ids("child").first()
                        && let Some(i) = names.iter().position(|n| *n == doc[id].name)
                    {
                        let row = links.entry(parent.name).or_default();
                        if row.len() < 32 && !row.contains(&i) {
                            row.push(i);
                        }
                    }
                }
            }
        }
        let active = entities
            .iter()
            .filter(|e| field(e, "classname") == "info_particle_system" && enabled(e));
        if systems.is_empty() {
            let n = active.count();
            if n != 0 {
                eprintln!(
                    "particles: {n} active entities without usable embedded systems; checking legacy bake"
                );
            }
            return Ok(false);
        }
        let mut jobs = vec![];
        let mut budget = MAX_SEEDS;
        let mut materials = BTreeMap::new();
        let mut missing = BTreeSet::new();
        let (mut placed, mut drops, mut trails, mut ropes, mut bursts) = (0, 0, 0, 0, 0);
        let (workers, profile) = loading::config();
        for e in active {
            placed += 1;
            let effect = field(e, "effect_name");
            let Some(ids) = links.get(effect) else {
                missing.insert(effect);
                continue;
            };
            let Ok(origin) = vec(field(e, "origin")) else {
                drops += 1;
                continue;
            };
            let angles = vec(field(e, "angles")).unwrap_or_default();
            for &system in ids {
                let s = &systems[system];
                let mut count = s.count;
                if s.kind == Kind::Rope {
                    count = count.saturating_sub(1).min(64);
                }
                if count == 0 || jobs.len() >= 2048 || count > budget {
                    drops += 1;
                    continue;
                }
                budget -= count;
                trails += usize::from(s.kind == Kind::Rain);
                ropes += usize::from(s.kind == Kind::Rope);
                bursts += usize::from(s.burst);
                let material = *materials
                    .entry(system)
                    .or_insert_with(|| self.pcf_material(f, s));
                let seed = 0x236abcdu32.wrapping_add(0x9e3779b9u32.wrapping_mul(jobs.len() as u32));
                if profile {
                    eprintln!(
                        "particle {effect} -> {} count={count} rate={:.3} image={} additive={} approx={}",
                        names[system],
                        s.rate,
                        self.lib.materials[material].diffuse,
                        self.lib.materials[material].additive,
                        s.approximate
                    );
                }
                jobs.push(Job {
                    system,
                    material,
                    origin,
                    angles,
                    seed,
                    count,
                    output: Vec::with_capacity(count),
                });
            }
        }
        // Deterministic output order regardless of which worker traced a
        // particular sheet. Avoid thread launches for small non-rain maps.
        let lanes = if trails >= 2 || MAX_SEEDS - budget >= 4096 {
            workers.min(jobs.len())
        } else {
            1
        };
        loading::batches(lanes, jobs.iter_mut(), |job| {
            let s = &systems[job.system];
            if s.kind != Kind::Rope {
                job.bake(f, s);
            }
            Ok(())
        })?;
        let base = self.groups.len();
        let before = self.indices.len();
        for job in &jobs {
            let start = self.indices.len();
            let s = &systems[job.system];
            if s.kind == Kind::Rope {
                self.ribbon(s, job);
            } else {
                for &seed in &job.output {
                    let first = self.vertices.len() as u32;
                    self.vertices
                        .extend(CORNERS.map(|uv| Vertex { uv, ..seed }));
                    self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
                }
            }
            if self.indices.len() > start {
                self.groups.push(Group {
                    start,
                    end: self.indices.len(),
                    material: job.material,
                    prop: false,
                    sky_layer: false,
                    clusters: vec![-1],
                });
            }
        }
        let textured = materials
            .values()
            .filter(|&&i| self.lib.materials[i].diffuse != 0)
            .count();
        let approx = materials
            .keys()
            .filter(|&&i| systems[i].approximate)
            .count();
        eprintln!(
            "embedded particles: {placed} active entities, {} systems ({trails} rain, {ropes} ribbons, {bursts} bursts), {} batches, {} seeds, {textured}/{} textured styles, {approx} approximate, {} missing names, {unsupported} unsupported definitions, {drops} dropped",
            jobs.len(),
            self.groups.len() - base,
            (self.indices.len() - before) / 6,
            materials.len(),
            missing.len()
        );
        if profile {
            for name in missing.iter().take(32) {
                eprintln!("unresolved particle: {name:?}");
            }
        }
        Ok(true)
    }
}

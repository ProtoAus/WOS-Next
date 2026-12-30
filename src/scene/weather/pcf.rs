// SPDX-License-Identifier: GPL-2.0-or-later
//! Map-owned particle libraries. Read from the BSP index only, never execute
//! scripts or follow library names on disk. Materials go through the same
//! bounded resolver as a world face. Keep the original DMX bytes until scene
//! construction, not references into a movable mount table.
use super::{
    dmx::{self, Element},
    *,
};
use std::collections::BTreeSet;

fn libraries(f: &Files) -> Result<Vec<String>> {
    let level = std::str::from_utf8(f.get("@level").ok_or("missing level name")?)?;
    let manifest = format!("maps/{level}_particles.txt");
    let mut names = vec![];
    if f.contains_key(&manifest) {
        check(
            embedded_size(f, &manifest)? <= 65536,
            "particle manifest too large",
        )?;
        let bytes = read_embedded(f, &manifest)?;
        let mut tokens = std::str::from_utf8(&bytes)?
            .lines()
            .flat_map(|s| {
                s.split("//")
                    .next()
                    .unwrap()
                    .split(['"', '{', '}', '\t', ' ', '\r'])
            })
            .filter(|s| !s.is_empty());
        while let Some(k) = tokens.next() {
            if k.eq_ignore_ascii_case("file")
                && let Some(file) = tokens.next()
            {
                let name = key(file.trim_start_matches('!'));
                if name.starts_with("particles/")
                    && name.ends_with(".pcf")
                    && f.contains_key(&name)
                    && !names.contains(&name)
                {
                    names.push(name);
                    check(names.len() <= 16, "particle library limit")?;
                }
            }
        }
    } else {
        names.extend(
            f.range("particles/".to_owned()..)
                .map(|(k, _)| k)
                .take_while(|k| k.starts_with("particles/"))
                .filter(|k| k.ends_with(".pcf"))
                .take(17)
                .cloned(),
        );
        check(names.len() <= 16, "particle library limit")?;
    }
    Ok(names)
}
fn image(e: &Element<'_>) -> Option<String> {
    let name = key(e.text("material"));
    let path = name
        .strip_prefix("materials/")
        .unwrap_or(&name)
        .trim_end_matches(".vmt");
    (path.len() <= 240
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" _-./".contains(&b)))
    .then(|| path.to_owned())
}
pub(crate) fn prepare_particles(f: &mut Files, materials: &mut BTreeSet<String>) {
    let mut remaining = 8 << 20;
    let mut loaded = 0;
    let mut definitions = 0;
    let names = libraries(f).unwrap_or_else(|e| {
        eprintln!("particle manifest: {e}");
        vec![]
    });
    for name in names {
        let bytes = (|| -> Result<_> {
            let n = embedded_size(f, &name)?;
            check(n <= remaining && n <= 4 << 20, "particle byte budget")?;
            remaining -= n;
            let data = read_embedded(f, &name)?;
            let doc = dmx::parse(&data)?;
            let defs = doc
                .iter()
                .filter(|e| e.kind == "DmeParticleSystemDefinition");
            let count = defs.clone().count();
            check(definitions + count <= 512, "too many PCF definitions")?;
            definitions += count;
            materials.extend(defs.filter_map(image));
            Ok(data)
        })();
        match bytes {
            Ok(bytes) => {
                f.insert(format!("@pcf/{loaded}"), bytes);
                loaded += 1;
            }
            Err(e) => eprintln!("embedded particle library: {e}"),
        }
    }
    if loaded == 0 {
        materials.extend(particle_materials(f).iter().map(|s| s.to_string()));
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Billboard,
    Flat,
    Trail,
    Rain,
    Rope,
}
#[derive(Default, Clone, Copy)]
pub(super) struct Range {
    pub mid: V,
    pub half: V,
}
impl Range {
    fn new(a: V, b: V) -> Self {
        Self {
            mid: scale(add(a, b), 0.5),
            half: scale(add(b, scale(a, -1.)), 0.5),
        }
    }
    pub fn sample(self, dice: &mut Dice) -> V {
        add(self.mid, dice.box_offset(self.half))
    }
}
pub(super) struct System {
    pub path: String,
    pub kind: Kind,
    pub surface: Surface,
    pub radius_curve: [f32; 4],
    pub life: [f32; 2],
    pub count: usize,
    pub rate: f32,
    pub burst: bool,
    pub origin: Range,
    pub offset: Range,
    pub local: Range,
    pub drift: V,
    pub jitter: f32,
    pub shell: [f32; 2],
    pub bias: V,
    pub radial: [f32; 2],
    /// Units of a ribbon that one texel covers.
    pub texel: f32,
    pub approximate: bool,
}
impl Element<'_> {
    fn xyz(&self, k: &str) -> V {
        let v = self.vector(k, [0.; 4]);
        from_fn(|i| v[i].clamp(-100000., 100000.))
    }
    fn pair(&self, lo: &str, hi: &str) -> Range {
        Range::new(self.xyz(lo), self.xyz(hi))
    }
}

/// Compile a finite subset of Source operators into the existing analytic
/// particle program. It's not an interpreter: reject other renderers rather
/// than showing an unrelated sprite. Surface fields are documented in GLSL.
pub(super) fn compile(doc: &[Element<'_>], e: &Element<'_>) -> Option<System> {
    let path = image(e)?;
    let mut ops = BTreeMap::new();
    let mut scales = vec![];
    let mut approximate = false;
    for key in [
        "emitters",
        "initializers",
        "operators",
        "renderers",
        "forces",
        "constraints",
    ] {
        let ids = e.ids(key);
        if ids.len() > 64 {
            return None;
        }
        for &i in ids {
            let op = &doc[i];
            let name = op.text("functionName");
            match name {
                "Radius Scale" => scales.push(op),
                "emit_continuously"
                | "emit_instantaneously"
                | "render_sprite_trail"
                | "render_rope"
                | "render_animated_sprites"
                | "Position Within Box Random"
                | "Position Within Sphere Random"
                | "Position Modify Offset Random"
                | "Lifetime Random"
                | "Radius Random"
                | "Alpha Random"
                | "Rotation Random"
                | "Rotation Spin Roll"
                | "Color Random"
                | "Movement Basic"
                | "Lifespan Decay"
                | "Alpha Fade and Decay"
                | "Alpha Fade In Random"
                | "Alpha Fade Out Random"
                | "Velocity Random" => (),
                _ => approximate = true,
            }
            ops.insert(name, op);
        }
    }
    let empty = Element::default();
    let op = |key: &str| ops.get(key).copied().unwrap_or(&empty);
    let renderer = &doc[*e.ids("renderers").first()?];
    let kind = match renderer.text("functionName") {
        "render_rope" => Kind::Rope,
        "render_sprite_trail"
            if op("Collision via traces").num("kill particle on collision", 0.) != 0. =>
        {
            Kind::Rain
        }
        "render_sprite_trail" => Kind::Trail,
        "render_animated_sprites" if renderer.num("orientation_type", 0.) == 2. => Kind::Flat,
        "render_animated_sprites" => Kind::Billboard,
        _ => return None,
    };
    let life = op("Lifetime Random");
    let (a, b) = (life.num("lifetime_min", 1.), life.num("lifetime_max", 1.));
    let lo = a.min(b).clamp(0.01, 180.);
    let hi = a.max(b).clamp(0.01, 180.);
    let continuous = ops.contains_key("emit_continuously");
    let duration = op("emit_continuously")
        .num("emission_duration", 0.)
        .clamp(0., 180.);
    let burst = duration > 0. || (!continuous && ops.contains_key("emit_instantaneously"));
    let cap = e.num("max_particles", 1000.).clamp(0., 8192.);
    let nominal = if continuous {
        op("emit_continuously")
            .num("emission_rate", 100.)
            .clamp(0., 8192.)
    } else {
        0.
    };
    let rate = if kind == Kind::Rain {
        nominal
    } else {
        nominal.min(cap / hi)
    };
    let count = if duration > 0. {
        (duration * nominal).ceil()
    } else if burst {
        op("emit_instantaneously").num("num_to_emit", 0.)
    } else {
        (rate
            * if kind == Kind::Rain {
                2.
            } else {
                (lo + hi) * 0.5
            })
        .ceil()
    }
    .min(cap) as usize;
    if count == 0 {
        return None;
    }
    let sphere = op("Position Within Sphere Random");
    let box_op = op("Position Within Box Random");
    let offset = op("Position Modify Offset Random");
    let mut origin = box_op.pair("min", "max");
    let mut shifted = offset.pair("offset min", "offset max");
    if offset.num("offset in local space 0/1", 0.) == 0. {
        origin.mid = add(origin.mid, shifted.mid);
        origin.half = add(origin.half, shifted.half);
        shifted = Range::default();
    }
    let vr = op("Velocity Random");
    let mut local = Range::default();
    for v in [vr, sphere] {
        let s = v.pair(
            "speed_in_local_coordinate_system_min",
            "speed_in_local_coordinate_system_max",
        );
        local.mid = add(local.mid, s.mid);
        local.half = add(local.half, s.half);
    }
    let noise = op("Velocity Noise");
    let variation = noise.pair("output minimum", "output maximum");
    let mut drift = if noise.num("Apply Velocity in Local Space (0/1)", 0.) != 0. {
        local.mid = add(local.mid, variation.mid);
        local.half = add(local.half, variation.half);
        [0.; 3]
    } else {
        variation.mid
    };
    let force = op("random force").pair("min force", "max force");
    let rms = (dot(force.half, force.half) * hi.min(1.) / 600.).sqrt();
    drift = add(drift, scale(force.mid, 0.5 * hi.min(1.)));
    let jitter = ((vr.num("random_speed_min", 0.) + vr.num("random_speed_max", 0.)) * 0.5)
        .abs()
        .clamp(0., 10000.)
        + rms;
    let mut gravity = -op("Movement Basic").xyz("gravity")[2];
    // WOS treats an acceleration that saturates within the lifetime as
    // terminal velocity (the upward beams on Boreas would otherwise escape).
    let speed = op("Movement Max Velocity").num("Maximum Velocity", 0.);
    if speed > 0. && gravity.abs() * hi >= speed {
        drift[2] -= gravity.signum() * speed;
        gravity = 0.;
    }
    let base = e.vector("color", [255.; 4]);
    let c0 = op("Color Random").vector("color1", base);
    let c1 = op("Color Random").vector("color2", c0);
    let alpha = op("Alpha Random");
    let a0 = alpha.num("alpha_min", base[3]).clamp(0., 255.);
    let a1 = alpha.num("alpha_max", a0).clamp(0., 255.);
    let decay = op("Alpha Fade and Decay");
    let fade = |name: &str, key: &str| {
        let a = op(name);
        let t = a.num(key, 0.);
        if a.num("proportional 0/1", 0.) != 0. {
            t
        } else {
            t / hi
        }
    };
    let fade_in = fade("Alpha Fade In Random", "fade in time max");
    let fade_out = fade("Alpha Fade Out Random", "fade out time max");
    let radius = op("Radius Random");
    let r0 = radius
        .num("radius_min", e.num("radius", 5.))
        .clamp(0., 4096.);
    let r1 = radius.num("radius_max", r0).clamp(0., 4096.);
    let start = scales
        .first()
        .unwrap_or(&&empty)
        .num("radius_start_scale", 1.)
        .clamp(0., 64.);
    let end = scales
        .last()
        .unwrap_or(&&empty)
        .num("radius_end_scale", 1.)
        .clamp(0., 64.);
    // Tensor2's portals have two operators meeting at 20% of life.
    // Interpolate each particle's own radius, not the mean growth per second.
    let (middle, knot) = if scales.len() >= 2 {
        (
            scales[0].num("radius_end_scale", 1.).clamp(0., 64.),
            scales[0].num("end_time", 1.).clamp(0.001, 0.999),
        )
    } else {
        (end, 1.)
    };
    let maximum = start.max(middle).max(end).max(0.0001);
    let radius_curve = [start / maximum, middle / maximum, end / maximum, knot];
    let rotation = op("Rotation Random");
    let roll = rotation.num("rotation_offset_min", 0.).clamp(-3600., 3600.);
    let spin = op("Rotation Spin Roll")
        .num("spin_rate_degrees", 0.)
        .clamp(-3600., 3600.);
    let (mode, geometry) = match kind {
        Kind::Rope => (2., -2.),
        Kind::Flat => (2., -1.),
        Kind::Rain => (6., renderer.num("max length", 80.).clamp(1., 256.)),
        Kind::Trail => (6., renderer.num("max length", 2000.).clamp(1., 10000.)),
        Kind::Billboard => (2., 0.),
    };
    let distance = e.num("maximum draw distance", 100000.);
    let surface = Surface {
        params: [
            geometry,
            gravity,
            mode,
            if distance <= 0. {
                100000.
            } else {
                distance.min(100000.)
            },
        ],
        reflection: [
            a0 / 255.,
            (a1 - a0) / 255.,
            decay.num("start_alpha", 0.).clamp(0., 1.),
            burst as u8 as f32,
        ],
        emission: [2. * r0 * maximum, 2. * r1 * maximum, 0., roll.to_radians()],
        detail_params: [
            c0[0] / 255.,
            c0[1] / 255.,
            c0[2] / 255.,
            (rotation
                .num("rotation_offset_max", roll)
                .clamp(-3600., 3600.)
                - roll)
                .to_radians(),
        ],
        phong: [
            (c1[0] - c0[0]) / 255.,
            (c1[1] - c0[1]) / 255.,
            (c1[2] - c0[2]) / 255.,
            spin.to_radians(),
        ],
        phase: [
            0.,
            decay.num("end_fade_in_time", fade_in).clamp(0., 1.),
            decay
                .num("start_fade_out_time", 1. - fade_out)
                .clamp(0., 1.),
            decay.num("end_fade_out_time", 1.).clamp(0.001, 1.),
        ],
        ..Default::default()
    };
    let range = |low: &str, high: &str| {
        [
            sphere.num(low, 0.).clamp(-10000., 10000.),
            sphere.num(high, 0.).clamp(-10000., 10000.),
        ]
    };
    let bias = sphere.vector("distance_bias", [1.; 4]);
    Some(System {
        path,
        kind,
        surface,
        radius_curve,
        life: [lo, hi],
        count,
        rate,
        burst,
        origin,
        offset: shifted,
        local,
        drift,
        jitter,
        shell: range("distance_min", "distance_max"),
        bias: from_fn(|i| bias[i].clamp(-8., 8.)),
        radial: range("speed_min", "speed_max"),
        texel: renderer.num("texel_size", 4.).clamp(0.01, 10000.),
        approximate,
    })
}

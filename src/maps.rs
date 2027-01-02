// SPDX-License-Identifier: GPL-2.0-or-later
//! Local BSP loading. Only reviewed courses can stage native collision.
pub mod compat;
mod gold;
#[cfg(feature = "menu-web")]
pub mod install;
#[cfg(test)]
mod tests;
use crate::{
    pack::*,
    scene::{Scene, V},
};
use std::{collections::BTreeSet, fs, path::PathBuf};
pub const SKY: [&str; 6] = ["rt", "lf", "bk", "ft", "up", "dn"];
// Discovery never grants access to the native BSP loader. Free play uses
// Rust collision queries with the same player mover.
pub fn catalog() -> Result<Vec<(String, PathBuf)>> {
    let mut maps = vec![];
    scan(&mut maps, crate::paths::maps())?;
    if crate::paths::root() != "." {
        scan(&mut maps, crate::paths::install_maps())?;
    }
    // Prefer the original installation on a case-insensitive name collision.
    maps.sort_by_cached_key(|(id, path)| (id.to_ascii_lowercase(), path.clone()));
    maps.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    Ok(maps)
}

fn scan(maps: &mut Vec<(String, PathBuf)>, root: PathBuf) -> Result<()> {
    let entries = match fs::read_dir(root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("bsp"))
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            && valid(stem)
            && entry.file_type()?.is_file()
        {
            check(maps.len() < 32768, "too many maps")?;
            maps.push((stem.to_string(), path));
        }
    }
    Ok(())
}

pub fn stem(s: &str) -> &str {
    let s = s.trim();
    s.rsplit_once('.')
        .filter(|(_, ext)| ext.eq_ignore_ascii_case("bsp"))
        .map_or(s, |(stem, _)| stem)
}

pub fn find(s: &str) -> Result<(String, PathBuf)> {
    let raw = stem(s);
    check(valid(raw), "use an installed map name without directories")?;
    catalog()?
        .into_iter()
        .find(|(id, _)| raw.eq_ignore_ascii_case(id))
        .ok_or_else(|| format!("unknown map {raw}; see --maps or add a .bsp to maps/").into())
}
fn valid(id: &str) -> bool {
    // Windows also interprets these names as devices with a .bsp extension.
    #[cfg(windows)]
    if id.len() <= 4
        && matches!(
            id.to_ascii_uppercase().as_bytes(),
            b"CON"
                | b"PRN"
                | b"AUX"
                | b"NUL"
                | [b'C', b'O', b'M', b'0'..=b'9']
                | [b'L', b'P', b'T', b'0'..=b'9']
        )
    {
        return false;
    }
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
pub fn name(s: &str) -> Result<String> {
    let (id, _) = find(s)?;
    Ok(if compat::course(&id) {
        id.to_ascii_lowercase()
    } else {
        id
    })
}
pub fn version(files: &Files) -> usize {
    files.get("@version").map_or(20, |v| v[0] as usize)
}
pub fn wide(files: &Files) -> bool {
    version(files) == 25
}
pub fn skyname(f: &Files) -> Result<String> {
    let es = entities(f)?;
    Ok(key(field(&es[0], "skyname")))
}
/// Named course locations for preview navigation. Only the numeric pose is
/// consumed. Do not pass entity-provided strings to the command interpreter.
pub fn viewpoints(f: &Files) -> Result<Vec<(String, V, V)>> {
    let mut points = vec![];
    for e in entities(f)? {
        if !matches!(
            field(&e, "classname"),
            "info_teleport_destination"
                | "info_player_start"
                | "info_player_intermission"
                | "point_viewcontrol"
        ) {
            continue;
        }
        let Ok(mut pos) = crate::scene::vec(field(&e, "origin")) else {
            continue;
        };
        if field(&e, "classname") == "point_viewcontrol" {
            pos[2] -= 64.;
        }
        let mut angles = crate::scene::vec(field(&e, "angles")).unwrap_or_default();
        angles[0] = (angles[0] + 180.).rem_euclid(360.) - 180.;
        let name = field(&e, "targetname");
        let label = if name.is_empty() {
            field(&e, "classname")
        } else {
            name
        };
        points.push((label.to_owned(), pos, angles));
    }
    Ok(points)
}
pub fn spawn(f: &Files) -> Result<(V, V)> {
    let es = entities(f)?;
    // A showcase camera is frequently the only location outside a remote
    // match staging cell. Use it if the designer included a fixed view and
    // the map routes spawning players to separate team destinations.
    if es.iter().any(|e| {
        field(e, "classname") == "info_teleport_destination"
            && field(e, "targetname")
                .to_ascii_lowercase()
                .contains("awperspawn")
    }) && let Some(cam) = es
        .iter()
        .find(|e| field(e, "classname") == "point_viewcontrol")
        && let Ok(mut pos) = crate::scene::vec(field(cam, "origin"))
        && let Ok(mut view) = crate::scene::vec(field(cam, "angles"))
    {
        pos[2] -= 64.;
        view[0] = (view[0] + 180.).rem_euclid(360.) - 180.;
        return Ok((pos, view));
    }
    // On maps with a remote holding room the regular player start is
    // immediately teleported by logic that the free camera does not run.
    if let Some(exit) = es.iter().find(|e| {
        field(e, "classname") == "info_teleport_destination"
            && field(e, "targetname").eq_ignore_ascii_case("tele_start")
    }) && es
        .iter()
        .filter(|e| {
            field(e, "classname") == "trigger_teleport"
                && field(e, "target").eq_ignore_ascii_case("tele_start")
        })
        .count()
        >= 3
        && let Ok(pos) = crate::scene::vec(field(exit, "origin"))
    {
        return Ok((
            pos,
            crate::scene::vec(field(exit, "angles")).unwrap_or_default(),
        ));
    }
    for cls in [
        "info_player_start",
        "info_player_terrorist",
        "info_player_counterterrorist",
        "info_player_teamspawn",
        "info_player_deathmatch",
        "info_player_combine",
        "info_player_rebel",
        "info_teleport_destination",
    ] {
        for e in &es {
            if field(e, "classname").eq_ignore_ascii_case(cls)
                && let Ok(pos) = crate::scene::vec(field(e, "origin"))
            {
                let mut angles = crate::scene::vec(field(e, "angles")).unwrap_or([
                    0.,
                    field(e, "angle").parse().unwrap_or(0.),
                    0.,
                ]);
                angles[0] = (angles[0] + 180.).rem_euclid(360.) - 180.;
                if !f.contains_key("@version") {
                    return Ok((pos, angles));
                }
                // Map logic is deliberately not executed in the viewer. Avoid
                // placing the camera inside an entry teleport or an isolated
                // staging room when the mapper provided a course destination.
                let mut first = None;
                for trigger in &es {
                    if field(trigger, "classname") != "trigger_teleport"
                        || field(trigger, "StartDisabled") == "1"
                    {
                        continue;
                    }
                    let Some(id) = field(trigger, "model")
                        .strip_prefix('*')
                        .and_then(|s| s.parse::<usize>().ok())
                        .filter(|&x| x < f["14"].len() / 48)
                    else {
                        continue;
                    };
                    let offset = crate::scene::vec(field(trigger, "origin")).unwrap_or_default();
                    let model = &f["14"][id * 48..];
                    let lo = model.vec3(0)?;
                    let hi = model.vec3(12)?;
                    if (0..3).all(|k| {
                        pos[k] >= lo[k] + offset[k] - 16. && pos[k] <= hi[k] + offset[k] + 16.
                    }) {
                        first = Some(field(trigger, "target"));
                        break;
                    }
                }
                let candidate = |label: &str| {
                    es.iter().find(|e| {
                        field(e, "classname") == "info_teleport_destination"
                            && field(e, "targetname").eq_ignore_ascii_case(label)
                    })
                };
                for target in [
                    Some("map_start"),
                    Some("main_start"),
                    Some("main_map_start_dest"),
                    Some("map_start_dest"),
                    Some("s1_start"),
                    Some("s1_start_dest"),
                    Some("stage1dest"),
                    Some("map_spawn"),
                    Some("spawn_dest"),
                    Some("stage1_dest"),
                    first.map(|_| "stage1"),
                    Some("s1"),
                    Some("tutorial"),
                    first.map(|_| "s1_reset"),
                    first,
                ]
                .into_iter()
                .flatten()
                {
                    if target.is_empty() || target.contains("jail") {
                        continue;
                    }
                    if let Some(dest) = candidate(target)
                        && let Ok(point) = crate::scene::vec(field(dest, "origin"))
                    {
                        let mut face = crate::scene::vec(field(dest, "angles")).unwrap_or(angles);
                        face[0] = (face[0] + 180.).rem_euclid(360.) - 180.;
                        return Ok((point, face));
                    }
                }
                return Ok((pos, angles));
            }
        }
    }
    let m = &f["14"];
    let mut mid = crate::scene::scale(crate::scene::add(m.vec3(0)?, m.vec3(12)?), 0.5);
    mid[2] -= 64.;
    eprintln!("no player entity: starting at level centre");
    Ok((mid, [0.; 3]))
}
fn normalize_faces(data: Vec<u8>, is_wide: bool) -> Result<Vec<u8>> {
    if !is_wide {
        check(data.len().is_multiple_of(56), "face stride")?;
        return Ok(data);
    }
    // Only fields consumed by scene.rs are narrowed. Wide edge IDs and
    // leaf-face lists remain full width; large Strata plane IDs are not used.
    check(data.len().is_multiple_of(72), "Strata face stride")?;
    let mut out = Vec::with_capacity(data.len() / 72 * 56);
    for d in data.as_chunks::<72>().0 {
        let mut face = [0; 56];
        face[4..8].copy_from_slice(&d[8..12]);
        for (from, to) in [(12, 8), (16, 10), (20, 12)] {
            let i = d.i(from)?;
            check((-1..65535).contains(&i), "face field too wide")?;
            face[to..to + 2].copy_from_slice(&(i as u16).to_le_bytes());
        }
        face[16..48].copy_from_slice(&d[28..60]);
        face[48..56].copy_from_slice(&d[60..68]);
        out.extend_from_slice(&face);
    }
    Ok(out)
}
fn static_props(b: &[u8], g: &[u8]) -> Result<(u8, Vec<u8>)> {
    if !g.is_empty() {
        let n = g.u(0)?;
        check(n <= 256, "game directory")?;
        for i in 0..n {
            let h = g.span(4 + i * 16, 16)?;
            if h.span(0, 4)? != b"prps" || h.u(12)? < 12 {
                continue;
            }
            let data = game_lump(b, h)?;
            if data.len() >= 12 {
                return Ok((h.h(6)? as u8, data));
            }
        }
    }
    Ok((0, vec![0; 12]))
}
fn read_source(b: &[u8], local: bool, level: &str) -> Result<(Files, bool)> {
    check(b.span(0, 4)? == b"VBSP", "not a Source VBSP")?;
    let ver = b.u(4)?;
    check([19, 20, 21, 25].contains(&ver), "unsupported VBSP version")?;
    let hdr = b.u(8 + 53 * 16 + 4)? > 0 && b.u(8 + 8 * 16 + 4)? == 0;
    let mut f = Files::new();
    f.insert("@version".into(), vec![ver as u8]);
    if hdr {
        f.insert("@hdr".into(), vec![1]);
    }
    // Schedule optional player collision lumps alongside geometry and
    // lightmaps, not in a second serial decompression pass.
    let mut ids = vec![
        0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 13, 14, 15, 16, 18, 26, 33, 35, 37, 38, 39, 40, 43, 44,
        42, 45, 52, 56, 59,
    ];
    if local {
        ids.extend([17, 19]);
    }
    source_sections(b, &ids, hdr, |sections, reserved| {
        normalize(b, ver, &mut f, sections)?;
        f.insert("@level".into(), level.as_bytes().to_vec());
        if reserved != 0 {
            resolve(&mut f, reserved)?;
        }
        Ok(f)
    })
}
fn normalize(
    b: &[u8],
    ver: usize,
    f: &mut Files,
    sections: Vec<(usize, usize, Vec<u8>)>,
) -> Result<()> {
    for (i, lv, data) in sections {
        match i {
            17 | 19 => {
                check(lv <= 1, "unsupported brush index format")?;
                if lv == 1 {
                    f.insert(format!("@wide{i}"), vec![1]);
                }
                f.insert(i.to_string(), data);
            }
            0 => {
                let t = String::from_utf8_lossy(&data);
                f.insert("0".into(), t.into_owned().into_bytes());
            }
            7 => {
                f.insert("7".into(), normalize_faces(data, lv == 2)?);
            }
            10 if lv == 0 => {
                check(data.len().is_multiple_of(56), "v19 leaf size")?;
                let mut leaf = Vec::new();
                for row in data.as_chunks::<56>().0 {
                    leaf.extend(&row[..32]);
                }
                f.insert("10".into(), leaf);
            }
            37 => {
                f.insert("@primver".into(), vec![lv as u8]);
                f.insert("37".into(), data);
            }
            15 => {
                f.insert("@lightver".into(), vec![lv as u8]);
                f.insert("15".into(), data);
            }
            43 => {
                // Some compiled BSP string tables contain legacy code-page or
                // mangled names. Keep byte offsets stable; report a fallback
                // material instead of rejecting unrelated, valid geometry.
                let mut bytes = data;
                for name in bytes.split_mut(|v| *v == 0) {
                    if std::str::from_utf8(name).is_err() {
                        for c in name.iter_mut() {
                            if !c.is_ascii_graphic() {
                                *c = b'_';
                            }
                        }
                    }
                }
                f.insert("43".into(), bytes);
            }
            35 => {
                let (v, props) = static_props(b, &data)?;
                f.insert("@sprp".into(), vec![v]);
                f.insert("props".into(), props);
            }
            40 => index_zip(f, data)?,
            45 if lv != 0 || !data.len().is_multiple_of(352) => continue,
            _ => {
                f.insert(i.to_string(), data);
            }
        }
    }
    for (key, stride) in [
        ("1", 20),
        ("2", 32),
        ("3", 12),
        ("5", if ver == 25 { 48 } else { 32 }),
        ("6", 72),
        ("7", 56),
        ("10", if ver == 25 { 56 } else { 32 }),
        ("12", if ver == 25 { 8 } else { 4 }),
        ("13", 4),
        ("14", 48),
        ("44", 4),
    ] {
        check(
            !f[key].is_empty() && f[key].len().is_multiple_of(stride),
            &format!("bad lump {key} stride"),
        )?;
    }
    // P780: when the old ushort directory wraps, VRAD still emitted
    // samples in leaf order. Only rebuild when the total is consistent.
    if ver != 25 && f["56"].len() / 28 > 65536 {
        let mut run = 0usize;
        let mut expanded = vec![];
        for d in f["52"].as_chunks::<4>().0 {
            let n = d.h(0)?;
            let offset = d.h(2)?;
            expanded.extend((n as u32).to_le_bytes());
            expanded
                .extend((if (run & 65535) == offset { run } else { offset } as u32).to_le_bytes());
            run += n;
        }
        if run == f["56"].len() / 28 {
            f.insert("52".into(), expanded);
        }
    }
    Ok(())
}
fn resolve(f: &mut Files, reserved: usize) -> Result<()> {
    let mut materials = BTreeSet::new();
    let mut models = BTreeSet::new();
    for t in f["2"].as_chunks::<32>().0 {
        let s = key(f["43"].z(f["44"].u(t.u(12)? * 4)?)?);
        if !s.starts_with("tools/") {
            materials.insert(s);
        }
    }
    let sky = skyname(f)?;
    if !sky.is_empty() && f["6"].as_chunks::<72>().0.iter().any(|t| t[64] & 6 != 0) {
        for suffix in SKY {
            materials.insert(format!("skybox/{sky}{suffix}"));
        }
    }
    let props = &f["props"];
    let n = props.u(0)?;
    check(n <= 16384, "prop dictionary size")?;
    for i in 0..n {
        models.insert(key(props.span(4 + 128 * i, 128)?.z(0)?));
    }
    for e in entities(f)? {
        let m = key(field(&e, "model"));
        match field(&e, "classname") {
            "env_lightglow" => {
                materials.insert("sprites/light_glow02_add_noz".to_string());
            }
            "env_sprite" | "env_glow" => {
                materials.insert(m.trim_end_matches(".vmt").to_owned());
            }
            "infodecal" => {
                materials.insert(key(field(&e, "texture")));
            }
            _ => {}
        }
        if m.starts_with("models/") && m.ends_with(".mdl") {
            models.insert(m);
        }
    }
    crate::scene::prepare_particles(f, &mut materials);
    if let Err(err) = crate::mounts::resolve_reserved(
        f,
        &materials.into_iter().collect::<Vec<_>>(),
        &models.into_iter().collect::<Vec<_>>(),
        reserved,
    ) {
        eprintln!("mounts: {err}");
    }
    crate::pack::profile_vtf_cache();
    let baked = f
        .keys()
        .any(|k| k.starts_with("@asset/sp_") && k.ends_with(".vhv"));
    f.retain(|k, v| {
        if k == "@pak" {
            return baked;
        }
        if k.starts_with("@asset/") {
            return k.ends_with(".vhv");
        }
        !v.is_empty() || !k.contains('/')
    });
    Ok(())
}
pub fn open(id: &str) -> Result<Files> {
    Ok(load(id, false)?.0)
}

// Keep the exact verified input for the independent native pin check. A
// preview or diagnostic can release the BSP before resolving external assets.
pub fn load(id: &str, collision: bool) -> Result<(Files, Vec<u8>)> {
    load_level(id, collision, false)
}

pub fn load_level(id: &str, collision: bool, local: bool) -> Result<(Files, Vec<u8>)> {
    load_identified(id, collision, local, None)
}
/// Compute identity once if a pin, directory join or photo needs it, from
/// the bytes actually parsed (free play discards them before returning).
pub fn load_identified(
    id: &str,
    collision: bool,
    local: bool,
    digest: Option<&mut [u8; 32]>,
) -> Result<(Files, Vec<u8>)> {
    let (_, path) = find(id)?;
    read_bsp(id, &path, collision, local, digest)
}

pub(crate) fn read_bsp(
    id: &str,
    path: &std::path::Path,
    collision: bool,
    local: bool,
    digest: Option<&mut [u8; 32]>,
) -> Result<(Files, Vec<u8>)> {
    check(
        fs::symlink_metadata(path)?.is_file(),
        "expected regular BSP",
    )?;
    if id.eq_ignore_ascii_case("surf_anubis") {
        let (files, bsp) = crate::pack::open_identified(path, digest)?;
        return Ok((files, if collision { bsp } else { vec![] }));
    }
    let b = bounded(path, 512 << 20)?;
    if collision || digest.is_some() {
        let identity = wosnext::digest(&b);
        if collision {
            check(
                compat::verified(id, identity),
                "unsupported BSP revision for movement; try --preview",
            )?;
        }
        if let Some(out) = digest {
            *out = identity;
        }
    }
    if id.eq_ignore_ascii_case("surfcatch_collision") && b.u(0)? == 30 {
        return Ok((gold::load(&b, local)?, vec![]));
    }
    // Reviewed native courses also need the two brush index lumps for the
    // chase camera and crash solver. Never promote a map to native movement.
    let (mut f, resolved) = read_source(&b, local || collision, id)?;
    let bsp = if collision {
        b
    } else {
        drop(b);
        vec![]
    };
    if !resolved {
        resolve(&mut f, 0)?;
    }
    Ok((f, bsp))
}
pub fn report(id: &str, f: &Files, s: &Scene) -> String {
    format!(
        "{{\"map\":\"{id}\",\"version\":{},\"faces\":{},\"triangles\":{},\"materials\":{},\"missing\":{},\"props\":{},\"displacements\":{},\"sky\":{},\"skipped_props\":{},\"textures\":{},\"hdr\":{}}}",
        version(f),
        f["7"].len() / 56,
        s.indices.len() / 3,
        s.lib.materials.len(),
        s.missing.len(),
        s.props_drawn,
        s.displacements,
        s.sky,
        s.skipped_props,
        s.lib.textures.len(),
        f.contains_key("@hdr")
    )
}
pub fn survey(filter: &str) -> Result<()> {
    for (id, _) in catalog()? {
        if !id.starts_with(filter) {
            continue;
        }
        eprintln!("survey {id}");
        let load = || -> Result<String> {
            let f = open(&id)?;
            let mut s = Scene::load(&f)?;
            let (mut eye, _) = spawn(&f)?;
            eye[2] += 64.;
            s.update(&f, eye, false, crate::scene::Layers::ALL, None)?;
            Ok(report(&id, &f, &s))
        };
        match load() {
            Ok(line) => println!("{line}"),
            Err(err) => {
                let e = err.to_string().replace(['\\', '"', '\n', '\t', '\r'], " ");
                println!("{{\"map\":\"{id}\",\"error\":\"{e}\"}}");
            }
        }
    }
    Ok(())
}

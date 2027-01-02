// SPDX-License-Identifier: GPL-2.0-or-later
//! Original playable-map cache and bounded readers shared with the multi-map viewer.
mod cache_policy;
mod embedded;
mod exact_cache;
pub(crate) use cache_policy::configure_cpu_caches;

// Optional single-process cache of successful light-lump expansions only.
// No map names, paths, or loading decisions are cached.
static LIGHT_CACHE: std::sync::OnceLock<exact_cache::ExactCache> = std::sync::OnceLock::new();

pub(crate) fn configure_light_cache(mib: usize) -> Result<()> {
    check(mib <= 256, "--light-cache-mib expects 0..256")?;
    if mib != 0 {
        LIGHT_CACHE
            .set(exact_cache::ExactCache::new(mib << 20))
            .map_err(|_| "light cache already configured")?;
    }
    Ok(())
}
#[cfg(test)]
mod sections_tests;
pub(crate) use embedded::{embedded_size, profile_vtf_cache};
pub use embedded::{fetch_embedded, index_zip, unpack as read_embedded};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{CStr, c_char},
    fs,
    path::Path,
};
#[cfg(test)]
pub const MAP: &str = "../WOS-Client/ftesurf/maps/surf_anubis.bsp";
pub(crate) use wosnext::commands::BSP_HASH;
const CACHE: &str = "cache/surf_anubis.wos";
const PACK_HASH: &str = "bc89e6baad190d5700a4d4481ab6194afe800cd309699067f9de29126e1bed73";
pub use wosnext::{Result, bounded, check, digest, hash};
pub type Files = BTreeMap<String, Vec<u8>>;
unsafe extern "C" {
    fn expand_lump(bytes: *const u8, size: usize, out: *mut u8, wanted: usize) -> i32;
    fn unpack(
        bytes: *const u8,
        size: usize,
        out: *mut std::ffi::c_void,
        push: unsafe extern "C" fn(*mut std::ffi::c_void, *const c_char, *const u8, usize),
    ) -> i32;
}
pub trait Bytes {
    fn span(&self, off: usize, n: usize) -> Result<&[u8]>;
    fn u(&self, p: usize) -> Result<usize> {
        Ok(u32::from_le_bytes(self.span(p, 4)?.try_into()?) as usize)
    }
    fn i(&self, p: usize) -> Result<i32> {
        Ok(self.u(p)? as i32)
    }
    fn h(&self, p: usize) -> Result<usize> {
        Ok(u16::from_le_bytes(self.span(p, 2)?.try_into()?) as usize)
    }
    fn f(&self, p: usize) -> Result<f32> {
        let f = f32::from_bits(self.u(p)? as u32);
        check(f.is_finite(), "nonfinite float")?;
        Ok(f)
    }
    fn vec3(&self, p: usize) -> Result<[f32; 3]> {
        Ok([self.f(p)?, self.f(p + 4)?, self.f(p + 8)?])
    }
    fn z(&self, p: usize) -> Result<&str>;
}
impl Bytes for [u8] {
    fn span(&self, p: usize, n: usize) -> Result<&[u8]> {
        self.get(p..p.checked_add(n).ok_or("range overflow")?)
            .ok_or_else(|| format!("range {p}+{n} outside {}", self.len()).into())
    }
    fn z(&self, p: usize) -> Result<&str> {
        let d = self.get(p..).ok_or("missing string")?;
        Ok(std::str::from_utf8(
            &d[..d
                .iter()
                .position(|b| *b == 0)
                .ok_or("unterminated string")?],
        )?)
    }
}
pub fn key(s: &str) -> String {
    s.trim()
        .replace('\\', "/")
        .replace("//", "/")
        .replace('\u{fffd}', "_")
        .to_ascii_lowercase()
}
unsafe extern "C" fn collect(
    files: *mut std::ffi::c_void,
    name: *const c_char,
    bytes: *const u8,
    size: usize,
) {
    unsafe {
        (*files.cast::<Files>()).insert(
            key(&CStr::from_ptr(name).to_string_lossy()),
            std::slice::from_raw_parts(bytes, size).to_vec(),
        );
    }
}
// Inspect the actual compressed header before scheduling or allocating. The
// directory's optional uncompressed length isn't authoritative on every BSP.
struct Section<'a> {
    id: usize,
    version: usize,
    bytes: &'a [u8],
    decoded: Option<usize>,
    output: Vec<u8>,
}
impl<'a> Section<'a> {
    fn parse(id: usize, version: usize, bytes: &'a [u8]) -> Result<Self> {
        let (bytes, decoded) = if bytes.starts_with(b"LZMA") {
            let n = bytes.u(4)?;
            check(n <= 384 << 20, "oversize lump")?;
            (bytes.span(12, bytes.u(8)? + 5)?, Some(n))
        } else {
            (bytes, None)
        };
        Ok(Self {
            id,
            version,
            bytes,
            decoded,
            output: Vec::new(),
        })
    }
    fn expand(&mut self) -> std::result::Result<(), &'static str> {
        if let Some(n) = self.decoded {
            self.output
                .try_reserve_exact(n)
                .map_err(|_| "lump allocation failed")?;
            self.output.resize(n, 0);
            // Only the checked properties, exact compressed payload and
            // requested size are inputs to this deterministic decoder.
            let decode = |out: &mut [u8]| {
                // Each call owns its filters and writes its entire output.
                let ok = unsafe {
                    expand_lump(self.bytes.as_ptr(), self.bytes.len(), out.as_mut_ptr(), n)
                };
                if ok == 1 {
                    Ok(())
                } else {
                    Err("invalid LZMA lump")
                }
            };
            if self.id == 8
                && let Some(cache) = LIGHT_CACHE.get()
            {
                cache.decode_into(self.bytes, &mut self.output, decode)?;
            } else {
                decode(&mut self.output)?;
            }
        } else {
            self.output
                .try_reserve_exact(self.bytes.len())
                .map_err(|_| "lump allocation failed")?;
            self.output.extend_from_slice(self.bytes);
        }
        Ok(())
    }
}
pub(crate) fn lump(b: &[u8], off: usize, size: usize) -> Result<Vec<u8>> {
    let mut section = Section::parse(0, 0, b.span(off, size)?)?;
    section.expand()?;
    Ok(section.output)
}

// Unlike an ordinary BSP lump, a compressed game directory entry records
// its decoded length. Only the LZMA header describes the bytes on disk.
pub(crate) fn game_lump(b: &[u8], header: &[u8]) -> Result<Vec<u8>> {
    const GAME: usize = 8 + 35 * 16;
    let start = b.u(GAME)?;
    let parent = b.span(start, b.u(GAME + 4)?)?;
    let off = header.u(8)?.checked_sub(start).ok_or("game lump offset")?;
    check(off >= 4 + parent.u(0)? * 16, "game lump overlaps directory")?;
    let size = header.u(12)?;
    if header.h(4)? & 1 == 0 {
        return Ok(parent.span(off, size)?.to_vec());
    }
    let data = parent.get(off..).ok_or("game lump offset")?;
    let mut section = Section::parse(35, header.h(6)?, data)?;
    check(
        section.decoded == Some(size),
        "bad compressed game lump size",
    )?;
    section.expand()?;
    Ok(section.output)
}

// Expand only checked, independent directory records. Restore the original
// order for lump normalization, ZIP indexing and all asset precedence rules.
fn plan_sections<'a>(b: &'a [u8], ids: &[usize], hdr: bool) -> Result<Vec<Section<'a>>> {
    let mut plan = Vec::with_capacity(ids.len());
    let mut total = 0usize;
    for &id in ids {
        let alt = if hdr {
            match id {
                7 => 58,
                8 => 53,
                15 => 54,
                52 => 51,
                56 => 55,
                _ => id,
            }
        } else {
            id
        };
        let index = if alt != id && b.u(12 + 16 * alt)? > 0 {
            alt
        } else {
            id
        };
        let pos = 8 + 16 * index;
        let size = b.u(pos + 4)?;
        let rec = Section::parse(id, b.u(pos + 8)?, b.span(b.u(pos)?, size)?)?;
        total += size.max(b.u(pos + 12)?).max(rec.decoded.unwrap_or(0));
        check(total <= 1536 << 20, "map expansion budget")?;
        plan.push(rec);
    }
    Ok(plan)
}

type Expanded = (usize, usize, Vec<u8>);
fn expand_sections(mut plan: Vec<Section<'_>>, limit: usize) -> Result<Vec<Expanded>> {
    let start = std::time::Instant::now();
    let (_, profile) = crate::loading::config();
    let compressed = plan.iter().filter(|s| s.decoded.is_some()).count();
    let total: usize = plan
        .iter()
        .map(|s| s.decoded.unwrap_or(s.bytes.len()))
        .sum();
    // liblzma permits up to 64 MiB of dictionary per job. Limit simultaneous
    // decoders and avoid threading small or entirely uncompressed maps.
    let workers = if total >= 1 << 20 {
        limit.min(4).min(compressed.max(1))
    } else {
        1
    };
    if workers == 1 {
        plan.iter_mut().try_for_each(Section::expand)?;
    } else {
        let mut jobs: Vec<_> = plan.iter_mut().collect();
        jobs.sort_unstable_by_key(|s| std::cmp::Reverse(s.decoded.unwrap_or(0)));
        crate::loading::batches(workers, jobs.into_iter(), Section::expand)?;
    }
    if profile {
        eprintln!(
            "load_bsp_ms {:.3} compressed={compressed} thread_limit={workers}",
            start.elapsed().as_secs_f64() * 1000.
        );
    }
    Ok(plan
        .into_iter()
        .map(|s| (s.id, s.version, s.output))
        .collect())
}

fn sections(b: &[u8], ids: &[usize], hdr: bool) -> Result<impl Iterator<Item = Expanded>> {
    Ok(expand_sections(plan_sections(b, ids, hdr)?, crate::loading::config().0)?.into_iter())
}

// A large, serial light stream often outlasts every other section combined.
// Keep its decoder busy while the caller normalizes geometry and resolves
// assets. Only ever lend one of the existing four decoder slots to it.
pub(crate) fn source_sections(
    b: &[u8],
    ids: &[usize],
    hdr: bool,
    assemble: impl FnOnce(Vec<Expanded>, usize) -> Result<Files>,
) -> Result<(Files, bool)> {
    let plan = plan_sections(b, ids, hdr)?;
    let (limit, _) = crate::loading::config();
    let workers = limit.min(4);
    // The full file stays borrowed through asset resolution on this path.
    // Avoid prolonging large allocations, tiny jobs and oversubscribing a
    // two-thread budget for maps with other expensive sections.
    let Some(at) = overlap_slot(&plan, workers, b.len()) else {
        let sections = expand_sections(plan, limit)?;
        return Ok((assemble(sections, 0)?, false));
    };
    overlap_light(plan, at, workers, assemble)
}

fn overlap_slot(plan: &[Section<'_>], workers: usize, file_size: usize) -> Option<usize> {
    if workers < 3 || file_size > 64 << 20 {
        return None;
    }
    plan.iter()
        .position(|s| s.id == 8 && s.decoded.is_some_and(|n| n > 0) && s.bytes.len() >= 4 << 20)
}

fn overlap_light(
    mut plan: Vec<Section<'_>>,
    at: usize,
    workers: usize,
    assemble: impl FnOnce(Vec<Expanded>, usize) -> Result<Files>,
) -> Result<(Files, bool)> {
    let (_, profile) = crate::loading::config();
    let ver = plan[at].version;
    // Keep the key present during assembly (counts and ordering matter),
    // but reserve its true decoded size against the mount byte budget.
    let mut light = std::mem::replace(&mut plan[at], Section::parse(8, ver, &[])?);
    let reserved = light.decoded.unwrap();
    let start = std::time::Instant::now();
    let (worker, files) = std::thread::scope(|scope| {
        let handle = std::thread::Builder::new()
            .name("wos-light".into())
            .spawn_scoped(scope, || light.expand())
            .ok();
        let files =
            expand_sections(plan, workers - 1).and_then(|sections| assemble(sections, reserved));
        (
            handle.map(|h| h.join().unwrap_or(Err("loader worker failed"))),
            files,
        )
    });
    // A refused thread is not a load failure. Finish that job on the
    // caller, preserving the decoder error before any assembly error.
    worker.unwrap_or_else(|| light.expand())?;
    let mut files = files?;
    files.insert("8".into(), light.output);
    if profile {
        eprintln!(
            "load_overlap_ms {:.3} light_bytes={reserved} thread_limit={workers}",
            start.elapsed().as_secs_f64() * 1000.
        );
    }
    Ok((files, true))
}
fn embedded(b: &[u8]) -> Result<Files> {
    check(
        b.span(0, 4)? == b"VBSP" && b.u(4)? == 20,
        "expected BSP v20",
    )?;
    let mut files = Files::new();
    for (i, _, data) in sections(
        b,
        &[
            0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 13, 14, 15, 16, 17, 18, 19, 35, 40, 43, 44, 52, 56,
        ],
        false,
    )? {
        match i {
            40 => check(
                unsafe {
                    unpack(
                        data.as_ptr(),
                        data.len(),
                        std::ptr::from_mut(&mut files).cast(),
                        collect,
                    )
                } == 1,
                "bad BSP pak",
            )?,
            35 => {
                check(
                    data.span(4, 4)? == b"prps" && data.h(10)? == 10,
                    "expected static props v10",
                )?;
                files.insert("props".into(), game_lump(b, data.span(4, 16)?)?);
            }
            _ => {
                files.insert(i.to_string(), data);
            }
        }
    }
    Ok(files)
}
fn dependencies(files: &Files) -> BTreeSet<String> {
    // The external dependency list is for the single accepted BSP, not a global Steam scan.
    let mut needed = BTreeSet::new();
    for n in [
        "dev/dev_water3_exp",
        "dev/dev_water3_beneath",
        "dev/reflectivity_10",
        "concrete/concreteceiling004a",
    ] {
        needed.insert(format!("materials/{n}.vmt"));
    }
    for n in [
        "dev/water_normal",
        "dev/reflectivity_10",
        "concrete/concreteceiling004a",
        "de_chateau/woodi",
        "dev/value50",
        "dev/valuesand20",
        "dev/valuesand90",
        "glass/unbreakable",
        "nature/dirtfloor005b",
        "nature/dirtfloor012a",
        "nature/rockfloor005a",
        "nature/rockfloor005a_normal",
    ] {
        needed.insert(format!("materials/{n}.vtf"));
    }
    needed.retain(|n| !files.contains_key(n));
    needed
}
fn encode(files: &Files) -> Vec<u8> {
    let mut d = b"WOSNEXT1".to_vec();
    for (key, x) in files {
        for bytes in [key.as_bytes(), x] {
            d.extend((bytes.len() as u32).to_le_bytes());
            d.extend(bytes);
        }
    }
    d
}
fn decode(d: &[u8]) -> Result<Files> {
    let mut files = Files::new();
    check(d.span(0, 8)? == b"WOSNEXT1", "old cache")?;
    let mut pos = 8;
    let mut read = || -> Result<&[u8]> {
        let n = d.u(pos)?;
        pos += 4;
        let data = d.span(pos, n)?;
        pos += n;
        Ok(data)
    };
    while files.len() < 1024 {
        let k = read()?;
        let v = read()?;
        files.insert(std::str::from_utf8(k)?.to_owned(), v.to_vec());
        if v.as_ptr_range().end == d.as_ptr_range().end {
            return Ok(files);
        }
    }
    Err("too many entries".into())
}
pub fn open(path: impl AsRef<Path>, rebuild: bool) -> Result<(Files, Vec<u8>)> {
    load_pack(path, rebuild, crate::paths::portable() && !rebuild, None)
}

pub(crate) fn open_identified(
    path: impl AsRef<Path>,
    digest: Option<&mut [u8; 32]>,
) -> Result<(Files, Vec<u8>)> {
    // A headless referee draws nothing. The BSP itself is pinned either way.
    let partial = crate::paths::portable() || cfg!(local_replay_only);
    load_pack(path, false, partial, digest)
}

// Inventory is evidence about resolved assets, not just names in the BSP.
// Do not accept the embedded-only fallback here, even on portable installs.
pub fn verified(path: impl AsRef<Path>, rebuild: bool) -> Result<(Files, Vec<u8>)> {
    load_pack(path, rebuild, false, None)
}

fn load_pack(
    path: impl AsRef<Path>,
    rebuild: bool,
    allow_partial: bool,
    digest: Option<&mut [u8; 32]>,
) -> Result<(Files, Vec<u8>)> {
    let bsp = bounded(path, 32 << 20)?;
    let identity = wosnext::digest(&bsp);
    check(
        wosnext::digest_hex(identity) == BSP_HASH,
        "unrecognized or damaged BSP: only the audited surf_anubis is supported",
    )?;
    if let Some(out) = digest {
        *out = identity;
    }
    if !rebuild && Path::new(CACHE).exists() {
        let data = bounded(CACHE, 256 << 20)?;
        if hash(&data) == PACK_HASH {
            return Ok((decode(&data)?, bsp));
        }
        check(
            crate::paths::portable(),
            "damaged or stale cache, use --import",
        )?;
        eprintln!("Ignoring stale cache; rebuilding from verified map");
    }
    let mut files = embedded(&bsp)?;
    let needed = dependencies(&files);
    let assets = crate::mounts::import_pinned(&needed, &mut files).and_then(|()| {
        let data = encode(&files);
        let digest = hash(&data);
        eprintln!(
            "import: {} entries, {} bytes, sha256 {digest}",
            files.len(),
            data.len()
        );
        check(
            digest == PACK_HASH,
            "unexpected asset revisions, not updating cache",
        )?;
        Ok(data)
    });
    let data = match assets {
        Ok(data) => data,
        // Partial or mismatched Steam content must never enter the verified
        // cache. Only display assets from the verified BSP in this case.
        Err(e) if allow_partial => {
            eprintln!("Using embedded assets only: {e}");
            files.retain(|key, _| !needed.contains(key));
            return Ok((files, bsp));
        }
        Err(e) => return Err(e),
    };
    fs::create_dir_all("cache")?;
    let temp = format!("{CACHE}.{}.tmp", std::process::id());
    fs::write(&temp, data)?;
    fs::rename(temp, CACHE)?;
    Ok((files, bsp))
}
// Preserve repeated Source outputs (including duplicate OnEndTouch).
pub fn entities(files: &Files) -> Result<Vec<Vec<(&str, &str)>>> {
    let text = std::str::from_utf8(&files["0"])?;
    let mut ents = vec![];
    let mut e = vec![];
    let mut inside = false;
    // Braces in an output string are not entity delimiters. Never execute
    // entity text, and preserve repeated Source I/O keys.
    for line in text.lines() {
        let line = line.trim().trim_end_matches('\0');
        if line == "{" {
            inside = true;
            e.clear();
            continue;
        }
        if line == "}" && inside {
            ents.push(std::mem::take(&mut e));
            inside = false;
            continue;
        }
        if inside
            && let Some(pair) = line.strip_prefix('"')
            && let Some((k, tail)) = pair.split_once('"')
            && let Some(v) = tail
                .trim()
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
        {
            e.push((k, v));
        }
    }
    check(!ents.is_empty(), "missing world entity")?;
    Ok(ents)
}
pub type Entity<'a> = Vec<(&'a str, &'a str)>;
pub fn field<'a>(e: &Entity<'a>, name: &str) -> &'a str {
    e.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map_or("", |x| x.1)
}
pub fn inventory(files: &Files) -> Result<String> {
    let es = entities(files)?;
    let count = |s: &str| es.iter().filter(|e| field(e, "classname") == s).count();
    let props = &files["props"];
    let p = 4 + 128 * props.u(0)?;
    let mut names = BTreeSet::new();
    for i in (0..files["44"].len()).step_by(4) {
        let n = key(files["43"].z(files["44"].u(i)?)?);
        if !n.starts_with("tools/") {
            names.insert(n);
        }
    }
    let mut report = BTreeSet::new();
    for e in &es {
        let name = field(e, "classname");
        let status = match name {
            "worldspawn"
            | "func_brush"
            | "info_player_start"
            | "info_teleport_destination"
            | "trigger_teleport"
            | "trigger_multiple" => "implemented for this map",
            "light" => "baked world + approximate local prop lighting",
            "prop_dynamic" => "static pose; 29 solid instances",
            "env_fire" | "env_smokestack" => "GPU particles; procedural flame and smoke textures",
            "env_cascade_light" | "light_environment" => "not applied: skyless map, P1898",
            "info_player_counterterrorist" | "info_player_terrorist" => {
                "unused: single player start exists"
            }
            "water_lod_control" => "water distance fade",
            _ => "UNHANDLED",
        };
        report.insert(format!("entity {name} : {status}"));
        for &(k, v) in e {
            if k.starts_with("On") {
                report.insert(format!("output {k} {v}"));
            }
        }
    }
    for (k, v) in files {
        if k.ends_with(".vmt") {
            let t = String::from_utf8_lossy(v);
            let mut tokens = t
                .lines()
                .flat_map(|l| l.split("//").next().unwrap_or("").split_whitespace())
                .map(|s| s.trim_matches('"').to_lowercase());
            if let Some(shader) = tokens.next() {
                let status = match shader.as_str() {
                    "lightmappedgeneric" => "LDR atlas; directional bump where present",
                    "vertexlitgeneric" => "approximate ambient cube + nearby lights",
                    "unlitgeneric" => "unlit base colour",
                    "water" => "depth-aware screen refraction, fog and reflections",
                    "refract" => "normal alpha, tint and screen refraction",
                    "patch" => "not evaluated (tool material)",
                    _ => "UNHANDLED",
                };
                report.insert(format!("shader {shader} : {status}"));
            }
            for s in tokens.filter(|s| s.starts_with(['$', '%'])) {
                let status = match s.as_str() {
                    "$basetexture"
                    | "$bumpmap"
                    | "$normalmap"
                    | "$translucent"
                    | "$pointsamplemagfilter"
                    | "$reflecttexture"
                    | "$nofresnel"
                    | "$reflectblendfactor"
                    | "$scale"
                    | "$refractamount"
                    | "$refracttint"
                    | "$bluramount"
                    | "$fogcolor"
                    | "$fogstart"
                    | "$fogend"
                    | "$fogenable"
                    | "$reflectamount"
                    | "$abovewater"
                    | "$cheapwaterstartdistance"
                    | "$cheapwaterenddistance" => "parsed",
                    "$bumpframe" | "$bumptransform" => "partial: frame and scroll proxies only",
                    "$surfaceprop" | "$model" => "metadata",
                    key if key.starts_with('%') => "compile-time metadata",
                    _ => "not evaluated",
                };
                report.insert(format!("parameter {s} : {status}"));
            }
        }
    }
    fs::write(
        "cache/inventory.txt",
        report.into_iter().collect::<Vec<_>>().join("\n"),
    )?;
    let counts = [
        ("faces", files["7"].len() / 56),
        ("brushes", files["18"].len() / 12),
        ("models", files["14"].len() / 48),
        ("lights", files["15"].len() / 88),
        ("props", props.u(p + 4 + 2 * props.u(p)?)?),
        ("prop_models", props.u(0)?),
        ("materials", names.len()),
        ("teleports", count("trigger_teleport")),
        ("destinations", count("info_teleport_destination")),
        ("multiples", count("trigger_multiple")),
        ("func_brush", count("func_brush")),
        ("dynamic", count("prop_dynamic")),
        ("smoke", count("env_smokestack")),
        ("fire", count("env_fire")),
    ];
    Ok(format!(
        "{{{}}}",
        counts
            .iter()
            .map(|(k, v)| format!("\"{k}\":{v}"))
            .collect::<Vec<_>>()
            .join(",")
    ))
}

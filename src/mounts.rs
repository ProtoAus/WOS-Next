// SPDX-License-Identifier: GPL-2.0-or-later
//! Read-only Source mounts. Only indexed Steam paths, never a map-supplied OS path.
#[cfg(test)]
mod archive_tests;
mod discovery;
mod preload;
pub(crate) mod sounds;
#[cfg(test)]
use preload::preload;
#[cfg(test)]
mod preload_tests;
mod steam;
use crate::{
    material::{Vmt, material_path, read_vmt, sky_textures},
    pack::*,
};
pub use discovery::{import_pinned, report};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::OnceLock,
};

const MAX_FILE: usize = 192 << 20;
const MAX_INDEX: usize = 750_000;
const MAX_BYTES: usize = 1536 << 20;
enum Source {
    Vpk {
        pack: usize,
        archive: usize,
        start: usize,
        len: usize,
        prefix: Box<[u8]>,
    },
    Loose(PathBuf, usize),
}
#[derive(Default)]
struct Index {
    entries: HashMap<String, Source>,
    roots: Vec<(PathBuf, usize)>,
    status: Vec<discovery::Status>,
}
fn wanted(path: &str) -> bool {
    (path.starts_with("materials/") && (path.ends_with(".vmt") || path.ends_with(".vtf")))
        || (path.starts_with("models/")
            && [".mdl", ".dx90.vtx", ".vvd", ".phy"]
                .iter()
                .any(|e| path.ends_with(e)))
}
// VPK directories contain many non-render assets. Build their keys in one
// reusable buffer; only retain an allocation for names we actually index.
// Keep the general normalizer for irregular paths rather than duplicating it.
fn archive_key<'a>(buf: &'a mut String, folder: &str, file: &str, ext: &str) -> &'a str {
    buf.clear();
    buf.push_str(folder);
    buf.push('/');
    buf.push_str(file);
    buf.push('.');
    buf.push_str(ext);
    if buf.as_bytes().contains(&b'\\') || buf.contains("//") || buf.contains('\u{fffd}') {
        *buf = key(buf);
    } else {
        buf.make_ascii_lowercase();
    }
    buf.trim()
}
fn archive_path(root: &Path, archive: usize) -> Result<PathBuf> {
    let name = root
        .file_name()
        .and_then(|x| x.to_str())
        .ok_or("VPK name")?;
    let suffix = if archive == 0x7fff {
        "dir".to_owned()
    } else {
        format!("{archive:03}")
    };
    Ok(root.with_file_name(format!("{name}_{suffix}.vpk")))
}
impl Index {
    fn steam() -> &'static Self {
        static INDEX: OnceLock<Index> = OnceLock::new();
        INDEX.get_or_init(|| Self::discover(None))
    }
    fn loose(
        &mut self,
        root: &Path,
        relative: &Path,
        budget: &mut usize,
        depth: usize,
        game: usize,
    ) -> Result<()> {
        let dir = root.join(relative);
        if depth > 16 || dir.is_symlink() || !dir.is_dir() {
            return Ok(());
        }
        for item in fs::read_dir(dir)? {
            check(
                *budget > 0 && self.entries.len() < MAX_INDEX,
                "oversize asset index",
            )?;
            *budget -= 1;
            let entry = item?;
            let kind = entry.file_type()?;
            let rel = relative.join(entry.file_name());
            if kind.is_dir() {
                self.loose(root, &rel, budget, depth + 1, game)?;
            } else if kind.is_file() {
                let path = key(&rel.to_string_lossy());
                if path.len() <= 512 && wanted(&path) {
                    self.entries
                        .entry(path)
                        .or_insert_with(|| Source::Loose(entry.path(), game));
                }
            }
        }
        Ok(())
    }
    fn vpk(&mut self, root: PathBuf, game: usize, needed: Option<&BTreeSet<String>>) -> Result<()> {
        self.vpk_selected(root, game, |name| {
            wanted(name) && needed.is_none_or(|set| set.contains(name))
        })
    }
    fn vpk_selected(
        &mut self,
        root: PathBuf,
        game: usize,
        selected: impl Fn(&str) -> bool,
    ) -> Result<()> {
        let path = archive_path(&root, 0x7fff)?;
        check(path.symlink_metadata()?.is_file(), "not a regular VPK")?;
        let mut file = File::open(path)?;
        let mut header = [0; 12];
        file.read_exact(&mut header)?;
        check(header.u(0)? == 0x55aa1234, "VPK signature")?;
        let head = match header.u(4)? {
            1 => 12,
            2 => 28,
            _ => return Err("VPK version".into()),
        };
        let n = header.u(8)?;
        check(n <= 32 << 20, "oversize VPK tree")?;
        file.seek(SeekFrom::Start(head as u64))?;
        let mut tree = vec![0; n];
        file.read_exact(&mut tree)?;
        let pack = self.roots.len();
        let mut pending = Vec::new();
        let mut chunks = HashMap::new();
        let mut scratch = String::with_capacity(128);
        let mut p = 0;
        let string = |p: &mut usize| -> Result<&str> {
            let data = tree.get(*p..).ok_or("VPK string offset")?;
            let len = data
                .iter()
                .take(513)
                .position(|&b| b == 0)
                .ok_or("VPK string")?;
            *p += len + 1;
            Ok(std::str::from_utf8(&data[..len]).unwrap_or("\u{fffd}"))
        };
        loop {
            let ext = string(&mut p)?;
            if ext.is_empty() {
                break;
            }
            loop {
                let folder = string(&mut p)?;
                if folder.is_empty() {
                    break;
                }
                loop {
                    let file = string(&mut p)?;
                    if file.is_empty() {
                        break;
                    }
                    let pre = tree.h(p + 4)?;
                    let archive = tree.h(p + 6)?;
                    let off = tree.u(p + 8)?;
                    let len = tree.u(p + 12)?;
                    check(tree.h(p + 16)? == 65535, "VPK terminator")?;
                    p += 18;
                    let prefix = tree.span(p, pre)?;
                    p += pre;
                    let name = archive_key(&mut scratch, folder, file, ext);
                    if name.len() > 512 || !selected(name) {
                        continue;
                    }
                    check(
                        self.entries.len() + pending.len() < MAX_INDEX,
                        "oversize VPK index",
                    )?;
                    let start = off + if archive == 0x7fff { head + n } else { 0 };
                    if len > 0 {
                        let size = match chunks.entry(archive) {
                            std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                            std::collections::hash_map::Entry::Vacant(e) => {
                                let meta = archive_path(&root, archive)?.symlink_metadata()?;
                                check(meta.is_file(), "missing or nonregular VPK chunk")?;
                                *e.insert(meta.len())
                            }
                        };
                        check(start as u64 + len as u64 <= size, "truncated VPK entry")?;
                    }
                    pending.push((
                        name.to_owned(),
                        Source::Vpk {
                            pack,
                            archive,
                            start,
                            len,
                            prefix: prefix.into(),
                        },
                    ));
                }
            }
        }
        // Never expose partial entries from a truncated or incomplete VPK.
        self.roots.push((root, game));
        for (name, entry) in pending {
            self.entries.entry(name).or_insert(entry);
        }
        Ok(())
    }
    fn read(&self, name: &str, limit: usize) -> Result<Vec<u8>> {
        let source = self
            .entries
            .get(name)
            .ok_or_else(|| format!("missing {name}"))?;
        let (mut file, len, prefix) = match source {
            Source::Loose(path, _) => {
                let file = File::open(path)?;
                let n = file.metadata()?.len() as usize;
                (file, n, &[][..])
            }
            Source::Vpk {
                pack,
                archive,
                start,
                len,
                prefix,
            } => {
                if *len == 0 {
                    check(prefix.len() <= limit, "asset limit")?;
                    return Ok(prefix.to_vec());
                }
                let mut file = File::open(archive_path(&self.roots[*pack].0, *archive)?)?;
                file.seek(SeekFrom::Start(*start as u64))?;
                (file, *len, prefix.as_ref())
            }
        };
        check(len <= limit && len + prefix.len() <= limit, "asset limit")?;
        let mut out = vec![0; prefix.len() + len];
        out[..prefix.len()].copy_from_slice(prefix);
        file.read_exact(&mut out[prefix.len()..])?;
        Ok(out)
    }
}

// CDTexture entries and texture names are both offsets into studiohdr_t, but
// the name offset is relative to its own mstudiotexture_t, not the header.
fn texture_names(mdl: &[u8], exists: impl Fn(&str) -> bool) -> Result<Vec<String>> {
    check(mdl.span(0, 4)? == b"IDST", "model signature")?;
    let (count, table, dirs, paths) = (mdl.u(204)?, mdl.u(208)?, mdl.u(212)?, mdl.u(216)?);
    check(
        count <= 2048 && dirs <= 128 && count * dirs <= 32768,
        "model material count",
    )?;
    let string = |offset: usize| -> Result<&str> {
        let tail = mdl.get(offset..).ok_or("model material offset")?;
        tail[..tail.len().min(513)].z(0)
    };
    let mut roots = vec![];
    for i in 0..dirs {
        let root = string(mdl.u(paths + 4 * i)?)?;
        roots.push(key(root).trim_matches('/').to_owned());
    }
    roots.push(String::new());
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let p = table + i * 64;
        let name = string(p + mdl.u(p)?)?;
        let mut selected = None;
        for root in &roots {
            let path = material_path(&format!("{root}/{name}"), ".vmt");
            if exists(&path) {
                selected = Some(path);
                break;
            }
            selected.get_or_insert(path);
        }
        let path = selected.ok_or("model material path")?;
        out.push(
            path.trim_start_matches("materials/")
                .trim_end_matches(".vmt")
                .to_owned(),
        );
    }
    Ok(out)
}
pub fn model_materials(files: &Files, mdl: &[u8]) -> Result<Vec<String>> {
    texture_names(mdl, |name| files.contains_key(name))
}
const EXTRA: [&str; 8] = [
    "$bumpmap2",
    "$blendmodulatetexture",
    "$envmap",
    "$envmapmask",
    "$detail",
    "$emissiveblendbasetexture",
    "$emissiveblendflowtexture",
    "$emissiveblendtexture",
];
struct Resolver<'a> {
    files: &'a mut Files,
    remaining: usize,
    ready: BTreeMap<String, Vec<u8>>,
    reserved: usize,
}
impl Resolver<'_> {
    // Never let speculative data displace a required asset, including a
    // later VMT, cube probe or Steam override. Preserve serial lookup order.
    fn room_for(&mut self, limit: usize) {
        if self.reserved > self.remaining - limit {
            self.ready.clear();
            self.reserved = 0;
        }
    }
    fn exists(&self, path: &str) -> bool {
        self.files.contains_key(path) || Index::steam().entries.contains_key(path)
    }
    fn load(&mut self, name: &str) -> Result<&[u8]> {
        check(name.len() <= 512 && wanted(name), "invalid asset path")?;
        if self.files.get(name).is_none_or(Vec::is_empty) {
            let limit = self.remaining.min(if name.ends_with(".vmt") {
                1 << 20
            } else {
                MAX_FILE
            });
            if let Some(data) = self.ready.remove(name) {
                self.reserved -= data.len();
                self.files.insert(name.to_owned(), data);
            } else if self.files.contains_key(name) {
                self.room_for(limit);
                crate::pack::fetch_embedded(self.files, name)?;
            } else {
                self.room_for(limit);
                check(self.files.len() < 100_000, "asset count limit")?;
                let data = Index::steam().read(name, limit)?;
                self.files.insert(name.to_owned(), data);
            }
            let len = self.files.get(name).ok_or("unloaded asset")?.len();
            if len > limit {
                self.files.insert(name.to_owned(), Vec::new());
                return Err(format!("asset limit {name}").into());
            }
            self.remaining -= len;
        }
        let bytes = self.files.get(name).ok_or("unloaded asset")?;
        check(!bytes.is_empty(), "empty asset")?;
        Ok(bytes)
    }
    // Literal env_cubemap on a prop needs the nearest actual bake, including
    // probes no world VMT names. Fetch only embedded members, under the same
    // budget, before the BSP ZIP index is discarded. Tensor2 has no samples.
    fn probes(&mut self) -> Result<()> {
        let Some(level @ ("surf_demise" | "surf_boreas")) = self
            .files
            .get("@level")
            .and_then(|s| std::str::from_utf8(s).ok())
        else {
            return Ok(());
        };
        let Some(samples) = self.files.get("42") else {
            return Ok(());
        };
        check(
            samples.len().is_multiple_of(16) && samples.len() <= 1024 * 16,
            "cubemap samples",
        )?;
        let mut names = BTreeSet::new();
        for row in samples.as_chunks::<16>().0 {
            let (x, y, z) = (row.i(0)?, row.i(4)?, row.i(8)?);
            names.insert(format!("materials/maps/{level}/c{x}_{y}_{z}.vtf"));
        }
        for name in names {
            if self.files.contains_key(&name) {
                self.load(&name)?;
            }
        }
        Ok(())
    }
    fn material(&mut self, path: &str) -> Result<Option<String>> {
        let hdr = self.files.contains_key("@hdr");
        let vmt = read_vmt(path, |file| {
            if !self.exists(file) {
                return Ok(None);
            }
            Ok(Some(Vmt::parse(self.load(file)?, hdr)?))
        })?;
        let mut loaded = false;
        let mut missing = None;
        for (file, _) in vmt.diffuse() {
            match self.load(&file) {
                Ok(_) => loaded = true,
                Err(e) => missing = Some(e),
            }
        }
        if !loaded {
            let name = material_path(path, ".vmt");
            if name.starts_with("materials/skybox/")
                && let Some(file) = vmt.sky_cube()
                && self.exists(&file)
            {
                self.load(&file)?;
                return Ok(None);
            }
            for (file, _) in sky_textures(&name) {
                if self.exists(&file) {
                    self.load(&file)?;
                    return Ok(None);
                }
            }
            if let Some(e) = missing {
                return Err(e);
            }
            if name.starts_with("materials/skybox/") {
                return Err(format!("missing sky material or diffuse for {name}").into());
            }
        }
        if let Some(file) = vmt.second() {
            self.load(&file)?;
        }
        for file in vmt
            .normal()
            .into_iter()
            .chain(EXTRA.iter().filter_map(|k| vmt.texture(k)))
        {
            if self.exists(&file) {
                self.load(&file)?;
            }
        }
        Ok(vmt.bottom())
    }
}

// Both inputs are canonical .vmt paths. Demise's bottom was authored and
// compiled with a stray .vmf extension. Only tolerate it for this lookup.
fn bottom_stem(path: &str) -> &str {
    let stem = path.strip_suffix(".vmt").unwrap_or(path);
    stem.strip_suffix(".vmf").unwrap_or(stem)
}

#[cfg(test)]
pub fn resolve(files: &mut Files, materials: &[String], models: &[String]) -> Result<()> {
    resolve_reserved(files, materials, models, 0)
}

/// Continue after individual misses so the caller can render the rest of a map.
/// Charge pending light bytes as if the decoder had already finished.
pub fn resolve_reserved(
    files: &mut Files,
    materials: &[String],
    models: &[String],
    light_bytes: usize,
) -> Result<()> {
    check(
        materials.len() <= 65536 && models.len() <= 16384,
        "asset root count",
    )?;
    let remaining = MAX_BYTES
        .saturating_sub(files.values().map(Vec::len).sum())
        .saturating_sub(light_bytes);
    let mut r = Resolver {
        files,
        remaining,
        ready: BTreeMap::new(),
        reserved: 0,
    };
    let mut needed = BTreeSet::new();
    let mut errors = vec![];
    let mut report = |name: &str, e: &dyn std::fmt::Display| {
        if errors.len() < 32 {
            errors.push(format!("{name}: {e}"))
        }
    };
    for name in materials {
        check(name.len() <= 512, "material name")?;
        needed.insert(key(name));
    }
    for model in models.iter().collect::<BTreeSet<_>>() {
        check(model.len() <= 512, "model path")?;
        let path = key(model);
        let Some(root) = path.strip_suffix(".mdl") else {
            report(&path, &"expected .mdl");
            continue;
        };
        if let Err(e) = r.load(&path) {
            report(&path, e.as_ref());
            continue;
        }
        match texture_names(&r.files[&path], |n| r.exists(n)) {
            Ok(names) => {
                needed.extend(names);
                check(needed.len() <= 65536, "material count")?;
            }
            Err(e) => report(&path, e.as_ref()),
        }
        for ext in [".vvd", ".dx90.vtx"] {
            let name = format!("{root}{ext}");
            if let Err(e) = r.load(&name) {
                report(&name, e.as_ref());
            }
        }
        // Its solid shape. Many models have none.
        let name = format!("{root}.phy");
        if r.exists(&name)
            && let Err(e) = r.load(&name)
        {
            report(&name, e.as_ref());
        }
    }
    r.ready = preload::prepare(r.files, &needed, r.remaining, light_bytes != 0);
    r.reserved = r.ready.values().map(Vec::len).sum();
    // FTE P233: only an explicit $bottommaterial link can recover a missing
    // underside. The parent can be a patched VMT, and may sort after its child.
    let mut bottoms = HashMap::new();
    let mut missing = Vec::new();
    for name in needed {
        let file = material_path(&name, ".vmt");
        if !file.starts_with("materials/skybox/") && !r.exists(&file) {
            // A particle bake can name a VTF directly. The installed
            // tesla_glow.vtf has no tesla_glow.vmt. Do not widen OS mounts.
            if crate::scene::particle_materials(r.files).contains(&name.as_str()) {
                let texture = material_path(&name, ".vtf");
                if let Err(e) = r.load(&texture) {
                    report(&texture, e.as_ref());
                }
                continue;
            }
            missing.push(file);
            continue;
        }
        match r.material(&name) {
            Ok(Some(bottom)) if bottoms.len() < 32 => {
                bottoms
                    .entry(bottom_stem(&bottom).to_owned())
                    .or_insert(file);
            }
            Ok(_) => {}
            Err(e) => report(&name, e.as_ref()),
        }
    }
    for file in missing {
        if let Some(parent) = bottoms.get(bottom_stem(&file)) {
            eprintln!("{file}: missing underside, using parent {parent}");
            r.files
                .insert(format!("@bottom/{file}"), parent.as_bytes().to_vec());
        } else {
            report(&file, &"missing VMT");
        }
    }
    if let Err(e) = r.probes() {
        report("cubemaps", e.as_ref());
    }
    if !errors.is_empty() {
        return Err(errors.join("; ").into());
    }
    Ok(())
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Every accepted shutter produces an independent, immutable take. The folder
//! rename, not a line in an unrelated checklist, is the completion marker.
use super::Camera;
use crate::pack::{Result, check};
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

pub(super) fn directory(dir: &Path) -> Result<()> {
    if let Err(e) = fs::create_dir(dir)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    check(
        crate::paths::directory(&dir.symlink_metadata()?),
        "Photo output must be a real directory",
    )
}
fn file(path: &Path) -> Option<fs::Metadata> {
    path.symlink_metadata().ok().filter(|m| m.is_file())
}
pub(super) fn stamp(path: &Path) -> Result<String> {
    let meta = file(path).ok_or("Expected a regular map file")?;
    Ok(format!(
        "{}:{}",
        meta.len(),
        meta.modified()?.duration_since(UNIX_EPOCH)?.as_nanos()
    ))
}
fn write(path: &Path, data: &str) -> Result<()> {
    let mut f = File::create_new(path)?;
    f.write_all(data.as_bytes())?;
    f.sync_all()?;
    Ok(())
}
fn png(path: &Path, width: u32, height: u32, size: u64) -> bool {
    if size < 45 || file(path).is_none_or(|m| m.len() != size) {
        return false;
    }
    let mut head = [0u8; 24];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head[..16] == b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"
        && head[16..20] == width.to_be_bytes()
        && head[20..] == height.to_be_bytes()
}
#[derive(Clone)]
pub(super) struct Take {
    pub number: u32,
    pub stamp: String,
    pub digest: String,
    pub camera: Camera,
}
impl Take {
    fn read(path: &Path, number: u32) -> Option<Self> {
        let info = path.join("camera.txt");
        if !path.symlink_metadata().ok()?.is_dir() || file(&info)?.len() > 1024 {
            return None;
        }
        let text = fs::read_to_string(info).ok()?;
        let mut it = text.split_ascii_whitespace();
        if it.next()? != "WOS-SHOT-1" {
            return None;
        }
        let stamp = it.next()?.to_owned();
        let digest = it.next()?.to_owned();
        if digest.len() != 64 || !digest.bytes().all(|a| a.is_ascii_hexdigit()) {
            return None;
        }
        let master = it.next()?.parse().ok()?;
        let thumb = it.next()?.parse().ok()?;
        let mut values = [0f32; 6];
        for v in &mut values {
            *v = it.next()?.parse().ok()?;
            if !v.is_finite() {
                return None;
            }
        }
        if it.next().is_some()
            || !png(&path.join("4k.png"), 3840, 2160, master)
            || !png(&path.join("preview.png"), 384, 216, thumb)
        {
            return None;
        }
        let [x, y, z, pitch, yaw, fov] = values;
        if !(35.0..=115.).contains(&fov)
            || pitch.abs() > 89.
            || [x, y, z].iter().any(|v| v.abs() > 1e7)
        {
            return None;
        }
        Some(Self {
            number,
            stamp,
            digest,
            camera: Camera {
                eye: [x, y, z],
                pitch,
                yaw,
                fov,
            },
        })
    }
}
fn number(name: &str) -> Option<u32> {
    let digits = name.strip_prefix("take-")?;
    let n = digits.parse::<u32>().ok()?;
    (n > 0 && format!("{n:04}") == digits).then_some(n)
}
fn takes(dir: &Path) -> impl Iterator<Item = (u32, PathBuf)> {
    let entries = dir
        .symlink_metadata()
        .ok()
        .filter(|m| m.is_dir())
        .and_then(|_| fs::read_dir(dir).ok());
    entries
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| Some((number(f.file_name().to_str()?)?, f.path())))
}
pub(super) fn latest(dir: &Path) -> Option<Take> {
    let mut found = None;
    for (n, path) in takes(dir) {
        if found.as_ref().is_none_or(|t: &Take| t.number < n)
            && let Some(t) = Take::read(&path, n)
        {
            found = Some(t);
        }
    }
    found
}
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn temp(dir: &Path) -> Result<Temp> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SERIAL: AtomicUsize = AtomicUsize::new(0);
    let path = dir.join(format!(
        ".writing-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&path)?;
    Ok(Temp(path))
}
pub(super) fn save(
    dir: &Path,
    stamp: &str,
    digest: &str,
    camera: Camera,
    shutter: impl FnOnce(&str, &str) -> Result<()>,
) -> Result<Take> {
    directory(dir)?;
    let n = takes(dir)
        .map(|(n, _)| n)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or("Too many takes")?;
    let staging = temp(dir)?;
    let master = staging.0.join("4k.png");
    let tile = staging.0.join("preview.png");
    shutter(
        master.to_str().ok_or("Output path is not UTF-8")?,
        tile.to_str().ok_or("Output path is not UTF-8")?,
    )?;
    let size = |path: &Path| -> Result<u64> {
        let f = File::options().read(true).write(cfg!(windows)).open(path)?;
        f.sync_all()?;
        Ok(f.metadata()?.len())
    };
    let [x, y, z] = camera.eye;
    let meta = format!(
        "WOS-SHOT-1\n{stamp} {digest}\n{} {}\n{x} {y} {z} {} {} {}\n",
        size(&master)?,
        size(&tile)?,
        camera.pitch,
        camera.yaw,
        camera.fov
    );
    write(&staging.0.join("camera.txt"), &meta)?;
    let saved = Take::read(&staging.0, n).ok_or("Incomplete 4K take")?;
    #[cfg(unix)]
    File::open(&staging.0)?.sync_all()?;
    crate::paths::publish(&staging.0, &dir.join(format!("take-{n:04}")))?;
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(saved)
}

/// A static, local-only review page. Map IDs pass the filename allowlist;
/// no map-provided entities, descriptions, scripts or network resources.
pub(super) type Index = BTreeMap<String, u32>;

pub(super) fn index(root: &Path) -> Result<Index> {
    let mut photos = BTreeMap::new();
    for folder in fs::read_dir(root)?.flatten() {
        let Some(id) = folder.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if super::slug(&id)
            && let Some(t) = latest(&folder.path())
        {
            photos.insert(id, t.number);
        }
    }
    Ok(photos)
}

pub(super) fn gallery(root: &Path, photos: &Index) -> Result<()> {
    let mut html = String::from(
        "<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'><title>WOS | Photo review</title><style>body{background:#0b1320;color:#eef5ff;font:16px system-ui;margin:4%}header{color:#7fe8d0;letter-spacing:.1em}main{display:grid;grid-template-columns:repeat(auto-fill,minmax(min(320px,100%),1fr));gap:20px}a{display:block;overflow-wrap:anywhere;text-decoration:none;color:inherit;background:#18273a;padding:10px;border-radius:12px}a:is(:hover,:focus-visible){outline:2px solid #7fe8d0}img{width:100%;display:block;border-radius:7px;margin-bottom:8px}small{color:#aec1de}</style><header>WORLD OF SURF / MAP PHOTOS</header>",
    );
    write!(
        html,
        "<h1>{} captured</h1><p>Click for 4K. To retake: <code>./wosnext --photo-queue --map MAP_NAME</code></p><main>",
        photos.len()
    )?;
    for (id, n) in photos {
        let base = format!("{id}/take-{n:04}");
        write!(
            html,
            "<a href='{base}/4k.png'><img width=384 height=216 style='height:auto' loading=lazy src='{base}/preview.png' alt='{id}'>{id}<br><small>Take {n} &middot; 3840 &times; 2160</small></a>"
        )?;
    }
    html.push_str("</main></html>");
    let stage = temp(root)?;
    let tmp = stage.0.join("index.html");
    write(&tmp, &html)?;
    fs::rename(tmp, root.join("index.html"))?;
    Ok(())
}

// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

// Retain only expensive ZIP-LZMA texture expansions, never path resolution,
// VTF interpretation or a scene's material and GPU bindings.
type VtfCache = exact_cache::ExactCache<256>;
pub(super) static VTF_CACHE: std::sync::OnceLock<VtfCache> = std::sync::OnceLock::new();

pub(crate) fn configure_vtf_cache(mib: usize) -> Result<()> {
    check(mib <= 256, "--vtf-cache-mib expects 0..256")?;
    if mib != 0 {
        VTF_CACHE
            .set(VtfCache::new(mib << 20))
            .map_err(|_| "VTF cache already configured")?;
    }
    Ok(())
}

pub(crate) fn profile_vtf_cache() {
    if let Some(cache) = VTF_CACHE.get()
        && crate::loading::config().1
        && let Some((hits, bytes, retained)) = cache.totals()
    {
        eprintln!(
            "load_vtf_cache total_hits={hits} total_decode_bytes_saved={bytes} retained_bytes={retained}"
        );
    }
}

/// BSP pak index. Each member stays compressed until referenced. The names
/// are in-memory keys and are never used as host filesystem paths.
pub fn index_zip(files: &mut Files, zip: Vec<u8>) -> Result<()> {
    if zip.is_empty() {
        return Ok(());
    }
    let start = zip.len().saturating_sub(65557);
    let end = start
        + zip[start..]
            .windows(4)
            .rposition(|x| x == b"PK\x05\x06")
            .ok_or("missing ZIP directory")?;
    let mut p = zip.u(end + 16)?;
    let last = p.checked_add(zip.u(end + 12)?).ok_or("ZIP overflow")?;
    check(last <= end, "ZIP directory range")?;
    for _ in 0..zip.h(end + 10)? {
        check(zip.span(p, 4)? == b"PK\x01\x02", "ZIP directory entry")?;
        let len = zip.h(p + 28)?;
        let raw = zip.span(p + 46, len)?;
        let name = key(&String::from_utf8_lossy(raw));
        let baked = name.starts_with("sp_") && name.ends_with(".vhv") && !name.contains('/');
        let asset = (name.starts_with("materials/") || name.starts_with("models/"))
            && [".vtf", ".vmt", ".mdl", ".vvd", ".vtx", ".phy"]
                .iter()
                .any(|s| name.ends_with(s));
        let particle = (name.starts_with("particles/") && name.ends_with(".pcf"))
            || (name.starts_with("maps/") && name.ends_with("_particles.txt"));
        if name.len() < 512 && (asset || baked || particle) {
            files.insert(format!("@asset/{name}"), (p as u32).to_le_bytes().to_vec());
            files.insert(name, vec![]);
        }
        p += 46 + len + zip.h(p + 30)? + zip.h(p + 32)?;
        check(p <= last, "ZIP directory overrun")?;
    }
    files.insert("@pak".into(), zip);
    Ok(())
}
pub fn fetch_embedded(files: &mut Files, name: &str) -> Result<()> {
    if !files.get(name).is_some_and(Vec::is_empty) {
        return Ok(());
    }
    let bytes = unpack(files, name)?;
    files.insert(name.into(), bytes);
    Ok(())
}
fn directory<'a>(files: &'a Files, name: &str) -> Result<(&'a [u8], usize, usize)> {
    let p = files
        .get(&format!("@asset/{name}"))
        .ok_or("no embedded asset")?
        .u(0)?;
    let z = files.get("@pak").ok_or("missing ZIP")?;
    let n = z.u(p + 24)?;
    check(n > 0 && n <= 128 << 20, "asset size limit")?;
    Ok((z, p, n))
}
pub(crate) fn embedded_size(files: &Files, name: &str) -> Result<usize> {
    directory(files, name).map(|(_, _, n)| n)
}
/// Per-instance light records can be discarded as soon as the prop is built.
pub fn unpack(files: &Files, name: &str) -> Result<Vec<u8>> {
    unpack_with(files, name, VTF_CACHE.get())
}
fn unpack_with(files: &Files, name: &str, cache: Option<&VtfCache>) -> Result<Vec<u8>> {
    let (z, p, n) = directory(files, name)?;
    let local = z.u(p + 42)?;
    check(z.span(local, 4)? == b"PK\x03\x04", "ZIP member")?;
    let src = z.span(
        local + 30 + z.h(local + 26)? + z.h(local + 28)?,
        z.u(p + 20)?,
    )?;
    let bytes = match z.h(p + 10)? {
        0 if src.len() == n => src.to_vec(),
        14 => {
            check(src.h(2)? == 5, "ZIP LZMA properties")?;
            let mut out = vec![0; n];
            let data = &src[4..];
            let decode = |out: &mut [u8]| {
                check(
                    unsafe { expand_lump(data.as_ptr(), data.len(), out.as_mut_ptr(), n) } == 1,
                    "embedded LZMA decode failed",
                )
            };
            if let Some(cache) = cache
                && n >= 64 << 10
                && name.ends_with(".vtf")
            {
                cache.decode_into(data, &mut out, decode)?;
            } else {
                decode(&mut out)?;
            }
            out
        }
        _ => return Err("unsupported ZIP method".into()),
    };
    Ok(bytes)
}

#[cfg(test)]
#[path = "embedded_tests.rs"]
mod tests;

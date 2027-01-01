// SPDX-License-Identifier: GPL-2.0-or-later
//! Speculative *decode* only. Never change lookup order, fallback, allocation
//! limits or GPU indices. Resolver consumes successes at the original call site.
use super::*;

// Most BSP asset time is spent decoding the LZMA-compressed VTFs, not VMTs.
// Plan from embedded scripts only. A patch referencing an external script or
// an unparseable material simply misses this optimization. Never open a second
// Steam archive, insert a missing name or invalidate a map in the planning pass.
fn candidates(files: &Files, materials: &BTreeSet<String>) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let hdr = files.contains_key("@hdr");
    for material in materials {
        let script = read_vmt(material, |name| {
            let Some(bytes) = files.get(name) else {
                return Ok(None);
            };
            if !bytes.is_empty() {
                return Vmt::parse(bytes, hdr).map(Some);
            }
            let n = crate::pack::embedded_size(files, name)?;
            check(n <= 1 << 20, "VMT size limit")?;
            Vmt::parse(&crate::pack::read_embedded(files, name)?, hdr).map(Some)
        });
        let Ok(script) = script else { continue };
        names.extend(script.diffuse().map(|(name, _)| name));
        names.extend(script.second());
        names.extend(script.normal());
        names.extend(EXTRA.iter().filter_map(|key| script.texture(key)));
        if names.len() > 8192 {
            return BTreeSet::new();
        }
    }
    names
}

pub(super) fn prepare(
    files: &Files,
    materials: &BTreeSet<String>,
    budget: usize,
    light_worker: bool,
) -> BTreeMap<String, Vec<u8>> {
    let (workers, profile) = crate::loading::config();
    let workers = workers.min(4).saturating_sub(usize::from(light_worker));
    if workers < 2 || budget < 1 << 20 || !files.contains_key("@pak") {
        return BTreeMap::new();
    }
    let start = profile.then(std::time::Instant::now);
    let names = candidates(files, materials);
    let out = preload(files, &names, budget, workers);
    if let Some(mark) = start {
        eprintln!(
            "load embedded_vtf={} bytes={} prepare_ms={:.3}",
            out.len(),
            out.values().map(Vec::len).sum::<usize>(),
            mark.elapsed().as_secs_f64() * 1000.
        );
    }
    out
}

pub(super) fn preload(
    files: &Files,
    names: &BTreeSet<String>,
    budget: usize,
    workers: usize,
) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    if workers < 2 || budget < 1 << 20 {
        return out;
    }
    let mut jobs = Vec::new();
    let mut total = 0usize;
    for name in names {
        if !name.ends_with(".vtf")
            || name.len() > 512
            || !files.get(name).is_some_and(Vec::is_empty)
        {
            continue;
        }
        let Ok(size) = crate::pack::embedded_size(files, name) else {
            continue;
        };
        if size > budget.min(384 << 20) - total {
            return out;
        }
        total += size;
        jobs.push((name, size, None));
    }
    if total < 1 << 20 || jobs.len() < 2 {
        return out;
    }
    jobs.sort_unstable_by_key(|job| std::cmp::Reverse(job.1));
    // Read-only input, one output slot per worker job. A failed entry is
    // retried normally by Resolver, including the ordinary error diagnostic.
    let workers = workers.min(4).min(jobs.len());
    let result = crate::loading::batches(workers, jobs.iter_mut(), |(name, _, bytes)| {
        *bytes = crate::pack::read_embedded(files, name).ok();
        Ok(())
    });
    if result.is_ok() {
        for (name, _, data) in jobs {
            if let Some(bytes) = data {
                out.insert(name.clone(), bytes);
            }
        }
    }
    out
}

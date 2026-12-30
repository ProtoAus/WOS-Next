// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU-only, load-scoped work. Disjoint output slices, immutable BSP bytes.
//! Never enter the mover, SDL, or the GPU driver on a worker.
use std::{
    sync::{Mutex, OnceLock},
    thread,
};

static CONFIG: OnceLock<(usize, bool)> = OnceLock::new();

pub(super) fn configure(requested: usize, profile: bool) -> Result<(), &'static str> {
    if requested > 8 {
        return Err("--load-threads expects 0 (auto) or 1..8");
    }
    let available = thread::available_parallelism().map_or(1, usize::from);
    let limit = if requested == 0 {
        available.saturating_sub(1).clamp(1, 4)
    } else {
        requested.min(available)
    };
    CONFIG
        .set((limit, profile))
        .map_err(|_| "loader already configured")
}

pub(super) fn config() -> (usize, bool) {
    CONFIG.get().copied().unwrap_or((1, false))
}

type JobResult = Result<(), &'static str>;

// The caller participates. Only lock to take the next stripe; no persistent
// pool or per-texel synchronization. A refused thread leaves work for others.
pub(super) fn batches<T: Send>(
    workers: usize,
    jobs: impl Iterator<Item = T> + Send,
    process: impl Fn(T) -> JobResult + Sync,
) -> JobResult {
    if workers <= 1 {
        let mut jobs = jobs;
        return jobs.try_for_each(process);
    }
    let pending = Mutex::new(jobs);
    let run = || -> JobResult {
        loop {
            let next = pending.lock().map_err(|_| "loader queue poisoned")?.next();
            let Some(job) = next else { return Ok(()) };
            process(job)?;
        }
    };
    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers - 1);
        for _ in 1..workers {
            let Ok(h) = thread::Builder::new()
                .name("wos-load".into())
                .spawn_scoped(scope, run)
            else {
                break;
            };
            handles.push(h);
        }
        let mut result = run();
        for h in handles {
            result = result.and(h.join().unwrap_or(Err("loader worker failed")));
        }
        result
    })
}

/// Row-major, byte-packed potentially visible sets. The last zero run of a
/// row may cover padding bits; never let it overwrite the following row.
#[derive(Default)]
pub(super) struct Pvs {
    count: usize,
    pub(super) data: Vec<u8>,
}
impl Pvs {
    pub(super) fn len(&self) -> usize {
        self.count
    }
    pub(super) fn decode(src: &[u8], workers: usize) -> Result<Self, &'static str> {
        if src.is_empty() {
            return Ok(Self::default());
        }
        let read = |pos: usize| -> Result<usize, &'static str> {
            let bytes = src.get(pos..pos + 4).ok_or("truncated PVS directory")?;
            Ok(u32::from_le_bytes(bytes.try_into().unwrap()) as usize)
        };
        let n = read(0)?;
        if n > 32768 {
            eprintln!("PVS budget exceeded; drawing all groups");
            return Ok(Self::default());
        }
        if n == 0 {
            return Ok(Self::default());
        }
        if src.len() < 4 + 8 * n {
            return Err("truncated PVS directory");
        }
        let stride = n.div_ceil(8);
        let mut data = vec![0; n * stride];
        #[cfg(feature = "goose")]
        if crate::goose::enabled(workers) {
            if crate::goose::visibility(src, &mut data, n) {
                return Ok(Self { count: n, data });
            }
            // Preserve the serial reader's exact failure diagnostic.
            data.fill(0);
        }
        let workers = if data.len() >= 256 * 1024 {
            workers.clamp(1, 8)
        } else {
            1
        };
        let rows = n.div_ceil(4 * workers);
        batches(
            workers,
            data.chunks_mut(rows * stride).enumerate(),
            |(chunk, bytes)| {
                for (i, row) in bytes.chunks_exact_mut(stride).enumerate() {
                    let mut p = read(4 + (chunk * rows + i) * 8)?;
                    if p < 4 + 8 * n {
                        return Err("PVS offset points into directory");
                    }
                    let mut out = 0;
                    while out < stride {
                        let x = *src.get(p).ok_or("truncated PVS row")?;
                        p += 1;
                        if x == 0 {
                            let run = *src.get(p).ok_or("truncated PVS run")?;
                            if run == 0 {
                                return Err("bad PVS");
                            }
                            p += 1;
                            out += run as usize;
                        } else {
                            row[out] = x;
                            out += 1;
                        }
                    }
                }
                Ok(())
            },
        )?;
        Ok(Self { count: n, data })
    }
}
pub(super) fn seen(vis: &Pvs, eye: i32, c: i32) -> bool {
    let (eye, i) = (eye as usize, c as usize);
    eye >= vis.count
        || i >= vis.count
        || vis.data[eye * vis.count.div_ceil(8) + i / 8] & (1 << (i % 8)) != 0
}

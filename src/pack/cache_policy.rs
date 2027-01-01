// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU decode budgets only. No memory probes on the frame or decoder hot paths.
use super::{LIGHT_CACHE, Result, configure_light_cache, embedded};
use std::{
    fs, io,
    path::{Component, Path},
    sync::mpsc,
    thread,
    time::Duration,
};

#[derive(Clone, Copy)]
struct Memory {
    total: u64,
    available: u64,
}

impl Memory {
    fn parse(info: &str) -> Option<Self> {
        let bytes = |field| {
            let mut words = info
                .lines()
                .find_map(|s| s.strip_prefix(field))?
                .split_whitespace();
            let kib = words.next()?.parse::<u64>().ok()?;
            (words.next() == Some("kB"))
                .then_some(kib)?
                .checked_mul(1024)
        };
        Some(Self {
            total: bytes("MemTotal:")?,
            available: bytes("MemAvailable:")?,
        })
    }

    // Containers and systemd scopes may have less RAM than /proc/meminfo
    // reports. A parent may be limited even when the leaf says "max".
    fn sample(read: impl Fn(&Path) -> io::Result<String>) -> Option<Self> {
        let mut memory = Self::parse(&read(Path::new("/proc/meminfo")).ok()?)?;
        let groups = read(Path::new("/proc/self/cgroup")).ok()?;
        let group = groups.lines().find_map(|s| s.strip_prefix("0::/"))?;
        if !Path::new(group)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        {
            return None; // Never follow a namespace-relative '..' out of the mount.
        }
        let root = Path::new("/sys/fs/cgroup");
        let mut dir = root.join(group);
        loop {
            // Distinguish an absent controller (including the hierarchy root)
            // from a lost cgroup, denied read, or malformed value. A failed
            // probe must not silently resume caching at the host's limits.
            let limit = |s: &str| match s.trim() {
                "max" => Some(u64::MAX),
                n => n.parse().ok(),
            };
            match read(&dir.join("memory.max")) {
                Ok(max) => {
                    let high = read(&dir.join("memory.high")).ok()?;
                    let cap = limit(&max)?.min(limit(&high)?);
                    if cap != u64::MAX {
                        let used = read(&dir.join("memory.current"))
                            .ok()?
                            .trim()
                            .parse()
                            .ok()?;
                        memory.total = memory.total.min(cap);
                        memory.available = memory.available.min(cap.saturating_sub(used));
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    read(&dir.join("cgroup.controllers")).ok()?;
                }
                Err(_) => return None,
            }
            if dir == root || !dir.pop() {
                break;
            }
        }
        Some(memory)
    }

    fn read() -> Option<Self> {
        if cfg!(target_os = "linux") {
            Self::sample(|path| fs::read_to_string(path))
        } else {
            None
        }
    }

    fn tier(self) -> usize {
        // RAM tiers in GB; the two cache caps themselves are in MiB.
        match self.total / 1_000_000_000 {
            0..8 => 0,
            8..16 => 64,
            16..32 => 128,
            _ => 256,
        }
    }
}

#[derive(Clone, Copy)]
struct Policy {
    light: Option<usize>,
    vtf: Option<usize>,
    auto: usize,
}

impl Policy {
    fn parse(args: &[String], memory: Option<Memory>) -> Result<Self> {
        let size = |name: &str| -> Result<Option<usize>> {
            let Some(i) = args.iter().position(|a| a == name) else {
                return Ok(None);
            };
            let value = args
                .get(i + 1)
                .ok_or_else(|| format!("missing {name} size"))?;
            let mib = value.parse::<usize>()?;
            if mib > 256 {
                return Err(format!("{name} expects 0..256").into());
            }
            Ok(Some(mib))
        };
        Ok(Self {
            light: size("--light-cache-mib")?,
            vtf: size("--vtf-cache-mib")?,
            auto: memory.map_or(0, Memory::tier),
        })
    }

    fn watches(self) -> bool {
        self.auto > 0 && (self.light.is_none() || self.vtf.is_none())
    }

    fn pause(self, memory: Option<Memory>, paused: bool) -> bool {
        // Leave room for a map switch. Reopening needs an extra 768 MiB,
        // more than both caches together, to avoid eviction/refill oscillation.
        let minimum = (if paused { 2304 } else { 1536 }) << 20;
        memory.is_none_or(|m| m.available < minimum || m.tier() < self.auto)
    }

    fn apply(self, paused: bool) {
        if self.light.is_none()
            && let Some(cache) = LIGHT_CACHE.get()
        {
            cache.set_paused(paused);
        }
        if self.vtf.is_none()
            && let Some(cache) = embedded::VTF_CACHE.get()
        {
            cache.set_paused(paused);
        }
    }
}

pub(crate) struct CacheWatch {
    stop: mpsc::Sender<()>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Drop for CacheWatch {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub(crate) fn configure_cpu_caches(args: &[String]) -> Result<Option<CacheWatch>> {
    let memory = Memory::read();
    let policy = Policy::parse(args, memory)?;
    let light = policy.light.unwrap_or(policy.auto);
    let vtf = policy.vtf.unwrap_or(policy.auto);
    configure_light_cache(light)?;
    embedded::configure_vtf_cache(vtf)?;
    let profile = crate::loading::config().1;
    let mut paused = policy.watches() && policy.pause(memory, false);
    if profile {
        eprintln!("load_cpu_cache light_mib={light} vtf_mib={vtf} auto_paused={paused}");
    }
    if !policy.watches() {
        return Ok(None);
    }
    policy.apply(paused);
    let (stop, rx) = mpsc::channel();
    let handle = thread::Builder::new()
        .name("wos-ram".into())
        .spawn(move || {
            while let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(Duration::from_secs(3))
            {
                let next = policy.pause(Memory::read(), paused);
                if paused || next {
                    policy.apply(next);
                }
                if profile && next != paused {
                    eprintln!("load_cpu_cache auto_paused={next}");
                }
                paused = next;
            }
        });
    match handle {
        Ok(handle) => Ok(Some(CacheWatch {
            stop,
            handle: Some(handle),
        })),
        Err(_) => {
            // No monitoring is not a loading failure. Fall back to manual caps only.
            policy.apply(true);
            if profile {
                eprintln!("load_cpu_cache auto_paused=true monitor_unavailable=true");
            }
            Ok(None)
        }
    }
}

#[cfg(test)]
#[path = "cache_policy_tests.rs"]
mod tests;

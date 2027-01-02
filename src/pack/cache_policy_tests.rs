// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

const GB: u64 = 1_000_000_000;

fn ram(gb: u64, available_mib: u64) -> Memory {
    Memory {
        total: gb * GB,
        available: available_mib << 20,
    }
}

fn options(line: &str, memory: Option<Memory>) -> Result<Policy> {
    Policy::parse(
        &line
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
        memory,
    )
}

#[test]
fn caps_are_per_cache_and_honor_exact_ram_cutoffs() {
    for (bytes, mib) in [
        (0, 0),
        (8 * GB - 1, 0),
        (8 * GB, 64),
        (16 * GB - 1, 64),
        (16 * GB, 128),
        (32 * GB - 1, 128),
        (32 * GB, 256),
        (u64::MAX, 256),
    ] {
        let p = options(
            "",
            Some(Memory {
                total: bytes,
                available: bytes,
            }),
        )
        .unwrap();
        assert_eq!(p.auto, mib);
        assert_eq!(p.watches(), mib > 0);
        assert!(p.light.is_none() && p.vtf.is_none());
    }
    let actual =
        Memory::parse("MemTotal: 16271872 kB\nMemFree: 64 kB\nMemAvailable: 3145728 kB\n").unwrap();
    assert_eq!(actual.tier(), 128);
    assert_eq!(actual.available, 3 << 30);
}

#[test]
fn explicit_zero_and_manual_sizes_are_independent() {
    let memory = Some(ram(32, 4096));
    let a = options("--light-cache-mib 0", memory).unwrap();
    assert_eq!((a.light, a.vtf, a.auto), (Some(0), None, 256));
    assert!(a.watches());
    let b = options("--vtf-cache-mib 12 --light-cache-mib 256", memory).unwrap();
    assert_eq!((b.light, b.vtf), (Some(256), Some(12)));
    assert!(!b.watches());
    for mem in [None, Some(ram(4, 1024))] {
        let p = options("--vtf-cache-mib 64", mem).unwrap();
        assert_eq!((p.light, p.vtf, p.auto), (None, Some(64), 0));
        assert!(!p.watches());
    }
    for flag in ["--light-cache-mib", "--vtf-cache-mib"] {
        for value in ["", "-1", "257", "auto", "--load-check"] {
            assert!(options(&format!("{flag} {value}"), memory).is_err());
        }
    }
}

#[test]
fn pressure_has_hysteresis_and_unknown_readings_do_not_enable_caching() {
    for s in [
        "",
        "MemTotal: 8192 kB",
        "MemTotal: 8 MB\nMemAvailable: 123 kB",
        "MemTotal: 18446744073709551615 kB\nMemAvailable: 234 kB",
    ] {
        assert!(Memory::parse(s).is_none());
    }
    let p = options("", Some(ram(16, 4096))).unwrap();
    assert!(p.pause(None, false));
    assert!(p.pause(Some(ram(16, 1535)), false));
    assert!(!p.pause(Some(ram(16, 1536)), false));
    assert!(p.pause(Some(ram(16, 2303)), true));
    assert!(!p.pause(Some(ram(16, 2304)), true));
    assert!(p.pause(Some(ram(8, 4096)), false));
}

fn fixture(path: &Path) -> io::Result<String> {
    Ok(match path.to_str().unwrap() {
        "/proc/meminfo" => "MemTotal: 33554432 kB\nMemAvailable: 8388608 kB\n",
        "/proc/self/cgroup" => "0::/group/leaf\n",
        "/sys/fs/cgroup/group/memory.max" => "12000000000",
        "/sys/fs/cgroup/group/memory.high" => "10000000000",
        "/sys/fs/cgroup/group/memory.current" => "9000000000",
        "/sys/fs/cgroup/group/leaf/memory.max" => "14000000000",
        "/sys/fs/cgroup/group/leaf/memory.high" => "max\n",
        "/sys/fs/cgroup/group/leaf/memory.current" => "8000000000",
        "/sys/fs/cgroup/cgroup.controllers" => "cpu memory",
        _ => return Err(io::ErrorKind::NotFound.into()),
    }
    .into())
}

#[cfg(target_os = "linux")] // control group paths
#[test]
fn hierarchical_limits_and_remaining_bytes_are_both_respected() {
    let mem = Memory::sample(fixture).unwrap();
    assert_eq!(mem.tier(), 64);
    assert_eq!(mem.available, GB);
    let low = Memory::sample(|path| {
        if path.ends_with("leaf/memory.max") {
            Ok("3000000000".into())
        } else {
            fixture(path)
        }
    })
    .unwrap();
    assert_eq!((low.tier(), low.available), (0, 0));
}

#[test]
fn failed_probes_cannot_resume_a_paused_cache_on_host_memory() {
    let limited = Memory::sample(fixture);
    let p = options("", limited).unwrap();
    assert!(p.pause(limited, false));
    for target in [
        "/proc/self/cgroup",
        "/sys/fs/cgroup/group/memory.max",
        "/sys/fs/cgroup/group/memory.high",
        "/sys/fs/cgroup/group/memory.current",
    ] {
        for error in [
            None,
            Some(io::ErrorKind::PermissionDenied),
            Some(io::ErrorKind::NotFound),
        ] {
            let sample = Memory::sample(|path| {
                if path != Path::new(target) {
                    return fixture(path);
                }
                match error {
                    None => Ok("invalid".into()),
                    Some(e) => Err(e.into()),
                }
            });
            assert!(sample.is_none());
            assert!(p.pause(sample, true));
        }
    }
    assert!(
        Memory::sample(|path| match path.to_str().unwrap() {
            "/proc/self/cgroup" => Ok("0::/../somewhere".into()),
            "/proc/meminfo" => fixture(path),
            _ => panic!("unexpected cgroup escape"),
        })
        .is_none()
    );
}

// SPDX-License-Identifier: GPL-2.0-or-later
use std::{env, fs, process::Command};

fn run(command: &mut Command) {
    assert!(
        command.status().expect("build tool").success(),
        "{command:?}"
    );
}
// The standalone trial manifest lives below the desktop source root.
fn track(path: &str) {
    let file = env::current_dir().unwrap().join(path);
    println!("cargo:rerun-if-changed={}", file.display());
}
fn include_bytes(hash: u64, bytes: &[u8]) -> u64 {
    // A checkout with Windows line ends is the same movement.
    let bytes = bytes.iter().filter(|&&b| b != b'\r');
    bytes.fold(hash, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}
fn include_source(hash: u64, path: impl AsRef<std::path::Path>) -> u64 {
    include_bytes(hash, &fs::read(path).expect("simulation source"))
}

const START: u64 = 0xcbf29ce484222325;

/// Names the movement in recorded runs: any change to its sources, a new name.
fn motion_id(motion: &std::path::Path) -> u64 {
    let mut files: Vec<_> = [motion.to_owned(), motion.join("collision")]
        .into_iter()
        .flat_map(|dir| fs::read_dir(dir).expect("movement sources"))
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let kind = path.extension().and_then(|x| x.to_str());
            matches!(kind, Some("c" | "h" | "sha256"))
        })
        .collect();
    files.sort();
    files.into_iter().fold(START, include_source)
}

/// Names what an input recording means: the movement above, and the number of
/// the rules around it (timer, course, zones, input format). That number is
/// raised by hand in src/contract.txt. A name made from those files' text would
/// refuse every earlier recording after a changed comment. Instead a test
/// (tests/contract.rs) asks for a decision whenever one of them changes.
/// This is a compatibility tag, not authentication.
fn contract(motion: u64) -> (String, String) {
    let mut sources = START;
    for path in [
        "bridge.h",
        "src/simulation.rs",
        "src/commands.rs",
        "src/checker.rs",
        "src/course.rs",
        "src/course/region.rs",
        "src/course/zones.rs",
        "src/course/saved.rs",
    ] {
        track(path);
        sources = include_source(sources, path);
    }
    let path = "src/contract.txt";
    track(path);
    let text = fs::read_to_string(path).expect(path);
    let rules: u32 = text
        .lines()
        .find_map(|line| line.strip_prefix("rules "))
        .and_then(|n| n.trim().parse().ok())
        .expect("src/contract.txt: a line \"rules NUMBER\"");
    let id = include_bytes(motion, format!("rules {rules}").as_bytes());
    (format!("{id:016x}"), format!("{sources:016x}"))
}

/// Speed pads once pushed every rider along one axis, whatever the map said,
/// and Momentum's and relative teleports did nothing. Recordings on maps where
/// that made a difference mean something else since then, so they have a name of
/// their own. All others keep theirs.
fn pads(contract: &str) -> String {
    rules(contract, "speed pads 1")
}

/// The same once more for maps with triggers that ask for a player's name:
/// those stayed out until v0.1.0-alpha.7.
fn names(contract: &str) -> String {
    rules(contract, "player names 1")
}

/// And for the other maps with terrain, which only held from above until
/// v0.1.0-alpha.7. Recordings from that time are still judged that way.
fn terrain(contract: &str) -> String {
    rules(contract, "solid terrain 1")
}

fn rules(contract: &str, what: &str) -> String {
    format!(
        "{:016x}",
        include_bytes(START, format!("{contract} {what}").as_bytes())
    )
}

// Private SurfLab prefixes are more disposable than submitted recordings.
// Invalidate local hints when the Rust-side mover or trigger code changes,
// without ever changing the public recording contract or hashing the planner.
fn local_guide_id() -> u64 {
    let mut hash = START;
    for file in ["src/play/surf.rs", "src/course/local.rs"] {
        track(file);
        hash = include_source(hash, file);
    }
    track("src/play/surf");
    fn visit(path: &std::path::Path, sources: &mut Vec<std::path::PathBuf>) {
        for file in fs::read_dir(path).expect("local mover") {
            let file = file.unwrap().path();
            if file.is_dir() {
                visit(&file, sources);
            } else if file.extension().is_some_and(|ext| ext == "rs") {
                sources.push(file);
            }
        }
    }
    let mut sources = Vec::new();
    visit(std::path::Path::new("src/play/surf"), &mut sources);
    sources.sort();
    sources.into_iter().fold(hash, include_source)
}

fn main() {
    build(std::path::Path::new("motion"));
}

// The standalone offline trial supplies a private source tree. Regular desktop,
// rooms and checker builds always use the original tree above.
pub fn build(motion_dir: &std::path::Path) {
    println!("cargo:rustc-check-cfg=cfg(surf_trial)");
    println!("cargo:rustc-check-cfg=cfg(local_replay_only)");
    let out = env::var("OUT_DIR").unwrap();
    let motion = motion_id(motion_dir);
    let (contract, sources) = contract(motion);
    let motion = format!("{motion:016x}");
    println!("cargo:rustc-env=MOTION_ID={motion}");
    println!("cargo:rustc-env=COURSE_ID={contract}");
    let pads = pads(&contract);
    println!("cargo:rustc-env=PADS_ID={pads}");
    let names = names(&contract);
    println!("cargo:rustc-env=NAMES_ID={names}");
    let terrain = terrain(&contract);
    println!("cargo:rustc-env=TERRAIN_ID={terrain}");
    println!("cargo:rustc-env=COURSE_SOURCES={sources}");
    if env::var_os("CARGO_FEATURE_DESKTOP").is_some()
        || env::var_os("CARGO_FEATURE_LOCAL_CHECKER").is_some()
    {
        println!("cargo:rustc-env=LAB_LOCAL_ID={:016x}", local_guide_id());
    }
    // rooms/desktop uses this same engine without adding registry dependencies
    // to the default build or the standalone checker.
    println!("cargo:rustc-check-cfg=cfg(feature, values(\"rooms\", \"shadow\"))");
    println!("cargo::metadata=motion_id={motion}");
    println!("cargo::metadata=course_id={contract}");
    println!("cargo::metadata=pads_id={pads}");
    println!("cargo::metadata=names_id={names}");
    println!("cargo::metadata=terrain_id={terrain}");
    println!("cargo::metadata=shaders={out}");
    for path in ["build.rs", "motion"] {
        track(path);
    }
    native(&out, motion_dir);
}

// Make tracks dependencies within each Cargo output directory, not changes to
// the environment. Invalidate on a configuration change, including a switch back.
fn stamp(path: &str, config: &str) {
    if fs::read_to_string(path).as_deref().ok() != Some(config) {
        fs::write(path, config).expect("toolchain stamp");
    }
}

fn native(out: &str, motion_dir: &std::path::Path) {
    let target = env::var("TARGET").unwrap();
    let cross = target != env::var("HOST").unwrap();
    // Only wrap the default native compiler. Respect explicit CC (including
    // wrappers), cross tools and installations without ccache.
    let cache = !cross
        && env::var_os("CC").is_none()
        && Command::new("ccache")
            .arg("--version")
            .output()
            .is_ok_and(|result| result.status.success());
    // Both builds share Cargo's job budget, including an explicit -j1.
    let job = || {
        let mut cmd = Command::new("make");
        if cache {
            cmd.env("CC", "ccache cc");
        }
        if let Some(jobs) = env::var_os("CARGO_MAKEFLAGS") {
            cmd.env("MAKEFLAGS", jobs);
        }
        cmd
    };
    let mut config = target.clone();
    for var in ["PATH", "CC", "AR", "CPATH", "C_INCLUDE_PATH"] {
        println!("cargo:rerun-if-env-changed={var}");
        config.push_str(&format!(";{var}={:?}", env::var_os(var)));
    }
    let desktop_build = env::var_os("CARGO_FEATURE_DESKTOP").is_some();
    let mut make = job();
    make.arg("-C").arg(motion_dir);
    if target == "x86_64-pc-windows-gnu" {
        make.arg("WOS_OBJECT_FORMAT=coff");
    }
    // Cargo's Rust linker setting does not select Make's C compiler, partial
    // linker, symbol tool or archiver. Never silently mix host/target objects.
    println!("cargo:rerun-if-env-changed=WOS_CROSS_PREFIX");
    if cross {
        let prefix = env::var("WOS_CROSS_PREFIX").unwrap_or_else(|_| match target.as_str() {
            "aarch64-unknown-linux-gnu" => "aarch64-linux-gnu-".into(),
            "x86_64-pc-windows-gnu" => "x86_64-w64-mingw32-".into(),
            _ => panic!("set WOS_CROSS_PREFIX for {target}"),
        });
        assert!(!prefix.is_empty(), "empty cross tool prefix");
        config.push_str(&format!(";prefix={prefix:?}"));
        for (var, tool) in [
            ("CC", "gcc"),
            ("LD", "ld"),
            ("OBJCOPY", "objcopy"),
            ("AR", "ar"),
        ] {
            make.arg(format!("{var}={prefix}{tool}"));
        }
    }
    for var in ["LD", "OBJCOPY", "CFLAGS", "CPPFLAGS"] {
        println!("cargo:rerun-if-env-changed={var}");
        config.push_str(&format!(";{var}={:?}", env::var_os(var)));
    }
    let native_tools = || {
        let mut cmd = job();
        cmd.args(
            make.get_args()
                .filter(|arg| arg.as_encoded_bytes().contains(&b'=')),
        );
        cmd
    };
    if desktop_build {
        let mut platform = native_tools();
        if target == "x86_64-pc-windows-gnu" {
            println!("cargo:rerun-if-env-changed=WOS_WINDOWS_SDK");
            let sdk = env::var("WOS_WINDOWS_SDK")
                .expect("set WOS_WINDOWS_SDK to the Win64 dependency prefix");
            assert!(
                std::path::Path::new(&sdk).is_absolute(),
                "WOS_WINDOWS_SDK must be absolute"
            );
            println!("cargo:rustc-link-search=native={sdk}/lib");
            config.push_str(&format!(";sdk={sdk:?}"));
        }
        desktop(out, &config, &mut platform);
    } else if env::var_os("CARGO_FEATURE_LOCAL_CHECKER").is_some() {
        // Keep the BSP decompressor and the shared Rust mover but no desktop
        // platform libraries or shader compiler on headless Linux servers.
        println!("cargo:rustc-cfg=local_replay_only");
        for path in [
            "tools/desktop.mk",
            "tools/bake_rider.py",
            "tools/rider_source.py",
            "io.c",
        ] {
            println!("cargo:rerun-if-changed={path}");
        }
        stamp(&format!("{out}/desktop.toolchain"), &config);
        let mut parser = native_tools();
        parser.args(["-r", "-f", "tools/desktop.mk", "local-checker"]);
        run(&mut parser);
        println!("cargo:rustc-link-search=native={out}");
        println!("cargo:rustc-link-lib=static=map_io");
    }
    let movement = format!("{out}/motion");
    fs::create_dir_all(&movement).expect("motion output directory");
    stamp(&format!("{movement}/toolchain"), &config);
    make.arg(format!("OUT={movement}"));
    make.arg("WOS_TOOLCHAIN_STAMP=1");
    run(&mut make);
    println!("cargo:rustc-link-search=native={movement}");
    println!("cargo:rustc-link-lib=static=motion");
    for lib in ["m", "zip", "lzma"] {
        println!("cargo:rustc-link-lib={lib}");
    }
    // The Win64 SDK links libzip statically; its zlib references come last.
    if desktop_build && target == "x86_64-pc-windows-gnu" {
        println!("cargo:rustc-link-lib=z");
        println!("cargo:rustc-link-lib=advapi32");
    }
}

fn desktop(out: &str, config: &str, make: &mut Command) {
    for path in [
        "tools/desktop.mk",
        "io.c",
        "gpu.c",
        "rider_gpu.h",
        "tools/rider_source.py",
        "tools/bake_rider.py",
        "latency.c",
        "audio.c",
        "arena_sound.h",
        "shaders",
    ] {
        track(path);
    }
    if env::var_os("CARGO_FEATURE_GOOSE").is_some() {
        goose(out);
    }
    if env::var_os("CARGO_FEATURE_BOX3D").is_some() {
        track("third_party/box3d");
        track("rider_physics.c");
        println!("cargo:rustc-link-lib=static=rider_physics");
    }
    stamp(&format!("{out}/desktop.toolchain"), config);
    run(make.args(["-r", "-f", "tools/desktop.mk"]));
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=platform");
    if env::var_os("CARGO_FEATURE_MENU_WEB").is_some() {
        println!("cargo:rerun-if-changed=menu_web.c");
        for lib in ["curl", "json-c", "jpeg"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
    // SDL finds the Vulkan loader inside the program: latency.c.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-bins=-Wl,--export-dynamic-symbol=vkGetInstanceProcAddr");
    }
    for lib in ["freetype", "SDL3", "png16", "z"] {
        println!("cargo:rustc-link-lib={lib}");
    }
}

fn goose(out: &str) {
    println!("cargo:rerun-if-env-changed=WOS_GOOSE");
    println!("cargo:rerun-if-changed=loader/kernels.goose");
    println!("cargo:rerun-if-changed=loader/bridge.c");
    let compiler = env::var_os("WOS_GOOSE")
        .expect("--features goose needs WOS_GOOSE=/absolute/path/to/aardappel/goose");
    assert!(std::path::Path::new(&compiler).is_absolute());
    println!("cargo:rerun-if-changed={}", compiler.to_string_lossy());
    for name in ["kernels.goose", "bridge.c"] {
        fs::copy(format!("loader/{name}"), format!("{out}/{name}")).unwrap();
    }
    run(Command::new(compiler).current_dir(out).args([
        "--standalone",
        "--header",
        "kernels.h",
        "-o",
        "kernels.c",
        "kernels.goose",
    ]));
    run(Command::new("clang").current_dir(out).args([
        "-O3",
        "-ffp-contract=off",
        "-fno-strict-aliasing",
        "-c",
        "kernels.c",
        "bridge.c",
    ]));
    run(Command::new("ar").current_dir(out).args([
        "rcs",
        "libwosgoose.a",
        "kernels.o",
        "bridge.o",
    ]));
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=wosgoose");
}

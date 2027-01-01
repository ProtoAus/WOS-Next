// SPDX-License-Identifier: GPL-2.0-or-later
use std::{env, process::Command};
fn run(command: &mut Command) {
    assert!(
        command.status().expect("build tool").success(),
        "{command:?}"
    );
}
fn include_bytes(hash: u64, bytes: &[u8]) -> u64 {
    // A checkout with Windows line ends is the same movement.
    let bytes = bytes.iter().filter(|&&b| b != b'\r');
    bytes.fold(hash, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}
fn include_source(hash: u64, path: impl AsRef<std::path::Path>) -> u64 {
    include_bytes(hash, &std::fs::read(path).expect("simulation source"))
}

const START: u64 = 0xcbf29ce484222325;

/// Names the movement in recorded runs: any change to its sources, a new name.
fn motion_id() -> u64 {
    let mut files: Vec<_> = ["motion", "motion/collision"]
        .into_iter()
        .flat_map(|dir| std::fs::read_dir(dir).expect(dir))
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
        println!("cargo:rerun-if-changed={path}");
        sources = include_source(sources, path);
    }
    let path = "src/contract.txt";
    println!("cargo:rerun-if-changed={path}");
    let text = std::fs::read_to_string(path).expect(path);
    let rules: u32 = text
        .lines()
        .find_map(|line| line.strip_prefix("rules "))
        .and_then(|n| n.trim().parse().ok())
        .expect("src/contract.txt: a line \"rules NUMBER\"");
    let id = include_bytes(motion, format!("rules {rules}").as_bytes());
    (format!("{id:016x}"), format!("{sources:016x}"))
}

fn main() {
    let out = env::var("OUT_DIR").unwrap();
    let motion = motion_id();
    let (contract, sources) = contract(motion);
    let motion = format!("{motion:016x}");
    println!("cargo:rustc-env=MOTION_ID={motion}");
    println!("cargo:rustc-env=COURSE_ID={contract}");
    println!("cargo:rustc-env=COURSE_SOURCES={sources}");
    // rooms/desktop uses this same engine without adding registry dependencies
    // to the default build or the standalone checker.
    println!("cargo:rustc-check-cfg=cfg(feature, values(\"rooms\", \"shadow\"))");
    println!("cargo::metadata=motion_id={motion}");
    println!("cargo::metadata=course_id={contract}");
    println!("cargo::metadata=shaders={out}");
    for path in ["build.rs", "motion"] {
        println!("cargo:rerun-if-changed={path}");
    }
    if env::var_os("CARGO_FEATURE_DESKTOP").is_some() {
        desktop(&out);
    }
    build_motion(&out);
}

fn desktop(out: &str) {
    for path in [
        "io.c",
        "gpu.c",
        "rider_gpu.h",
        "tools/rider_source.py",
        "tools/bake_rider.py",
        "latency.c",
        "audio.c",
        "shaders",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    run(Command::new("python3")
        .args(["-B", "tools/bake_rider.py"])
        .arg(std::path::Path::new(out).join("rider.bin")));
    if env::var_os("CARGO_FEATURE_GOOSE").is_some() {
        goose(out);
    }
    if env::var_os("CARGO_FEATURE_BOX3D").is_some() {
        box3d(out);
    }
    let mut files = vec!["io", "gpu", "latency", "audio"];
    let web = env::var_os("CARGO_FEATURE_MENU_WEB").is_some();
    if web {
        println!("cargo:rerun-if-changed=menu_web.c");
        files.push("menu_web");
    }
    for f in &files {
        run(Command::new("cc").args([
            "-I/usr/include/freetype2",
            "-O2",
            "-Wall",
            "-Wextra",
            "-g",
            "-ffp-contract=off",
            "-c",
            &format!("{f}.c"),
            "-o",
            &format!("{out}/{f}.o"),
        ]));
    }
    run(Command::new("ar")
        .args(["rcs", &format!("{out}/libplatform.a")])
        .args(files.iter().map(|f| format!("{out}/{f}.o"))));
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=platform");
    if web {
        for lib in ["curl", "json-c", "jpeg"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
    // SDL finds the Vulkan loader inside the program: latency.c.
    println!("cargo:rustc-link-arg-bins=-Wl,--export-dynamic-symbol=vkGetInstanceProcAddr");
    for s in [
        "world.vert",
        "world.frag",
        "ui.vert",
        "ui.frag",
        "rider.vert",
        "rider.frag",
        "particles.vert",
        "particles.frag",
        "line.vert",
        "line.frag",
        "range.vert",
        "range.frag",
    ] {
        run(Command::new("glslc").args([
            "-O",
            &format!("shaders/{s}"),
            "-o",
            &format!("{out}/{s}.spv"),
        ]));
    }
    // Lamp cards test in the vertex shader whether their lamp can be seen.
    run(Command::new("glslc").args([
        "-O",
        "-DLAMP",
        "shaders/world.vert",
        "-o",
        &format!("{out}/lamp.vert.spv"),
    ]));
    // The opaque/sky path cannot discard. Let the GPU reject hidden
    // samples before any material work, including MSAA depth writes.
    run(Command::new("glslc").args([
        "-O",
        "-DSOLID=1",
        "shaders/world.frag",
        "-o",
        &format!("{out}/solid.frag.spv"),
    ]));
    // Maps with real-time lamps: many copies of one model, lit per pixel. The
    // lamps' buffers follow the pictures in the same set.
    run(Command::new("glslc").args([
        "-O",
        "-DCROWD",
        "shaders/world.vert",
        "-o",
        &format!("{out}/crowd.vert.spv"),
    ]));
    run(Command::new("glslc").args([
        "-O",
        "shaders/depth.frag",
        "-o",
        &format!("{out}/depth.frag.spv"),
    ]));
    for (name, flags) in [
        ("lit", &[][..]),
        ("lit_solid", &["-DSOLID=1"]),
        ("lit_capture", &["-DWATER_DEPTH"]),
        ("lit_capture_solid", &["-DSOLID=1", "-DWATER_DEPTH"]),
    ] {
        run(Command::new("glslc")
            .args(["-O", "-DLAMPS=11"])
            .args(flags)
            .args(["shaders/world.frag", "-o"])
            .arg(format!("{out}/{name}.frag.spv")));
    }
    // The distance of fences and leaves: with the holes of the real thing.
    run(Command::new("glslc").args([
        "-O",
        "-DWATER_DEPTH",
        "-DHOLES",
        "shaders/world.frag",
        "-o",
        &format!("{out}/holes.frag.spv"),
    ]));
    // A second colour target carries linear eye depth where that is quicker than
    // drawing the scene again for it. Keep the ordinary shaders free of unused MRT
    // outputs.
    for (name, variant) in [("capture", "-DCAPTURE"), ("capture_solid", "-DSOLID")] {
        run(Command::new("glslc").args([
            "-O",
            "-DWATER_DEPTH",
            variant,
            "shaders/world.frag",
            "-o",
            &format!("{out}/{name}.frag.spv"),
        ]));
    }
    for lib in ["freetype", "SDL3", "png16", "z"] {
        println!("cargo:rustc-link-lib={lib}");
    }
}

fn box3d(out: &str) {
    println!("cargo:rerun-if-changed=third_party/box3d");
    println!("cargo:rerun-if-changed=rider_physics.c");
    let root = std::env::current_dir().unwrap();
    let vendor = root.join("third_party/box3d");
    let mut sources: Vec<_> = std::fs::read_dir(vendor.join("src"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "c"))
        .collect();
    sources.sort();
    sources.push(root.join("rider_physics.c"));
    let objects = sources
        .iter()
        .map(|source| std::path::Path::new(source.file_name().unwrap()).with_extension("o"));
    run(Command::new("cc")
        .current_dir(out)
        .args([
            "-std=gnu17",
            "-O2",
            "-ffp-contract=off",
            "-fno-strict-aliasing",
            "-DNDEBUG",
            "-DB3_MAX_WORLDS=1",
            "-c",
            "-I",
        ])
        .arg(vendor.join("include"))
        .args(&sources));
    run(Command::new("ar")
        .current_dir(out)
        .args(["rcs", "librider_physics.a"])
        .args(objects));
    println!("cargo:rustc-link-lib=static=rider_physics");
}

fn build_motion(out: &str) {
    let target = env::var("TARGET").unwrap();
    let cross = target != env::var("HOST").unwrap();
    let mut make = Command::new("make");
    make.args(["-C", "motion"]);
    if target == "x86_64-pc-windows-gnu" {
        make.arg("WOS_OBJECT_FORMAT=coff");
    }
    // Cargo's Rust linker setting does not select Make's C compiler, partial
    // linker, symbol tool or archiver. Never silently mix host/target objects.
    println!("cargo:rerun-if-env-changed=WOS_CROSS_PREFIX");
    let prefix = if cross {
        Some(
            env::var("WOS_CROSS_PREFIX").unwrap_or_else(|_| match target.as_str() {
                "aarch64-unknown-linux-gnu" => "aarch64-linux-gnu-".into(),
                "x86_64-pc-windows-gnu" => "x86_64-w64-mingw32-".into(),
                _ => panic!("set WOS_CROSS_PREFIX for {target}"),
            }),
        )
    } else {
        None
    };
    let mut config = format!("{target}:{prefix:?}");
    for (var, tool) in [
        ("CC", "gcc"),
        ("LD", "ld"),
        ("OBJCOPY", "objcopy"),
        ("AR", "ar"),
    ] {
        if let Some(prefix) = &prefix {
            assert!(!prefix.is_empty(), "empty cross tool prefix");
            make.arg(format!("{var}={prefix}{tool}"));
        } else {
            println!("cargo:rerun-if-env-changed={var}");
            config.push_str(&format!(";{var}={:?}", env::var_os(var)));
        }
    }
    // A different SDK may supply the same prefixed compiler names.
    for var in ["PATH", "CFLAGS", "CPPFLAGS"] {
        println!("cargo:rerun-if-env-changed={var}");
        config.push_str(&format!(";{var}={:?}", env::var_os(var)));
    }
    // Make dependencies don't model changed flags. This stamp invalidates
    // *all* native objects on a configuration change, including a switch back.
    let movement = format!("{out}/motion");
    std::fs::create_dir_all(&movement).expect("motion output directory");
    let stamp = format!("{movement}/toolchain");
    if std::fs::read_to_string(&stamp).as_ref().ok() != Some(&config) {
        std::fs::write(&stamp, config).expect("motion toolchain stamp");
    }
    make.arg(format!("OUT={movement}"));
    make.arg("WOS_TOOLCHAIN_STAMP=1");
    // As many jobs at once as cargo itself may run.
    if let Some(jobs) = env::var_os("CARGO_MAKEFLAGS") {
        make.env("MAKEFLAGS", jobs);
    }
    run(&mut make);
    println!("cargo:rustc-link-search=native={movement}");
    println!("cargo:rustc-link-lib=static=motion");
    for lib in ["m", "zip", "lzma"] {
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
        std::fs::copy(format!("loader/{name}"), format!("{out}/{name}")).unwrap();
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

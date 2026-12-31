// SPDX-License-Identifier: GPL-2.0-or-later
use std::{env, process::Command};
fn run(command: &mut Command) {
    assert!(
        command.status().expect("build tool").success(),
        "{command:?}"
    );
}
/// Names the movement in recorded runs: any change to its sources, a new name.
fn motion_id() -> String {
    let mut hash = 0xcbf29ce484222325u64;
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
    for path in files {
        for byte in std::fs::read(path).unwrap() {
            // A checkout with Windows line ends is the same movement.
            if byte != b'\r' {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
            }
        }
    }
    format!("{hash:016x}")
}
fn main() {
    let out = env::var("OUT_DIR").unwrap();
    println!("cargo:rustc-env=MOTION_ID={}", motion_id());
    for path in [
        "build.rs",
        "io.c",
        "gpu.c",
        "latency.c",
        "audio.c",
        "bridge.h",
        "shaders",
        "motion",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    if env::var_os("CARGO_FEATURE_GOOSE").is_some() {
        goose(&out);
    }
    let files = ["io", "gpu", "latency", "audio"];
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
    // SDL finds the Vulkan loader inside the program: latency.c.
    println!("cargo:rustc-link-arg-bins=-Wl,--export-dynamic-symbol=vkGetInstanceProcAddr");
    for s in [
        "world.vert",
        "world.frag",
        "ui.vert",
        "ui.frag",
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
    // Never search the checkout for an archive from a different solver or profile.
    let movement = format!("{out}/motion");
    std::fs::create_dir_all(&movement).expect("motion output directory");
    let mut make = Command::new("make");
    make.args(["-C", "motion", &format!("OUT={movement}")]);
    // As many jobs at once as cargo itself may run.
    if let Some(jobs) = env::var_os("CARGO_MAKEFLAGS") {
        make.env("MAKEFLAGS", jobs);
    }
    run(&mut make);
    println!("cargo:rustc-link-search=native={movement}");
    println!("cargo:rustc-link-lib=static=motion");
    for lib in ["freetype", "SDL3", "m", "zip", "lzma", "z"] {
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

// SPDX-License-Identifier: GPL-2.0-or-later
// Reuse the exact application assets and native libraries from the offline
// crate. No second native build and no symlinks or generated source copies.
fn main() {
    println!("cargo:rustc-check-cfg=cfg(local_replay_only)");
    for (name, metadata) in [
        ("MOTION_ID", "DEP_WOSNEXT_MOTION_ID"),
        ("COURSE_ID", "DEP_WOSNEXT_COURSE_ID"),
        ("PADS_ID", "DEP_WOSNEXT_PADS_ID"),
        ("NAMES_ID", "DEP_WOSNEXT_NAMES_ID"),
        ("TERRAIN_ID", "DEP_WOSNEXT_TERRAIN_ID"),
        ("WOS_SHADER_DIR", "DEP_WOSNEXT_SHADERS"),
    ] {
        println!(
            "cargo:rustc-env={name}={}",
            std::env::var(metadata).unwrap()
        );
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-bins=-Wl,--export-dynamic-symbol=vkGetInstanceProcAddr");
    }
}

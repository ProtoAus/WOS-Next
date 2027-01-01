// SPDX-License-Identifier: GPL-2.0-or-later
// Reuse the bounded LZMA decoder, not the desktop build or the rendering pipeline.
use std::{env, path::PathBuf, process::Command};
fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=../../io.c");
    let object = out.join("lumps.o");
    assert!(
        Command::new("cc")
            .args([
                "-std=gnu11",
                "-O2",
                "-ffunction-sections",
                "-c",
                "../../io.c",
                "-o"
            ])
            .arg(&object)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("ar")
            .arg("rcs")
            .arg(out.join("liblabio.a"))
            .arg(&object)
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=labio");
    println!("cargo:rustc-link-lib=zip");
    println!("cargo:rustc-link-lib=lzma");
}

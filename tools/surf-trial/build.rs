// SPDX-License-Identifier: GPL-2.0-or-later
#[allow(dead_code)]
#[path = "../../build.rs"]
mod desktop;

use std::{env, path::PathBuf, process::Command};

fn main() {
    let here = env::current_dir().unwrap();
    let root = here.parent().unwrap().parent().unwrap();
    let source = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("trial");
    for name in [
        "build.rs",
        "prepare.py",
        "contacts.patch",
        "mover.patch",
        "practice.patch",
    ] {
        println!("cargo:rerun-if-changed={name}");
    }
    assert!(
        Command::new("python3")
            .args(["-IB", "prepare.py"])
            .arg(&source)
            .status()
            .expect("prepare trial movement")
            .success()
    );
    println!("cargo:rustc-cfg=surf_trial");
    println!(
        "cargo:rustc-check-cfg=cfg(feature, values(\"menu-web\", \"checker\", \"goose\", \"local-checker\"))"
    );
    env::set_current_dir(root).unwrap();
    desktop::build(&source.join("motion"));
}

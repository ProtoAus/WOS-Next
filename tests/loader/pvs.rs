// SPDX-License-Identifier: GPL-2.0-or-later
//! Standalone benchmark of the exact production PVS implementation.
#[path = "../../src/loading.rs"]
#[allow(dead_code)]
mod loading;
use std::{fs, hint::black_box, time::Instant};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let workers = std::env::args()
        .nth(1)
        .ok_or("specify threads")?
        .parse::<usize>()?;
    if !(1..=8).contains(&workers) {
        return Err("expected 1..8 threads".into());
    }
    let src = fs::read("pvs.bin")?;
    for i in 0..15 {
        let start = Instant::now();
        let vis = black_box(loading::Pvs::decode(&src, workers)?);
        println!("{}", start.elapsed().as_nanos());
        if i == 14 {
            fs::write("rust.bin", vis.data)?;
        }
    }
    Ok(())
}

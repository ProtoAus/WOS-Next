// SPDX-License-Identifier: GPL-2.0-or-later
//! Optional native kernels. No file access, heap ownership or game state
//! crosses the ABI. The C shim includes the compiler's generated header.
use crate::scene::{V, Vertex};
use std::sync::Mutex;

#[cfg(not(all(target_endian = "little", target_pointer_width = "64")))]
compile_error!("the optional Goose loader requires a little-endian 64-bit host");
const _: () =
    assert!(std::mem::size_of::<Vertex>() == 44 && std::mem::offset_of!(Vertex, normal) == 40);

// A Goose program has one host thread. Each call starts and finishes one
// complete program on its caller, including joining the worker pool. This
// also permits the next load to move to another thread and leaves no idle
// runtime in the play loop. Never mutate the host environment after startup.
static PROGRAM: Mutex<()> = Mutex::new(());
unsafe extern "C" {
    fn accel_visibility(src: *const u8, len: usize, dst: *mut u8, size: usize, n: usize) -> u8;
    fn accel_bounds(
        points: *const Vertex,
        np: usize,
        indices: *const u32,
        ni: usize,
        ranges: *const [u32; 2],
        boxes: *mut [V; 2],
        count: usize,
    );
}

pub fn enabled(workers: usize) -> bool {
    // Goose derives its pool size from the environment. Don't accidentally
    // bypass --load-threads, e.g. inside a restricted CPU affinity mask.
    let enabled = (1..=8).contains(&workers)
        && std::env::var("GOOSE_THREADS").is_ok_and(|v| v == workers.to_string());
    if crate::loading::config().1 {
        eprintln!("load_goose enabled={enabled} workers={workers}");
    }
    enabled
}
pub fn visibility(src: &[u8], data: &mut [u8], n: usize) -> bool {
    let _lock = PROGRAM.lock().unwrap();
    unsafe { accel_visibility(src.as_ptr(), src.len(), data.as_mut_ptr(), data.len(), n) != 0 }
}
pub fn bounds(points: &[Vertex], indices: &[u32], ranges: &[[u32; 2]]) -> Vec<[V; 2]> {
    let mut boxes = vec![[[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]]; ranges.len()];
    let _lock = PROGRAM.lock().unwrap();
    unsafe {
        accel_bounds(
            points.as_ptr(),
            points.len(),
            indices.as_ptr(),
            indices.len(),
            ranges.as_ptr(),
            boxes.as_mut_ptr(),
            ranges.len(),
        );
    }
    boxes
}

// SPDX-License-Identifier: GPL-2.0-or-later
// Optional ahead-of-time CPU kernels. Inputs and outputs are owned by Rust.
import std;
import binary;

fn decode(src: const u8[:], row: u8[:], n: i64, i: i64) -> bool {
    let offset, ok = binary::read_u32le(src, 4 + 8 * i);
    var p: i64 = offset;
    if !ok || p < 4 + 8*n { return false; }
    var j: i64 = 0;
    while j < row.len {
        if p >= src.len { return false; }
        let x = src[p];
        p++;
        if x == 0 {
            if p >= src.len || src[p] == 0 { return false; }
            j += src[p];
            p++;
        } else {
            row[j] = x;
            j++;
        }
    }
    true
}

// Output is zero-filled on entry. Invalid encodings go back to the Rust
// reader for diagnostics; never abort or index past a bad row.
export fn wos_visibility(src: const u8[:], dst: distinct u8[:], n: i64) -> bool {
    if n < 1 || n > 32768 || src.len < 4 + 8*n || dst.len != n*((n+7)/8) { return false; }
    var failed: i64 = 0;
    par for i in n {
        if !decode(src, dst.chunk(i,n), n, i) { failed += 1; }
    }
    failed == 0
}

// Match the 44-byte GPU vertex without copying positions into a second array.
struct Point {
    x: f32, y: f32, z: f32, u: f32, v: f32, s: f32, t: f32,
    r: f32, g: f32, b: f32, normal: i32
}
struct Span { first: u32, end: u32 }
struct Box3 { x: f32, y: f32, z: f32, a: f32, b: f32, c: f32 }

export fn wos_bounds(points: const Point[:], indices: const u32[:], ranges: const Span[:], boxes: distinct Box3[:]) {
    par for &box, i in boxes {
        let range = ranges[i];
        if range.first >= range.end { continue; }
        let seed = points[indices[range.first]];
        // A simd reduction here materializes and merges six block arrays
        // per group, even for a single triangle. Keep one running box in
        // registers; the outer par loop still distributes independent groups.
        var x = seed.x;
        var y = seed.y;
        var z = seed.z;
        var a = seed.x;
        var b = seed.y;
        var c = seed.z;
        // A NaN seed cannot initialize min/max. Later NaNs compare false,
        // so min(acc, next) and max(acc, next) keep the previous value,
        // matching f32::min/max. Preserve the scalar path for a bad seed.
        if seed.x != seed.x || seed.y != seed.y || seed.z != seed.z { continue; }
        var marker = seed.normal;
        for j in range.first..range.end {
            let p = points[indices[j]];
            x = min(x,p.x);
            y = min(y,p.y);
            z = min(z,p.z);
            a = max(a,p.x);
            b = max(b,p.y);
            c = max(c,p.z);
            marker = max(marker,p.normal);
        }
        // A positive signed high byte marks a sprite. Leave its sentinel
        // intact so the caller expands the box using the actual quad size.
        if marker < 16777216 { box = Box3{x,y,z,a,b,c}; }
    }
}

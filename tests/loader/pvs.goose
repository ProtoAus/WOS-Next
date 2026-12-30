// SPDX-License-Identifier: GPL-2.0-or-later
// Optional offline experiment. No map/Steam dependencies or FFI in the game.
import std;
import os;
import binary;

fn word(data: const u8[:], at: i64) -> i64 {
    let value, ok = binary::read_u32le(data, at);
    if !ok { abort("truncated directory"); }
    value
}

fn expand(src: const u8[:], out: distinct u8[:], n: i64) {
    par for i in n {
        let row = out.chunk(i, n);
        var p = word(src, 4 + 8 * i);
        if p < 4 + n*8 { abort("PVS offset points into directory"); }
        var j: i64 = 0;
        while j < row.len {
            if p >= src.len { abort("truncated row"); }
            let x = src[p];
            p++;
            if x == 0 {
                if p >= src.len || src[p] == 0 { abort("bad run"); }
                j += src[p];
                p++;
            } else {
                row[j] = x;
                j++;
            }
        }
    }
}

fn measure(src: const u8[:], last: bool) {
    let start = clock_ns();
    let n = word(src, 0);
    if n < 1 || n > 32768 || src.len < 4 + n*8 { abort("expected nonempty PVS"); }
    var out: u8[>..] = [];
    out.resize(n*((n+7)/8), 0);
    expand(src, out, n);
    let elapsed = clock_ns() - start;
    print(elapsed);
    if last && !write_file("goose.bin", out) { abort("write failed"); }
}

fn main() {
    var src: u8[>..] = [];
    if !read_file("pvs.bin", src) { abort("input missing"); }
    for i in 15 { measure(src, i == 14); }
}

// SPDX-License-Identifier: GPL-2.0-or-later
// Independent parallel oracle for the landing broad phase. No solver, BSP or
// player-tape input. Rows are queries, columns are faces in original order.
import std;
import os;
import binary;

fn coord(src: const u8[:], at: i64) -> f64 {
    let x, ok = binary::read_f64le(src, at);
    if !ok { abort("truncated coordinates"); }
    x
}

fn scan(src: const u8[:], out: distinct u8[:], n: i64, m: i64) {
    par for q in m {
        let mask = out.chunk(q, m);
        for i in n {
            var inside = true;
            for axis in 3 {
                let x = coord(src, 8 + 56*n + 24*q + 8*axis);
                let at = 8 + i*56 + axis*8;
                if x < coord(src, at) - 4096.0 || x > coord(src, at + 24) + 4096.0 {
                    inside = false;
                }
            }
            if inside && coord(src, 8 + 56*i + 48) >= 4096.0 { mask[i] = 1; }
        }
    }
}

fn main() {
    var src: u8[>..] = [];
    read_stdin(src);
    let count, a = binary::read_u32le(src, 0);
    let queries, b = binary::read_u32le(src, 4);
    let n = count as i64;
    let m = queries as i64;
    if !a || !b || n < 1 || n > 4096 || m < 1 || m > 16384 || src.len != 8 + n*56 + m*24 {
        abort("invalid fixture");
    }
    var out: u8[>..] = [];
    out.resize(n*m, 0);
    scan(src, out, n, m);
    write_stdout(out);
}

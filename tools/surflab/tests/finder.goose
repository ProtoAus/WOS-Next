// SPDX-License-Identifier: GPL-2.0-or-later
// Optional independent oracle for the linear-time Rust finder. Exhaustively
// measure every stretch, shortest first, then earliest. No game or tape I/O.
import std;
import os;
import binary;

fn word(data: const u8[:], at: i64) -> i64 {
    let v, ok = binary::read_u32le(data, at);
    if !ok { abort("missing split"); }
    v
}

fn check(data: const u8[:], out: u8[>..]&) {
    var p: i64 = 0;
    while p < data.len {
        let n = word(data, p);
        p += 4;
        if n < 1 || n > 254 || p + n*8 > data.len { abort("invalid course"); }
        var best: i64 = 0;
        var first: i64 = 0;
        var stop: i64 = 0;
        for k in n {
            var a: i64 = 0;
            var b: i64 = 0;
            for i in n - k {
                let end = i + k + 1;
                let at = p + (end - 1)*8;
                let left = word(data, at) - a;
                let right = word(data, at + 4) - b;
                if left <= 0 || right <= 0 { abort("unordered splits"); }
                if left - right > best {
                    best = left - right;
                    first = i;
                    stop = end;
                }
                a = word(data, p + i*8);
                b = word(data, p + i*8 + 4);
            }
        }
        binary::write_u32le(out, first as u32);
        binary::write_u32le(out, stop as u32);
        binary::write_u32le(out, best as u32);
        p += n*8;
    }
}

fn main() {
    var data: u8[>..] = [];
    var result: u8[>..] = [];
    read_stdin(data);
    check(data, result);
    write_stdout(result);
}

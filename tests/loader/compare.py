#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Optional Linux benchmark: compare production Rust and Goose on the same
validated Source visibility lump. Only transient, private files; no assets
in the checkout. See README.md for the AOT build and measurement contracts.
"""
import argparse
import hashlib
import json
import lzma
import os
from pathlib import Path
from statistics import median
import struct
import subprocess
import tempfile
import time


def checked_pvs(name):
    if not name.isascii() or not name.replace('_', '').replace('-', '').isalnum():
        raise ValueError('expected a local map stem')
    root = Path('../WOS-Client/ftesurf/maps')
    path = root / (name + '.bsp')
    manifest = Path('.local/maps.sha256').read_text().splitlines()
    pin = next((s[:64] for s in manifest if s[64:].strip() == path.name), None)
    if not pin or path.is_symlink() or not path.is_file() or path.stat().st_size > 512 << 20:
        raise ValueError('missing or oversized map')
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != pin or data[:4] != b'VBSP':
        raise ValueError('not a pinned Source map')
    offset, size = struct.unpack_from('<II', data, 8 + 4 * 16)
    if not 4 <= size <= 128 << 20 or offset + size > len(data):
        raise ValueError('empty, oversized or truncated visibility')
    raw = data[offset:offset + size]
    if raw.startswith(b'LZMA'):
        n, packed = struct.unpack_from('<II', raw, 4)
        if n > 128 << 20 or 17 + packed > len(raw):
            raise ValueError('bad PVS compression')
        alone = raw[12:17] + struct.pack('<Q', n) + raw[17:17 + packed]
        raw = lzma.LZMADecompressor(format=lzma.FORMAT_ALONE, memlimit=128 << 20).decompress(alone, n + 1)
        if len(raw) != n:
            raise ValueError('wrong PVS length')
    return raw


def reference(raw):
    """Decode independently without a worker pool, outside the timings."""
    n, = struct.unpack_from('<I', raw)
    if not 1 <= n <= 32768 or len(raw) < 4 + n * 8:
        raise ValueError('no supported PVS')
    stride = (n + 7) // 8
    out = bytearray()
    for i in range(n):
        pos, = struct.unpack_from('<I', raw, 4 + 8 * i)
        if pos < 4 + n * 8:
            raise ValueError('bad row offset')
        stop = len(out) + stride
        while len(out) < stop:
            x = raw[pos]
            pos += 1
            if x:
                out.append(x)
            else:
                if not raw[pos]:
                    raise ValueError('bad zero run')
                out.extend(bytes(min(raw[pos], stop - len(out))))
                pos += 1
    return out


def compare(name, rust, goose):
    data = checked_pvs(name)
    expected = reference(data)
    print(json.dumps(dict(map=name, input=len(data), output=len(expected), parity='Python reference')))
    with tempfile.TemporaryDirectory() as temp:
        cwd = Path(temp)
        (cwd / 'pvs.bin').write_bytes(data)
        for count in (1, 4, 8):
            for lang, binary in [('rust', rust), ('goose', goose)]:
                cmd = [binary, str(count)] if lang == 'rust' else [binary]
                start = time.monotonic_ns()
                result = subprocess.run(cmd, cwd=cwd, env={'GOOSE_THREADS': str(count)},
                                        text=True, stdout=subprocess.PIPE, check=True, timeout=20)
                elapsed = (time.monotonic_ns() - start) / 1e6
                times = [int(x) / 1e6 for x in result.stdout.splitlines()]
                output = cwd / (lang + '.bin')
                if len(times) != 15 or min(times) <= 0 or output.read_bytes() != expected:
                    raise ValueError(f'{lang}/{count} measurement or output mismatch')
                output.unlink()
                print(json.dumps(dict(map=name, implementation=lang, limit=count, first_ms=times[0],
                                      median_ms=median(times[1:]), process_ms=elapsed, samples_ms=times)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('map')
    parser.add_argument('rust', type=Path)
    parser.add_argument('goose', type=Path)
    a = parser.parse_args()
    if not os.environ.get('WOS_LOCK_GAME_FD'):
        parser.error('use ./queue.sh nice -n 19 unshare -cn python3 -B tests/loader/compare.py ...')
    compare(a.map, a.rust.resolve(strict=True), a.goose.resolve(strict=True))

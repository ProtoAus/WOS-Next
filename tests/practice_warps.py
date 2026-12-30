# SPDX-License-Identifier: GPL-2.0-or-later
"""Moving hull checks against separately decoded Garden and Null BSP data.

Run from WOS-Next: ./queue.sh nice -n 19 unshare -cn python3 -B tests/practice_warps.py
Bounds are candidate generators only: some volumes are concave/overlapping.
Do not count a candidate as proof that its requested volume fired.
"""
from itertools import product
import lzma
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile


def lump(path, index):
    with path.open('rb') as f:
        f.seek(8 + index * 16)
        offset, length = struct.unpack('<II', f.read(8))
        assert 0 < length < 8 << 20
        f.seek(offset)
        raw = f.read(length)
    if not raw.startswith(b'LZMA'):
        return raw
    n, packed = struct.unpack_from('<II', raw, 4)
    assert 0 < n < 8 << 20 and packed + 17 == length
    stream = raw[12:17] + struct.pack('<Q', n) + raw[17:]
    data = lzma.LZMADecompressor(format=lzma.FORMAT_ALONE, memlimit=128 << 20).decompress(stream, n + 1)
    assert len(data) == n
    return data


def brush_centres(lumps, model):
    # Multi-brush teleports can have most of their model bounds empty. Walk
    # the reviewed BSP20 node tree and sample each brush, including thin ones.
    todo = [struct.unpack_from('<i', lumps[14], model * 48 + 36)[0]]
    visited, brushes = set(), set()
    while todo:
        node = todo.pop()
        if node in visited:
            continue
        visited.add(node)
        if node >= 0:
            todo.extend(struct.unpack_from('<ii', lumps[5], node * 32 + 4))
        else:
            start, size = struct.unpack_from('<HH', lumps[10], (-node - 1) * 32 + 24)
            brushes.update(struct.unpack_from(f'<{size}H', lumps[17], start * 2))
    for brush in sorted(brushes):
        first, count = struct.unpack_from('<ii', lumps[18], brush * 12)
        assert count >= 6
        distances = []
        for i in range(first, first + 6):
            plane, = struct.unpack_from('<H', lumps[19], i * 8)
            distances.append(struct.unpack_from('<f', lumps[1], plane * 20 + 12)[0])
        yield [(hi - lo) * .5 for lo, hi in zip(distances[::2], distances[1::2])]


def test(level, expected):
    path = Path('../WOS-Client/ftesurf/maps') / (level + '.bsp')
    lumps = {i: lump(path, i) for i in (1, 5, 10, 14, 17, 18, 19)}
    teleports = {}
    origins = {}
    exits = {}
    for block in lump(path, 0).decode('latin1').split('}\n'):
        pairs = re.findall(r'"([^"]*)"\s*"([^"]*)"', block)
        fields = dict(pairs)
        cls = fields.get('classname')
        if cls == 'trigger_teleport':
            model = int(fields['model'][1:])
            target = fields['target']
            velocity = fields.get('VelocityMode', fields.get('velocitymode', '0'))
            for k, v in pairs:
                if k == 'OnStartTouch' and 'SetAbsVelocity(' in v:
                    velocity = 'keep-z' if 'GetAbsVelocity' in v else 'stop'
            teleports[model] = (target, velocity)
            origins[model] = tuple(map(float, fields.get('origin', '0 0 0').split()))
        if cls == 'info_teleport_destination':
            x, y, z = map(float, fields['origin'].split())
            exits[fields['targetname']] = (x, y, z + 1, 0, float(fields.get('angles', '0 0 0').split()[1]))
    assert len(teleports) == expected
    rows = []
    for model in teleports:
        bounds = struct.unpack_from('<6f', lumps[14], 48 * model)
        points = list(brush_centres(lumps, model))
        for f in product((.08, .5, .92), repeat=3):
            points.append([a + (b - a) * t for a, b, t in zip(bounds, bounds[3:], f)])
        for point in points:
            # Brush mins/maxs are local to the entity. Centre the player's
            # vertical hull, not the feet, in even a very thin trigger.
            xyz = [o + x for o, x in zip(origins[model], point)]
            xyz[2] -= 31
            rows.append(' '.join(map(str, [*xyz, 30, 40, -100])))
    with tempfile.TemporaryDirectory() as folder:
        probes = Path(folder) / 'probes'
        probes.write_text('\n'.join(rows) + '\n')
        p = subprocess.run(['target/release/wosnext', '--factory', '--map', level, '--drops', probes,
                            '--contacts', '--winner'], check=True, text=True, capture_output=True, timeout=45)
    answers = p.stdout.splitlines()
    assert len(answers) == len(rows)
    hit, winners, clear = set(), set(), set()
    for i, row in enumerate(answers):
        r = row.split()
        assert int(r[0]) == i and len(r) == 13
        winner = int(r[-1])
        if winner == -1:
            assert r[9] == '0' and r[11] == '-'
            continue
        ids = list(map(int, r[11].split(',')))
        assert ids[0] == winner and r[9:11] == ['1', '0']
        hit.update(ids)
        winners.add(winner)
        target, mode = teleports[winner]
        assert all(math.isclose(float(x), y, abs_tol=.002) for x, y in zip(r[1:6], exits[target])), (level, row, target)
        u, v, w = map(float, r[6:9])
        if mode in ('1', 'stop'):
            assert (u, v, w) == (0., 0., 0.), row
        if mode in ('2', 'keep-z'):
            assert (u, v) == (0., 0.), row
        if mode == '2':
            assert w <= 0., row
        if mode in ('2', 'keep-z') and w == -112.:
            clear.add(mode)
        if mode == '0' and math.isclose(math.hypot(u, v), 50., abs_tol=.001):
            clear.add(mode)
    assert hit == winners == teleports.keys(), (level, 'missing winners', teleports.keys() - winners)
    assert {v for _, v in teleports.values()} - {'1', 'stop'} <= clear, (level, clear)
    print(f'{level}: {len(hit)}/{expected} volumes contacted, {len(winners)} winners; checked exits and velocity policies')


if __name__ == '__main__':
    if not __debug__ or not os.getenv('WOS_LOCK_GAME_FD'):
        raise SystemExit('use ./queue.sh nice -n 19 unshare -cn python3 -B tests/practice_warps.py')
    test('surf_null', 117)
    test('surf_garden', 137)

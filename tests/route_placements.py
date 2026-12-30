# SPDX-License-Identifier: GPL-2.0-or-later
"""Independent offline placement oracle; run under ./queue.sh unshare -cn.

Derive expected spawn transforms directly from installed zones and the matching
BSP entity lump, not from engine output. No generated coordinates are stored.
"""
import json
import lzma
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys

MAPS = Path('../WOS-Client/ftesurf/maps')
EXE = Path(sys.argv[1] if len(sys.argv) > 1 else 'target/release/wosnext').resolve()


def require(ok, detail):
    if not ok:
        raise AssertionError(detail)


def destinations(level):
    with (MAPS / (level + '.bsp')).open('rb') as bsp:
        magic, version, start, length = struct.unpack('<4sIII', bsp.read(16))
        require(magic == b'VBSP' and version in (19, 20, 21) and 0 < length <= 16 << 20, level)
        bsp.seek(start)
        lump = bsp.read(length)
        require(len(lump) == length, 'truncated entity lump')
    if lump.startswith(b'LZMA'):
        length = int.from_bytes(lump[4:8], 'little')
        require(length <= 16 << 20, 'oversized entity lump')
        alone = lump[12:17] + struct.pack('<Q', length) + lump[17:]
        lump = lzma.decompress(alone, format=lzma.FORMAT_ALONE, memlimit=64 << 20)
        require(len(lump) == length, 'wrong entity length')
    points = {}
    for entity in re.findall(r'\{([^{}]+)\}', lump.decode('latin1')):
        fields = dict(re.findall(r'"([^"\n]+)"\s*"([^"\n]*)"', entity))
        if fields.get('classname') == 'info_teleport_destination' and 'targetname' in fields:
            x, y, z = map(float, fields['origin'].split())
            pitch, yaw, _ = map(float, fields.get('angles', '0 0 0').split())
            points.setdefault(fields['targetname'].lower(), []).append((x, y, z + 1, pitch, yaw))
    return points


def check(level, stages, bonuses):
    tracks = json.loads((MAPS / 'zones/local' / (level + '.json')).read_bytes())['tracks']
    segments = tracks['main']['zones']['segments']
    extras = tracks.get('bonuses', [])
    require((len(segments), len(extras)) == (stages, bonuses), (level, 'zone counts'))
    points = destinations(level)
    requests = [('main', 'Main', segments[0])]
    for i, seg in enumerate(segments, 1):
        requests.append((f'stage {i}', 'Main' if stages == 1 else f'Stage {i}', seg))
    for i, track in enumerate(extras, 1):
        requests.append((f'bonus {i}', f'Bonus {i}', track['zones']['segments'][0]))
    script = ';'.join(f'{cmd};course;getpos;restart;course;getpos' for cmd, _, _ in requests)
    script += f';stage {stages+1};bonus {bonuses+1};stage 0;course;getpos;quit'
    proc = subprocess.run([EXE, '--factory', '--practice', '--map', level, '--exec', script],
                          env={**os.environ, 'SDL_VIDEODRIVER': 'dummy'},
                          capture_output=True, text=True, timeout=60)
    require(proc.returncode == 0, (level, proc.returncode, proc.stderr[-300:]))
    require(proc.stderr.count('No such stage or bonus') == 3, (level, 'invalid indices'))
    samples = []
    last = None
    for line in proc.stderr.splitlines():
        if line.startswith('Practice '):
            last = line
        elif line.startswith('setpos '):
            require(last, (level, 'missing course label'))
            pos, ang = line.split('; setang ')
            samples.append((last, tuple(map(float, pos.split()[1:] + ang.split()[:2]))))
            last = None
    require(len(samples) == 2 * len(requests) + 1, (level, 'sample count', len(samples)))
    require(samples[-1] == samples[-2], 'invalid placement mutated active route')
    for i, (cmd, label, seg) in enumerate(requests):
        dest = seg['checkpoints'][0]['regions'][0]['teleDestTargetname'].lower()
        require(len(points.get(dest, [])) == 1, (level, cmd, 'missing or ambiguous entity'))
        for state, pose in samples[2*i:2*i+2]:
            require(state.startswith('Practice ' + label + ' ') and ' armed' in state,
                    (level, cmd, state))
            require(all(math.isclose(a, b, abs_tol=.002) for a, b in zip(pose, points[dest][0], strict=True)),
                    (level, cmd, 'coordinates or angles'))
    print(f'PASS {level}: main, {stages} stages, {bonuses} bonuses, restarts, invalid indices')


if __name__ == '__main__':
    if not os.environ.get('WOS_LOCK_GAME_FD'):
        raise SystemExit('use ./queue.sh unshare -cn python3 -B tests/route_placements.py')
    check('surf_null', 1, 0)
    check('surf_garden', 10, 3)
    check('surf_anubis', 3, 9)

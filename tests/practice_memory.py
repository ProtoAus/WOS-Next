# SPDX-License-Identifier: GPL-2.0-or-later
"""Offline CLI check; run from the repo root with a warm Anubis cache."""
import os
from pathlib import Path
import subprocess
import sys

exe = Path(sys.argv[1] if len(sys.argv) > 1 else 'target/release/wosnext').resolve()


def run(script, *args):
    job = subprocess.run([exe, '--factory', '--exec', script + '; quit', *args],
                         env={**os.environ, 'SDL_VIDEODRIVER': 'dummy'}, timeout=30,
                         capture_output=True, text=True, check=True)
    return job.stderr.splitlines()


def require(ok, what):
    if not ok:
        raise AssertionError(what)


positions = [(i, 100 + i, -200 - i) for i in range(1, 9)]
save = [f'setpos {x} {y} {z};savepos' for x, y, z in positions]
load = [f'loadpos {x};getpos' for x, _, _ in reversed(positions)]
log = run(';'.join(['loadpos', 'rewind 3', *save, 'restart', *load,
                    'setpos 9 8 7', 'savepos 1', 'restart', 'loadpos 1', 'getpos',
                    'sl_del 1', 'sl_first', 'getpos', 'sl_delall', 'sl_delall', 'loadpos']))
require(log.count('error: no saves on this map yet') == 2 and
        'error: no practice history yet' in log,
        'empty memory must not make up a position')
actual = [tuple(map(float, line.split(';')[0].split()[1:]))
          for line in log if line.startswith('setpos ')]
require(actual == [*reversed(positions), (9, 8, 7), positions[1]], 'list order, replace or remove')

invalid = [f'{action} {arg}' for action in ('savepos', 'loadpos')
           for arg in ('0', '-1', '9', '1.5', 'text', '2 3', '999999999999999999999')]
invalid += [f'rewind {arg}' for arg in ('0', '-1', 'NaN', 'inf', '10.01', '1 2', 'text')]
log = run(';'.join(['getpos', *invalid, 'getpos']))
require(sum(s.startswith('error:') for s in log) == len(invalid), 'invalid argument accepted')
poses = [line for line in log if line.startswith('setpos ')]
require(len(poses) == 2 and poses[0] == poses[1], 'invalid command changed position')
log = run('sv_cheats 0;rewind 1', '--commands')
require(any('requires sv_cheats 1' in line for line in log), 'rewind')
log = run('sv_cheats 0;savepos;loadpos', '--commands')
require(not any('error' in line or 'requires' in line for line in log), 'saves need no cheats')
print('PASS practice saves: order, replace, remove, delete all, empty, invalid args, sv_cheats 0')

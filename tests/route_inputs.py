# SPDX-License-Identifier: GPL-2.0-or-later
"""Offline movement diagnostics, not verifier passes. One map per game lock.
Compare only AFTER the input-only trace has finished. No name or player data in logs.
"""
import csv
import hashlib
import math
import os
from pathlib import Path
import re
import subprocess
import sys


def candidates(level):
    seen = set()
    for source in ['runs', 'online']:
        folder = Path('../WOS-Client/ftesurf/data') / source / level
        for path in sorted(folder.rglob('*.rec')):
            data = path.read_bytes()
            if (b'pmsrcver=18 ' not in data or b'\nseed ' not in data
                    or b'\ninend ' not in data or b'\npause ' in data):
                continue
            digest = hashlib.sha256(data).hexdigest()
            if digest in seen:
                continue
            seen.add(digest)
            leg = int(re.search(rb'(?m)^leg (\d+)', data)[1])
            yield path, data, leg, digest[:12]


def main(level):
    if level not in ('surf_tensor2', 'surf_demise') or not os.environ.get('WOS_LOCK_GAME_FD'):
        raise SystemExit('use ./queue.sh python3 -B tests/route_inputs.py surf_tensor2|surf_demise')
    for path, data, leg, label in candidates(level):
        proc = subprocess.run(['target/release/wosnext', level, '--factory', '--trace', path],
                              capture_output=True, timeout=20, text=True)
        if proc.returncode:
            print(label, 'failed', proc.stderr.splitlines()[-1][:90], flush=True)
            continue
        with open('logs/ticks.csv') as f:
            rows = list(csv.DictReader(f))
        xyz = lambda row: [float(row[k]) for k in ('x', 'y', 'z')]
        last = [line for line in data.splitlines() if re.match(rb'^\d+\.\d+ ', line)][-1].split()
        end = list(map(float, last[1:4]))
        # Some leg views end just before the forced handoff to the next stage.
        delta = math.dist(end, xyz(rows[-1]))
        prev = math.dist(end, xyz(rows[-2])) if len(rows)>1 else delta
        print(label, 'leg', leg, 'clockend', int(b'\nclockend ' in data), 'ticks', len(rows),
              'last-view distance (penultimate/final)', round(prev,2), round(delta, 2),
              'warps', rows[-1]['teleports'],
              proc.stdout.splitlines()[0], flush=True)


if __name__ == '__main__':
    main(sys.argv[1])

#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""One short uncapped sample per lock. Run from WOS-Next via ./queue.sh."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def load():
    # Approximate competing CPU load. No command lines, tracing or input events.
    ticks = {}
    for entry in Path('/proc').glob('[0-9]*/stat'):
        try:
            pid, _, rest = entry.read_text().partition('(')
            name, _, rest = rest.rpartition(')')
            if name in ('wosnext', 'next-baseline'):
                continue
            fields = rest.split()
            ticks[pid] = int(fields[11]) + int(fields[12])
        except (OSError, UnicodeError, ValueError, IndexError):
            continue
    return time.monotonic(), ticks


def measured_ms(data, warmup):
    start = 0
    elapsed = 0.
    while elapsed < warmup and start < len(data):
        elapsed += data[start]
        start += 1
    if len(data) - start < 100:
        raise RuntimeError('not enough measured frames')
    return data[start:]


def stats(intervals):
    ordered = sorted(intervals)
    n = len(ordered)

    def pct(q):
        return round(ordered[math.ceil(q*n) - 1], 3)

    return dict(intervals=n, seconds=round(sum(ordered)/1000, 3),
                fps=round(1000/statistics.mean(ordered)), p50=pct(.5), p99=pct(.99),
                p999=pct(.999), worst=pct(1), over8=sum(t > 8 for t in intervals))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('map')
    parser.add_argument('--frames', type=int, default=1800)
    parser.add_argument('--replay', action='store_true')
    parser.add_argument('--turn', action='store_true')
    parser.add_argument('--preview',action='store_true',help='use the same free-flight start as the original renderer')
    args = parser.parse_args()
    if not os.environ.get('WOS_LOCK_GAME_FD'):
        parser.error('use ./queue.sh python3 -B tests/frames.py <map>')
    if args.replay and (args.map != 'surf_anubis' or args.turn):
        parser.error('the fixed replay is for surf_anubis only')
    exe = Path('.local/next-baseline' if os.environ.get('WOSNEXT_BASELINE') == '1' else 'target/release/wosnext')
    if args.map not in subprocess.check_output([exe, '--maps'], text=True).splitlines():
        parser.error('not in local inventory')
    directory = Path(tempfile.mkdtemp(dir='logs', prefix='frames.'))
    print(directory, flush=True)
    exec_line = 'cl_showfps 2; mat_vsync 0; fps_max 0'
    if args.turn:
        exec_line += '; +right'
    cmd = ['./lab.sh', '--factory', '--map', args.map, '--exec', exec_line]
    if args.preview:
        cmd.append('--preview')
    if args.replay:
        cmd += ['--replay', '.local/qa/pack/r02.rec']
    else:
        cmd += ['--frames', str(args.frames)]
    # Wait for three quiet seconds after acquiring the lock. Yield if a
    # competing build is still busy; never hold the game lock indefinitely.
    quiet = 0
    before, previous = load()
    for _ in range(8):
        time.sleep(1)
        now, ticks = load()
        work = sum(ticks[p] - previous[p] for p in ticks.keys() & previous.keys())
        quiet = quiet + 1 if work/os.sysconf('SC_CLK_TCK')/(now-before) < .8 else 0
        before, previous = now, ticks
        if quiet >= 3:
            break
    if quiet < 3:
        raise SystemExit('busy: yield this timing hold')
    start = time.monotonic()
    before, previous = load()
    competing = []
    with (directory/'run.log').open('w') as out, subprocess.Popen(cmd, stdout=out, stderr=out) as job:
        while True:
            try:
                result = job.wait(timeout=.5)
                if result:
                    raise SystemExit(result)
                break
            except subprocess.TimeoutExpired:
                now, ticks = load()
                total = sum(ticks[p] - previous[p] for p in ticks.keys() & previous.keys())
                competing.append(total / os.sysconf('SC_CLK_TCK') / (now - before))
                before, previous = now, ticks
    elapsed = time.monotonic() - start
    report = (directory/'run.log').read_text()
    if '1920x1200, 4x MSAA' not in report or (args.replay and '972 playback ticks' not in report):
        raise RuntimeError('unexpected render or replay settings')
    intervals = Path('logs/frame-ms.txt').read_bytes()
    (directory/'frame-ms.txt').write_bytes(intervals)
    data = list(map(float, intervals.splitlines()))
    if not args.replay and len(data) != args.frames - 1:
        raise RuntimeError('missing frame intervals')
    report = dict(map=args.map, cmd=cmd, run=str(directory), elapsed=round(elapsed, 3),
                  build=hashlib.sha256(exe.read_bytes()).hexdigest(),
                  background_avg=round(statistics.mean(competing or [0]), 2),
                  background_peak=round(max(competing or [0]), 2),
                  full=stats(data), after_500ms=stats(measured_ms(data, 500.)))
    (directory/'summary.json').write_text(json.dumps(report, indent=2)+'\n')
    print(json.dumps(report), flush=True)


if __name__ == '__main__':
    main()

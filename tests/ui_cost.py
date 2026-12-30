#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""One uncapped fixed-camera UI measurement per lock. No assertions on FPS.
Example: ./queue.sh nice -n 19 python3 -B tests/ui_cost.py all
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess

PRESETS = {
    'none': 'cl_drawhud 0',
    'hud': 'cl_drawhud 1',
    'boarding': 'cl_drawhud 1; hud_boarding 1',
    'ticks': 'net_graph 3',
    'all': 'net_graph 3; r_budget 3; r_pipeline 2; r_frametime 1',
    'console': 'toggleconsole',
    'picker': 'mapmenu',
    'bindings': 'keybinds',
    'blur': 'scr_conblur 1; toggleconsole',
}


def measure(preset, frames):
    settings = 'mat_vsync 0; fps_max 0; scr_conblur 0; ' + PRESETS[preset]
    command = ['./lab.sh', '--factory', '--map', 'surf_anubis', '--profile-ui',
               '--frames', str(frames), '--exec', settings]
    if preset == 'boarding':
        command.extend(['--replay', '.local/qa/pack/r02.rec'])
    result = subprocess.run(command, stdin=subprocess.DEVNULL, text=True, capture_output=True)
    if result.returncode:
        raise RuntimeError((result.stdout + result.stderr)[-1600:])
    folder = Path(next(s.removeprefix('lab: ') for s in result.stdout.splitlines() if s.startswith('lab: ')))
    log = (folder/'program').read_text()
    report = json.loads(next(s.removeprefix('telemetry ') for s in log.splitlines() if s.startswith('telemetry ')))
    assert report['frames'] == frames and report['ui_draws'] == int(preset != 'none'), report
    intervals = Path('logs/frame-ms.txt').read_text()
    (folder/'ms.txt').write_text(intervals)
    values = [float(s) for s in intervals.splitlines()]
    assert len(values) == frames - 1 and abs(sum(values) - report['elapsed_ms']) < 0.1
    # Exclude the first half second from the interval statistics. UI counters
    # in the process report are means across ALL successful frames.
    ms = 0.
    warm = []
    for duration in values:
        if ms >= 500:
            warm.append(duration)
        ms += duration
    assert len(warm) >= 500
    warm.sort()
    data = dict(preset=preset, command=command, folder=str(folder), telemetry=report,
                build=hashlib.sha256(Path('target/release/wosnext').read_bytes()).hexdigest(),
                first_ms=values[:2], cold_and_warm_peak=max(values),
                warm_frames=len(warm), fps=round(1000/statistics.mean(warm), 1),
                median=statistics.median(warm), p99=warm[int(.99*(len(warm)-1))], worst=max(warm))
    print(json.dumps(data))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('preset', choices=PRESETS)
    parser.add_argument('--frames', type=int, default=3600)
    args = parser.parse_args()
    if not os.environ.get('WOS_LOCK_GAME_FD'):
        parser.error('use ./queue.sh nice -n 19 python3 -B tests/ui_cost.py <preset>')
    measure(args.preset, args.frames)

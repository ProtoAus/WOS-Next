# SPDX-License-Identifier: GPL-2.0-or-later
"""Check diagnostic cvars without assets. Use ./queue.sh python3 -B tests/telemetry.py --live for the lab smoke test."""
import argparse
import json
import math
import os
from pathlib import Path
import re
import subprocess


LIMITS = {'r_budget': 3, 'r_pipeline': 2, 'r_pipelinehud': 2, 'r_frametime': 1, 'net_graph': 3}
FRAMES = 130


def console(script=None):
    args = ['target/release/wosnext', '--factory', '--commands']
    if script is not None:
        args += ['--exec', script]
    proc = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=10)
    assert proc.returncode == 0, (script, proc.stderr)
    assert 'Unknown command:' not in proc.stderr, (script, proc.stderr)
    return proc


def offline():
    missing = LIMITS.keys() - set(console().stdout.splitlines())
    assert not missing, f'not listed by --commands: {missing}'
    for name, maximum in LIMITS.items():
        # Query before any assignment, then exercise every mode and reset to off.
        modes = [*range(1, maximum + 1), 0]
        script = '; '.join([name] + [f'{name} {mode}; {name}' for mode in modes])
        log = console(script).stderr
        canonical = 'r_pipeline' if name == 'r_pipelinehud' else name
        values = re.findall(rf'^"{canonical}" = "([^"]*)" \( def\. "0" \)$', log, re.M)
        assert values == ['0', *map(str, modes)] and 'error:' not in log, (name, log)
        # A console error ends the current command list, so isolate each rejection.
        for bad in (-1, 0.5, maximum + 1):
            command = f'{name} {bad}'
            log = console(command).stderr
            assert re.search(r'^error: .+', log, re.M), (command, log)

    log = console('r_pipelinehud 2; r_pipeline; r_pipeline 1; r_pipelinehud').stderr
    assert re.findall(r'^"r_pipeline" = "(\d+)"', log, re.M) == ['2', '1'], log
    print('PASS diagnostic defaults, integer modes, rejection and pipeline alias')


def live():
    script = 'fps_max 120; r_budget 3; r_pipeline 2; r_frametime 1; net_graph 3'
    args = ['./lab.sh', '--factory', '--map', 'surf_anubis', '--frames', str(FRAMES),
            '--exec', script, '--validate']
    proc = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True, text=True)
    log = proc.stdout + '\n' + proc.stderr
    assert proc.returncode == 0, log[-2000:]
    assert not re.search(r'^error:|Unknown command:|Validation (Error|Warning)|VUID-', log, re.M), log[-2000:]
    reports = [line.removeprefix('telemetry ') for line in proc.stdout.splitlines()
               if line.startswith('telemetry ')]
    assert len(reports) == 1, proc.stdout[-2000:]
    data = json.loads(reports[0])
    for key in ('frames', 'ticks_in', 'ticks_out'):
        assert type(data[key]) is int, data
    for key in ('elapsed_ms', 'ui_ms', 'ui_quads', 'ui_draws'):
        value = data[key]
        assert type(value) in (int, float) and math.isfinite(value), data
    assert data['frames'] == FRAMES and 500 <= data['elapsed_ms'] <= 4000, data
    assert 0 < data['ui_ms'] <= data['elapsed_ms'] / FRAMES, data
    # The whole overlay is batched in one draw per successful submission.
    assert data['ui_draws'] == 1 and data['ui_quads'] > 0, data

    # --frames records intervals between successful submissions, not a duration
    # for the first frame. Compare local commands/simulation to this independent
    # clock, not to a packet rate, the frame count or the requested FPS.
    intervals = list(map(float, Path('logs/frame-ms.txt').read_text().splitlines()))
    assert len(intervals) == FRAMES - 1 and all(math.isfinite(ms) and ms > 0 for ms in intervals)
    assert abs(sum(intervals) - data['elapsed_ms']) <= 250, data
    expected = sum(min(ms, 250) for ms in intervals) / 15
    assert data['ticks_out'] == data['ticks_in'], data
    assert abs(data['ticks_in'] - expected) <= 2, (expected, data)  # first/last tick
    print('PASS live telemetry', reports[0])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument('--live', action='store_true', help='also run the isolated Anubis lab')
    args = parser.parse_args()
    if not __debug__:
        parser.error('run without -O so checks are enabled')
    if args.live and not os.environ.get('WOS_LOCK_GAME_FD'):
        parser.error('use ./queue.sh python3 -B tests/telemetry.py --live')
    offline()
    if args.live:
        live()

#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Interleave serial/parallel launches. Always check outputs against one another.
With --baseline compare whole --inventory commands, otherwise report CPU-stage
measurements (including file lookup, excluding hash diagnostic and rendering).
"""
import argparse
import json
import os
from pathlib import Path
from statistics import median
import subprocess
import time


def sample(exe, mode, args):
    cmd = [exe, '--factory', '--map', args.map]
    cmd += ['--inventory'] if args.baseline else ['--load-check', '--load-profile']
    if mode != 'old':
        cmd += ['--load-threads', args.threads[0] if mode == 'goose' else mode]
    start = time.monotonic_ns()
    env = dict(os.environ)
    if args.goose and mode == 'goose':
        env['GOOSE_THREADS'] = args.threads[0]
    else:
        env.pop('GOOSE_THREADS', None)
    res = subprocess.run(cmd, text=True, capture_output=True, timeout=30, env=env)
    report = {'process_ms': round((time.monotonic_ns() - start) / 1e6, 3)}
    if res.returncode:
        raise RuntimeError(f'{cmd}: {res.stderr[-800:]}')
    if not args.baseline:
        if mode == 'goose' and res.stderr.count('load_goose enabled=true') != 2:
            raise RuntimeError('Goose kernels inactive: check your binary, thread count and affinity')
        for line in res.stderr.splitlines():
            if line.startswith('load_cpu '):
                report.update(json.loads(line.removeprefix('load_cpu ')))
            elif line.startswith(('load_bsp_ms ', 'load_files_ms ', 'load_to_scene_ms ', 'load_bounds_ms ')):
                key, value, *_ = line.split()
                report[key] = float(value)
        if not {'load_files_ms', 'scene_ms', 'load_to_scene_ms', 'light_ms', 'pvs_ms'} <= report.keys():
            raise RuntimeError('missing CPU timings')
    return json.loads(res.stdout), report


def measure(args):
    modes = ['old', '0'] if args.baseline else [*args.threads]
    if args.goose:
        modes.append('goose')
    samples = {mode: [] for mode in modes}
    reference = None
    for i in range(args.rounds + 1):  # discard one warm-up per mode
        for mode in (reversed(modes) if i % 2 else modes):
            exe = args.baseline if mode == 'old' else args.goose if mode == 'goose' else args.exe
            output, report = sample(exe, mode, args)
            if reference is None:
                reference = output
            elif output != reference:
                raise RuntimeError(f'load output mismatch: {args.map}, {mode}')
            if i:
                samples[mode].append(report)
    for mode, rows in samples.items():
        stats = {key: round(median(s[key] for s in rows), 3) for key in rows[0]}
        print(json.dumps(dict(map=args.map, mode=mode, median=stats, runs=rows)))


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('map')
    p.add_argument('--exe', type=Path, default=Path('target/release/wosnext'))
    ab = p.add_mutually_exclusive_group()
    ab.add_argument('--baseline', type=Path)
    ab.add_argument('--goose', type=Path, help='compare native Goose build with Rust at one --threads setting')
    p.add_argument('--rounds', type=int, choices=range(1, 11), default=3)
    p.add_argument('--threads', nargs='+', choices=list('012345678'), default=['1', '2', '4', '8'])
    args = p.parse_args()
    if args.goose and (len(args.threads) != 1 or args.threads[0] == '0'):
        p.error('--goose needs one explicit --threads number, 1 through 8')
    if not os.environ.get('WOS_LOCK_GAME_FD'):
        p.error('use ./queue.sh nice -n 19 unshare -cn python3 -B tests/loader/measure.py ...')
    measure(args)

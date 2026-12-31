# SPDX-License-Identifier: GPL-2.0-or-later
"""Every r_lowlatency with and without vsync, switched with real keys while
playing, with a new window size in between, after a run with a frame cap. The cap
must be exact, and no mode may lose refreshes.
Run on a quiet computer: WOS_PACE_CHECK=1 bash tests/switch.sh. With WOS_VALIDATE=1
only the switching and the cap count.
"""
from pathlib import Path
import json
import os
import statistics
import subprocess
import time

FRAMES = Path('logs/frame-ms.txt')
J, K, L, U, I, O, P = 36, 37, 38, 22, 23, 24, 25
SETTINGS = ('fps_max 300; mat_vsync 0; bind j quit; bind k mat_vsync 1; bind l fps_max 0'
            '; bind u r_lowlatency 0; bind i r_lowlatency 1; bind o r_lowlatency 2; bind p fps_max 90')
HOLD = 1.6


def resize(w, h):
    subprocess.run(['wlr-randr', '--output', 'HEADLESS-1', '--custom-mode', f'{w}x{h}@120'], check=True)
    time.sleep(.5)


def check(game, log, keys):
    FRAMES.unlink(missing_ok=True)
    marks = []

    def hold(name):
        time.sleep(.4)
        marks.append((name, time.monotonic(), time.monotonic() + HOLD))
        time.sleep(HOLD)
        assert game.poll() is None, log.read_text(errors='replace')[-600:]

    resize(1920, 1200)
    hold('cap 300')
    keys(L)
    for vsync in (0, 1):
        if vsync:
            keys(K)
        for mode, key in enumerate((U, I, O)):
            keys(key)
            resize(1280, 720)
            resize(1920, 1200)
            hold(f'vsync {vsync}, low latency {mode}')
    # A cap below the refresh rate, and back: nothing may have piled up.
    keys(I, P)
    hold('vsync 1, cap 90')
    keys(L)
    hold('vsync 1 again')
    end = time.monotonic()
    keys(J)
    if game.wait(timeout=6):
        raise RuntimeError('abnormal exit')
    text = log.read_text(errors='replace')
    assert 'Unknown command' not in text and 'wait failed' not in text, text[-600:]
    frames = [float(x) for x in FRAMES.read_text().splitlines()]
    at = end - sum(frames) / 1000
    parts = {name: [] for name, _, _ in marks}
    for ms in frames:
        for name, a, b in marks:
            if a <= at < b:
                parts[name].append(ms)
        at += ms / 1000
    report = {}
    for name, part in parts.items():
        part.sort()
        assert len(part) > 100, (name, len(part))
        report[name] = dict(frames=len(part), mean=round(statistics.mean(part), 3),
                            p99=round(part[int(.99 * (len(part) - 1))], 3), worst=round(part[-1], 3))
    print(json.dumps(report, indent=1))
    means = {name: r['mean'] for name, r in report.items()}
    assert abs(means['cap 300'] - 1000 / 300) < .01, means
    assert abs(means['vsync 1, cap 90'] - 1000 / 90) < .15, means
    # One frame at a time costs more through Xwayland: about 1.4 times the plain time.
    single = 1.55 if os.environ.get('WOS_VIDEO_DRIVER') == 'x11' else 1.35
    # The Vulkan checker makes the game itself several times slower.
    for vsync in (0, 1) if os.environ.get('WOS_VALIDATE') != '1' else ():
        plain = means[f'vsync {vsync}, low latency 0']
        assert means[f'vsync {vsync}, low latency 1'] < plain * 1.05, means
        assert means[f'vsync {vsync}, low latency 2'] < plain * (1.05 if vsync else single), means
    if os.environ.get('WOS_VALIDATE') != '1':
        assert means['vsync 1 again'] < means['vsync 1, low latency 0'] * 1.05, means
    # What the game knows about this screen, and how late it dares to start.
    screen = json.loads(next(line for line in text.splitlines() if line.startswith('vsync ')).split(' ', 1)[1])
    print(screen)
    assert abs(screen['every_ms'] - 1000 / 120) < .01, screen
    if os.environ.get('WOS_VALIDATE') != '1':
        assert screen['start_after_ms'] > 2 and screen['missed'] < screen['refreshes'] / 20, screen
    print('PASS every pacing mode, switched while playing')

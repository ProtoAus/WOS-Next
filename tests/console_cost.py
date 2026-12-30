# SPDX-License-Identifier: GPL-2.0-or-later
"""What the console costs, with real keys: closed, the first time it opens, open,
10,000 lines at once, and open with a full log and blur. Every frame counts.
Run on a quiet computer: WOS_CONSOLE_CHECK=1 bash tests/switch.sh
"""
from pathlib import Path
import json
import statistics
import time

LINES = 10_000
FLOOD = Path('cfg/flood.cfg')
FRAMES = Path('logs/frame-ms.txt')
SETTINGS = 'fps_max 0; mat_vsync 0; con_textsize 16; bind k scr_conblur 1; bind j quit'
GRAVE, ENTER, SPACE, J, K = 41, 28, 57, 36, 37
EXEC_FLOOD = [18, 45, 18, 46, SPACE, 33, 38, 24, 24, 32]
HOLD = 3.


def prepare():
    FLOOD.parent.mkdir(exist_ok=True)
    FLOOD.write_text(''.join(f'echo {n}\n' for n in range(LINES)))
    FRAMES.unlink(missing_ok=True)


def check(game, log, keys):
    marks = []

    def mark(name):
        marks.append((name, time.monotonic()))

    time.sleep(1)
    mark('closed')
    time.sleep(HOLD)
    mark('open')
    keys(GRAVE)
    time.sleep(HOLD)
    keys(*EXEC_FLOOD)
    mark('10000 lines')
    keys(ENTER)
    time.sleep(HOLD)
    keys(GRAVE, K)
    time.sleep(.3)
    mark('full, with blur')
    keys(GRAVE)
    time.sleep(HOLD)
    keys(GRAVE)
    time.sleep(.1)
    end = time.monotonic()
    keys(J)
    if game.wait(timeout=6):
        raise RuntimeError('abnormal exit')
    FLOOD.unlink()
    text = log.read_text(errors='replace')
    assert 'Unknown command' not in text, text[-600:]
    # The frames only know how long each took. The last one is the quit.
    frames = [float(x) for x in FRAMES.read_text().splitlines()]
    at = end - sum(frames) / 1000
    parts = {name: [] for name, _ in marks}
    for ms in frames:
        name = next((name for name, t in reversed(marks) if at >= t), None)
        if name:
            parts[name].append(ms)
        at += ms / 1000
    report = {}
    for name, part in parts.items():
        part.sort()
        assert len(part) > 300, (name, len(part))
        report[name] = dict(frames=len(part), mean=round(statistics.mean(part), 3),
                            p99=round(part[int(.99 * (len(part) - 1))], 3), worst=round(part[-1], 3))
    print(json.dumps(report, indent=1))
    slow = {name: r['worst'] for name, r in report.items() if r['worst'] > 8}
    assert not slow, f'frames over 8 ms: {slow}'
    print('PASS console closed, first open, 10,000 lines at once, full log with blur: no frame over 8 ms')

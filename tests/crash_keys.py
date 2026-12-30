# SPDX-License-Identifier: GPL-2.0-or-later
"""The game is killed in the middle of a run. The next start has a save there.
Run in a disposable copy of the tree: WOS_CRASH_CHECK=1 bash tests/switch.sh"""
from pathlib import Path
import re
import runpy
import subprocess
import time

RUNS, SAVES = Path('runs/surf_anubis'), Path('saves/surf_anubis')
LIVE = RUNS / 'live.run'
base = runpy.run_path('tests/saves_keys.py')
Player, KEY, W, J = base['Player'], base['KEY'], base['W'], 36


def check(send, game, log, words, again):
    p = Player(send, game, log, words)
    p.tap(J)  # the first bonus: there is ground behind its start
    p.expect('Bonus 1 ')
    p.key(W, 1)
    p.mouse(2.2)
    p.key(W, 0)
    if LIVE.exists():
        raise AssertionError('written before it is worth it')
    end = time.monotonic() + 27
    while not LIVE.exists() and time.monotonic() < end:
        p.mouse(.5)
    if not LIVE.exists():
        raise AssertionError('nothing written: ' + p.new())
    first = LIVE.stat().st_mtime_ns
    p.mouse(5.4)
    if LIVE.stat().st_mtime_ns == first:
        raise AssertionError('written only once')
    want = p.pose()
    game.kill()
    game.wait()

    with again() as game:
        try:
            p.game, p.seen = game, 0
            end = time.monotonic() + 12
            while 'loading view:' not in log.read_text(errors='replace') and time.monotonic() < end:
                time.sleep(.05)
            p.expect(r'ended in a crash\. Save #1 goes on from there', .3)
            p.picture('recovered')
            time.sleep(.3)
            p.tap(KEY['2'])
            said = p.expect(r'Loaded #1   0:(\d\d)\.')
            seconds = int(re.search(r'Loaded #1   0:(\d\d)', said)[1])
            here = p.pose()
            if max(abs(a - b) for a, b in zip(here, want)) > 40 or seconds < 20:
                raise AssertionError((here, want, seconds))
            p.key(W, 1)
            p.mouse(.3)
            p.key(W, 0)
            p.quit()
        finally:
            if game.poll() is None:
                game.kill()
    left = [f for f in RUNS.rglob('*')] if RUNS.exists() else []
    if left or sorted(f.name for f in SAVES.iterdir()) != ['0001.run', '0001.save']:
        raise AssertionError(left)
    job = subprocess.run([game.args[0], '--check-run', SAVES / '0001.run'],
                         capture_output=True, text=True)
    if job.returncode or 'Same run: unfinished' not in job.stdout:
        raise AssertionError(job.stdout + job.stderr[-400:])
    print(f'PASS crash: killed after {seconds} s of a run, back at the same place')

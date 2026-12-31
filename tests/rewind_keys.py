# SPDX-License-Identifier: GPL-2.0-or-later
"""Rewind, playing on from a replay, and demolines, with real key presses and
mouse movement.
Run in a disposable copy of the tree: WOS_REWIND_CHECK=1 bash tests/switch.sh"""
import re
import runpy
import time

from pathlib import Path

RUNS = Path('runs/surf_anubis')
ESC, TAB, W, T, A, S, D, J, K, SPACE = 1, 15, 17, 20, 30, 31, 32, 36, 37, 57
ENTER, LEFT, RIGHT, ONE, TWO = 28, 105, 106, 2, 3
MOUSE2 = 0x111
Hand = runpy.run_path('tests/board_keys.py')['Hand']
craft = runpy.run_path('tests/board_keys.py')['craft']


def near(a, b, most):
    return sum((x - y) ** 2 for x, y in zip(a, b)) ** .5 <= most


def fly(p, times):
    """Hops and small steps on the ground below the start of the first bonus."""
    for i in range(times):
        for way in ((W, S), (S, W))[i % 2]:
            p.tap(SPACE)
            p.key(way, 1)
            p.mouse(.12)
            p.key(way, 0)
            p.mouse(.4)


def check(send, game, log, words, again):
    p = Hand(send, game, log, words)
    p.tap(J)
    p.expect('Bonus 1 ')
    p.key(W, 1)
    p.mouse(2.2)
    p.key(W, 0)
    fly(p, 5)
    p.mouse(.3)
    end = p.pose()
    p.picture('flown')
    # A clean run: it asks once.
    p.tap(T)
    time.sleep(.1)
    p.picture('asked')
    p.expect('Press again to rewind')
    p.tap(T)
    time.sleep(.5)
    p.picture('rewind')
    p.key(A, 1)
    time.sleep(1.1)
    p.picture('rewind-held')
    p.key(A, 0)
    time.sleep(.3)
    p.picture('rewind-back')
    # On from there at once, with the keys that are down.
    began = time.monotonic()
    p.key(S, 1)
    p.tap(ENTER)
    text = p.expect(r'Going on from #1 ', .1)
    print(text.strip().split('\n')[-1], f'{time.monotonic() - began:.2f} s')
    there = re.search(r'from #1   ([\d:.]+) ', text)[1]
    a = p.pose()
    p.picture('going-on')
    if near(a, p.pose(), 5.):
        raise AssertionError('not going on')
    p.key(S, 0)
    fly(p, 2)
    # The key for the last save leads back there.
    p.key(TWO, 1)
    p.expect('Loaded #1   ' + re.escape(there))
    if near(p.pose(), end, 30.):
        raise AssertionError('the strafe key did not go back')
    p.picture('loaded')
    p.key(TWO, 0)
    fly(p, 3)
    # Segmented by now: no question. Another save without leaving.
    p.tap(T)
    time.sleep(.5)
    p.key(A, 1)
    time.sleep(1.4)
    p.key(A, 0)
    p.tap(ONE)
    p.expect('Saved #2 ')
    p.picture('rewind-saved')
    p.tap(ESC)
    time.sleep(.2)
    fly(p, 1)
    p.tap(K)
    p.expect('Input recorded: runs/surf_anubis/', .4)
    fresh = p.new()
    if 'error' in fresh:
        raise AssertionError(fresh)
    p.quit()
    [kept] = RUNS.iterdir()
    craft(kept)

    with again() as game:
        try:
            p.game, p.seen = game, 0
            end = time.monotonic() + 12
            while 'loading view:' not in log.read_text(errors='replace') and time.monotonic() < end:
                time.sleep(.05)
            time.sleep(.6)
            lines(p)
        finally:
            if game.poll() is None:
                game.kill()
    print('PASS rewind: back, on, save, replay on, demolines')


def row(p, n, button):
    # The rows of the list on a screen of 1920 x 1200, see console/board.rs.
    p.to(1000, 456 + 26 * n)
    p.button(button, 1)
    p.button(button, 0)
    time.sleep(.1)


def lines(p):
    p.tap(TAB)
    time.sleep(.1)
    p.tap(LEFT)  # main, wherever it opened
    p.picture('board')
    row(p, 0, MOUSE2)
    p.picture('board-menu')
    p.click(1000 + 60, 456 + 5 + 45)
    time.sleep(.3)
    for n in (4, 9):
        row(p, n, MOUSE2)
        p.click(1000 + 60, 456 + 26 * n + 5 + 45)
        time.sleep(.3)
    p.picture('board-shown')
    p.tap(ESC)
    p.tap(J)
    time.sleep(.3)
    p.picture('demolines-start')
    p.key(W, 1)
    p.mouse(1.4)
    p.key(W, 0)
    p.picture('demolines-1')
    # Off the path, over a ramp and down: the map puts them back at the start.
    p.key(D, 1)
    p.mouse(.5)
    p.picture('demolines-2')
    p.mouse(2.2)
    p.key(D, 0)
    p.new()
    p.tap(T)
    time.sleep(.4)
    for n in range(4):
        p.key(A, 1)
        time.sleep(.55)
        p.key(A, 0)
        time.sleep(.15)
        p.picture(f'fallen-{n}')
    p.tap(ESC)
    time.sleep(.2)
    # Watch one of them, and play on from the middle of it.
    p.tap(TAB)
    row(p, 0, 0x110)  # it opens at the bonus
    time.sleep(3.2)
    p.tap(SPACE)
    time.sleep(.2)
    p.picture('watch')
    p.new()
    p.tap(ENTER)
    print(p.expect(r'Going on from #\d+ ', .15).strip().split('\n')[-1])
    time.sleep(.2)
    p.picture('watch-on')
    fresh = p.new()
    if re.search('error|panic', fresh):
        raise AssertionError(fresh)
    p.quit()

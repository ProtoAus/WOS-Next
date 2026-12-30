# SPDX-License-Identifier: GPL-2.0-or-later
"""Leaderboard and replay viewer with real key presses and mouse movement.
Run in a disposable copy of the tree: WOS_BOARD_CHECK=1 bash tests/switch.sh"""
from pathlib import Path
import os
import re
import runpy
import time

RUNS = Path('runs/surf_anubis')
ESC, TAB, W, R, S, D, F, G, K, F10, SPACE = 1, 15, 17, 19, 31, 32, 33, 34, 37, 68, 57
LEFT, RIGHT, DOWN = 105, 106, 108
MOUSE1, MOUSE2 = 0x110, 0x111
Player = runpy.run_path('tests/saves_keys.py')['Player']


class Hand(Player):
    size = (1920, 1200)

    def stamp(self):
        return int(time.monotonic() * 1000) & 0xffffffff

    def to(self, x, y):
        self.send(8, 1, self.words(self.stamp(), int(x), int(y), *self.size))
        self.send(8, 4)
        time.sleep(.05)

    def button(self, code, down):
        self.send(8, 2, self.words(self.stamp(), code, down))
        self.send(8, 4)
        time.sleep(.05)

    def click(self, x, y):
        self.to(x, y)
        self.button(MOUSE1, 1)
        self.button(MOUSE1, 0)

    def resize(self, size):
        self.size = tuple(map(int, size.split('x')))


def craft(kept):
    """More entries from one kept try: the input is real, the results are not."""
    text, data = kept.read_bytes().split(b'\ndata ', 1)
    data = data.split(b'\n', 1)[1]
    lines = text.decode().split('\n')
    ticks = int(next(x for x in lines if x.startswith('ticks ')).split()[1])
    player = next(i for i, x in enumerate(lines) if x.startswith('player '))
    kept.unlink()
    now = int(time.time())
    whole = (ticks - 100) * .015

    def add(n, name, times, playable=True):
        out = [x for x in lines if playable or not x.startswith('part ')]
        out[player] = 'player ' + name
        out[player + 1:player + 1] = times
        body = data if playable else b''
        path = RUNS / f'{now - n * 86000}-main-{n}.run'
        path.write_bytes('\n'.join(out).encode() + b'\ndata %d\n' % len(body) + body)

    def t(track, stage, kind, parts, seconds, n):
        return f'{track} {stage} {kind} {parts} {seconds} {now - n * 86000}'

    names = ['Player', 'WWWWWWWWWWWWWWWWWWWWWWWW', 'Ann', 'Some One Else']
    for n in range(1, 41):
        add(n, names[n % 4], ['time ' + t(0, 0, 0, 1, whole + n * .731, n)])
    third = (ticks - 100) // 3
    add(50, 'Runner', ['time ' + t(0, 0, 0, 1, whole, 50),
                       f'split {100 + third} ' + t(0, 1, 0, 1, third * .015, 50),
                       f'split {100 + 2 * third} ' + t(0, 2, 0, 1, third * .015, 50)])
    add(51, 'Runner', ['time ' + t(0, 0, 1, 4, whole * .9, 51)])
    add(52, 'Only a time', ['time ' + t(0, 0, 1, 2, whole * .95, 52)], False)
    add(53, 'Player', ['time ' + t(1, 0, 0, 1, whole * .8, 53)])


def check(send, game, log, words, again):
    p = Hand(send, game, log, words)
    p.tap(R)
    p.new()
    p.key(W, 1)
    p.mouse(5.6)
    p.key(D, 1)
    p.mouse(1.2)
    p.key(D, 0)
    p.mouse(.8)
    p.tap(K)
    p.expect('Input recorded: runs/surf_anubis/', .3)
    p.key(W, 0)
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
            play(p)
        finally:
            if game.poll() is None:
                game.kill()
    print('PASS board: hold, tap, right click, stages, kinds, watch, seek, camera, close')


def play(p):
    p.tap(R)
    p.new()
    # Held: a look, and the keys still belong to the game.
    p.key(TAB, 1)
    time.sleep(.35)
    p.picture('board-held')
    before = p.pose()
    p.key(W, 1)
    time.sleep(.3)
    p.key(W, 0)
    p.key(TAB, 0)
    time.sleep(.1)
    if p.pose() == before:
        raise AssertionError('no walking under the held board')
    p.picture('board-gone')
    # Tapped: it stays, with the pointer.
    p.tap(TAB)
    p.to(1000, 640)
    p.picture('board')
    p.tap(S)
    p.picture('board-segmented')
    p.tap(S)
    p.tap(RIGHT)
    p.picture('board-stage')
    p.tap(LEFT)
    for size in ('1280x720', '720x480', '1920x1200'):
        p.resize(size)
        p.picture('board-' + size, size)
    p.new()
    # The first row, once from the keyboard and once with a click.
    p.key(28, 1)
    p.key(28, 0)
    time.sleep(.6)
    p.picture('watch')
    p.tap(SPACE)
    p.tap(RIGHT)
    time.sleep(.2)
    p.picture('watch-paused')
    p.tap(LEFT)
    p.tap(SPACE)
    time.sleep(2.6)
    p.picture('watch-middle')
    p.tap(SPACE)
    # Around the player with the right button, away with the walking keys.
    p.to(960, 600)
    p.button(MOUSE2, 1)
    p.key(S, 1)
    p.mouse(.35)
    p.key(S, 0)
    p.button(MOUSE2, 0)
    p.picture('watch-free')
    for size in ('1280x720', '720x480', '1920x1200'):
        p.resize(size)
        p.picture('watch-' + size, size)
    p.tap(TAB)
    p.picture('watch-board')
    p.tap(TAB)
    p.tap(ESC)
    time.sleep(.2)
    p.picture('back')
    fresh = p.new()
    if 'error' in fresh:
        raise AssertionError(fresh)
    p.quit()

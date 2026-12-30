# SPDX-License-Identifier: GPL-2.0-or-later
"""Practice saves with real key presses, across a quit and a new start.
Run in a disposable copy of the tree: WOS_SAVES_CHECK=1 bash tests/switch.sh"""
from pathlib import Path
import re
import subprocess
import time

SAVES = Path('saves/surf_anubis')
W, R, D, G, Z, F10 = 17, 19, 32, 34, 44, 68
KEY = {str(n): n + 1 for n in range(1, 10)} | {'0': 11}


class Player:
    def __init__(self, send, game, log, words):
        self.send, self.game, self.log, self.words = send, game, log, words
        self.seen = len(log.read_text(errors='replace'))

    def key(self, code, down):
        self.send(7, 1, self.words(int(time.monotonic() * 1000) & 0xffffffff, code, down))
        time.sleep(.03)

    def tap(self, code):
        self.key(code, 1)
        self.key(code, 0)

    def new(self, wait=.25):
        time.sleep(wait)
        text = self.log.read_text(errors='replace')
        fresh, self.seen = text[self.seen:], len(text)
        return fresh

    def expect(self, what, wait=.25):
        fresh = self.new(wait)
        if not re.search(what, fresh):
            raise AssertionError(f'expected {what!r}, got {fresh!r}')
        return fresh

    def pose(self):
        self.tap(G)
        line = re.search(r'setpos ([^;]+);', self.expect('setpos '))
        return tuple(map(float, line[1].split()))

    def picture(self, name, size=None):
        if size:
            subprocess.run(['wlr-randr', '--output', 'HEADLESS-1', '--custom-mode', size], check=True)
            time.sleep(.7)
        subprocess.run(['grim', self.log.parent / f'{name}.png'], check=True)

    def quit(self):
        self.tap(F10)
        if self.game.wait(timeout=4) != 0:
            raise AssertionError('abnormal exit')


def check(send, game, log, words, again):
    p = Player(send, game, log, words)
    p.tap(R)  # from the hallway to the start of the course
    p.new()
    p.key(W, 1)
    time.sleep(1.1)
    for n in (1, 2, 3):
        p.tap(KEY['1'])
        p.expect(rf'Saved #{n} ', .45)
    p.picture('note')
    p.key(W, 0)
    p.tap(KEY['3'])
    if 'oaded' in p.new():
        raise AssertionError('3 belongs to the closed window')

    # Held: stays. Let go: flies on.
    p.key(KEY['2'], 1)
    p.expect('Loaded #3 ')
    held = p.pose()
    time.sleep(.5)
    if p.pose() != held:
        raise AssertionError('moved while held')
    p.picture('held')
    p.key(KEY['2'], 0)
    time.sleep(.4)
    if p.pose() == held:
        raise AssertionError('still held after letting go')

    p.tap(Z)
    p.picture('window')
    for key, n in (('5', 1), ('3', 2), ('4', 1), ('4', 3), ('3', 1), ('6', 3), ('4', 2)):
        p.tap(KEY[key])
        p.expect(f'Loaded #{n} ')
    # From the start both lines of save #2 lie ahead.
    p.key(W, 1)
    p.key(D, 1)
    time.sleep(.8)
    p.key(W, 0)
    p.key(D, 0)
    p.tap(R)
    p.new()
    p.picture('lines')
    p.tap(KEY['2'])
    p.expect('Loaded #2 ')
    for size in ('1280x720', '720x480', '1920x1200'):
        p.picture('window-' + size, size)
    p.new()
    p.tap(KEY['1'])
    p.expect('Saved #4 ')
    p.tap(KEY['7'])
    p.expect('Removed #4')
    p.tap(KEY['8'])
    p.expect('Again within 3 s')
    p.picture('sure')
    p.tap(KEY['0'])
    p.tap(KEY['3'])
    if 'oaded' in p.new():
        raise AssertionError('0 did not close the window')
    p.quit()
    files = sorted(f.name for f in SAVES.iterdir())
    if files != ['0001.save', '0002.save', '0003.save']:
        raise AssertionError(files)
    want = [tuple(float(x) for x in re.search(rb'\npos (.+)\n', f.read_bytes())[1].split())
            for f in sorted(SAVES.iterdir())]

    with again() as game:
        try:
            p.game, p.seen = game, 0
            end = time.monotonic() + 12
            while 'pipelines' not in log.read_text(errors='replace') and time.monotonic() < end:
                time.sleep(.05)
            time.sleep(.6)
            p.new()
            p.key(KEY['2'], 1)
            p.expect('Loaded #3 ')
            got = p.pose()
            if max(abs(a - b) for a, b in zip(got, want[2])) > .01:
                raise AssertionError(f'{got} after a restart, saved {want[2]}')
            p.picture('restarted')
            p.key(KEY['2'], 0)
            p.tap(Z)
            p.tap(KEY['8'])
            p.tap(KEY['8'])
            p.expect('Deleted 3 saves')
            p.quit()
        finally:
            if game.poll() is None:
                game.kill()
    if list(SAVES.iterdir()):
        raise AssertionError('files left after delete all')
    print('PASS saves: keys, hold, window, three sizes, quit, start, load, delete all')

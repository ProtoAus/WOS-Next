# SPDX-License-Identifier: GPL-2.0-or-later
"""Practice saves and the input recorder with real key presses and mouse
movement, across a quit and a new start.
Run in a disposable copy of the tree: WOS_SAVES_CHECK=1 bash tests/switch.sh"""
from pathlib import Path
import re
import subprocess
import time

SAVES = Path('saves/surf_anubis')
RUNS = Path('runs/surf_anubis')
W, R, D, G, K, Z, F10 = 17, 19, 32, 34, 37, 44, 68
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

    def mouse(self, seconds):
        """About 250 movements a second, in quarters of a count."""
        end, i = time.monotonic() + seconds, 0
        while time.monotonic() < end:
            i += 1
            stamp = int(time.monotonic() * 1000) & 0xffffffff
            dx, dy = (i % 7 - 3) * 64, (i % 5 - 2) * 32
            self.send(8, 0, self.words(stamp, dx & 0xffffffff, dy & 0xffffffff))
            self.send(8, 4)
            time.sleep(.004)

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
    p.mouse(1.1)
    p.tap(K)
    p.expect('Input recorded: runs/surf_anubis/', .3)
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
    # Play the recorded try again without a window, from the file alone.
    [run] = RUNS.iterdir()
    job = subprocess.run([game.args[0], '--check-run', run], capture_output=True, text=True)
    print(job.stdout.strip())
    print(*[x for x in run.read_bytes().split(b'\ndata ')[0].decode().split('\n')
            if x.split(' ')[0] in ('device', 'connected', 'key')], sep='\n')
    seen = re.search(r'Same run: unfinished, .* (\d+) inputs', job.stdout)
    if job.returncode or not seen or int(seen[1]) < 150:
        raise AssertionError(job.stdout + job.stderr[-400:])
    files = sorted(f.name for f in SAVES.iterdir())
    if files != [f'000{n}.{kind}' for n in (1, 2, 3) for kind in ('run', 'save')]:
        raise AssertionError(files)
    want = [tuple(float(x) for x in re.search(rb'\npos (.+)\n', f.read_bytes())[1].split())
            for f in sorted(SAVES.glob('*.save'))]

    with again() as game:
        try:
            p.game, p.seen = game, 0
            end = time.monotonic() + 12
            while 'loading view:' not in log.read_text(errors='replace') and time.monotonic() < end:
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

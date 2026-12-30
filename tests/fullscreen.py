# SPDX-License-Identifier: GPL-2.0-or-later
"""Alt+Enter with a real keyboard event path, in the private lab.
Run WOS_FULLSCREEN_CHECK=1 WOS_VALIDATE=1 bash tests/switch.sh.
"""
import subprocess
import time

SETTINGS = '; bind k vid_width; bind return "echo Enter reached the game"; bind keypadenter "echo Enter reached the game"'
ALT, ENTER, PAD, K, GRAVE = 56, 28, 96, 37, 41


def check(send, game, log, keys, wait, words):
    def key(code, down):
        send(7, 1, words(int(time.monotonic() * 1000) & 0xffffffff, code, down))
        time.sleep(.03)

    def toggle(code=ENTER, hold=0.):
        key(ALT, 1)
        key(code, 1)
        time.sleep(hold)
        key(code, 0)
        key(ALT, 0)
        time.sleep(.5)

    def width(expected):
        keys(K)
        wait(f'"vid_width" = "{expected}"')

    def capture(name):
        subprocess.run(['grim', log.parent / (name + '.png')], check=True)

    # Larger than the game's own window, so the two sizes differ.
    subprocess.run(['wlr-randr', '--output', 'HEADLESS-1', '--custom-mode', '2560x1440'], check=True)
    time.sleep(.5)
    width(1920)
    capture('window')
    toggle()
    width(2560)
    capture('fullscreen')
    toggle()
    width(1920)
    toggle(PAD)
    width(2560)
    toggle(hold=1.2)  # key repeat must not switch back and forth
    width(1920)
    # With text in the console the command must not run.
    keys(GRAVE)
    time.sleep(.2)
    keys(16, 22, 23, 20)  # quit
    toggle()
    if game.poll() is not None:
        raise RuntimeError('Alt+Enter ran the console line')
    keys(14, 14, 14, 14, GRAVE)
    time.sleep(.2)
    width(2560)
    toggle()
    width(1920)
    if 'Enter reached the game' in log.read_text(errors='replace'):
        raise RuntimeError('Alt+Enter also pressed Enter')
    keys(ENTER)
    wait('Enter reached the game')
    keys(68)  # F10
    if game.wait(timeout=5) != 0:
        raise RuntimeError('abnormal exit')
    print('PASS Alt+Enter both ways, keypad, key repeat, open console and plain Enter')

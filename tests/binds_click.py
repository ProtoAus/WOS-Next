# SPDX-License-Identifier: GPL-2.0-or-later
"""Real keyboard/mouse acceptance from tests/switch.py in disposable labwc only."""
import os
from pathlib import Path
import subprocess
import time


def check(send, game, log, keys, wait, words):
    cfg = Path('cfg/bindprobe.cfg')
    if (os.environ.get('WLR_BACKENDS') != 'headless'
            or not os.environ.get('WOS_LOCK_GAME_FD')
            or Path(os.environ['XDG_RUNTIME_DIR']).resolve() != log.parent.resolve() / 'run'
            or os.environ.get('WOS_BINDS_CHECK') != '1' or Path('cfg').is_symlink()
            or cfg.exists() or cfg.is_symlink()):
        raise RuntimeError('Need a disposable .local test tree with no bindprobe config')

    def stamp():
        return int(time.monotonic() * 1000) & 0xffffffff

    def click(x, y):
        send(8, 1, words(stamp(), x, y, 1920, 1200))
        send(8, 4)
        for down in (1, 0):
            time.sleep(.06)
            send(8, 2, words(stamp(), 0x110, down))
            send(8, 4)
        time.sleep(.1)

    def capture(name):
        time.sleep(.18)
        subprocess.run(['grim', log.parent / (name + '.png')], check=True)

    keys(37)  # default K opens directly on Movement
    capture('keys-first')
    send(8, 3, words(stamp(), 0, (-10 * 256) & 0xffffffff))  # vertical axis up
    send(8, 4)
    capture('look')
    click(1218, 401)  # sensitivity
    keys(11, 52, 2, 3, 6, 28)  # 0.125, Enter
    click(1218, 464)  # turn speed
    keys(5, 2, 10, 52, 3, 6)  # 419.25, Apply without Enter
    capture('number')
    click(1256, 856)
    keys(1)
    time.sleep(.16)
    click(1196, 343)
    capture('binds')
    click(1088, 441)  # forward, alternate
    keys(37, 28)      # K, confirm moving it from Key bindings
    click(956, 472)   # back, primary
    keys(37)
    capture('conflict')
    keys(1, 109)      # cancel conflict, page down
    capture('page')
    keys(107)
    capture('end')
    keys(102)
    time.sleep(.16)
    click(1256, 856)  # apply -> picker
    keys(1, 41)       # game -> console
    time.sleep(.18)
    for code, key, action in [(37, 'k', '+forward'), (17, 'w', '+forward'), (31, 's', '+back')]:
        keys(48, 23, 49, 32, 57, code, 28)
        wait(f'{key} : {action}')
    # writeconfig bindprobe
    keys(17, 19, 23, 20, 18, 46, 24, 49, 33, 23, 34, 57, 48, 23, 49, 32, 25, 19, 24, 48, 18, 28)
    wait('Wrote local config.')
    lines = cfg.read_text().splitlines()
    # W is already the preferred primary; K needs no extra column metadata.
    if any(line.startswith('bindslot ') for line in lines):
        raise RuntimeError('redundant binding column saved')
    for line in ('bind k "+forward"', 'bind w "+forward"', 'bind s "+back"',
                 'seta sensitivity "0.125"', 'seta cl_yawspeed "419.25"'):
        if lines.count(line) != 1:
            raise RuntimeError(f'expected one {line!r} in {cfg}')
    cfg.rename(log.parent / cfg.name)
    keys(41, 68)
    if game.wait(timeout=5) != 0:
        raise RuntimeError('abnormal close')
    print('PASS K, wheel up, exact values, alternate, cancelled conflict, scrolling, config and F10')

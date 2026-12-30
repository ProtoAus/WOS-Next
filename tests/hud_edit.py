# SPDX-License-Identifier: GPL-2.0-or-later
"""The HUD editor with real clicks and drags, three sizes, old settings and a
new start.
Run in a disposable copy of the tree: WOS_HUD_CHECK=1 bash tests/switch.sh"""
from pathlib import Path
import re
import subprocess
import time

CONFIG = Path('cfg/config.cfg')
# As an older build saves it: a moved timer, nothing about the new settings.
# FPS, net graph and crosshair have no switch in the editor.
OLD = '''// WOS Next local settings
seta hud_keys_size "1.5"
seta hud_timer_x "0.5"
seta hud_timer_y "0.3"
seta cl_showfps "1"
seta net_graph "2"
seta crosshair "0"
'''
LEFT, RIGHT = 0x110, 0x111
ESC, F3, F10, H = 1, 61, 68, 35
ROWS = ['timer', 'speed', 'strafe', 'board', 'ramp', 'input', 'all']


def check(send, game, log, keys, words, again):
    size = [1920, 1200]

    def stamp():
        return int(time.monotonic() * 1000) & 0xffffffff

    def point(x, y):
        send(8, 1, words(stamp(), round(x), round(y), *size))
        send(8, 4)
        time.sleep(.03)

    def button(code, down):
        send(8, 2, words(stamp(), code, down))
        send(8, 4)
        time.sleep(.04)

    def click(x, y, code=LEFT):
        point(x, y)
        button(code, 1)
        button(code, 0)

    def drag(a, b, shift=False, name=None):
        point(*a)
        button(LEFT, 1)
        if shift:
            send(7, 2, words(1, 0, 0, 0))
        for i in range(1, 9):
            point(a[0] + (b[0] - a[0]) * i / 8, a[1] + (b[1] - a[1]) * i / 8)
        if name:
            picture(name)
        button(LEFT, 0)
        if shift:
            send(7, 2, words(0, 0, 0, 0))

    def picture(name):
        time.sleep(.2)
        subprocess.run(['grim', log.parent / (name + '.png')], check=True)

    def resize(w, h):
        subprocess.run(['wlr-randr', '--output', 'HEADLESS-1', '--custom-mode', f'{w}x{h}'], check=True)
        size[:] = w, h
        time.sleep(.7)

    def top():
        return round((size[1] - (46 + 28 * len(ROWS) + 72)) / 2)

    def row(name, x=49):
        return x, top() + 46 + 28 * ROWS.index(name) + 14

    def quit(process):
        keys(F10)
        if process.wait(timeout=5) != 0:
            raise AssertionError('abnormal exit')
        return dict(re.findall(r'^seta (\S+) "(.*)"$', CONFIG.read_text(), re.M))

    def expect(got, **want):
        for name, value in want.items():
            if got[name] != value:
                raise AssertionError(f'{name} is {got[name]}, not {value}')

    picture('old')           # the timer where the old settings had it
    keys(ESC)
    time.sleep(.2)
    picture('picker')
    keys(F3)
    picture('editor')
    click(*row('ramp'))
    click(*row('speed', 150))  # opens its settings
    picture('speed')
    click(*row('speed', 150))
    click(*row('input'))       # both gone, no outline left
    click(*row('input', 150))
    picture('input-off')
    click(*row('input'))
    click(*row('input', 150))
    # The timer to the bottom, a little off the centre: it snaps to both.
    drag((960, 400), (966, 1185), name='drag')
    drag((230, 1100), (1880, 560))        # net graph to the right edge
    drag((60, 35), (1890, 20))            # FPS to the top right corner
    drag((960, 750), (700, 300), shift=True)
    drag((960, 520), (500, 620))          # strafe bar
    click(500, 620, RIGHT)                # and back
    picture('moved')
    keys(ESC)
    time.sleep(.2)
    keys(ESC)
    picture('play')
    for w, h in ((1280, 720), (720, 480), (2560, 1440)):
        resize(w, h)
        picture(f'play-{w}')
        keys(H)
        picture(f'editor-{w}')
        keys(H)
    got = quit(game)
    expect(got, hud_timer_x='0.5', hud_timer_y='1', hud_net_x='1', hud_fps_x='1', hud_fps_y='0',
           net_graph='2', cl_showfps='1', hud_boarding='1', hud_strafe_x='0.5', hud_strafe_y='0.42')
    if float(got['hud_speed_x']) in (0., .5, 1.) or not .3 < float(got['hud_speed_x']) < .42:
        raise AssertionError(got['hud_speed_x'])

    resize(1920, 1200)
    with again() as game:
        try:
            end = time.monotonic() + 12
            while 'loading view:' not in log.read_text(errors='replace') and time.monotonic() < end:
                time.sleep(.05)
            time.sleep(.6)
            picture('restarted')
            keys(H)
            time.sleep(.1)
            reset = 16 + 12 + 50, top() + 46 + 28 * len(ROWS) + 72 - 24
            click(*reset)
            picture('sure')
            click(*reset)
            picture('reset')
            keys(ESC)
            after = quit(game)
        finally:
            if game.poll() is None:
                game.kill()
    changed = {k for k in got if got[k] != after[k]}
    expect(after, hud_timer_y='0', hud_net_x='0', hud_net_y='1', hud_fps_x='0', net_graph='2',
           cl_showfps='1', crosshair='0', hud_boarding='0', hud_speed_x='0.5', hud_speed_y='0.6269')
    print('Reset changed:', *sorted(changed))
    print('PASS HUD editor: old settings, switches, drags, snapping, Shift, right-click, sizes, restart, reset')

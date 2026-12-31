# SPDX-License-Identifier: GPL-2.0-or-later
"""Run only through tests/switch.sh on a new, private labwc compositor."""
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import time

sys.path.insert(0, '.local/qa')
from console_input import devices, words


def probe(sock, game, log, again):
    send = devices(sock)
    cursor = 0

    def wait(marker):
        nonlocal cursor
        end = time.monotonic() + 12
        while time.monotonic() < end and game.poll() is None:
            text = log.read_text(errors='replace')
            at = text.find(marker, cursor)
            if at != -1:
                cursor = at + len(marker)
                return
            time.sleep(.05)
        raise RuntimeError(f'Missing {marker!r}: {log.read_text()[-650:]}')

    def keys(*codes):
        for code in codes:
            for down in (1, 0):
                send(7, 1, words(int(time.monotonic()*1000) & 0xffffffff, code, down))
                time.sleep(.025)

    def loaded(level, *, first=False):
        wait('{"map":"' + level + '"')
        wait('loading view:' if first else 'level ready: ' + level)
        time.sleep(.6)
        print('Loaded', level, 'PID', game.pid, flush=True)

    loaded('surf_anubis', first=True)
    if os.environ.get('WOS_RESIZE_CHECK') == '1':
        import runpy
        return runpy.run_path('tests/resize.py')['check'](send, game, log, keys, words)
    if os.environ.get('WOS_FULLSCREEN_CHECK') == '1':
        import runpy
        return runpy.run_path('tests/fullscreen.py')['check'](send, game, log, keys, wait, words)
    if os.environ.get('WOS_BINDS_CHECK') == '1':
        import runpy
        return runpy.run_path('tests/binds_click.py')['check'](send, game, log, keys, wait, words)
    if os.environ.get('WOS_HUD_CHECK') == '1':
        import runpy
        return runpy.run_path('tests/hud_edit.py')['check'](send, game, log, keys, words, again)
    if os.environ.get('WOS_SAVES_CHECK') == '1':
        import runpy
        return runpy.run_path('tests/saves_keys.py')['check'](send, game, log, words, again)
    if os.environ.get('WOS_BOARD_CHECK') == '1':
        import runpy
        return runpy.run_path('tests/board_keys.py')['check'](send, game, log, words, again)
    if os.environ.get('WOS_REWIND_CHECK') == '1':
        import runpy
        return runpy.run_path('tests/rewind_keys.py')['check'](send, game, log, words, again)
    if os.environ.get('WOS_CRASH_CHECK') == '1':
        import runpy
        return runpy.run_path('tests/crash_keys.py')['check'](send, game, log, words, again)
    if os.environ.get('WOS_CONSOLE_CHECK') == '1':
        import runpy
        return runpy.run_path('tests/console_cost.py')['check'](game, log, keys)
    if os.environ.get('WOS_PACE_CHECK') == '1':
        import runpy
        return runpy.run_path('tests/pacing.py')['check'](game, log, keys)
    if os.environ.get('WOS_REUSE_CHECK') == '1':
        import runpy
        return runpy.run_path('tests/reuse.py')['check'](game, log, keys, wait)
    if os.environ.get('WOS_PICKER_CHECK') == '1':
        def capture(name):
            time.sleep(.18)
            subprocess.run(['grim', log.parent / (name + '.png')], check=True)

        def click(x, y):
            def stamp():
                return int(time.monotonic() * 1000) & 0xffffffff
            send(8, 1, words(stamp(), x, y, 1920, 1200))
            send(8, 4)
            for down in (1, 0):
                time.sleep(.06)
                send(8, 2, words(stamp(), 0x110, down))
                send(8, 4)

        capture('world')
        keys(1)  # Esc, then narrow to courses and search for Boreas.
        capture('picker')
        keys(15, 48, 24, 19, 18)  # Tab, bore
        capture('filter')
        click(1256, 856)
        loaded('surf_boreas')
        keys(41)
        capture('console')
        keys(1)  # Esc closes the console without opening the picker.
        capture('closed')
        keys(1)
        time.sleep(.16)
        keys(30, 49, 22, 48, 23, 31, 28)  # anubis, Enter
        loaded('surf_anubis')
        keys(68)
        if game.wait(timeout=4) != 0:
            raise RuntimeError('abnormal exit')
        print('PASS Esc picker, Tab, filter, mouse load, console Esc, keyboard return')
        return
    if os.environ.get('WOS_UI_CHECK') == '1':
        # Bounded diagnostic capture, private labwc socket only. No real
        # desktop or user cfg. Take the console at two adjacent font sizes.
        def capture(name):
            subprocess.run(['grim', log.parent/(name+'.png')], check=True)
        time.sleep(1.0)
        capture('diagnostics')
        keys(41)
        time.sleep(.12)
        keys(24,17,33,25)  # owfp
        time.sleep(.2)
        capture('font19')
        for _ in range(4):
            keys(14)
        keys(46,24,49)  # con
        send(7, 2, words(1, 0, 0, 0))
        keys(12)
        send(7, 2, words(0, 0, 0, 0))
        keys(20,18,45,20,31,23,44,18,57,3,11,28)  # textsize 20
        time.sleep(.2)
        capture('font20')
        keys(41,68)
        if game.wait(timeout=3)!=0:
            raise RuntimeError('abnormal exit')
        print('PASS diagnostic and console captures')
        return
    # Private compositor only: check a live non-prefix search, selection,
    # Enter-to-accept and command execution, without masking history/Tab.
    keys(41)
    time.sleep(.2)
    keys(24,17,33,25)  # owfp, in the middle of cl_showfps
    time.sleep(.25)
    subprocess.run(['grim', log.parent/'completion.png'], check=True)
    keys(108,28,3,28)  # Down, accept, 2, execute
    wait('cl_showfps = 2')
    keys(41)
    time.sleep(.15)
    keys(41)  # grave
    time.sleep(.2)
    keys(50, 30, 25, 57, 48, 24, 19, 18, 30, 31, 15, 28)  # map boreas + Tab, Enter
    loaded('surf_boreas')
    keys(41)
    time.sleep(.2)
    keys(49,24,46,38,23,25,28)  # noclip
    wait('noclip on')
    # Use physical keys and the normal F9 path; no mock console or HUD.
    def counter(mode):
        keys(46, 38)  # cl
        send(7, 2, words(1, 0, 0, 0))  # hold Shift for underscore
        keys(12)
        send(7, 2, words(0, 0, 0, 0))
        keys(31, 35, 24, 17, 33, 25, 31, 57, {0: 11, 1: 2, 2: 3}[mode], 28)
        wait(f'cl_showfps = {mode}')
        keys(41)
        time.sleep(.5)
        keys(67)  # F9
        wait('triangles |')
        captures = re.findall(r'^shots/(\d+\.png): cluster', log.read_text(), re.M)
        screenshot = Path('shots') / captures[-1]
        screenshot.rename(log.parent / f'fps-{mode}.png')
        keys(41)
        time.sleep(.15)

    for mode in (1, 2, 0):
        counter(mode)
    keys(50, 30, 25, 57, 30, 49, 22, 48, 23, 31, 15, 28)  # map anubis + Tab, Enter
    loaded('surf_anubis')
    keys(68)  # F10
    if game.wait(timeout=4) != 0:
        raise RuntimeError('abnormal exit')
    print('PASS round trip, substring dropdown, completion, noclip, cl_showfps 1/2/0 and orderly quit')


if __name__ == '__main__':
    runtime = Path(os.environ['XDG_RUNTIME_DIR']).resolve()
    display = os.environ.get('WAYLAND_DISPLAY', '')
    if not (os.environ.get('WLR_BACKENDS') == 'headless'
            and os.environ.get('WOS_LOCK_GAME_FD') and runtime.name == 'run'
            and runtime.parent.name.startswith('switch.') and runtime.parent.parent == Path('logs').resolve()
            and re.fullmatch(r'wayland-\d+', display)):
        raise SystemExit('Use bash tests/switch.sh')
    subprocess.run(['wlr-randr', '--output', 'HEADLESS-1', '--custom-mode', '1920x1200'], check=True)
    log = runtime.parent / 'program'
    with socket.socket(socket.AF_UNIX) as sock, log.open('w') as out:
        sock.settimeout(4)
        sock.connect(str(runtime / display))
        settings = 'fps_max 90'
        if os.environ.get('WOS_FULLSCREEN_CHECK') == '1':
            import runpy
            settings += runpy.run_path('tests/fullscreen.py')['SETTINGS']
        if os.environ.get('WOS_UI_CHECK') == '1':
            settings += ('; cl_showfps 2; r_budget 3; r_pipeline 2; r_frametime 1; net_graph 3'
                         '; con_textsize 19; echo AaBbCcDdEeFfGgHhIiJjKkLlMmNn'
                         '; echo OoPpQqRrSsTtUuVvWwXxYyZz 0123456789'
                         '; echo HIHIHIHIHIHIHIHIHIHIHIHIHIHIHIHI')
        args = ['target/release/wosnext', '--factory', '--load-profile', '--exec', settings]
        kept = ('WOS_SAVES_CHECK', 'WOS_BOARD_CHECK', 'WOS_REWIND_CHECK', 'WOS_CRASH_CHECK')
        if '1' in map(os.environ.get, kept):
            # Saves reach the disk only without --factory: never the real ones.
            if any(Path(x).exists() for x in ('saves', 'runs', 'cfg/config.cfg')):
                raise SystemExit('this check needs a disposable tree')
            args.remove('--factory')
            args[-1] += '; bind g getpos; bind k run_keep; bind j bonus 1'
        if os.environ.get('WOS_HUD_CHECK') == '1':
            # The editor saves its settings, so never next to real ones.
            if Path('cfg/config.cfg').exists():
                raise SystemExit('WOS_HUD_CHECK needs a disposable tree')
            import runpy
            Path('cfg').mkdir(exist_ok=True)
            Path('cfg/config.cfg').write_text(runpy.run_path('tests/hud_edit.py')['OLD'])
            args.remove('--factory')
            args[-1] += '; bind h hud_edit'
        if os.environ.get('WOS_CONSOLE_CHECK') == '1':
            import runpy
            cost = runpy.run_path('tests/console_cost.py')
            cost['prepare']()
            args[-1] = cost['SETTINGS']
            args += ['--frames', '1000000', '--map', 'surf_anubis']
        if os.environ.get('WOS_PACE_CHECK') == '1':
            import runpy
            args[-1] = runpy.run_path('tests/pacing.py')['SETTINGS']
            args += ['--frames', '1000000', '--map', 'surf_anubis', '--profile-frames']
        if os.environ.get('WOS_VALIDATE') == '1':
            args.append('--validate')

        def start():
            out.seek(0)
            out.truncate()
            return subprocess.Popen(args, stdout=out, stderr=out)

        with start() as game:
            try:
                probe(sock, game, log, start)
            finally:
                if game.poll() is None:
                    game.kill()

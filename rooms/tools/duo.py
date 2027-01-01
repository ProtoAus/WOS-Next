#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Two real clients on one PC. Run via `bash rooms/play.sh duo [MAP]`."""
from contextlib import ExitStack
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time

from invitations import issue


ROOT = Path(__file__).resolve().parents[2]
GAME = ROOT / 'target/release/wosnext-rooms'
RELAY = ROOT / 'rooms/target/release/room-relay'


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def prepare(dest, maps, level):
    # Separate portable installs, including config, logs, cache and saves.
    # Stage only the selected BSP, two optional test courses and their zones.
    # Never stage the full library, contacts, profile or existing invitations.
    (dest / 'maps/zones/local').mkdir(parents=True)
    shutil.copy(GAME, dest / 'next')
    for name in dict.fromkeys((level, 'surf_anubis', 'surf_null')):
        bsp = maps / f'{name}.bsp'
        if not bsp.is_file() or bsp.is_symlink():
            if name == level:
                raise SystemExit(f'Duo needs a regular local maps/{level}.bsp')
            continue
        if bsp.stat().st_size > 512 << 20:
            raise SystemExit('BSP larger than the local loader limit')
        shutil.copyfile(bsp, dest / 'maps' / bsp.name)
        zones = Path('zones/local') / f'{name}.json'
        if (maps / zones).is_file() and not (maps / zones).is_symlink():
            shutil.copyfile(maps / zones, dest / 'maps' / zones)
    # Cap both windows, not the user's normal client. Never read live configs.
    (dest / 'cfg').mkdir()
    (dest / 'cfg/config.cfg').write_text('fps_max 90\n')
    return dest / 'next'


def run(folder, level):
    maps = ROOT / 'maps'
    if not maps.is_dir():
        maps = ROOT.parent / 'WOS-Client/ftesurf/maps'
    revision = subprocess.check_output([GAME, '--room-version'], text=True).strip()
    names = ['Blue', 'Gold']
    games = {name: prepare(folder / name, maps, level) for name in names}
    keys = folder / 'invites'
    issue(keys, names, 44033)
    with ExitStack() as cleanup:
        # Ask the kernel for a free loopback port; clients cannot cross into
        # an existing room or a real LAN session even if one is running.
        server = subprocess.Popen([RELAY, '--directory', keys / 'relay', '127.0.0.1:0', revision, '2'],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        cleanup.callback(stop, server)
        ready = re.fullmatch(r'room ready (127\.0\.0\.1:[0-9]+)', server.stdout.readline().strip())
        if not ready:
            raise SystemExit('Could not start the local directory')
        clients = []
        for name, game in games.items():
            invite = keys / 'players' / name
            (invite / 'address').write_text(ready[1] + '\n')
            client = subprocess.Popen([game, '--lobby', invite, '--map', level], cwd=game.parent)
            cleanup.callback(stop, client)
            clients.append(client)
        print('Duo: Blue and Gold. Move away from spawn to see the other rider. '
              'Y chats. Close both windows to finish. This session is not saved.', flush=True)
        while any(p.poll() is None for p in clients):
            if server.poll() is not None or any(p.poll() not in (None, 0) for p in clients):
                raise SystemExit('A duo process failed; closing this local session')
            time.sleep(.25)
        server.communicate('quit\n', timeout=4)
        if server.returncode or any(p.returncode != 0 for p in clients):
            raise SystemExit('Duo failed')


def interrupt(*_):
    raise KeyboardInterrupt


if __name__ == '__main__':
    if len(sys.argv) != 2 or not re.fullmatch(r'[A-Za-z0-9_][A-Za-z0-9_-]{0,127}', sys.argv[1]):
        raise SystemExit(__doc__)
    os.umask(0o077)
    signal.signal(signal.SIGTERM, interrupt)
    try:
        with tempfile.TemporaryDirectory(prefix='duo-', dir=ROOT / 'target') as tmp:
            run(Path(tmp), sys.argv[1])
    except KeyboardInterrupt:
        raise SystemExit(130)

# SPDX-License-Identifier: GPL-2.0-or-later
"""Run from the game root under its queue and in an isolated network namespace."""
from contextlib import ExitStack
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import threading
import time
from invitations import issue
from loss import Link


if not __debug__ or not os.getenv('WOS_LOCK_GAME_FD') or {name for _,name in socket.if_nameindex()} != {'lo'}:
    raise SystemExit('use a private network namespace and the game queue')


def close(proc):
    if proc.poll() is None:
        proc.terminate()
    proc.wait(timeout=4)


def flight(out, **env):
    # Cargo would change cwd to rooms/desktop; run the harness from the game directory.
    args = [os.environ['ROOM_GAME_TEST'], 'replay::stage_tests::desktop_route_captures_finish_from_rest',
            '--ignored', '--exact', '--test-threads=1']
    return subprocess.Popen(args, env={**os.environ, 'WOS_STAGE_FIXTURES': str(out), **env})


with tempfile.TemporaryDirectory(dir='target') as root, ExitStack() as cleanup:
    path = Path(root).resolve()
    keys = path/'keys'
    size = int(os.environ.get('ROOM_SIZE', '8'))
    assert size in (8,32)
    issue(keys, [f'rider{i}' for i in range(size)], 44033)
    _, rev, _, _ = subprocess.check_output(['target/release/wos-check', '--job-info'],text=True).split()
    proc = flight(path/'offline')
    cleanup.callback(close, proc)
    assert proc.wait(timeout=50) == 0
    relay = subprocess.Popen(['rooms/target/release/room-relay', keys/'relay', '127.0.0.1:44033', rev, str(size)],
                             stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
    cleanup.callback(close, relay)
    assert relay.stdout.readline().startswith('room ready ')
    link = Link(44033, range(44100,44100+size))
    thread = threading.Thread(target=link.run,daemon=True)
    thread.start()
    cleanup.callback(thread.join, 1)
    cleanup.callback(setattr,link,'stop',True)
    riders = []
    for i in range(size):
        folder = keys/'players'/f'rider{i}'
        (folder/'address').write_text(f'127.0.0.1:{44100+i}\n')
        if i:
            peer = subprocess.Popen(['rooms/target/release/examples/rider',folder,rev],
                                    stdout=subprocess.PIPE,text=True)
            cleanup.callback(close, peer)
            riders.append(peer)
    test = 'ui::lines::tests::room_frame_cost'
    subprocess.run([os.environ['ROOM_GAME_TEST'],test,'--exact','--ignored','--nocapture'],
                   env={**os.environ,'ROOM_SIZE':str(size),'SURF_ROOM_BENCH':str(keys/'players/rider0')},
                   check=True,timeout=15)
    mark = path/'drop'
    live = flight(path/'online', SURF_ROOM_FLIGHT=str(keys/'players/rider0'), SURF_ROOM_DROP=str(mark))
    cleanup.callback(close, live)
    deadline = time.monotonic()+26
    while not mark.exists() and live.poll() is None and time.monotonic()<deadline:
        time.sleep(.04)
    assert mark.exists(), 'flight never reached tick 1800'
    time.sleep(.2)
    relay.kill()
    relay.wait()
    assert live.wait(timeout=26)==0
    for name in ['main','stage1','stage2','stage3']:
        assert (path/'offline'/f'{name}.wosc').read_bytes()==(path/'online'/f'{name}.wosc').read_bytes()
    for peer in riders:
        assert peer.wait(timeout=10)==0
        text=peer.stdout.read().strip()
        assert f'peak={size-1} ' in text and 'chat=1' in text and 'visible=0 ' not in text, text
    assert link.drops and thread.is_alive()
    print(f'PASS {size} players: join, chat, leave/rejoin, relay outage: main capture byte-identical, all four replays passed; {link.drops}/{link.packets} UDP packets dropped, 5-65 ms delays')
    print(f'QUIC payload bytes including handshake, ACKs, impaired delivery and UI test: {link.payload-link.forwarded} to relay / {link.forwarded} from relay')

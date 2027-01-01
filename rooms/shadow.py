#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Play an invited one-shot or repeatable live test. Linux only."""
import argparse
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
GAME = ROOT / 'target/release/wosnext-rooms'
PLAYER = ROOT / 'rooms/target/release/shadow-player'


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['check', 'play', 'session'])
    parser.add_argument('--stage', type=int, choices=(1, 2, 3), help='initial standalone stage for session')
    parser.add_argument('invitation', type=Path)
    parser.add_argument('recording', type=Path, nargs='?')
    parser.add_argument('--lan', action='store_true', help='allow private IPv4 instead of loopback')
    args = parser.parse_args()
    playing = args.action != 'check'
    session = args.action == 'session'
    if args.stage and not session:
        parser.error('--stage requires session')
    if playing != (args.recording is not None):
        parser.error('play and session require a new recording filename; check takes none')
    if playing:
        path = args.recording.absolute()
        if not path.parent.is_dir() or os.path.lexists(path):
            parser.error('choose a new recording file in an existing directory')
    if not PLAYER.is_file() or not GAME.is_file():
        parser.error('build the shadow player and desktop first (see rooms/README.md)')
    capability = '--require-live-session' if session else '--require-shadow'
    revision = subprocess.check_output([GAME, '--room-version', capability],
                                       cwd=ROOT, text=True, timeout=5).strip()
    with tempfile.TemporaryDirectory(prefix='shadow-', dir='/tmp') as run:
        role = 'player' if args.action == 'play' else args.action
        cmd = [PLAYER, role, 'lan' if args.lan else 'local',
               args.invitation.absolute(), run, revision]
        with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as helper:
            try:
                if not select.select([helper.stdout], [], [], 8)[0] or helper.stdout.readline() != 'ready\n':
                    parser.error('could not connect to the invited receiver')
                if not playing:
                    print('Invitation accepted. No attempt started.')
                    return 0
                if session:
                    print('Live session: fresh main and stage starts share movement inputs. '
                          'Restart to request a new receipt; quit to end sharing.', flush=True)
                else:
                    print('Live test: the operator receives your movement inputs. Restart ends live verification.', flush=True)
                capture = ['--capture-stage', str(args.stage)] if args.stage else ['--capture-main']
                invitation = '--live-session-dir' if session else '--shadow-dir'
                return subprocess.call([GAME, 'surf_anubis', '--practice', '--factory',
                                        *capture, path, invitation, run], cwd=ROOT)
            finally:
                # On exit give a just-sent cancellation time to arrive. Never
                # wait for a remote score or hold the game open for a reply.
                try:
                    helper.wait(timeout=.25 if session else 2)
                except subprocess.TimeoutExpired:
                    helper.kill()


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (OSError, subprocess.SubprocessError) as error:
        sys.exit(f'Could not start the live test: {error}')

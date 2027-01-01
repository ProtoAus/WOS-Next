# SPDX-License-Identifier: GPL-2.0-or-later
"""Called by autojoin.sh only. Use a disposable portable installation."""
import os
from pathlib import Path
import shutil
import subprocess as sp
import tempfile


def run():
    # proc is namespace-local even if sysfs has not been remounted.
    devices = Path('/proc/net/dev').read_text().splitlines()[2:]
    if [line.split(':')[0].strip() for line in devices] != ['lo']:
        raise SystemExit('requires isolated network namespace')
    binaries = Path(os.environ['CARGO_TARGET_DIR']).resolve() / 'debug'
    with tempfile.TemporaryDirectory() as temp:
        game = Path(temp).resolve() / 'Game directory'
        exe = game / 'wosnext-rooms'
        root = game.parent / 'outside'
        game.mkdir()
        shutil.copy2(binaries / exe.name, exe)
        (game / 'maps').mkdir()
        (game / 'pak01_dir.vpk').touch()
        sp.run(['python3', '-B', 'rooms/tools/invitations.py', '--internet', '172.32.0.1',
                '--guests', root, 'Blue', 'Gold'], check=True)

        def check(*args, success=True, env=None):
            result = sp.run([exe, *args], cwd=game.parent, env=env, text=True,
                            capture_output=True, timeout=10)
            assert result.returncode == (0 if success else 1), (args, result.stderr)
            return result.stdout.strip()

        rev = check('--room-version')
        addr = (root / 'relay/address').read_text().strip()
        with sp.Popen([binaries / 'room-relay', '--internet', '--directory', '--guests',
                       root / 'relay', addr, rev, '8'], stdin=sp.PIPE, stdout=sp.PIPE,
                      text=True) as host:
            try:
                assert host.stdout.readline().startswith('room ready ')
                saved = game / 'cfg/online.path'
                check('--check-online', success=False)
                shutil.copytree(root / 'public', game / 'online')
                check('--check-online')
                check('--check-online', env={**os.environ, 'WOS_ONLINE': str(root / 'missing')},
                      success=False)
                assert not saved.exists()
                check('--set-online', 'outside/players/Blue')
                assert saved.read_text() == str(root / 'players/Blue')
                assert saved.stat().st_mode & 0o777 == 0o600
                check('--set-online', 'outside/bad', success=False)
                shutil.rmtree(game / 'online')
                check('--check-online')
                check('--offline', '--online', 'outside/public', success=False)
                check('--forget-online')
                assert not saved.exists()
                check('--check-online', success=False)
            finally:
                host.communicate('quit\n', timeout=5)
        print('Passed: packaged guest, private preference, precedence, refusal, offline, forget')


if __name__ == '__main__':
    run()

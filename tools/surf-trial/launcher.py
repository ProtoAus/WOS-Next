# SPDX-License-Identifier: GPL-2.0-or-later
"""Check the real launcher in an empty install. No build, GPU, profile or network."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    exe = root / 'target/release'
    exe.mkdir(parents=True)
    launcher = shutil.copy(Path(__file__).resolve().parents[2] / 'wosnext', root)
    # Stub all installation-dependent branches, including a saved online profile.
    for name, script in {
        'cargo': 'exit 0',
        'pkg-config': 'exit 1',
        'wos-lock': 'shift 2; exec "$@"',
    }.items():
        stub = root / name
        stub.write_text('#!/bin/bash\n' + script + '\n')
        stub.chmod(0o700)
    for suffix in ['', '-rooms', '-surf-trial']:
        stub = exe / ('wosnext' + suffix)
        stub.write_text('#!/bin/bash\nprintf "%s\\n" "${0##*/}" "$@"\n')
        stub.chmod(0o700)

    def check(args, binary, *forwarded):
        env = {'PATH': tmp + os.pathsep + os.defpath, 'WOS_ONLINE': 'saved'}
        run = subprocess.run([launcher, *args.split()], check=True, capture_output=True,
                             text=True, env=env)
        expected = [binary, *forwarded]
        if run.stdout.splitlines() != expected:
            raise AssertionError((args, run.stdout, expected))

    enhanced = 'wosnext-surf-trial'
    standard = 'wosnext-rooms'
    check('--practice', enhanced, '--practice', 'surf_anubis')
    for args in ['--practice surf_demise', 'surf_demise --practice',
                 '--offline --practice --map surf_demise', '--map surf_demise --practice']:
        check(args, enhanced, '--practice', 'surf_demise')
    check('--surf-trial surf_garden', enhanced, 'surf_garden')
    check('--surf-trial --online', enhanced, '--online')  # rejected in the closed parser
    check('--standard surf_boreas --practice', standard, '--map', 'surf_boreas', '--practice')
    check('--standard --practice surf_demise', standard, '--map', 'surf_demise', '--practice')
    check('--standard --offline surf_demise --practice', standard, '--map', 'surf_demise',
          '--practice', '--offline')
    for args in ['', '--offline', 'surf_garden', '--offline surf_garden', '--preview',
                 '--practice --online saved', '--lan-lobby LAN', '--local-job next',
                 '--practice --capture-stage 1 stage.wosc', '--practice --replay old.rec',
                 '--practice --exec quit', '--practice --check-run old.run', '--surf-worker a b']:
        check(args, standard, *args.split())
    print('PASS: launcher practice, opt-out, trial, tools, captures, replays and rooms')

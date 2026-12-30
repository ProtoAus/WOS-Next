# SPDX-License-Identifier: GPL-2.0-or-later
"""Exercise motion verification without a build: python3 -B tests/motion_manifest.py"""
import hashlib
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
VERIFY = ['make', '-C', 'motion', 'verify']


class MotionManifest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix='motion project ')
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        motion = self.root / 'motion'
        self.mover = motion / 'mover'
        self.mover.mkdir(parents=True)
        shutil.copyfile(ROOT / 'motion/Makefile', motion / 'Makefile')
        with (motion / 'mover.sha256').open('w') as manifest:
            for filename in ('sample.c', 'sample.h'):
                path = self.mover / filename
                data = f'mover {filename}\n'.encode()
                path.write_bytes(data)
                manifest.write(f'{hashlib.sha256(data).hexdigest()}  {path.relative_to(motion)}\n')

    def check_command(self, command, *, valid):
        # Do not inherit MAKEFLAGS or other checkout-specific overrides.
        env = {'PATH': os.environ['PATH'], 'LC_ALL': 'C', 'GIT_DIR': str(self.root / 'no-git')}
        result = subprocess.run(command, cwd=self.root, env=env, text=True,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if valid:
            self.assertEqual(result.returncode, 0, result.stdout)
        else:
            self.assertGreater(result.returncode, 0, result.stdout)

    def test_valid_in_path_with_spaces(self):
        self.check_command(VERIFY, valid=True)

    def test_same_size_mover_edit(self):
        source = self.mover / 'sample.c'
        source.write_bytes(source.read_bytes().upper())
        self.check_command(VERIFY, valid=False)

    def test_unlisted_header(self):
        (self.mover / 'shadow.h').touch()
        self.check_command(VERIFY, valid=False)

    def test_symlink_with_matching_bytes(self):
        header = self.mover / 'sample.h'
        header.symlink_to(header.rename(self.root / 'outside.h'))
        self.check_command(VERIFY, valid=False)

    def test_missing_mover_source(self):
        (self.mover / 'sample.c').unlink()
        self.check_command(VERIFY, valid=False)

    def test_spaced_output_rules(self):
        # `verify` alone never asks make for the individual object rules.
        # Parse the recipe arguments too: even a successful dry run can
        # silently split an unquoted object path at the shell boundary.
        motion = self.root / 'motion'
        out = self.root / 'out dir'
        collision = motion / 'collision'
        collision.mkdir()
        sources = {}
        for base, units in (
            (motion, 'adapter sha256 tick triggers vbsp props runtime'),
            (self.mover, 'mover_crouch mover_eye mover_floor mover_fly mover_forces mover_jump mover_keys mover_ladder '
                         'mover_swim mover_tick mover_travel'),
            (collision, 'pmovetst mathlib com_bih q1bsp mod_phy'),
        ):
            for unit in units.split():
                source = base / f'{unit}.c'
                source.touch()
                sources[str(out / f'{unit}.o')] = os.path.relpath(source, motion)
        proc = subprocess.run(['make', '-n', '-C', 'motion', f'OUT={out}',
                               'CC=qa-cc', 'LD=qa-ld', 'AR=qa-ar', 'all'],
                              cwd=self.root, env={'PATH': os.environ['PATH'], 'LC_ALL': 'C'},
                              text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        self.assertEqual(proc.returncode, 0, proc.stdout)
        commands = [shlex.split(s) for s in proc.stdout.splitlines() if s.startswith('qa-')]
        compiled = {cmd[cmd.index('-o') + 1]: cmd[-1] for cmd in commands if cmd[0] == 'qa-cc'}
        self.assertEqual(compiled, sources)
        link, = [cmd for cmd in commands if cmd[0] == 'qa-ld']
        dest = link.index('-o') + 1
        self.assertEqual(link[dest], str(out / 'motion.o'))
        self.assertCountEqual(link[dest + 1:], sources.keys())
        archive, = [cmd for cmd in commands if cmd[0] == 'qa-ar']
        self.assertEqual(archive[3], str(out / 'motion.o'))
        self.assertEqual(archive[-1], str(out / 'libmotion.a'))
        self.assertFalse(out.exists())


if __name__ == '__main__':
    unittest.main()

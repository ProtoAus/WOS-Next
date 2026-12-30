# SPDX-License-Identifier: GPL-2.0-or-later
"""Exercise motion verification without a build or donor: python3 -B tests/motion_manifest.py"""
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
# Only exercise the existing-destination branch. The project itself is not a donor.
PREPARE = ['bash', 'tools/prepare-collision.sh', '.']


class MotionManifest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix='motion project ')
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        for relative in ('motion/Makefile', 'tools/prepare-collision.sh'):
            (self.root / relative).parent.mkdir()
            shutil.copyfile(ROOT / relative, self.root / relative)

        motion = self.root / 'motion'
        self.destination = self.root / '.local/fte-collision'
        self.mover = motion / 'mover'
        self.common = self.destination / 'engine/common'
        for name, base, directory in (('mover', motion, self.mover),
                                      ('collision', self.destination, self.common)):
            directory.mkdir(parents=True)
            with (motion / f'{name}.sha256').open('w') as manifest:
                for filename in ('sample.c', 'sample.h'):
                    path = directory / filename
                    data = f'{name} {filename}\n'.encode()
                    path.write_bytes(data)
                    manifest.write(f'{hashlib.sha256(data).hexdigest()}  {path.relative_to(base)}\n')

    def check_command(self, command, *, valid):
        # Do not inherit FTE, MAKEFLAGS or other checkout-specific overrides.
        env = {'PATH': os.environ['PATH'], 'LC_ALL': 'C', 'GIT_DIR': str(self.root / 'no-git')}
        result = subprocess.run(command, cwd=self.root, env=env, text=True,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if valid:
            self.assertEqual(result.returncode, 0, result.stdout)
        else:
            self.assertGreater(result.returncode, 0, result.stdout)

    def test_valid_in_path_with_spaces(self):
        self.check_command(VERIFY, valid=True)
        self.check_command(PREPARE, valid=True)

    def test_same_size_mover_edit(self):
        source = self.mover / 'sample.c'
        source.write_bytes(source.read_bytes().upper())
        self.check_command(VERIFY, valid=False)

    def test_modified_destination_preserved(self):
        header = self.common / 'sample.h'
        edited = header.read_bytes().upper()
        header.write_bytes(edited)
        self.check_command(VERIFY, valid=False)
        self.check_command(PREPARE, valid=False)
        self.assertEqual(header.read_bytes(), edited)

    def test_unlisted_header(self):
        for directory in (self.mover, self.common):
            extra = directory / 'shadow.h'
            extra.touch()
            with self.subTest(directory=directory):
                self.check_command(VERIFY, valid=False)
            extra.unlink()

    def test_symlink_with_matching_bytes(self):
        for directory in (self.mover, self.common):
            header = directory / 'sample.h'
            target = header.rename(self.root / 'outside.h')
            header.symlink_to(target)
            with self.subTest(directory=directory):
                self.check_command(VERIFY, valid=False)
            target.replace(header)

    def test_missing_mover_source(self):
        (self.mover / 'sample.c').unlink()
        self.check_command(VERIFY, valid=False)

    def test_incomplete_destination(self):
        source = self.common / 'sample.c'
        source.unlink()
        self.check_command(VERIFY, valid=False)
        self.check_command(PREPARE, valid=False)
        self.assertFalse(source.exists())
        self.assertTrue((self.common / 'sample.h').is_file())

    def test_missing_destination(self):
        shutil.rmtree(self.destination)
        self.check_command(VERIFY, valid=False)

    def test_spaced_output_rules(self):
        # `verify` alone never asks make for the individual object rules.
        # Parse the recipe arguments too: even a successful dry run can
        # silently split an unquoted object path at the shell boundary.
        motion = self.root / 'motion'
        out = self.root / 'out dir'
        plugin = self.destination / 'plugins/hl2'
        plugin.mkdir(parents=True)
        sources = {}
        for base, units in (
            (motion, 'adapter tick triggers vbsp props runtime'),
            (self.mover, 'mover_crouch mover_floor mover_forces mover_jump mover_ladder mover_swim mover_tick mover_travel'),
            (self.common, 'sha2 pmovetst mathlib com_bih q1bsp'),
            (plugin, 'mod_phy'),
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

#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""python3 -B tests/portable.py target/release/wosnext — synthetic Linux CLI tests."""

from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest


def snapshot(root):
    # Catch a new log, changed config, or even a rewrite of identical bytes.
    return {
        p.relative_to(root): (p.stat().st_mtime_ns, p.read_bytes() if p.is_file() else None)
        for p in root.rglob('*')
    }


class Portable(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory(prefix='wosnext-portable-')
        self.addCleanup(tmp.cleanup)
        base = Path(tmp.name).resolve()
        self.game = base / 'Space Game'
        self.game.mkdir()
        self.binary = self.game / 'wosnext'
        shutil.copyfile(BINARY, self.binary)
        self.binary.chmod(0o700)
        self.maps = self.game / 'maps'
        self.caller = base / 'unrelated' / 'caller'
        (self.caller / 'cfg').mkdir(parents=True)
        (self.caller / 'cfg/config.cfg').write_text('bind f "quit"\n')
        (self.caller / 'cfg/autoexec.cfg').write_text('host_writeconfig wrong_root; quit\n')
        (self.caller / 'maps').mkdir()
        (self.caller / 'maps/from_caller.bsp').write_bytes(b'caller')
        # Both the caller-relative and executable-relative legacy paths exist.
        for parent in (base, self.caller.parent):
            sibling = parent / 'WOS-Client/ftesurf/maps'
            sibling.mkdir(parents=True)
            (sibling / 'from_sibling.bsp').write_bytes(b'sibling')
        home = base / 'empty home'
        home.mkdir(mode=0o700)
        # In particular, inherit no Steam, XDG, driver or display overrides.
        self.env = {
            'HOME': str(home), 'XDG_RUNTIME_DIR': str(home), 'TMPDIR': str(home),
            'SDL_VIDEO_DRIVER': 'dummy', 'SDL_AUDIO_DRIVER': 'dummy', 'LC_ALL': 'C',
        }
        self.original = snapshot(self.caller)

    def cli(self, *args, error=False):
        proc = subprocess.run(
            [str(self.binary), *args], cwd=self.caller, env=self.env,
            capture_output=True, text=True, timeout=12, check=False,
        )
        self.assertEqual(snapshot(self.caller), self.original, args)
        self.assertNotRegex(proc.stderr, r'(?i)panic|backtrace|stack overflow|assertion failed')
        if error:
            # Neither a signal (negative return code) nor a Rust panic is a refusal.
            self.assertEqual(proc.returncode, 1, proc)
            self.assertRegex(proc.stderr, r'(?m)^wosnext: \S')
            self.assertNotRegex(proc.stderr, r'(?i)SDL GPU|Vulkan (?:error|device)|No such file or directory')
            return proc.stderr
        self.assertEqual(proc.returncode, 0, proc)
        return proc.stdout

    def test_no_install_or_manifest(self):
        self.assertIn('--maps', self.cli('--help'))
        self.assertEqual(self.cli('--maps'), '')
        for name in ('maps', 'fonts', 'cfg', 'saves', 'runs', 'cache', 'screenshots', 'logs'):
            self.assertTrue((self.game / name).is_dir(), name)
        self.assertFalse((self.game / 'shots').exists())
        self.maps.mkdir(exist_ok=True)
        self.assertEqual(self.cli('--maps'), '')
        (self.maps / 'new_Map.BsP').write_bytes(b'synthetic')
        self.assertEqual(self.cli('--maps').splitlines(), ['new_Map'])
        (self.game / '.local').mkdir(exist_ok=True)
        (self.game / '.local/maps.sha256').write_text('0' * 64 + '  nonexistent.bsp\n')
        self.assertEqual(self.cli('--maps').splitlines(), ['new_Map'])

    def test_catalog_filters_extensions_stems_and_file_types(self):
        self.maps.mkdir()
        for name in ('z9.BSP', 'Beta.Bsp', 'a_B-c.bSp', '0.bsp', 'x' * 128 + '.bsp',
                     'x' * 129 + '.bsp', '.bsp', '.hidden.bsp', 'extra.dot.bsp',
                     'bad name.bsp', 'é.bsp', 'a;b.bsp', 'other.bsp.zip', 'notbsp', 'a.vmf'):
            (self.maps / name).write_bytes(b'not a map')
        (self.maps / 'folder.bsp').mkdir()
        (self.maps / 'folder.bsp/nested.bsp').write_bytes(b'nested')
        (self.maps / 'link.bsp').symlink_to('z9.BSP')
        (self.maps / 'broken.bsp').symlink_to('absent')
        expected = ['0', 'a_B-c', 'Beta', 'x' * 128, 'z9']
        self.assertEqual(self.cli('--maps').splitlines(), expected)

    def test_duplicates_do_not_depend_on_directory_order(self):
        self.maps.mkdir()
        names = ['sky.bsp', 'sKy.BSP', 'Sky.bsp', 'Sky.BSP', 'Upper.bsp', 'alpha.bsp']
        for order in (names, reversed(names)):
            for name in order:
                (self.maps / name).write_bytes(b'map')
            self.assertEqual(self.cli('--maps').splitlines(), ['alpha', 'Sky', 'Upper'])
            for name in names:
                (self.maps / name).unlink()

    def test_direct_map_name_never_searches_other_installs(self):
        for name in ('absent', 'from_caller', 'from_sibling'):
            with self.subTest(name=name):
                error = self.cli(name, error=True)
                self.assertRegex(error, r'(?i)unknown map|map not in local catalog')

    def test_reject_redirected_game_directories(self):
        (self.game / 'cfg').symlink_to(self.caller / 'cfg', target_is_directory=True)
        self.assertIn('symlink', self.cli('--commands', error=True))

    def test_modes_and_course_pins(self):
        self.maps.mkdir()
        (self.maps / 'NewMap.bsp').write_bytes(b'unreviewed')
        (self.maps / 'SURF_BOREAS.BSP').write_bytes(b'wrong revision')
        self.assertIn('no reviewed practice profile', self.cli('newmap', '--practice', error=True))
        (self.maps / 'SURF_OTHER.BSP').write_bytes(b'unreviewed')
        self.assertIn('no reviewed practice profile', self.cli('surf_other', '--practice', error=True))
        self.assertIn('not a Source', self.cli('surf_other', error=True))
        self.assertIn('unsupported BSP revision', self.cli('surf_boreas', error=True))
        self.assertIn('not a Source', self.cli('surf_boreas', '--preview', error=True))
        self.assertIn('use a map name', self.cli('../sibling/other.bsp', error=True))
        self.assertIn('unrecognized', self.cli('--import', 'maps/from_caller.bsp', error=True))

    def test_bad_preview_and_untrusted_course_fail_before_display(self):
        self.maps.mkdir()
        for name in ('MiXeD.BSP', 'surf_anubis.bsp'):
            (self.maps / name).write_bytes(b'not a Source map')
        for args in (('mixed', '--preview'), ('surf_anubis',), ('surf_anubis', '--practice')):
            with self.subTest(args=args):
                error = self.cli(*args, error=True)
                self.assertNotRegex(error, r'(?i)unknown map|map not in local catalog')
        self.assertFalse((self.game / 'cache/surf_anubis.wos').exists())


if __name__ == '__main__':
    if len(sys.argv) != 2:
        raise SystemExit('usage: python3 -B tests/portable.py target/release/wosnext')
    BINARY = Path(sys.argv.pop()).resolve(strict=True)
    unittest.main()

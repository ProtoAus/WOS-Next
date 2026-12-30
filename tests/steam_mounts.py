# SPDX-License-Identifier: GPL-2.0-or-later
"""Synthetic, offline Steam discovery checks for a compiled wosnext.

./queue.sh nice -n 19 unshare -cn python3 -B tests/steam_mounts.py target/release/wosnext
"""
import hashlib
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib


ASSET = 'materials/test/tile.vmt'
CSS = 'steamapps/common/Counter-Strike Source/cstrike'
MOM = 'steamapps/common/Momentum Mod Playtest'
CSS_LABEL = 'Counter-Strike: Source'
ACCOUNT = '76561198012345678'
DATA = b'UnlitGeneric {}'


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data if isinstance(data, bytes) else data.encode())


def md5(data):
    return hashlib.md5(data, usedforsecurity=False).digest()


def pack(directory, name='cstrike_pak', version=1, corrupt=False):
    # One valid VMT first, so a damaged tail also tests for partial indexing.
    archive = 0x7fff if version == 1 else 0
    entry = struct.pack('<IHHIIH', zlib.crc32(DATA), 0, archive, 0, len(DATA), 0xffff)
    tree = b'vmt\0materials/test\0'
    if version == 2:
        preload = struct.pack('<IHHIIH', zlib.crc32(DATA), len(DATA), 0x7fff, 0, 0, 0xffff)
        tree += b'first\0' + preload + DATA
    tree += b'tile\0' + entry
    if corrupt:
        tree += b'broken\0' + entry[:-2] + b'\0\0'
    tree += b'\0\0\0'
    header = struct.pack('<III', 0x55aa1234, version, len(tree))
    if version == 1:
        contents = header + tree + DATA
    else:
        chunk = directory / f'{name}_000.vpk'
        write(chunk, DATA)
        sums = struct.pack('<III', 0, 0, len(DATA)) + md5(DATA)
        header += struct.pack('<IIII', 0, len(sums), 48, 0)
        body = header + tree + sums + md5(tree) + md5(sums)
        contents = body + md5(body)
    write(directory / f'{name}_dir.vpk', contents)


def snapshot(root):
    return {p.relative_to(root): (p.stat().st_mtime_ns, p.read_bytes() if p.is_file() else None)
            for p in root.rglob('*')}


class SteamMounts(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir='target', prefix='private-library-')
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.home = self.root / 'home'
        self.xdg = self.home / 'xdg'
        self.xdg.mkdir(parents=True)
        self.steam = self.root / 'Private Steam'
        self.apps = self.steam / 'steamapps'

    def report(self, roots=None, asset=ASSET, console=False):
        env = dict(HOME=str(self.home), XDG_DATA_HOME=str(self.xdg))
        if roots is not None:
            env['WOS_STEAM_ROOTS'] = os.pathsep.join(map(str, roots))
        args = ['--mounts'] + ([asset] if asset else [])
        if console:
            args = ['--commands', '--factory', '--exec', ('mounts ' + asset).strip()]
        before = snapshot(self.root)
        with tempfile.TemporaryDirectory(dir=self.root) as cwd:
            proc = subprocess.run([exe, *args], cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                                  text=True, capture_output=True, timeout=4)
        self.assertEqual(before, snapshot(self.root), 'Steam inputs changed')
        log = proc.stdout + proc.stderr
        for private in (str(self.root), self.root.name, 'Private Steam', 'Private Install', ACCOUNT):
            if private in log:
                self.fail('local path or Steam account in diagnostic')
        self.assertEqual(proc.returncode, 0, log)
        report = proc.stderr if console else proc.stdout
        self.assertIn('Steam: ', report)
        self.assertIn('indexed assets', report)
        self.assertIn('Momentum Mod: ', report)
        self.assertIn(CSS_LABEL + ': ', report)
        if asset:
            self.assertIn('Steam lookup: ', report)
        else:
            self.assertNotIn('Steam lookup: ', report)
        return report

    def lookup(self, expected, roots=None, asset=ASSET, console=False):
        report = self.report(roots, asset, console)
        lines = [line for line in report.splitlines() if 'Steam lookup: ' in line]
        self.assertEqual(len(lines), 1, report)
        self.assertIn(f' -> {expected};', lines[0])
        self.assertIn(asset.lower(), lines[0].lower())
        return report

    def test_cli_and_console(self):
        pack(self.steam / CSS)
        for console in (False, True):
            with self.subTest(console=console):
                status = self.report([self.steam], '', console)
                self.assertIn(CSS_LABEL + ': Mounted', status)
                self.assertIn('Half-Life 2: Not installed', status)
                self.lookup(CSS_LABEL + ' (VPK)', [self.steam], ASSET.upper(), console)
                self.lookup('not found', [self.steam], 'materials/test/absent.vmt', console)

    def test_auto_discovery(self):
        for steam in (self.xdg / 'Steam', self.home / '.local/share/Steam',
                      self.home / '.var/app/com.valvesoftware.Steam/.local/share/Steam'):
            with self.subTest(location=steam.relative_to(self.home)):
                pack(steam / CSS)
                self.lookup(CSS_LABEL + ' (VPK)')
                (steam / CSS / 'cstrike_pak_dir.vpk').unlink()

    def test_exclusive_roots(self):
        pack(self.xdg / 'Steam' / CSS)
        self.lookup(CSS_LABEL + ' (VPK)')
        self.assertIn('Steam: 0 libraries, 0 indexed assets', self.lookup('not found', []))
        second = self.root / 'second'
        pack(second / MOM / 'mount', 'hl2', version=2)
        write(self.steam / CSS / 'materials/test/other.vmt', DATA)
        roots = [self.apps, second]
        self.lookup('Momentum Mod (VPK)', roots)
        self.lookup(CSS_LABEL + ' (loose)', roots, 'materials/test/other.vmt')
        self.lookup('not found', [self.apps])
        # Resolves to a real library from the temporary cwd if incorrectly accepted.
        self.lookup('not found', ['../second'])

    def test_libraryfolders_and_manifest(self):
        library = self.root / 'another library'
        pack(library / 'steamapps/common/Private Install/cstrike')
        write(library / 'steamapps/appmanifest_240.acf',
              '"AppState" { "appid" "240" "installdir" "Private Install" '
              f'"LastOwner" "{ACCOUNT}" }}')
        for entry in (f'"{library}"', f'{{ "path" "{library}" "apps" {{ "240" "1" }} }}'):
            with self.subTest(legacy=entry.startswith('"')):
                write(self.apps / 'libraryfolders.vdf', f'"libraryfolders" {{ "1" {entry} }}')
                self.lookup(CSS_LABEL + ' (VPK)', [self.steam])

    def test_malformed_libraryfolders(self):
        library = self.root / 'second'
        pack(library / CSS)
        for text in (f'"libraryfolders" {{ "1" {{ "path" "{library}"',
                     '"libraryfolders" { "1" "../second" }'):
            with self.subTest(relative='../' in text):
                write(self.apps / 'libraryfolders.vdf', text)
                self.lookup('not found', [self.steam])

    def test_invalid_install_directories(self):
        pack(self.apps / 'Private Install/cstrike')
        pack(self.apps / 'common/Private Install/cstrike')
        manifest = self.apps / 'appmanifest_240.acf'
        for directory in ('../Private Install', self.apps / 'Private Install'):
            with self.subTest(absolute=Path(directory).is_absolute()):
                write(manifest, f'"AppState" {{ "appid" "240" "installdir" "{directory}" }}')
                self.lookup('not found', [self.steam])
        write(manifest, '"AppState" { "appid" "240" "installdir" "Private Install"')
        self.lookup('not found', [self.steam])

    def test_pack_precedence(self):
        second = self.root / 'second'
        roots = [self.steam, second]
        write(second / MOM / 'momentum' / ASSET, DATA)
        self.lookup('Momentum Mod (loose)', roots, ASSET.upper())
        pack(self.steam / CSS)
        self.lookup(CSS_LABEL + ' (VPK)', roots)
        pack(second / MOM / 'mount', 'hl2', version=2)
        for order in (roots, roots[::-1], roots):
            self.lookup('Momentum Mod (VPK)', order)

    def test_missing_chunk(self):
        pack(self.steam / CSS, version=2)
        first = 'materials/test/first.vmt'
        self.lookup(CSS_LABEL + ' (VPK)', [self.steam], first)
        self.lookup(CSS_LABEL + ' (VPK)', [self.steam])
        (self.steam / CSS / 'cstrike_pak_000.vpk').unlink()
        for asset in (first, ASSET):
            report = self.lookup('not found', [self.steam], asset)
            self.assertIn(CSS_LABEL + ': Incomplete', report)

    def test_corrupt_directory(self):
        pack(self.steam / CSS, corrupt=True)
        report = self.lookup('not found', [self.steam])
        self.assertIn(CSS_LABEL + ': Incomplete', report)

    def test_cs2_only(self):
        pack(self.apps / 'common/Counter-Strike Global Offensive/game/csgo', 'pak01', version=2)
        report = self.lookup('not found', [self.steam])
        self.assertIn('CS:GO Legacy: No Source 1 content', report)


if __name__ == '__main__':
    if not os.environ.get('WOS_LOCK_GAME_FD') or len(sys.argv) != 2:
        raise SystemExit('use ./queue.sh nice -n 19 unshare -cn python3 -B tests/steam_mounts.py target/release/wosnext')
    exe = Path(sys.argv.pop()).resolve(strict=True)
    unittest.main(verbosity=2)

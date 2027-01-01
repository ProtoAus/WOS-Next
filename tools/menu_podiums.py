#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Extract public Main podiums from an old local FTESURF-BOARDS cache.

No HTTP, database access or account files. Print a snapshot to stdout; never
install it implicitly or export raw account IDs. Input is already public board
responses; rows with mismatched selectors, aliases or viewer data are skipped.
"""
import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

SOURCES = ('ranked', 'ksf', 'momentum')
SLUG = re.compile(r'[a-z0-9_-]{1,64}')
COLORS = re.compile(r'\^(?:[0-9]|x[0-9a-fA-F]{3}|&[0-9A-Fa-f-]{2})')


def podium(text, slug, source):
    tier = SOURCES[source]
    start = f'@ 0 0 {tier} clean'
    lines = iter(text.splitlines())
    if next(lines, '') != 'FTESURF-BOARDS 1' or start not in lines:
        return []
    parts = []
    for line in lines:
        if line == '@end':
            break
        parts.append(line)
    else:
        return []
    try:
        body = json.loads(''.join(parts))
    except (ValueError, RecursionError):
        return []
    selectors = {'v': 1, 'map': slug, 'tier': tier, 'style': 'clean',
                 'track': 0, 'leg': 0, 'offset': 0}
    if not isinstance(body, dict) or any(body.get(k) != v for k, v in selectors.items()):
        return []
    if 'viewer' in body or not isinstance(body.get('rows'), list):
        return []
    out = []
    for rank, row in enumerate(body['rows'][:3], 1):
        if not isinstance(row, dict) or row.get('r') != rank:
            break
        ms, name, player = row.get('ms'), row.get('name'), row.get('player')
        if type(ms) is not int or not 0 < ms <= 864000000 or not isinstance(name, str):
            break
        # Match the public board's Steam-only avatar key. An old install ID is
        # never an avatar or display fallback, even in very old cached bodies.
        avatar = '-'
        if row.get('av') == 1 and isinstance(player, str) and re.fullmatch(r'[0-9]{17}', player):
            avatar = hashlib.sha256(player.encode('ascii')).hexdigest()[:12]
        name = COLORS.sub('', name)
        name = ''.join(c for c in name if c.isprintable()).strip()[:32]
        if not name or (isinstance(player, str) and player and player.casefold() in name.casefold()):
            name = 'Player'
        out.append(f'{slug}\t{source}\t{rank}\t{ms}\t{name}\t{avatar}')
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('boards', type=Path, help='local data/boards directory')
    root = parser.parse_args().boards
    if not root.is_dir():
        parser.error('expected a local board cache directory')
    print('WOS-PODIUM 1')
    maps = rows = 0
    for entry in sorted(root.glob('*.txt'))[:32768]:
        if not SLUG.fullmatch(entry.stem) or entry.is_symlink() or not entry.is_file():
            continue
        try:
            with entry.open('rb') as f:
                data = f.read(2**20 + 1)
            if len(data) > 2**20:
                continue
            text = data.decode('utf-8')
        except (UnicodeError, OSError):
            continue
        seen = False
        for source in range(len(SOURCES)):
            for line in podium(text, entry.stem, source):
                print(line)
                rows += 1
                seen = True
        maps += seen
    print(f'{maps} maps, {rows} podium places', file=sys.stderr)


if __name__ == '__main__':
    main()

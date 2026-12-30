# SPDX-License-Identifier: GPL-2.0-or-later
"""Determinism, not replay compatibility. Leaves the historical step1.py gate alone.

Private inputs required. Run under the game lock:
  ./queue.sh unshare -cn python3 -B tests/clean_repeat.py target/release/wosnext
"""
import csv
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
PACK = ROOT / '.local/qa/pack'
OUTPUTS = ('ticks-before.csv', 'ticks.csv', 'hud.csv', 'boarding.txt')


def check(ok, why):
    if not ok:
        raise AssertionError(why)


def digest(path):
    with path.open('rb') as data:
        return hashlib.file_digest(data, 'sha256').hexdigest()


def inputs():
    seen = {}
    for spec in json.loads((PACK / 'manifest.json').read_text())['records']:
        name = spec['id']
        check(re.fullmatch(r'(?:open/)?r[0-9]+', name), 'bad case ID')
        rec = PACK / f'{name}.rec'
        key = digest(rec)
        check(key == spec['sha256'], f'{name}: wrong input')
        ticks = spec['ticks']
        check(seen.get(key, ticks) == ticks and ticks > 0, f'{name}: tick count')
        if key not in seen:
            seen[key] = ticks
            yield rec, ticks


def run(exe, rec, ticks, cwd):
    logs = cwd / 'logs'
    for name in OUTPUTS:
        (logs / name).unlink(missing_ok=True)
    env = dict(PATH=os.defpath, HOME=str(cwd), SDL_VIDEO_DRIVER='dummy',
               VK_DRIVER_FILES=str(cwd / 'no-vulkan.json'))
    proc = subprocess.run([exe, '--factory', '--trace', rec], cwd=cwd, env=env,
                          stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=45)
    check(proc.returncode == 0, f'{rec.stem}: trace exited {proc.returncode}')
    summary = re.search(r'^(\d+) ticks; \d+ raw contacts; \d+ board events; (\d+) teleports;',
                        proc.stdout, re.MULTILINE)
    check(summary and int(summary[1]) == ticks, 'missing completion summary')
    values = []
    before = []
    teleports = 0
    for name in OUTPUTS:
        path = logs / name
        check(path.is_file() and path.stat().st_size > 0, f'missing {name}')
        if name.endswith('.csv'):
            with path.open(newline='') as src:
                rows = csv.DictReader(src, strict=True)
                columns = rows.fieldnames or []
                hud = name == 'hud.csv'
                check(len(columns) == (5 if hud else 24), 'wrong column count')
                hits = 0
                for i in range(ticks):
                    row = next(rows, {})
                    check(None not in row and None not in row.values() and row.get('tick') == str(i),
                          f'{name}: invalid row {i}')
                    if not hud:
                        check(all(math.isfinite(float(x)) for x in row.values()),
                              f'{name}: nonfinite row {i}')
                        hits += int(row['board'])
                        # One trigger pass per tick. The first phase must still
                        # carry the previous tick's count, even on a warp.
                        count = int(row['teleports'])
                        if name == 'ticks-before.csv':
                            before.append(count)
                        else:
                            check(before[i] == teleports and count - teleports in (0, 1),
                                  f'{name}: inconsistent teleport phases at tick {i}')
                            teleports = count
                check(next(rows, None) is None, f'{name}: extra ticks')
                check(hud or hits > 0, f'{name}: no board observations')
        values.append(digest(path))
    check(not (logs / OUTPUTS[0]).samefile(logs / OUTPUTS[1]), 'aliased phases')
    check(teleports == int(summary[2]), 'trace and final teleport count disagree')
    return values, teleports


def main():
    check(os.environ.get('WOS_LOCK_GAME_FD'), 'run via ./queue.sh')
    exe = Path(sys.argv[1] if len(sys.argv) > 1 else 'target/release/wosnext').resolve()
    check(len(sys.argv) <= 2 and exe.is_file(), 'expected development binary')
    binary = digest(exe)
    cases = list(inputs())
    count = sum(ticks for _, ticks in cases)
    check((len(cases), count) == (9, 18577), 'incomplete QA pack')
    with tempfile.TemporaryDirectory(prefix='clean-motion-') as tmp:
        cwd = Path(tmp)
        for folder in ('maps', 'logs', 'cache'):
            (cwd / folder).mkdir()
        bsp = ROOT.parent / 'WOS-Client/ftesurf/maps/surf_anubis.bsp'
        cache = ROOT / 'cache/surf_anubis.wos'
        shutil.copyfile(bsp, cwd / 'maps' / bsp.name)
        shutil.copyfile(cache, cwd / 'cache' / cache.name)
        warps = 0
        for i, (rec, ticks) in enumerate(cases):
            first, total = run(exe, rec, ticks, cwd)
            second, _ = run(exe, rec, ticks, cwd)
            for name, a, b in zip(OUTPUTS, first, second, strict=True):
                check(a == b, f'case {i}: nondeterministic {name}')
            warps += total
        check(warps > 0, 'pack did not exercise a teleport')
    check(binary == digest(exe), 'binary changed during comparison')
    print(f'PASS {len(cases)} repeated inputs, {count} ticks per pass; not legacy verification')


if __name__ == '__main__':
    main()

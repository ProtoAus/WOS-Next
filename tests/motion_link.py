# SPDX-License-Identifier: GPL-2.0-or-later
"""Check a Linux build before stripping. No engine checkout or maps required.

python3 -B tests/motion_link.py path/to/out/motion/libmotion.a target/release/wosnext
"""
import re
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
MOTION = ROOT / 'motion'
MOVER = MOTION / 'mover'
COLLISION = ROOT / '.local/fte-collision'
LOCAL = 'adapter tick runtime triggers vbsp props'.split()
FORBIDDEN = {'pm_source', 'pmove', 'pm_mover'}


def check(ok, message):
    if not ok:
        raise SystemExit(message)


def symbols(path, *flags):
    lines = subprocess.check_output(['nm', *flags, path], text=True).splitlines()
    return {s.split()[-1] for s in lines if len(s.split()) >= 2}


def dependencies(out):
    subprocess.run(['make', '-s', '-C', MOTION, 'verify'], check=True)
    solver = set(MOVER.glob('*.c'))
    subset = set(COLLISION.rglob('*.c'))
    allowed = {p for p in MOTION.glob('*.h')} | {ROOT / 'bridge.h'}
    allowed.update(MOTION / (name + '.c') for name in LOCAL)
    allowed.update(p for p in COLLISION.rglob('*') if p.is_file())
    allowed.update(MOVER.iterdir())
    # The plugin implementation files are included by the local BSP/prop adapters.
    sources = solver | {p for p in subset if p.parent.name == 'common' or p.name == 'mod_phy.c'}
    sources.update(MOTION / (name + '.c') for name in LOCAL)
    used = set()
    for source in sources:
        name = source.stem
        dep = (out / (name + '.d')).read_text().replace('\\\n', ' ').splitlines()[0]
        target, tokens = dep.split(':', 1)
        # GCC quotes whitespace in make dependency targets, including OUT_DIR.
        target = target.replace(r'\ ', ' ')
        obj = out / (name + '.o')
        check(obj.is_file() and (MOTION / target).resolve() == obj, f'wrong object for {name}')
        files = {(MOTION / token).resolve() for token in tokens.split()}
        check(source in files and not files - allowed, f'unexpected inputs to {name}: {files - allowed}')
        if source in solver:
            check(MOVER / 'mover.h' in files and all(p.parent == MOVER for p in files),
                  f'{name} is not standalone')
        used.update(files)
    check(not (set(MOVER.iterdir()) | subset) - used, 'unused pinned motion source')
    # pmove.h is the shared FTE collision interface, not the movement implementation.
    check(not any(p.suffix == '.c' and p.stem in FORBIDDEN for p in used), 'old solver input')
    print(f'PASS {len(solver)} standalone mover units, {len(sources)} compiler dependency lists')


def main(archive, game):
    out = archive.parent
    dependencies(out)
    check(subprocess.check_output(['ar', 't', archive]).splitlines() == [b'motion.o'],
          'unexpected archive member')
    check(subprocess.check_output(['ar', 'p', archive, 'motion.o']) == (out / 'motion.o').read_bytes(),
          'archive does not match its object')
    api = set(re.findall(r'\b(motion_[a-z_]+)\s*\(', (ROOT / 'bridge.h').read_text()))
    check(symbols(archive, '-g', '--defined-only') == api, 'motion ABI changed')
    check('Mover_Tick' in symbols(out / 'tick.o', '-u'), 'missing call to Mover_Tick')
    check('Mover_Tick' in symbols(out / 'mover_tick.o', '--defined-only'), 'missing mover implementation')
    # Inspect symbols, not arbitrary bytes: the recorder field "pmsrcver=" is still valid input.
    for path in (archive, game):
        names = symbols(path, '-a')
        check('Mover_Tick' in names, f'{path}: missing mover (or already stripped)')
        bad = {s for s in names if s.startswith(('PMSrc', 'PM_PlayerMove', 'PMMover'))
               or s in {name + '.c' for name in FORBIDDEN}}
        check(not bad, f'{path}: old mover symbols {bad}')
    print(f'PASS {len(api)} ABI exports, Mover_Tick linked, no legacy mover symbols')


if __name__ == '__main__':
    check(len(sys.argv) == 3, __doc__)
    main(*(Path(arg).resolve(strict=True) for arg in sys.argv[1:]))

# SPDX-License-Identifier: GPL-2.0-or-later
"""Build a private copy of the reviewed motion sources. Never patch the checkout."""
import hashlib
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def check_file(path, expected):
    # The full-index git diffs pin both ends of every edit, including the mover
    # manifest. No git index, repository metadata or external source is needed.
    data = path.read_bytes()
    blob = b'blob %d\0' % len(data) + data
    if hashlib.sha1(blob).hexdigest() != expected:
        raise SystemExit(f'Surf trial: {path.name} changed; review and refresh the overlay')


def prepare(out):
    files = [Path('bridge.h'), Path('motion/Makefile'), Path('motion/mover.sha256')]
    for sub in ('motion', 'motion/mover', 'motion/collision', 'motion/arena'):
        files.extend(p.relative_to(ROOT) for p in (ROOT / sub).iterdir() if p.suffix in ('.c', '.h'))
    with tempfile.TemporaryDirectory(prefix='surf-trial-') as temp:
        work = Path(temp)
        for name in files:
            dest = work / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes((ROOT / name).read_bytes().replace(b'\r\n', b'\n'))
        for layer in ('mover', 'contacts', 'practice'):
            patch = (HERE / (layer + '.patch')).read_bytes().replace(b'\r\n', b'\n')
            edits = re.findall(rb'^diff --git a/(\S+) b/\1\nindex ([0-9a-f]{40})\.\.([0-9a-f]{40}) 100644$', patch, re.M)
            if not edits or len(edits) != patch.count(b'diff --git '):
                raise SystemExit('Expected full-index edits to existing files only')
            for path, before, _ in edits:
                name = Path(path.decode())
                if name not in files:
                    raise SystemExit(f'Unexpected trial source: {name}')
                check_file(work / name, before.decode())
            subprocess.run(['patch', '-s', '-p1', '--batch', '--fuzz=0'], input=patch, cwd=work, check=True)
            for path, _, after in edits:
                check_file(work / path.decode(), after.decode())
        for name in files:
            dest = out / name
            data = (work / name).read_bytes()
            if not dest.is_file() or dest.read_bytes() != data:
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(data)


if __name__ == '__main__':
    prepare(Path(sys.argv[1]))

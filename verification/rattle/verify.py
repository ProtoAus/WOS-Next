#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Optional x86-64 Linux proof check. No downloads, Cargo hooks or shared caches."""
import argparse
import hashlib
import importlib
from pathlib import Path
import re
import resource
import subprocess
import tarfile
import tempfile

BINARY = 'f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0'
SOURCE = '4e5d430bc3da0ac290af65d97899923e08cb2941e95258d198666c8b752446f0'
LIBRARIES = '7687711a4d6877d1e9086934145c6e92cda9b10fcd5c7fcdbdb13c5b9ca1f985'


def check_digest(path, expected):
    with path.open('rb') as f:
        if hashlib.file_digest(f, 'sha256').hexdigest() != expected:
            raise SystemExit(f'Wrong Rattle input: {path.name}')


def prepare(archive, src):
    # Read only the libraries. Construct RattleCallTable from the source
    # distribution's locked model, following logic/linux/table/call_table.bzl.
    with tarfile.open(archive, 'r:gz') as tar:
        prefix = tar.next().name + '/'
        roots = ('rattle/logic/', 'rattle/bazel/', 'rattle/third_party/',
                 'antt/lib/', 'antt/port/', 'antt/third_party/')
        members = (m for m in tar if m.name.removeprefix(prefix).startswith(roots))
        tar.extractall(src, members=members, filter='data')
        tree = src / prefix
        table = tree / 'rattle/logic/linux/table'
        children = {}
        for line in (table / 'model.lock').read_text().splitlines():
            digest, origin = line.split()
            data = tar.extractfile(prefix + 'x86-model/' + origin).read()
            if data.startswith(b'-- Copyright '):
                data = re.sub(rb'\A(?:--[^\n]*\n)*?-- (?:SPDX-License-Identifier: |Modified by )[^\n]*\n',
                              b'', data, count=1)
            if hashlib.sha256(data).hexdigest() != digest:
                raise SystemExit('Unexpected locked model input')
            rel = Path(origin.split('/', 3)[3])
            path = table / 'src' / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(re.sub(r'(?<!\w)X86(?:User)?\.(?=[A-Z])', 'RattleCallTable.', data.decode()))
            parent = table / 'src'
            for part in rel.with_suffix('').parts:
                children.setdefault(parent, {})[f'pub mod {part}\n'] = None
                parent /= part
        for parent, lines in children.items():
            if not parent.with_suffix('.antt').exists():
                (parent / 'Lib.antt').write_text(''.join(lines))
        return tree


def logic_args(tree, work):
    # Same length-prefixed, NUL-separated inputs as bazel/hash_library.sh.
    libs = {'std': 'lib', 'native': 'lib/native', 'collections': 'port/collections',
            'seplogic': 'port/seplogic', 'reals': 'lib/reals', 'text': 'lib/native-text'}
    args = ['--threads', '1', '--logic-hashes', '/work/hashes']
    build = (tree / 'rattle/bazel/BUILD.bazel').read_text()
    lines = []
    for label, name in re.findall(r'"//(antt:[^"]+|logic/[^"]+)": "(\w+)"', build):
        path = ('antt/' + libs[name] if label.startswith('antt:') else 'rattle/' + label) + '/src'
        files = sorted((tree / path).rglob('*.antt'), key=str)
        data = b''.join(f.read_bytes() + b'\0' for f in files)
        digest = hashlib.sha256(len(data).to_bytes(8, 'little') + data).hexdigest()
        lines.append(' '.join([name, digest, *(str(f.relative_to(tree / path)) for f in files)]))
        args.extend(['--logic', f'{name}=/src/{path}'])
    manifest = work / 'hashes'
    manifest.write_text('\n'.join(lines) + '\n')
    check_digest(manifest, LIBRARIES)
    return args


def proof_terms(function, log):
    # Only goal *names* come from the checker. No admitted goals or generated
    # assumptions. AnTT must discharge the original obligations with grind_qf.
    names = re.findall(r'^    goal ([\w-]+), line', log, re.M)
    if 'has goals' not in log or not names or len(set(names)) != len(names):
        raise SystemExit('Unexpected goal discovery:\n' + log[:2000])
    goals = [function + '-' + name for name in names]
    lines = ['from RattleGenerated.Prelude use ThisTarget',
             'mod proofs ⦃this_target : ThisTarget⦄ where']
    lines.extend(f'from Rattle.lab.crate.needs use {g}-goal' for g in goals)
    for g in goals:
        lines.extend([f'pub {g} {{𝓁}} : {g}-goal {{𝓁}}', f'{g} known = grind_qf'])
    return '\n'.join(lines) + '\n', len(goals)


def verify(root, binary, archive, checks):
    check_digest(binary, BINARY)
    check_digest(archive, SOURCE)
    tree = prepare(archive, root)
    work, proof = root / 'work', root / 'proof'
    work.mkdir()
    proof.mkdir()
    logic = logic_args(tree, work)
    command = ['nice', '-n', '15', 'bwrap', '--unshare-all', '--die-with-parent',
               '--new-session', '--clearenv', '--ro-bind', binary, '/rattle',
               '--ro-bind', tree, '/src', '--ro-bind', proof, '/proof',
               '--bind', work, '/work', '--dev', '/dev', '--proc', '/proc',
               '--tmpfs', '/tmp', '--chdir', '/work', '--', '/rattle']

    def run(step, output, *args, failure=False):
        result = subprocess.run([*command, step, '--output', output, *logic, *args],
                                capture_output=True, text=True, timeout=240)
        log = result.stdout + result.stderr
        if result.returncode != int(failure) or 'axiom' in log.lower():
            raise SystemExit(f'{step} {output} exited {result.returncode}:\n{log[:2500]}')
        return log

    print('Checking pinned logic...', flush=True)
    run('logic', 'checked', '--crate-name', 'logic')
    logic.extend(['--checked-logic', 'checked', '--crate-name', 'lab'])
    for name, function, source, reject in checks:
        path = proof / (name + '.rt')
        path.write_text(source)
        src = '/proof/' + path.name
        log = run('theorem', name + '.needs', src, failure=True)
        terms, count = proof_terms(function, log)
        (proof / 'Lib.antt').write_text(terms)
        theorem = name + '.theorem'
        log = run('theorem', theorem, '--antt', 'Lib.antt=/proof/Lib.antt', src,
                  failure=reject is not None)
        if reject is None:
            run('typing', name + '.typed', theorem)
            print(f'PASS {name}: {count} goals + typing', flush=True)
        else:
            # A tool failure or an unrelated false postcondition is not a pass.
            clauses = set()
            for diagnostic in log.split('error:'):
                match = re.search(rf'{function}-(returns[\w-]*) known = grind_qf', diagnostic)
                if match and 'The hypotheses hold, and the goal fails' in diagnostic:
                    goal = match[1]
                    clauses.add(int(goal.split('unnamed-')[-1]) if 'unnamed-' in goal else 1)
            if reject not in clauses:
                raise SystemExit(f'Missing counterexample for {name} clause {reject}:\n{log[:2000]}')
            print(f'REJECT {name}: counterexample for clause {reject}', flush=True)


SUITES = ('story', 'events', 'saves', 'clock', 'surflab', 'rewind', 'visibility', 'rooms', 'textures', 'finder', 'landing')


def collect(suites):
    # Give every case its own files, even when two suites both use 'credit'.
    # Never report success on a missing suite, an empty suite or controls alone.
    checks = []
    for suite in suites:
        batch = list(importlib.import_module(suite).cases())
        names = [case[0] for case in batch]
        if len(set(names)) != len(names) or not all(re.fullmatch(r'[a-zA-Z0-9_]+', n) for n in names):
            raise SystemExit(f'{suite}: expected unique, nonempty case names')
        if not any(c[3] is None for c in batch) or not any(c[3] is not None for c in batch):
            raise SystemExit(f'{suite}: expected both a proof and a negative control')
        checks.extend((f'{suite}_{name}', *case) for name, *case in batch)
    return checks


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rattle', required=True, type=Path, help='pinned preview executable')
    parser.add_argument('--source', required=True, type=Path, help='matching source tar.gz')
    parser.add_argument('suite', nargs='?', default='story', choices=(*SUITES, 'all'))
    opts = parser.parse_args()
    checks = collect(SUITES if opts.suite == 'all' else (opts.suite,))
    resource.setrlimit(resource.RLIMIT_AS, (6 << 30, 6 << 30))
    resource.setrlimit(resource.RLIMIT_STACK, (64 << 20, 64 << 20))
    resource.setrlimit(resource.RLIMIT_FSIZE, (512 << 20, 512 << 20))
    with tempfile.TemporaryDirectory(prefix='wos-rattle-') as temp:
        verify(Path(temp), opts.rattle.resolve(), opts.source.resolve(), checks)
    accepted = sum(c[3] is None for c in checks)
    print(f'Verified {accepted} proofs and {len(checks) - accepted} negative controls.')

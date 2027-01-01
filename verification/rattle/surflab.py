# SPDX-License-Identifier: GPL-2.0-or-later
"""Read the same integer decisions compiled by the offline stage analyser."""
from pathlib import Path

SRC = Path(__file__).resolve().parents[2] / 'tools/surflab/src'

VIABLE = '''
    requires { 0 < best }
    ensures { result ≡ true → zero < next }
    ensures { result ≡ true → next < zero + best }
    ensures { zero < next → next < zero + best → result ≡ true }
'''
PAIRED = '''
    ensures { result ≡ true → 12 ≤ first }
    ensures { result ≡ true → first + 24 ≤ second }
    ensures { result ≡ true → second + 12 ≤ end }
    ensures { result ≡ true → second + 24 ≤ first + 204 }
    ensures { 12 ≤ first → first + 24 ≤ second → second + 12 ≤ end → second + 24 ≤ first + 204 → result ≡ true }
'''


def decision(file, name, contract, controls):
    rust = (SRC / file).read_text()
    # Each module contains one decision followed by its Rust boundary tests.
    code, marker, _ = rust.partition('#[cfg(test)]')
    head, brace, body = code[code.index('pub fn '):].strip().partition(' {')
    if not marker or not brace or not head.startswith(f'pub fn {name}(') or code.count('fn ') != 1:
        raise SystemExit(f'Review SurfLab extraction: {name}')
    source = '#[total]\n' + head + contract + '{' + body + '\n'
    yield name, name, source, None
    for case, old, new, clause in controls:
        if body.count(old) != 1:
            raise SystemExit(f'Review SurfLab mutation: {case}')
        yield case, name, source.replace(old, new), clause


def cases():
    yield from decision('cutoff.rs', 'viable', VIABLE, [
        ('accept_tie', 'next - zero < best', 'next - zero <= best', 2),
        ('miss_tick', 'next - zero < best', 'next - zero < best - 1', 3),
    ])
    yield from decision('window.rs', 'paired', PAIRED, [
        ('overlap', '>= 24', '>= 23', 2),
        ('truncated', 'end - second >= 12', 'end - second >= 11', 3),
        ('over_budget', '<= 180', '<= 181', 4),
        ('deny_adjacent', '>= 24', '> 24', 5),
    ])

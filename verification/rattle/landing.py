# SPDX-License-Identifier: GPL-2.0-or-later
"""Landing slabs: exact row, high clamp and separation of the three axes."""
from pathlib import Path
import re

SRC = Path(__file__).resolve().parents[2] / 'tools/surflab/src/atlas/evidence/start/solve/landing.rs'


def cases():
    text = SRC.read_text()
    for check in ('const SLABS: usize = 272;', 'const MARGIN: f64 = 4096.;',
                  'let lo = bucket(axis, f.lo[axis] - MARGIN);',
                  'let hi = bucket(axis, f.hi[axis] + MARGIN);',
                  'let start = bucket(i, pos[i]) * words;',
                  'row(axis, (x / 512. + 136.) as usize)',
                  'for r in lo..=hi {', '3 * SLABS * words', 'x[word] & y[word] & z[word]'):
        if text.count(check) != 1:
            raise SystemExit(f'Review landing index at {check}')
    rows = re.findall(r'^(fn row\([^{}]+\) -> usize) (\{\n[^\n]+\n[^\n]+\n\})$', text, re.M)
    if len(rows) != 1:
        raise SystemExit('Review landing row after Rust changes')
    signature, body = rows[0]
    body = body.replace('SLABS', '272')
    rule = f'''#[total]
pub {signature}
    requires {{ axis < 3 }}
    ensures {{ axis * 272 ≤ result }}
    ensures {{ result < axis * 272 + 272 }}
    ensures {{ cell < 272 → result ≡ axis * 272 + cell }}
    ensures {{ 272 ≤ cell → result ≡ axis * 272 + 271 }}
{body}
'''
    yield 'row', 'row', rule, None
    for name, old, new, clause in [
            ('off_by_one', 'cell < 272', 'cell <= 272', 2),
            ('lost_first', '{ cell }', '{ 1 }', 3),
            ('wrap_last', '272 - 1', '0', 4)]:
        if body.count(old) != 1:
            raise SystemExit(f'Review landing mutation: {name}')
        yield name, 'row', rule.replace(body, body.replace(old, new)).replace('usize', 'u32'), clause

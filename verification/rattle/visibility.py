# SPDX-License-Identifier: GPL-2.0-or-later
"""Check the row key used when reusing visibility across camera turns."""
from pathlib import Path
import re

SRC = Path(__file__).resolve().parents[2] / 'src'


def cases():
    selection = (SRC / 'scene/selection.rs').read_text()
    loading = (SRC / 'loading.rs').read_text()
    for source, fragment in [(selection, 'let row = row_key(eye, vis.len() as i32);'),
                             (selection, 'if self.row == Some(row)'),
                             (loading, 'if n > 32768 {'),
                             (loading, 'eye >= vis.count')]:
        if source.count(fragment) != 1:
            raise SystemExit(f'Review visibility check at {fragment}')
    matches = re.findall(r'^(fn row_key\([^{}]+\) -> i32) (\{\n[^\n]+\n\})$', selection, re.M)
    if len(matches) != 1:
        raise SystemExit('Review visibility row key')
    signature, body = matches[0]
    key = f'''#[total]
pub {signature}
    requires {{ pos 0 ≤ℤ rows }}
    requires {{ rows ≤ℤ pos 32768 }}
    ensures {{ pos 0 ≤ℤ eye → eye <ℤ rows → result ≡ eye }}
    ensures {{ eye <ℤ pos 0 → result ≡ (pos 0 -ℤ pos 1) }}
    ensures {{ rows ≤ℤ eye → result ≡ (pos 0 -ℤ pos 1) }}
{body}
'''
    yield 'row', 'row_key', key, None
    for name, old, new, clause in [('hide_zero', 'eye >= 0', 'eye > 0', 1),
                                   ('alias_solid', 'else { -1 }', 'else { 0 }', 2),
                                   ('past_end', 'eye < rows', 'eye <= rows', 3)]:
        if body.count(old) != 1:
            raise SystemExit(f'Review visibility mutation: {name}')
        yield name, 'row_key', key.replace(old, new), clause

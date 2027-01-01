# SPDX-License-Identifier: GPL-2.0-or-later
"""One half-open interval for live missions, replay discovery and retention."""
from pathlib import Path
import re

SRC = Path(__file__).resolve().parents[2] / 'src'


def cases():
    board = (SRC / 'play/board.rs').read_text()
    browser = SRC / 'console/browser'
    # Caller checks signal drift; the proof concerns the expression itself.
    for text, call in [(board, 'in_window(r.time.at, week, week + WEEK)'),
                       ((browser / 'story.rs').read_text(), 'in_window(at, from, to)'),
                       ((browser / 'story/next.rs').read_text(), 'board::in_window(time.at, week, week + WEEK)')]:
        if text.count(call) != 1:
            raise SystemExit(f'Review event window caller: {call}')
    matches = re.findall(r'^(pub fn in_window\([^{}]+\) -> bool) (\{\n    [^{}\n]+\n\})$', board, re.M)
    if len(matches) != 1:
        raise SystemExit('Review the event window signature or body')
    signature, body = matches[0]
    rule = f'''#[total]
{signature}
    ensures {{ result ≡ true → start ≤ at }}
    ensures {{ result ≡ true → at < end }}
    ensures {{ start ≤ at → at < end → result ≡ true }}
{body}
'''
    yield 'window', 'in_window', rule, None
    # Replacing either endpoint must yield an actual counterexample.
    yield 'late', 'in_window', rule.replace('at < end\n}', 'at <= end\n}'), 2
    yield 'miss_start', 'in_window', rule.replace('start <= at', 'start < at'), 3

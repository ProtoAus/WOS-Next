# SPDX-License-Identifier: GPL-2.0-or-later
"""Check the shared WSR6 map-chat and rider-visibility decision."""
from pathlib import Path
import re

SRC = Path(__file__).resolve().parents[2] / 'rooms/src'


def cases():
    src = (SRC / 'directory.rs').read_text()
    rules = re.findall(r'^(fn share_map\([^{}]+\) -> bool) (\{\n    [^{}\n]+\n\})$', src, re.M)
    if len(rules) != 1:
        raise SystemExit('Review the share_map rule or its extraction')
    for path, expression in (
        ('directory.rs', 'share_map(self.epoch,other.epoch,self.map==other.map,self.build==other.build,)'),
        ('relay.rs', 'kind==SAY&&room.directory&&!from.activity.same_map(&p.activity)'),
        ('relay/fanout.rs', '||!to.activity.same_map(&from.activity)'),
    ):
        if ''.join((SRC / path).read_text().split()).count(expression) != 1:
            raise SystemExit(f'Review map isolation in {path}')
    signature, body = rules[0]
    rule = f'''#[total]
pub {signature}
    ensures {{ sender ≡ 0 → result ≡ false }}
    ensures {{ viewer ≡ 0 → result ≡ false }}
    ensures {{ same_name ≡ false → result ≡ false }}
    ensures {{ same_build ≡ false → result ≡ false }}
    ensures {{ 0 < sender → 0 < viewer → same_name ≡ true → same_build ≡ true → result ≡ true }}
{body}
'''
    yield 'same_map', 'share_map', rule, None
    yield 'show_lobby', 'share_map', rule.replace('viewer != 0 && ', ''), 2
    yield 'wrong_bsp', 'share_map', rule.replace(' && same_build', ''), 4
    yield 'sync_counters', 'share_map', rule.replace('sender != 0', 'sender == viewer && sender != 0'), 5

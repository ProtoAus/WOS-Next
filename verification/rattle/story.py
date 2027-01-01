# SPDX-License-Identifier: GPL-2.0-or-later
"""Contracts on two small functions shared by Rust and the Rattle dialect."""
from pathlib import Path
import re

STORY = Path(__file__).resolve().parents[2] / 'src/console/browser/story'

# The wire decoder rejects zero timestamps. The resolving mark may be
# shared across tabs; an unresolved sibling must not hinder a first link.
FRESH = '''
    requires { 0 < incoming }
    ensures { result ≡ true → here ≤ incoming }
    ensures { result ≡ true → changed ≡ true → resolved ≡ true → other ≤ incoming }
    ensures { here ≤ incoming → other ≤ incoming → result ≡ true }
    ensures { here ≤ incoming → changed ≡ false → result ≡ true }
    ensures { here ≤ incoming → resolved ≡ false → result ≡ true }
'''

# The largest local book has six missions worth three trophies each.
# The prior total already contains the previous contribution of this mission.
TOTAL = '''
    requires { previous ≤ total }
    requires { previous ≤ earned }
    requires { earned ≤ 3 }
    requires { total ≤ 18 }
    ensures { result + previous ≡ total + earned }
    ensures { total ≤ result }
    ensures { previous ≡ earned → result ≡ total }
'''


def rule(file, name, contract):
    # Only simple top-level expression functions, no macros or nested blocks.
    # Preserve the signature and executable expression verbatim. Reject drift.
    rust = (STORY / file).read_text()
    matches = re.findall(rf'^(fn {name}\([^{{}}]*\) -> \w+) ({{\n    [^{{}}\n]+\n}})$', rust, re.M)
    if len(matches) != 1:
        raise SystemExit(f'Review extraction of {name} after Rust changes')
    signature, body = matches[0]
    return f'#[total]\npub {signature}{contract}{body}\n'


def mutate(source, old, new):
    if source.count(old) != 1:
        raise SystemExit('Update negative controls for the new Rust expression')
    return source.replace(old, new)


def cases():
    fresh = rule('public.rs', 'fresh', FRESH)
    total = rule('next.rs', 'updated_total', TOTAL)
    yield 'fresh', 'fresh', fresh, None
    yield 'credit', 'updated_total', total, None
    # Change exactly one rule. Each must fail the specified postcondition.
    yield 'old_guard', 'fresh', mutate(fresh, 'incoming >= other', 'true'), 2
    yield 'block_link', 'fresh', mutate(fresh, '!resolved || ', ''), 5
    yield 'reject_tie', 'fresh', mutate(fresh, 'incoming >= here', 'incoming > here'), 3
    # With usize, grind_qf proves the real expression but an opaque Target
    # prevents it from *certifying* a counterexample. Run the paired negative
    # control separately at a fixed width, never instead of the usize proof.
    fixed = total.replace('usize', 'u32')
    yield 'bounded_credit', 'updated_total', fixed, None
    yield 'double_count', 'updated_total', mutate(fixed, '(earned - previous)', 'earned'), 1

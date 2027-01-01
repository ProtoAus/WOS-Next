# SPDX-License-Identifier: GPL-2.0-or-later
"""Texture admission: preserve the payload and handle caps without wasting an exact fit."""
from pathlib import Path
import re

VIDEO = Path(__file__).resolve().parents[2] / 'src/video'


def cases():
    cache = (VIDEO / 'cache.rs').read_text()
    matches = re.findall(r'^(fn fits\([^{}\n]+\) -> bool) (\{\n    [^{}\n]+\n\})$', cache, re.M)
    if len(matches) != 1:
        raise SystemExit('Review texture budget predicate after Rust changes')
    # Guard against caller drift; these checks do not prove submission or IO.
    for text, steps in [(cache, ['if bytes == 0 || bytes > self.limit {',
                                 'while !fits(self.used, self.entries.len(), bytes, self.limit) {',
                                 'self.used += bytes;']),
                        ((VIDEO / 'residency.rs').read_text(),
                         ['gpu_ready(', '"level upload failed",', 'batch.publish(&mut self.cache, &images);'])]:
        for step in steps:
            if text.count(step) != 1:
                raise SystemExit(f'Review texture admission order at {step}')
            text = text.partition(step)[2]
    signature, body = matches[0]
    rule = f'''#[total]
pub {signature}
    requires {{ 0 < bytes }}
    requires {{ bytes ≤ limit }}
    requires {{ used ≤ limit }}
    requires {{ count ≤ 4096 }}
    ensures {{ result ≡ true → count + 1 ≤ 4096 }}
    ensures {{ result ≡ true → used + bytes ≤ limit }}
    ensures {{ count < 4096 → used + bytes ≤ limit → result ≡ true }}
{body}
'''
    yield 'budget', 'fits', rule, None
    # Certify counterexamples at a concrete width in addition to the usize proof.
    fixed = rule.replace('usize', 'u32')
    yield 'fixed_budget', 'fits', fixed, None
    for name, old, new, clause in [
            ('extra_slot', 'count < 4096', 'count <= 4096', 1),
            ('forget_charge', 'used <= limit - bytes', 'used <= limit', 2),
            ('waste_exact', 'used <= limit - bytes', 'used < limit - bytes', 3)]:
        if body.count(old) != 1:
            raise SystemExit(f'Review texture mutation {name}')
        yield name, 'fits', fixed.replace(body, body.replace(old, new)), clause

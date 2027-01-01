# SPDX-License-Identifier: GPL-2.0-or-later
"""The native inactive-slot rule and a model of one interrupted replacement."""
from pathlib import Path
import re

WRITER = Path(__file__).resolve().parents[2] / 'src/play/record/writer.rs'

# 0: before staging; 1: recording replaced; 2: header renamed, not synced;
# 3+: header durable, old recording may be gone. Phase 2 permits either header.
# A retry's prediction is deliberately unconstrained. The live header, not
# the last request, determines what the next write must leave untouched.
PAIR = '''#[total]
pub fn paired(live_b: bool, queued_b: bool, phase: u8, see_new: bool) -> bool
    requires { phase < 2 → see_new ≡ false }
    requires { 3 ≤ phase → see_new ≡ true }
    ensures { result ≡ true }
{
    let has_tape = true;
    let target_b = EXPRESSION;
    let old_intact = (phase < 1 || target_b != live_b) && phase < 3;
    let new_intact = phase >= 1 && (phase < 3 || target_b != live_b);
    (!see_new && old_intact) || (see_new && new_intact)
}
'''


def cases():
    rust = WRITER.read_text()
    matches = re.findall(r'^(fn stage_on_b\(has_tape: bool, live_b: bool\) -> bool) '
                         r'\{\n    ([^{}\n]+)\n\}$', rust, re.M)
    if len(matches) != 1:
        raise SystemExit('Review the recording-slot rule after Rust changes')
    signature, expr = matches[0]
    # These checks flag protocol drift for review; they do not prove IO.
    steps = ['let previous = s.publication.current(&path)?;',
             's.head.spare = stage_on_b(previous.is_some(), previous.unwrap_or(false));',
             'run.write(&tape)?;', 'file::settle(&s.dir)?;',
             'save::write(&path, &s.map, &s.head, &s.line)?;',
             's.publication.published(&path, &s.head)?;', 'file::settle(&s.dir)?;',
             'if let Some(spare) = previous {', 'change(&gone, || remove(&gone))']
    body = rust.partition('fn save(mut s: ToSave)')[2].partition('\n}')[0]
    for step in steps:
        _, found, body = body.partition(step)
        if not found:
            raise SystemExit(f'Review save ordering at {step}')
    slot = f'''#[total]
pub {signature}
    ensures {{ has_tape ≡ false → result ≡ false }}
    ensures {{ has_tape ≡ true → live_b ≡ false → result ≡ true }}
    ensures {{ live_b ≡ true → result ≡ false }}
{{
    {expr}
}}
'''
    yield 'slot', 'stage_on_b', slot, None
    pair = PAIR.replace('EXPRESSION', expr)
    yield 'pair', 'paired', pair, None
    yield 'queued_slot', 'paired', PAIR.replace('EXPRESSION', 'queued_b'), 1
    yield 'early_cleanup', 'paired', pair.replace('&& phase < 3;', '&& phase < 2;'), 1

# SPDX-License-Identifier: GPL-2.0-or-later
"""Protect the live clock, even when the viewer would show the previous try."""
from pathlib import Path
import re

SRC = Path(__file__).resolve().parents[2] / 'src'


def cases():
    viewer = (SRC / 'play/watch/again.rs').read_text()
    rule = re.findall(r'^(fn confirm_rewind\([^{}]+\) -> bool) (\{\n    [^{}\n]+\n\})$',
                      viewer, re.M)
    if len(rule) != 1:
        raise SystemExit('Review the rewind warning signature or body')
    signature, body = rule[0]
    entry = viewer.partition('fn rewind_key(')[2].partition('fn go_back_in(')[0]
    for text in ('let a = course.attempt();',
                 'let [clean, stage_clean] = a.kinds().map(|k| k == Kind::Clean);',
                 'if confirm_rewind(a.running(), clean, stage_clean, sure) {'):
        if entry.count(text) != 1:
            raise SystemExit(f'Review the live rewind check: {text}')
    prompt = f'''#[total]
pub {signature}
    ensures {{ running ≡ true → clean ≡ true → confirmed ≡ false → result ≡ true }}
    ensures {{ running ≡ true → stage_clean ≡ true → confirmed ≡ false → result ≡ true }}
    ensures {{ confirmed ≡ true → result ≡ false }}
    ensures {{ running ≡ false → result ≡ false }}
    ensures {{ clean ≡ false → stage_clean ≡ false → result ≡ false }}
{body}
'''
    yield 'confirm', 'confirm_rewind', prompt, None
    # Deliberately reintroduce dependence on which recording opens first.
    previous = prompt.replace('running: bool', 'showing_live: bool, running: bool')
    previous = previous.replace('running &&', 'showing_live && running &&')
    yield 'previous_try', 'confirm_rewind', previous, 1
    yield 'ignore_stage', 'confirm_rewind', prompt.replace('(clean || stage_clean)', 'clean'), 2

    # Model the order of the two independent clocks separately. The checked
    # Rust expression uses Kind::max; 0/1/2 mean clean/segmented/practice.
    course = (SRC / 'course.rs').read_text()
    saves = (SRC / 'play/saves.rs').read_text()
    kinds = re.search(r'pub enum Kind \{([^}]+)\}', course)
    if not kinds or re.findall(r'^    (\w+),$', kinds[1], re.M) != ['Clean', 'Segmented', 'Practice']:
        raise SystemExit('Review the order of timer classifications')
    if saves.count('std::array::from_fn(|i| saved.kinds()[i].max(flown.kinds()[i]))') != 1:
        raise SystemExit('Review saved and replayed clock classification')
    strict = '''#[total]
pub fn restore(saved: u8, flown: u8) -> u8
    requires { saved ≤ 2 }
    requires { flown ≤ 2 }
    ensures { saved ≤ result }
    ensures { flown ≤ result }
    ensures { flown ≤ saved → result ≡ saved }
    ensures { saved ≤ flown → result ≡ flown }
{
    if saved > flown { saved } else { flown }
}
'''
    yield 'restore', 'restore', strict, None
    yield 'lose_saved_kind', 'restore', strict.replace('if saved > flown { saved } else { flown }', 'flown'), 1

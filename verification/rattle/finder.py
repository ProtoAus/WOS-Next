# SPDX-License-Identifier: GPL-2.0-or-later
"""Time outside the stage clock and positive gains over matched intervals."""
from surflab import decision

GAP = '''
    requires { 0 < timed }
    requires { previous + timed ≤ end }
    ensures { result + previous + timed ≡ end }
    ensures { result < end }
'''

GAIN = '''
    requires { a0 < a1 }
    requires { b0 < b1 }
    ensures { a1 + b0 ≤ b1 + a0 → result ≡ 0 }
    ensures { b1 + a0 < a1 + b0 → result + b1 + a0 ≡ a1 + b0 }
    ensures { result < a1 - a0 }
'''


def cases():
    yield from decision('bin/finder/gap.rs', 'gap', GAP, [
        ('omit_previous', 'end - previous - timed', 'end - timed', 1),
        ('omit_timed', 'end - previous - timed', 'end - previous', 1),
    ])
    yield from decision('bin/finder/gain.rs', 'gain', GAIN, [
        ('whole_reference', 'let reference = a1 - a0;', 'let reference = a1;', 1),
        ('whole_other', 'let other = b1 - b0;', 'let other = b1;', 2),
    ])

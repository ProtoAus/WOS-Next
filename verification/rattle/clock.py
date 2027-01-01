# SPDX-License-Identifier: GPL-2.0-or-later
"""Fixed-point input: an inductive budget across any number of event splits."""
from pathlib import Path

SRC = Path(__file__).resolve().parents[2] / 'src'

# For e wall nanoseconds used, n successful ticks and p fixed-point units:
# n*T + p < T + e*M. A normalized carry establishes this at e=n=0.
# Each credit is bounded by d*M because speed() clamps to 5x. We model the
# product as a bounded input to keep the proof linear, not a float conversion.
T, M, LIMIT = 15_000_000_000_000, 5_000_000, 250_000_000
BUDGET = f'''
    requires {{ e ≤ {LIMIT} }}
    requires {{ n * {T} + p < {T} + e * {M} }}
'''
CREDIT = f'''#[total]
pub fn credit(e: u64, n: u32, p: u64, d: u64, added: u64) -> u64{BUDGET}
    requires {{ e + d ≤ {LIMIT} }}
    requires {{ added ≤ d * {M} }}
    ensures {{ n * {T} + result < {T} + (e + d) * {M} }}
{{
    p + added
}}
'''
TICK = f'''#[total]
pub fn tick(e: u64, n: u32, p: u64) -> u32{BUDGET}
    requires {{ {T} ≤ p }}
    ensures {{ result * {T} + (p - {T}) < {T} + e * {M} }}
    ensures {{ result ≤ 84 }}
{{
    n + 1
}}
'''


def cases():
    rust = (SRC / 'input.rs').read_text()
    telemetry = (SRC / 'telemetry.rs').read_text()
    if 'pub const STEP: Duration = Duration::from_millis(15);' not in telemetry:
        raise SystemExit('Review input clock proof against new step')
    for text in ('const UNITS: u64 = 1_000_000;',
                 'const TICK: u64 = telemetry::STEP.as_nanos() as u64 * UNITS;',
                 'const LIMIT_NS: u64 = 250_000_000;',
                 'let clipped = self.cursor.max(end.saturating_sub(LIMIT_NS));',
                 't => t.clamp(self.cursor, end),',
                 'self.partial += (at - self.cursor) * scale;', 'self.cursor = at;',
                 'while self.partial >= TICK {', 'self.partial -= TICK;',
                 'frame.ticks += 1;',
                 '(c.num("host_timescale").clamp(0.01, 5.) as f64 * UNITS as f64).round() as u64'):
        if rust.count(text) != 1:
            raise SystemExit(f'Review input clock proof at {text}')
    yield 'credit', 'credit', CREDIT, None
    yield 'tick', 'tick', TICK, None
    yield 'extra_credit', 'credit', CREDIT.replace('p + added', 'p + added + 1'), 1
    yield 'miss_last_tick', 'tick', TICK.replace('result ≤ 84', 'result ≤ 83'), 2

// SPDX-License-Identifier: GPL-2.0-or-later
// All indices are zero-based, end-exclusive. A centre includes samples at [-12,+11].
// Two windows must not share observations; cap combined native rollout at 204 ticks.
pub fn paired(first: u32, second: u32, end: u32) -> bool {
    first >= 12
        && second >= first
        && second - first >= 24
        && second - first <= 180
        && end >= second
        && end - second >= 12
}

#[cfg(test)]
mod tests {
    use super::*;
    fn simple(a: u32, b: u32, end: u32) -> bool {
        let (x, y) = (i64::from(a), i64::from(b));
        x - 12 >= 0 && x + 12 <= y - 12 && y + 12 <= i64::from(end) && (y + 12) - (x - 12) <= 204
    }
    #[test]
    fn contacts_require_complete_nonoverlapping_windows() {
        for a in [
            0,
            1,
            11,
            12,
            13,
            47,
            998,
            59999,
            u32::MAX - 215,
            u32::MAX - 36,
            u32::MAX,
        ] {
            for b in [
                0,
                1,
                12,
                35,
                36,
                37,
                192,
                193,
                59990,
                u32::MAX - 12,
                u32::MAX,
            ] {
                for end in [0, 1, 47, 48, 49, 204, 205, 59999, u32::MAX] {
                    assert_eq!(paired(a, b, end), simple(a, b, end));
                }
            }
        }
        assert!(paired(12, 36, 48));
        assert!(!paired(12, 35, 48));
        assert!(paired(12, 192, 204));
        assert!(!paired(12, 193, 205));
        assert!(!paired(12, 36, 47));
    }
}

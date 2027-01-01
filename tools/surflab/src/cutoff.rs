// SPDX-License-Identifier: GPL-2.0-or-later
// `zero` is the index of departure. This is for strictly faster completions only.
// A fork cannot change departure. A restart or a broken clock invalidates the fork.
pub fn viable(zero: u32, next: u32, best: u32) -> bool {
    if next <= zero {
        return false;
    }
    next - zero < best
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edges() {
        for zero in [0, 1, 85, 59998, u32::MAX - 1, u32::MAX] {
            for next in [0, 1, 2, 85, 86, 87, 1088, 1089, 1090, 1091, 59999, u32::MAX] {
                for best in [0, 1, 2, 1005, 1006, u32::MAX] {
                    let delta = i64::from(next) - i64::from(zero);
                    assert_eq!(
                        viable(zero, next, best),
                        0 < delta && delta < i64::from(best)
                    );
                }
            }
        }
    }
}

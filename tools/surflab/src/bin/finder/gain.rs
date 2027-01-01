// SPDX-License-Identifier: GPL-2.0-or-later
// Time saved across two real intervals with matching stage boundaries.
#[expect(
    clippy::implicit_saturating_sub,
    reason = "show Rattle both arithmetic branches"
)]
pub fn gain(a0: u32, a1: u32, b0: u32, b1: u32) -> u32 {
    let reference = a1 - a0;
    let other = b1 - b0;
    if reference > other {
        reference - other
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disjoint_clocks_and_unsigned_limits() {
        assert_eq!(gain(6, 10, 40, 44), 0);
        assert_eq!(gain(0, 1, 0, u32::MAX), 0);
        assert_eq!(gain(0, u32::MAX, 5, 6), u32::MAX - 1);
        assert_eq!(gain(u32::MAX - 3, u32::MAX, 0, 2), 1);
    }
}

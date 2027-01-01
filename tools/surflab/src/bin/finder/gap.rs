// SPDX-License-Identifier: GPL-2.0-or-later
// The main clock keeps running through holds and retries. Zero elapsed stage
// time or an overlapping interval is not an observed stage line.
pub fn gap(previous: u32, end: u32, timed: u32) -> u32 {
    end - previous - timed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossing_and_long_hold() {
        assert_eq!(gap(10, 13, 3), 0);
        assert_eq!(gap(2, 10, 2), 6);
        assert_eq!(gap(0, u32::MAX, 1), u32::MAX - 1);
    }
}

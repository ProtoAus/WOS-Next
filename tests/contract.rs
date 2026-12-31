// SPDX-License-Identifier: GPL-2.0-or-later
//! The files around the movement decide what a recorded line of input gives.

#[test]
fn a_change_around_the_movement_is_a_decision() {
    let text = include_str!("../src/contract.txt");
    let noted = text.lines().find_map(|line| line.strip_prefix("sources "));
    let now = env!("COURSE_SOURCES");
    assert_eq!(
        noted.map(str::trim),
        Some(now),
        "\nsrc/contract.txt says what to do now. The new number is {now}\n"
    );
}

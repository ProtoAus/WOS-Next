// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{
    console::Console,
    course::{Kind, display_tests::fixture},
    play::{Game, board::tests::run},
    ui::panels::tests::preview,
};

#[test]
fn everything_stays_inside_the_window_at_every_size() {
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    g.course = Some(fixture());
    let runs = (0..40).map(|i| {
        let mut r = run(1_798_600_000 + i, 3000. + i as f64 * 77.7, Kind::Segmented);
        r.player = "WWWWWWWWWWWWWWWWWWWWWWWW".into();
        r
    });
    g.times.sample("surf_test", runs.collect());
    for size in [[1920., 1200.], [1280., 720.], [720., 480.], [600., 360.]] {
        let mut ui = preview();
        ui.resize(size);
        let mut c = Console::new("surf_test", false);
        c.resize(size);
        c.run("+showscores");
        c.board.segmented = true;
        c.board.sync(&g);
        assert_eq!(c.board.lines.len(), 40);
        // With its menu, opened in the last corner.
        c.board.lines[0].demoline = Some([0.3, 1., 0.35]);
        let [x, y, w, h] = c.board.panel;
        c.board.open_menu(0, [x + w, y + h]);
        assert!(c.board.menu.is_some());
        ui.board(&c.board, None, 0, [0.94, 15., 0.]);
        let [x, y, w, h] = c.board.panel;
        assert!(x + w <= size[0] && y + h <= size[1]);
        for q in &ui.verts {
            let inside = q[0] >= x - 1.
                && q[1] >= y - 1.
                && q[0] + q[2] <= x + w + 1.
                && q[1] + q[3] <= y + h + 1.;
            assert!(
                inside,
                "{size:?}: {:?} outside {:?}",
                &q[..4],
                c.board.panel
            );
        }
        assert!(ui.verts.len() > 380, "{size:?} {}", ui.verts.len());
    }
}

#[test]
fn ranked_rows_and_local_pb_fit_the_smallest_window() {
    use crate::console::board::{Line, Replay};
    let mut ui = preview();
    let mut c = Console::new("surf_test", false);
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    g.course = Some(fixture());
    c.board.has_ranked = true;
    ui.resize([600., 360.]);
    c.resize([600., 360.]);
    c.run("+showscores");
    let b = &mut c.board;
    b.sync(&g);
    assert!(b.ranked() && b.kinds.iter().all(|k| k[2] > 0.));
    b.lines.push(Line {
        replay: Replay::Ranked(50),
        recording: None,
        player: "W".repeat(64),
        avatar: Some("abc123def456".into()),
        time: "1193:02:47.295".into(),
        behind: "+1193:02:46".into(),
        parts: String::new(),
        date: Default::default(),
        playable: false,
        demoline: None,
    });
    b.list.n = 1;
    b.summary = "WOS ranked clean   /   WR 1:07.001   /   Top 50 of 200000   /   Local PB 3:27:18.542   /   F5 refresh".into();
    ui.board(
        b,
        Some(&crate::console::browser::Browser::new(false)),
        0,
        [0.94, 15., 0.],
    );
    assert!(!ui.verts.is_empty());
    for q in &ui.verts {
        assert!(
            q[0] >= -1. && q[1] >= -1. && q[0] + q[2] <= 601. && q[1] + q[3] <= 361.,
            "{:?}",
            &q[..4]
        );
    }
}

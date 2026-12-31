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
        ui.board(&c.board, 0, [0.94, 15., 0.]);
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

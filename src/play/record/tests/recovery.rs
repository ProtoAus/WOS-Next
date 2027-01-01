// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Console, Folder, Game, Hand, LIVE, LIVE_FILE, MOVER, Player, Run, game, walk};

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_crash_checkpoint_follows_a_rewind_or_load() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("branched");
    let live = dir.0.join("runs").join(LIVE_FILE);
    let mut g = game();
    let from = g.player.pos;
    g.course = Some(walk(from, from[0] + 50_000., "hall"));
    g.saves.open_in("surf_anubis", &dir.0.join("saves"));
    g.enable_history().unwrap();
    g.record.open("surf_anubis", false);
    g.record.dir = Some(dir.0.join("runs"));
    g.restart();
    let mut c = Console::new("surf_anubis", false);
    let mut hand = Hand::new(0);
    hand.play(&mut g, &mut c, 3.);
    g.save_command("sl_save", "1", false).unwrap();
    hand.play(&mut g, &mut c, 23.);
    g.save_command("sl_save", "2", false).unwrap();
    hand.play(&mut g, &mut c, 5.);
    g.record.writer.finish();
    let original = Run::read(&live).unwrap();
    let mut expect = original.ticks;
    for rewind in [true, false] {
        if rewind {
            g.rewind("4.5").unwrap();
        } else {
            g.save_command("sl_load", "2", false).unwrap();
        }
        let cut = g.record.kept_now(&g.player).unwrap().ticks;
        assert!(cut < expect && expect - cut < LIVE as u32);
        g.tick(&mut c);
        g.record.writer.finish();
        let replacement = Run::read(&live).unwrap();
        let end = replacement.snaps.last().unwrap();
        assert_eq!(replacement.cuts.last(), Some(&cut), "rewind={rewind}");
        assert_eq!(replacement.ticks, cut + 1);
        assert_eq!(end.player.pos, g.player.pos);
        let now = g.course.as_ref().unwrap().attempt();
        assert_eq!(end.local.attempt.unwrap().text(), now.text());
        assert_eq!(end.local.attempt.unwrap().kinds(), now.kinds());
        expect = replacement.ticks;
    }
    // No recovery file yet for a short run. Its old future must vanish too.
    g.save_command("sl_load", "1", false).unwrap();
    g.record.writer.finish();
    assert!(!live.exists());
}

#[test]
fn checkpoint_at_a_stage_boundary_includes_the_completed_split() {
    use crate::play::Spawn;
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("checkpoint-split");
    let mut c = Console::new("surf_test", false);
    let mut g = Game::spawn(Spawn::local(Player::default()));
    g.noclip = false;
    g.record.map = "surf_test".into();
    g.record.dir = Some(dir.0.clone());
    let mut course = walk([0.; 3], 420., "hall");
    let mut p = g.player;
    p.pos[0] = 100.;
    course.tick(&g.player, &p, 0.015);
    course.tick(&p, &p, 21.);
    course.at_best(super::Kind::Segmented);
    g.record.before = course.attempt();
    let mut tape = g.record.new_tape(
        super::Head {
            attempt: Some(course.attempt()),
            carried: Some([0.; 14]),
            ..Default::default()
        },
        false,
    );
    tape.cut(0, super::Item::Cut);
    tape.put(super::Item::Tick);
    g.record.tape = Some(tape);
    g.player.pos[0] = 210.;
    g.player.grounded = 1;
    course.tick(&p, &g.player, 0.015);
    assert_eq!(course.attempt().leg().1, 2);
    g.course = Some(course);
    g.record_result(&mut c);
    g.record.writer.finish();
    let file = Run::read(&dir.0.join(LIVE_FILE)).unwrap();
    let memory = g.record.kept_now(&g.player).unwrap();
    assert_eq!(memory.splits.len(), 1);
    assert_eq!(memory.splits[0].time.kind, super::Kind::Segmented);
    assert_eq!(memory.clean, memory.ticks);
    assert_eq!(file.splits, memory.splits);
    assert_eq!(file.clean, memory.clean);
}

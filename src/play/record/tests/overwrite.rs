// SPDX-License-Identifier: GPL-2.0-or-later
//! Real save commands, writer and readers, without a map or player data.
use super::{Folder, Game, Item, Job, Player, Said, interrupt, own, sample};
use crate::play::{
    Spawn,
    record::Tape,
    saves::{self, file},
};
use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

const MAP: &str = "surf_test";

fn game(root: &Path) -> Game {
    let mut g = Game::spawn(Spawn::local(Player::default()));
    g.saves.open_in(MAP, root);
    g
}

fn queue(g: &mut Game, serial: u8) {
    g.record.tape = Some(Tape::of(sample()));
    g.player.pos[0] = serial.into();
    g.save_command("sl_save", "1", false).unwrap();
}

fn receipt(g: &mut Game) -> bool {
    let Some(Said::Saved(ticket, result)) = g.record.writer.done() else {
        panic!("missing save receipt");
    };
    let ok = result.is_ok();
    g.saves.written(ticket, result);
    ok
}

fn check_pair(dir: &Path) -> file::Head {
    let h = file::head(&saves::path(dir, 1), MAP).unwrap();
    let path = saves::tape_path(dir, 1, h.spare);
    let t = Tape::read(&path, h.tape.unwrap()).expect("matching byte and tick counts");
    // All candidate recordings have equal sizes and ticks. Verify identity too.
    let items = t.run.items().unwrap();
    let Some(Item::Mark(_, pos, _)) = items.last() else {
        panic!("missing mark")
    };
    assert_eq!(h.player.pos, *pos, "wrong recording under {path:?}");
    h
}

#[test]
fn retry_preserves_the_published_recording_at_every_cut() {
    let cuts = [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)];
    for start_b in [false, true] {
        for defer in [false, true] {
            for first in cuts {
                for retry in cuts {
                    let root = Folder::new("retry");
                    let dir = root.0.join(MAP);
                    let mut g = game(&root.0);
                    queue(&mut g, 1);
                    if start_b {
                        queue(&mut g, 2);
                    }
                    g.record.writer.finish();
                    assert!(receipt(&mut g));
                    if start_b {
                        assert!(receipt(&mut g));
                    }
                    let mut last = check_pair(&dir);
                    assert_eq!(last.spare, start_b);
                    for (serial, cut) in [(3, first), (4, retry)] {
                        let mut write = || {
                            queue(&mut g, serial);
                            g.record.writer.finish();
                        };
                        if let Some(step) = cut {
                            interrupt(&dir, step, write);
                        } else {
                            write();
                        }
                        let h = check_pair(&dir);
                        let new = h.player.pos[0] == f32::from(serial);
                        assert!(new || (cut.is_some() && h.player.pos == last.player.pos));
                        if !defer || serial == 4 {
                            if defer {
                                let _ = receipt(&mut g);
                            }
                            let ok = receipt(&mut g);
                            assert!(cut.is_some() || ok);
                            if ok {
                                assert!(new);
                                assert_eq!(g.saves.list[0].head.spare, h.spare);
                            }
                        }
                        last = h;
                    }
                }
            }
        }
    }
}

#[test]
fn failed_creation_or_stale_list_cannot_replace_or_delete_another_save() {
    let root = Folder::new("occupied");
    let dir = root.0.join(MAP);
    let mut late = game(&root.0);
    let mut other = game(&root.0);
    queue(&mut other, 1);
    other.record.writer.finish();
    let mut stale = game(&root.0);
    queue(&mut other, 2);
    other.record.writer.finish();
    let files = [saves::path(&dir, 1), saves::tape_path(&dir, 1, true)];
    let before = files.each_ref().map(|p| fs::read(p).unwrap());
    for g in [&mut late, &mut stale] {
        queue(g, 3);
        queue(g, 4);
        g.save_command("sl_del", "1", false).unwrap();
        g.record.writer.finish();
        assert!(!receipt(g) && !receipt(g));
        assert!(matches!(g.record.writer.done(), Some(Said::Failed(_))));
        assert_eq!(files.each_ref().map(|p| fs::read(p).unwrap()), before);
    }
    let lock = own(&dir).unwrap();
    queue(&mut other, 5);
    other.record.writer.finish();
    assert!(receipt(&mut other) && receipt(&mut other));
    assert!(!receipt(&mut other));
    drop(lock);
    assert_eq!(check_pair(&dir).player.pos[0], 2.);
    queue(&mut other, 6);
    other.save_command("sl_del", "1", false).unwrap();
    queue(&mut other, 7);
    other.record.writer.finish();
    assert!(receipt(&mut other) && receipt(&mut other));
    assert_eq!(check_pair(&dir).player.pos[0], 7.);
}

#[test]
fn sweep_respects_ambiguous_headers_and_pose_only_saves() {
    let root = Folder::new("uncertain");
    let dir = root.0.join(MAP);
    let mut g = game(&root.0);
    interrupt(&dir, 2, || {
        queue(&mut g, 1);
        g.record.writer.finish();
    });
    assert!(!receipt(&mut g));
    let tape = saves::tape_path(&dir, 1, false);
    let old = SystemTime::now() - Duration::from_secs(9000);
    fs::File::open(&tape).unwrap().set_modified(old).unwrap();
    g.record.tape = None;
    g.save_command("sl_save", "1", false).unwrap();
    g.record.writer.finish();
    assert!(receipt(&mut g));
    let path = saves::path(&dir, 1);
    let pose = fs::read(&path).unwrap();
    let end = pose.windows(6).position(|w| w == b"\nline ").unwrap();
    fs::write(
        &path,
        [
            &pose[..end],
            b"\ntape 323 3263\nname b\nname a",
            &pose[end..],
        ]
        .concat(),
    )
    .unwrap();
    let mut sweep = || {
        g.record.writer.send(Job::SweepSaves(dir.clone()));
        g.record.writer.finish();
    };
    sweep();
    assert!(tape.exists());
    fs::write(&path, pose).unwrap();
    let lock = own(&dir).unwrap();
    sweep();
    assert!(
        tape.exists(),
        "swept while another writer owns the directory"
    );
    drop(lock);
    sweep();
    assert!(!tape.exists());
    assert!(super::super::file::settle(&dir.join("missing")).is_err());
}

// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    Job, LIVE, LIVE_FILE, Said, ToSave,
    check::{Replay, Seen},
    file::{Item, Pace, Run, Split, Time, name},
    own,
    snap::Snap,
};
use crate::{
    console::Console,
    course::{Attempt, Course, Kind, display_tests::walk},
    input::Input,
    play::{
        Game, MAP, MOVER, Player,
        saves::{Line, file::Head},
    },
    scene::{V, add, dot, scale},
    video::Event,
};
use std::{fs, sync::Arc};

mod overwrite;
mod recovery;

#[cfg(surf_trial)]
#[test]
#[ignore = "requires the reviewed maps and exclusive mover access"]
fn trial_is_live_practice_without_a_tape() -> crate::Result<()> {
    use crate::pack::Bytes;
    let _guard = MOVER.lock().unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut maps = root.join("maps");
    if !maps.is_dir() {
        maps = root.join("../WOS-Client/ftesurf/maps");
    }
    for map in &wosnext::commands::MAPS {
        let name = map.name;
        let path = maps.join(format!("{name}.bsp"));
        let mut g = Game::new(path.to_str().unwrap(), None)?;
        let bsp = fs::read(&path)?;
        let entities = crate::pack::lump(&bsp, bsp.u(8)?, bsp.u(12)?)?;
        g.points = crate::maps::viewpoints(&crate::pack::Files::from([("0".into(), entities)]))?;
        let course = Course::load(&maps, name)?;
        g.cmd.maxvelocity = course.max_velocity();
        g.course = Some(course);
        g.place(0, 1, false)?;
        let mut console = Console::new(name, true);
        // Both initial launch and in-process replacement use this path.
        // Even with player settings enabled, storage must remain isolated.
        crate::open_session(&mut g, name, true, &mut console);
        assert!(g.record.dir.is_none());
        assert!(!g.tas.allowed);
        g.enable_history()?;
        let mut saved = None;
        for i in 0..220 {
            match i {
                40 => console.run("+forward"),
                75 => {
                    saved = Some(g.player.pos);
                    console.run("sl_save");
                    g.actions(&mut console);
                    assert_eq!(g.saves.list.len(), 1);
                }
                80 => console.run("+jump;+moveleft"),
                95 => {
                    g.rewind("0.09")?;
                    assert_eq!(g.ticks, 89);
                }
                105 => console.run("-jump;-forward;+duck"),
                118 => console.run("-moveleft;-duck"),
                130 => {
                    console.run("sl_load");
                    g.actions(&mut console);
                    assert_eq!(Some(g.player.pos), saved);
                }
                150 => g.restart(),
                _ => (),
            }
            g.tick(&mut console);
            assert_eq!(g.cmd.version, 25);
            assert_eq!(
                g.course.as_ref().unwrap().attempt().kinds(),
                [Kind::Practice; 2]
            );
            assert!(g.record.tape.is_none() && g.record.evidence.is_none());
            assert!(g.record.old.is_empty() && g.record.last.is_none());
            assert!(
                g.player
                    .pos
                    .into_iter()
                    .chain(g.player.vel)
                    .all(f32::is_finite)
            );
        }
    }
    Ok(())
}

const ALL: [Item; 24] = [
    Item::Tick,
    Item::Moves([450., -450., 0.], 5),
    Item::Rules([0.015, 800., 150., 5., 4., 75., 260., 3500., 4.]),
    Item::View([-12.25, 87.123_46]),
    Item::Look([0.5, 0.022, 0.022]),
    Item::From(3),
    Item::Mouse(125, [3., -4.]),
    Item::Mouse(-7, [-65535., 65535.]),
    Item::Mouse(1_000_000, [0.503_906_25, -1.25]),
    Item::Mouse(0, [-0., 1.]),
    Item::Key(8, 0, 26, true),
    Item::Key(8, 1, 1, false),
    Item::Wheel(300_000, -1.),
    Item::Axis(16_000, 3, -32768.),
    Item::Key(9, 2, 1, true),
    Item::FocusLost(1),
    Item::Mark(960_000, [-3216.5, 0.1, 1e-7], None),
    Item::Mark(-1, [0.3, 0.1, 1e-7], Some([1800.25, -0.1, 3.])),
    Item::Mouse(125, [-4., 3.]),
    Item::Mouse(125, [4., 0.]),
    Item::Mouse(-1, [1., 0.]),
    Item::Path([0, -70_000, i32::MIN]),
    Item::Cut,
    Item::Place {
        cut: true,
        grounded: false,
        ducked: true,
        pose: [1., 2., 3., 4., 5., 6., 7., 8., 47.],
        carried: [0.25; 14],
    },
];

fn sample() -> Run {
    let mut run = Run {
        map: "surf_test".into(),
        motion: super::file::MOTION.into(),
        start: Head {
            created: 1_798_600_000,
            map_bytes: 77,
            attempt: Attempt::parse("armed 0 0 0 0 0 0 held 0 - -"),
            carried: Some([1., 0., 0., 0., 2., 0., 0., 0., 0., 0., 32767., 0., 0., 0.]),
            ..Head::default()
        },
        player: "Some One".into(),
        time: Some(Time {
            leg: (0, 0),
            kind: Kind::Segmented,
            segments: 4,
            seconds: 48.93,
            at: 1_798_600_100,
        }),
        splits: vec![Split {
            time: Time {
                leg: (0, 1),
                seconds: 12.5,
                segments: 1,
                ..Time::default()
            },
            tick: 900,
        }],
        cuts: vec![1000, 1000, 2400],
        earlier: 0,
        clean: 700,
        end: Attempt::parse("finished 0 2 0 1 48.93 0 timing 40.5 12.25 -"),
        ticks: 3262,
        devices: vec!["mouse 7 A\nB".into(), "keyboard 3 unknown".into()],
        keys: vec![(0, 26, "+forward".into()), (1, 1, "+left".into())],
        ..Run::default()
    };
    ALL.iter().for_each(|i| i.put(run.data.tail()));
    let snap = |at, ticks| {
        let numbers = "1 -2.5 3e0 4 5 6 -7 88 47 0 1";
        let carried = "1 0 0 0 2 0 0 0 0 0 32767 0 0 0";
        let hud = "0.015 450 -450 0 800 150 5 4 75 260 3500 4 1 0 1 + 2 7.5 90 1 2 3 4 5 + -6 \
                   + 8 - + 9 + 60 + 1.5 900 - + 3 + 61 true 0 0 1";
        let timer = "1 0 running 0 2 0 1 48.93 0 timing 40.5 12.25 -";
        let text = format!("{at} {ticks} {numbers} {carried} 0.5 0 0 30 -80 96 -3 {hud} {timer}");
        Arc::new(Snap::parse(&text.replace("3e0", "3")).unwrap())
    };
    run.snaps = vec![snap(9, 64), snap(60, 64), snap(61, 3000)];
    run
}

#[test]
fn recording_keeps_everything_and_refuses_damage() {
    let run = sample();
    let file = run.file(&["mouse 33e4:3617 C".into()], None).unwrap();
    let text = file.windows(6).position(|w| w == b"\ndata ").unwrap();
    let back = Run::parse(&file, None).unwrap();
    assert_eq!(back.items().unwrap(), ALL);
    // NaN-free comparison above treats -0 as 0: check its bits as well.
    let Item::Mouse(_, [x, _]) = back.items().unwrap()[9] else {
        panic!()
    };
    assert!(x.is_sign_negative());
    assert_eq!(back.start.carried, run.start.carried);
    assert_eq!((back.ticks, back.time), (run.ticks, run.time));
    assert_eq!((&back.player, &back.splits), (&run.player, &run.splits));
    assert_eq!((&back.cuts, back.clean), (&run.cuts, run.clean));
    assert_eq!(back.end.unwrap().text(), run.end.unwrap().text());
    assert_eq!(back.devices, ["mouse 7 A B", "keyboard 3 unknown"]);
    assert_eq!(back.keys, run.keys);
    let snaps = |r: &Run| r.snaps.iter().map(|s| s.text()).collect::<Vec<_>>();
    assert_eq!((snaps(&back), back.snaps.len()), (snaps(&run), 3));
    // The input does not need them: what makes no sense is left out.
    let mut odd = run.clone();
    let mut last = Snap::clone(&run.snaps[2]);
    (last.at, last.ticks) = (1 << 20, 3001);
    odd.snaps = [2, 0, 1].map(|i| run.snaps[i].clone()).into();
    odd.snaps.push(Arc::new(last));
    let back = Run::parse(&odd.file(&[], None).unwrap(), None).unwrap();
    assert_eq!(snaps(&back), [run.snaps[2].text()]);
    assert_eq!(back.items().unwrap(), ALL);
    for bad in [
        "",
        "1",
        "9 64 1 2",
        &run.snaps[0].text().replace("88", "NaN"),
    ] {
        assert!(Snap::parse(bad).is_none(), "{bad}");
    }
    // Back to an earlier moment, for a rewind.
    odd = run.clone();
    odd.truncate(60);
    assert_eq!((odd.data.len(), odd.snaps.len()), (60, 2));
    odd.truncate(59);
    assert_eq!(odd.snaps.len(), 1);
    assert_eq!(name(&run, 5), "5-main-48.930-segmented");
    for n in (0..file.len()).step_by(3) {
        assert!(Run::parse(&file[..n], None).is_err(), "{n} bytes");
    }
    for i in 0..file.len() {
        for b in [0, b'9', b'\n', 0xff] {
            let mut bad = file.clone();
            bad[i] = b;
            if let Ok(run) = Run::parse(&bad, None) {
                let _ = run.items(); // an answer or an error, never a panic
            }
        }
    }
    assert!(text < 3000);
}

#[test]
fn recordings_of_the_earlier_versions_still_count() {
    // Both had the bytes as they are behind the text.
    let old = |run: &Run| {
        let text = String::from_utf8_lossy(&run.file(&[], None).unwrap()).into_owned();
        let text = text.split_inclusive('\n');
        let text = text
            .take_while(|l| !l.starts_with("part "))
            .collect::<String>();
        text + &format!("data {}\n", run.data.len())
    };
    let mut run = sample();
    let second = old(&run).replace("WOS-NEXT-RUN 3", "WOS-NEXT-RUN 2");
    let mut file = second.into_bytes();
    file.extend(run.data.since(0));
    let back = Run::parse(&file, None).unwrap();
    assert_eq!((back.time, back.items().unwrap()), (run.time, ALL.to_vec()));
    run.data = Default::default();
    ALL[..17].iter().for_each(|i| i.put(run.data.tail()));
    let new = old(&run);
    let old = new
        .lines()
        .filter(|l| {
            let word = l.split(' ').next().unwrap();
            !["player", "time", "split", "cuts", "kind"].contains(&word)
        })
        .map(|l| l.replace("WOS-NEXT-RUN 3", "WOS-NEXT-RUN 1") + "\n")
        .collect::<String>();
    let mut file = old.into_bytes();
    file.extend(run.data.since(0));
    let back = Run::parse(&file, None).unwrap();
    let time = back.time.unwrap();
    assert_eq!((time.leg, time.kind), ((0, 0), Kind::Clean));
    assert_eq!((time.seconds, time.at), (48.93, 1_798_600_048));
    assert_eq!(back.start.attempt.unwrap().kinds(), [Kind::Clean; 2]);
    assert_eq!(back.items().unwrap(), ALL[..17]);
}

/// Input nobody can shorten much, in `n` full pieces.
fn noise(run: &mut Run, seed: u64, n: usize) {
    let mut x = seed;
    for _ in 0..n {
        while !run.data.full() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let d = [(x % 90) as f32, (x >> 40) as f32 % 90.];
            Item::Mouse((x >> 20) as i64 % 9000, d).put(run.data.tail());
        }
        run.data.seal();
    }
}

fn published(dir: &std::path::Path, id: u32) -> crate::play::saves::file::Publication {
    use crate::play::saves;
    saves::file::open(&saves::path(dir, id), "surf_test")
        .unwrap()
        .1
}

/// A save with this recording and an empty line.
fn to_save(run: Run, dir: &std::path::Path, id: u32, replace: bool) -> Job {
    Job::Save(Box::new(ToSave {
        ticket: id.into(),
        dir: dir.to_owned(),
        id,
        map: "surf_test".into(),
        head: Head {
            tape: Some((run.data.len(), run.ticks)),
            ..run.start
        },
        line: Line::default(),
        run: Some(run),
        publication: if replace {
            published(dir, id)
        } else {
            Default::default()
        },
    }))
}

#[test]
fn long_recordings_share_their_pieces_and_leave_none_behind() {
    let dir = Folder::new("parts");
    let parts = || {
        let found = fs::read_dir(dir.0.join("parts"));
        found.map_or(0, |d| d.count())
    };
    let at = |n: u32| dir.0.join(format!("{n:04}.run"));
    let mut w = super::writer::Writer::default();
    let mut run = sample();
    let all = |run: &Run| run.data.since(0);
    // Short: everything in its own file.
    w.send(to_save(run.clone(), &dir.0, 1, false));
    let mut kept = vec![(1, all(&run))];
    for n in 2..=5 {
        noise(&mut run, n.into(), 3);
        w.send(to_save(run.clone(), &dir.0, n, false));
        kept.push((n, all(&run)));
        w.finish();
        assert_eq!(parts(), 3 * (n as usize - 1), "after {n}");
    }
    // Another way on from the third one.
    let mut other = Run::read(&at(3)).unwrap();
    noise(&mut other, 99, 1);
    w.send(to_save(other.clone(), &dir.0, 6, false));
    kept.push((6, all(&other)));
    w.finish();
    assert_eq!(parts(), 13);
    // The same in another folder: other names of the same files.
    let more = dir.0.join("more");
    w.send(to_save(other.clone(), &more, 1, false));
    w.finish();
    let there = fs::read_dir(more.join("parts")).unwrap().flatten();
    #[cfg(unix)]
    let names = there.map(|e| std::os::unix::fs::MetadataExt::nlink(&e.metadata().unwrap()));
    #[cfg(windows)]
    let names = there.map(|e| crate::paths::links(&fs::File::open(e.path()).unwrap()).unwrap());
    assert_eq!(names.collect::<Vec<_>>(), [2; 7]);
    assert_eq!(Run::parts(&more.join("0001.run")).unwrap().len(), 7);
    fs::remove_dir_all(more).unwrap();
    let size = |n| fs::metadata(at(n)).unwrap().len();
    assert!((2..=6).all(|n| size(n) < 4096), "only lists");
    for (n, bytes) in &kept {
        assert_eq!(Run::read(&at(*n)).unwrap().data.since(0), *bytes, "{n}");
        assert_eq!(Run::head(&at(*n)).unwrap().1, bytes.len(), "{n}");
    }
    // Each goes with the last one that needs it, whatever the order.
    for (gone, left) in [(4, 13), (5, 7), (3, 7), (2, 7)] {
        w.send(Job::Forget(
            dir.0.clone(),
            vec![(gone, published(&dir.0, gone))],
        ));
        w.finish();
        assert_eq!(parts(), left, "without {gone}");
    }
    assert_eq!(Run::read(&at(6)).unwrap().data.since(0), all(&other));
    // Saved over by something short.
    w.send(to_save(sample(), &dir.0, 6, true));
    w.finish();
    assert!(!dir.0.join("parts").exists() && !at(6).exists());
    assert_eq!(Run::read(&dir.0.join("0006b.run")).unwrap().ticks, 3262);
    // One is missing: an error, and never another run in its place.
    w.send(to_save(other.clone(), &dir.0, 7, false));
    w.finish();
    drop((run, other));
    let name = Run::parts(&at(7)).unwrap().remove(2);
    fs::remove_file(dir.0.join("parts").join(name)).unwrap();
    let error = Run::read(&at(7)).err().unwrap().to_string();
    assert!(error.contains("missing"), "{error}");
}

/// Faults belong to a folder, so independent tests can run in parallel.
fn interrupt(dir: &std::path::Path, step: u32, write: impl FnOnce()) -> u32 {
    use super::file::disk::ENDS;
    ENDS.lock().unwrap().push((dir.to_owned(), step));
    write();
    let mut ends = ENDS.lock().unwrap();
    let i = ends.iter().position(|(d, _)| d == dir).unwrap();
    ends.swap_remove(i).1
}

/// The power goes at every single step of writing a save: whenever it does, the
/// one from before or the new one is there with all it needs.
#[test]
fn a_save_is_whole_or_not_there_whenever_the_power_goes() {
    use crate::play::saves::{self, file as save};
    let dir = Folder::new("power");
    let mut w = super::writer::Writer::default();
    let (mut one, mut two) = (sample(), sample());
    noise(&mut one, 1, 2);
    two.data = one.data.clone();
    noise(&mut two, 2, 1);
    let find = |id| -> Option<usize> {
        let head = save::head(&saves::path(&dir.0, id), "surf_test").ok()?;
        let run = Run::read(&saves::tape_path(&dir.0, id, head.spare)).unwrap();
        assert_eq!((run.data.len(), run.ticks), head.tape.unwrap());
        // Every byte can be read, not only counted.
        Some(run.data.since(0).len())
    };
    let [first, second] = [&one, &two].map(|r| r.data.len());
    let (mut kept, mut done, mut steps) = (0, 0, 0);
    for step in 0.. {
        // A new one, and one written over an older one.
        for n in ["parts", "0001.save", "0001.run", "0001b.run"] {
            let _ = fs::remove_dir_all(dir.0.join(n));
            let _ = fs::remove_file(dir.0.join(n));
        }
        w.send(to_save(one.clone(), &dir.0, 1, false));
        w.finish();
        assert_eq!(find(1), Some(first));
        let _ = fs::remove_file(saves::path(&dir.0, 2));
        while w.done().is_some() {}
        let left = interrupt(&dir.0, step, || {
            w.send(to_save(two.clone(), &dir.0, 1, true));
            w.send(to_save(two.clone(), &dir.0, 2, false));
            w.finish();
        });
        let said = std::iter::from_fn(|| w.done()).map(|s| match s {
            Said::Saved(id, done) => (id, done.is_ok()),
            _ => panic!("another job"),
        });
        for (id, good) in said {
            let there = find(id as u32);
            // Never "saved" before it is.
            assert!(!good || there == Some(second), "{id}, step {step}");
            assert!(id == 2 || [Some(first), Some(second)].contains(&there));
            assert!(id == 1 || [None, Some(second)].contains(&there));
            kept += u32::from(there == Some(first));
            done += u32::from(good);
        }
        if left > 0 {
            steps = step;
            break;
        }
    }
    assert!(steps > 12 && kept > 5 && done > 5, "{steps} {kept} {done}");
    assert!(!saves::tape_path(&dir.0, 1, false).exists());
    // What a cut left behind goes, once it is old. What is in use stays.
    let orphan = saves::tape_path(&dir.0, 9, false);
    let other = dir.0.join("009.run");
    for path in [&orphan, &saves::tape_path(&dir.0, 1, false), &other] {
        one.write(path).unwrap();
    }
    let sweep = |w: &mut super::writer::Writer| {
        w.send(Job::SweepSaves(dir.0.clone()));
        w.finish();
    };
    sweep(&mut w);
    assert!(orphan.exists(), "it may be written right now");
    for e in fs::read_dir(&dir.0).unwrap().flatten() {
        if cfg!(windows) && e.path().is_dir() {
            continue; // Windows cannot open a folder like a file.
        }
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(9000);
        let file = fs::File::options()
            .read(true)
            .write(cfg!(windows))
            .open(e.path())
            .unwrap();
        file.set_modified(then).unwrap();
    }
    sweep(&mut w);
    assert!(!orphan.exists() && !saves::tape_path(&dir.0, 1, false).exists());
    assert!(other.exists(), "not a name of ours");
    assert_eq!([find(1), find(2)], [Some(second); 2]);
}

#[test]
fn leftover_pieces_go_but_never_those_that_may_be_needed() {
    let dir = Folder::new("leftover");
    let parts = dir.0.join("parts");
    let path = dir.0.join("5-main-1.000.run");
    let mut run = sample();
    noise(&mut run, 5, 3);
    run.write(&path).unwrap();
    let age = |name: &str, seconds: u64| {
        let path = parts.join(name);
        fs::write(&path, "x").unwrap();
        let f = fs::File::options().write(true).open(&path).unwrap();
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(seconds);
        f.set_modified(then).unwrap();
        path
    };
    let old = [age("abc-1", 9000), age("abc-2.tmp", 9000)];
    let stays = [age("abc-3", 5), age("holiday.txt", 9000)];
    let sweep = || {
        let mut w = super::writer::Writer::default();
        w.send(Job::Sweep(dir.0.clone()));
        w.finish();
    };
    // Nobody can say what a damaged one needs.
    let bad = dir.0.join("9-main-1.000.run");
    fs::write(&bad, "WOS-NEXT-RUN 9\n").unwrap();
    sweep();
    assert!(old.iter().all(|p| p.exists()));
    fs::remove_file(bad).unwrap();
    sweep();
    assert!(!old.iter().any(|p| p.exists()) && stays.iter().all(|p| p.exists()));
    assert_eq!(Run::read(&path).unwrap().data.since(0), run.data.since(0));
}

#[test]
fn an_ordinary_mouse_costs_a_few_bytes_a_count() {
    let mut data = vec![];
    for i in 0..1000 {
        Item::Mouse(1000, [(i % 9) as f32 - 5., 5.]).put(&mut data);
    }
    assert_eq!(data.len(), 5000);
    // 8000 a second, a count or two each.
    data.clear();
    for i in 0..1000 {
        Item::Mouse(125, [(i % 3) as f32 - 1., (i % 2) as f32]).put(&mut data);
    }
    assert_eq!(data.len(), 2000);
}

#[test]
fn nothing_from_a_menu_the_console_or_an_unbound_key_is_recorded() {
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    let mut c = Console::new("surf_test", false);
    c.run("bind h \"echo my secret\"");
    g.record.tape = Some(g.record.new_tape(Head::default(), false));
    let mut q = Input::new(0);
    let mut at = 0;
    let mut send = |g: &mut Game, c: &mut Console, kind: i32, key: &str, code: i32| {
        at += 1000;
        let mut e = Event::sample(at, kind, key);
        (e.key, e.dx) = (code, 3.);
        let mut e = Some(e);
        q.poll(|| e.take());
        q.frame(at, c, g, false, |_, _| true);
        g.record.tape.as_ref().unwrap().run.data.len()
    };
    let none = send(&mut g, &mut c, 2, "P", 19); // not bound to anything
    assert_eq!(none, 0);
    c.run("freecam front");
    let aim = (g.player.yaw, g.player.pitch);
    assert_eq!(
        send(&mut g, &mut c, 5, "", 0),
        none,
        "orbit entered the tape"
    );
    assert_eq!(aim, (g.player.yaw, g.player.pitch));
    c.run("firstperson");
    let walk = send(&mut g, &mut c, 2, "W", 26);
    assert!(walk > 0);
    let custom = send(&mut g, &mut c, 2, "H", 11);
    assert!(custom > walk);
    let run = &g.record.tape.as_ref().unwrap().run;
    assert_eq!(
        run.keys,
        [(0, 26, "+forward".into()), (0, 11, "other".into())]
    );
    let open = send(&mut g, &mut c, 2, "`", 53); // the key itself is a bind
    for (kind, key) in [(2, "W"), (3, "W"), (4, "secret"), (5, ""), (6, ""), (8, "")] {
        assert_eq!(send(&mut g, &mut c, kind, key, 26), open, "{kind}");
    }
    let _ = send(&mut g, &mut c, 2, "`", 53);
    assert!(send(&mut g, &mut c, 5, "", 0) > open);
}

/// A thousand mouse counts a second, keys at odd moments, uneven frames.
pub(in crate::play) struct Hand {
    q: Input,
    pub at: u64,
    n: u64,
    /// After each tick, until a finish.
    pub seen: Vec<Player>,
}
impl Hand {
    pub fn new(at: u64) -> Self {
        Self {
            q: Input::new(at),
            at,
            n: 0,
            seen: vec![],
        }
    }
    pub fn play(&mut self, g: &mut Game, c: &mut Console, seconds: f64) {
        let start = self.at;
        let end = start + (seconds * 1e9) as u64;
        let mut keys = vec![
            (5_000_000, 2, "W", 26),
            (610_000_000, 2, "D", 7),
            (900_300_000, 2, "Space", 44),
            (961_700_000, 3, "Space", 44),
            (1_000_000_000, 2, "Q", 20),
            (1_090_000_000, 3, "Q", 20),
            (1_100_000_000, 2, "E", 8),
            (1_190_000_000, 3, "E", 8),
            (1_200_000_000, 3, "D", 7),
            (1_300_100_000, 2, "A", 4),
            (1_500_000_000, 3, "A", 4),
        ]
        .into_iter()
        .peekable();
        while self.at < end && !g.quit {
            let frame = self.at + 1_000_000 + self.n % 7 * 900_000;
            let mut events = vec![];
            while self.at < frame {
                self.at += 1_000_123;
                self.n += 1;
                while let Some((t, kind, key, code)) = keys.next_if(|k| start + k.0 <= self.at) {
                    let mut e = Event::sample(start + t, kind, key);
                    (e.key, e.device) = (code, 3);
                    events.push(e);
                }
                let mut e = Event::sample(self.at, 5, "");
                e.device = 7 + u32::from(self.n > 1500);
                let wave = (self.n as f32 * 0.013).sin();
                (e.dx, e.dy) = (
                    (wave * 6.).round(),
                    if self.n % 3 == 0 { 0.251 * wave } else { 0. },
                );
                events.push(e);
            }
            let mut events = events.into_iter();
            self.q.poll(|| events.next());
            let seen = &mut self.seen;
            self.q.frame(self.at, c, g, false, |g, c| {
                let done = g.course.as_ref().is_some_and(Course::finished);
                g.tick(c);
                if !done {
                    seen.push(g.player);
                }
                true
            });
        }
    }
}

fn course(g: &Game) -> Course {
    let from = g.player.pos;
    walk(from, from[0] + 420., "hall")
}
pub(in crate::play) fn game() -> Game {
    let mut g = Game::new(MAP, None).unwrap();
    let mut c = Console::new("surf_anubis", false);
    // The spawn drops into a long hall. Lay the course along its floor.
    for _ in 0..200 {
        g.tick(&mut c);
    }
    assert_eq!(g.player.grounded, 1);
    let half = crate::scene::add(g.player.pos, [210., 0., 0.]);
    g.points = vec![
        ("hall".into(), g.player.pos, [0.; 3]),
        ("hall2".into(), half, [0.; 3]),
    ];
    g.course = Some(course(&g));
    g
}
/// Everything recorded so far, oldest first.
fn files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    files.sort_by_key(|p| fs::metadata(p).unwrap().modified().unwrap());
    files
}
pub(in crate::play) struct Folder(pub std::path::PathBuf);
impl Folder {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("wosnext-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn main_capture_saves_once_without_overwriting_or_splicing() {
    use crate::capture::{Recorder, Request};
    use wosnext::commands::{Route, Tape};
    let _guard = MOVER.lock().unwrap();
    let dir = Folder::new("capture");
    let path = dir.0.join("hall.wosc");
    let mut g = game();
    let mut c = Console::new("surf_anubis", false);
    c.run("+forward");
    let request = || Request {
        path: path.clone(),
        route: Route::MAIN,
    };
    g.ticks = 0;
    let mut recording = Recorder::start(request(), &mut g, &mut c).unwrap();
    // A disallowed time scale before departure cannot become a clean input
    // prefix when the course re-arms. No saving until a canonical restart.
    c.run("host_timescale 0.5");
    recording.tick(&mut g, &mut c);
    c.run("host_timescale 1");
    for _ in 0..200 {
        recording.tick(&mut g, &mut c);
    }
    assert!(!path.exists());
    g.place(0, 1, false).unwrap();
    for _ in 0..35 {
        recording.tick(&mut g, &mut c);
    }
    g.restart();
    let mut finish = None;
    for tick in 1..=200 {
        recording.tick(&mut g, &mut c);
        if g.course.as_ref().unwrap().finished() {
            finish.get_or_insert(tick);
        }
    }
    // Simulate an error return before normal shutdown gets to finish().
    drop(recording);
    let bytes = fs::read(&path).unwrap();
    let tape = Tape::decode(&bytes).unwrap();
    assert_eq!(tape.inputs.len(), finish.unwrap());
    assert!(tape.elapsed_ticks > 0);
    assert_eq!(tape.route, Route::MAIN);
    assert!(Recorder::start(request(), &mut g, &mut c).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    // A stage recorder stops on the handover even if the next stage is
    // already flying by the time the background write completes.
    let out = dir.0.join("stage.wosc");
    let route = Route::stage(1).unwrap();
    g.ticks = 0;
    let mut stage = Recorder::start(
        Request {
            path: out.clone(),
            route,
        },
        &mut g,
        &mut c,
    )
    .unwrap();
    let mut handover = None;
    for tick in 1..=200 {
        stage.tick(&mut g, &mut c);
        if g.course.as_ref().unwrap().attempt().handed_over() {
            handover.get_or_insert(tick);
        }
    }
    stage.finish(&mut c);
    let stage = Tape::decode(&fs::read(out).unwrap()).unwrap();
    assert_eq!(stage.route, route);
    assert_eq!(stage.inputs.len(), handover.unwrap());

    // An active main in stage 2 keeps its main clock on an ordinary stage 2
    // retry. The recovery command must still give a fresh standalone stage.
    let out = dir.0.join("last.wosc");
    let route = Route::stage(2).unwrap();
    g.ticks = 0;
    let mut last = Recorder::start(
        Request {
            path: out.clone(),
            route,
        },
        &mut g,
        &mut c,
    )
    .unwrap();
    g.place(0, 1, false).unwrap();
    for _ in 0..200 {
        last.tick(&mut g, &mut c);
        if g.course.as_ref().unwrap().attempt().leg() == (0, 2) {
            break;
        }
    }
    let a = g.course.as_ref().unwrap().attempt();
    assert!(a.running() && !a.single() && a.leg() == (0, 2));
    c.run("stage 2");
    g.actions(&mut c);
    assert!(!g.course.as_ref().unwrap().attempt().single());
    c.run("main; stage 2");
    g.actions(&mut c);
    assert!(route.at_start(g.course.as_ref().unwrap()));
    let mut done = None;
    for tick in 1..=200 {
        last.tick(&mut g, &mut c);
        if g.course.as_ref().unwrap().finished() {
            done.get_or_insert(tick);
        }
    }
    last.finish(&mut c);
    let stage = Tape::decode(&fs::read(out).unwrap()).unwrap();
    assert_eq!(stage.route, route);
    assert_eq!(stage.inputs.len(), done.unwrap());
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn local_finish_saves_the_run_without_granting_public_medals() {
    use crate::console::browser::Browser;
    let _guard = MOVER.lock().unwrap();
    let dir = Folder::new("story");
    let mut g = game();
    let mut c = Console::new("surf_anubis", false);
    let mut b = Browser::new(false);
    b.page = crate::console::browser::story::STORY;
    c.browser = Some(Box::new(b));
    g.record.map = "surf_anubis".into();
    g.record.dir = Some(dir.0.clone());
    g.restart();
    Hand::new(0).play(&mut g, &mut c, 3.5);
    let book = c.browser.as_ref().unwrap().book();
    assert_eq!(book.trophies, 0);
    assert!(book.chapters.is_empty());
    drop(g);
    let mut times = vec![];
    crate::play::board::read_course_times(&dir.0, "surf_anubis", |t| times.push(t));
    assert_eq!(times.len(), 1);
    assert_eq!(times[0].leg, (0, 0));
    assert!(times[0].seconds > 0.);
}

#[test]
#[ignore = "requires all reviewed courses and exclusive mover access"]
fn practice_mission_destinations() {
    use crate::{console::browser::story, maps};
    let _guard = MOVER.lock().unwrap();
    for level in ["anubis", "boreas", "demise", "tensor2", "garden", "null"] {
        let map = format!("surf_{level}");
        let path = maps::find(&map).unwrap().1;
        let mut g = Game::new(path.to_str().unwrap(), None).unwrap();
        g.points = maps::viewpoints(&maps::open(&map).unwrap()).unwrap();
        let course = Course::load(&crate::paths::maps(), &map).unwrap();
        let routes = course.legs();
        g.course = Some(course);
        let mut c = Console::new(&map, true);
        for (track, stage) in routes.into_iter().rev() {
            if stage != 0 {
                continue;
            }
            c.actions.push_back(story::start(track));
            g.actions(&mut c);
            assert_eq!(
                g.course.as_ref().unwrap().restart_leg(),
                (track, 1),
                "{map}"
            );
        }
    }
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_recorded_runs_play_again_exactly() {
    let _guard = MOVER.lock().unwrap();
    let dir = Folder::new("runs");
    let mut g = game();
    let mut c = Console::new("surf_anubis", false);
    c.run("name \"Some One\"");
    g.record.map = "surf_anubis".into();
    g.record.dir = Some(dir.0.clone());
    g.restart();
    // Longer than the lead: the wait must not pile up.
    let mut q = Input::new(0);
    q.frame(100, &mut c, &mut g, false, |_, _| true);
    for _ in 0..1500 {
        g.tick(&mut c);
    }
    Hand::new(0).play(&mut g, &mut c, 3.5);
    let label = g.course_label.clone();
    assert!(label.contains("finished"), "{label} at {:?}", g.player.pos);
    assert!(g.record.tape.is_none(), "the course is over");
    drop(g); // waits for the file
    let found = files(&dir.0);
    assert_eq!(found.len(), 1, "{found:?}");
    let path = &found[0];
    let run = Run::read(path).unwrap();
    assert!(run.ticks < 667 + 400, "{} ticks", run.ticks);
    assert_eq!(run.devices.len(), 3, "{:?}", run.devices);
    assert!(run.keys.iter().any(|k| k.2 == "+jump"));
    assert_eq!(run.player, "Some One");
    let time = run.time.unwrap();
    assert_eq!((time.leg, time.kind), ((0, 0), Kind::Clean));
    let stages = run.splits.iter().map(|s| s.time).collect::<Vec<_>>();
    assert_eq!(stages.len(), 2);
    assert_eq!([stages[0].leg, stages[1].leg], [(0, 1), (0, 2)]);
    assert!(stages.iter().all(|s| s.kind == Kind::Clean));
    assert!(stages[0].seconds + stages[1].seconds <= time.seconds + 1e-6);
    assert_eq!(run.splits[1].tick, run.ticks);
    let items = run.items().unwrap();
    let views = items.iter().filter(|i| matches!(i, Item::View(_))).count();
    assert!(
        (10..=14).contains(&views),
        "{views} views: only the turn keys"
    );
    let mut g = game();
    let said = g.check_run(path).unwrap();
    assert!(said.starts_with("Same run: 0:0"), "{said}");
    eprintln!("{said}; {} bytes", fs::metadata(path).unwrap().len());
    // One mouse count more, or another sensitivity: not the same run.
    for change in [0, 1] {
        let mut bad = run.clone();
        bad.data = Default::default();
        for (i, item) in items.iter().enumerate() {
            let item = match *item {
                Item::Mouse(us, [x, y]) if change == 0 && i > items.len() / 2 => {
                    Item::Mouse(us, [x + 9., y])
                }
                Item::Look([_, a, b]) if change == 1 => Item::Look([0.51, a, b]),
                item => item,
            };
            item.put(bad.data.tail());
        }
        let error = g.replay_run(bad).unwrap_err().to_string();
        assert!(error.contains("not the same run at tick"), "{error}");
    }
    // Nor with a better time or stage time written in.
    let mut bad = run.clone();
    bad.time.as_mut().unwrap().seconds -= 0.3;
    assert!(g.replay_run(bad).is_err());
    let mut bad = run.clone();
    bad.splits[0].time.seconds -= 0.3;
    assert!(g.replay_run(bad).is_err());
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_segmented_runs_play_again_exactly() {
    let _guard = MOVER.lock().unwrap();
    let dir = Folder::new("segments");
    let saves = Folder::new("segment-saves");
    let mut c = Console::new("surf_anubis", false);
    let start = |c: &mut Console| {
        let mut g = game();
        g.record.map = "surf_anubis".into();
        g.record.dir = Some(dir.0.clone());
        g.saves.open_in("surf_anubis", &saves.0);
        g.enable_history().unwrap();
        g.restart();
        c.run("-forward");
        g
    };
    let run = |g: &mut Game, c: &mut Console, line: &str| {
        c.run(line);
        g.actions(c);
        assert!(
            !c.lines.back().unwrap().starts_with("error"),
            "{:?}",
            c.lines.back()
        );
    };
    // One: save, fly on, go back to it, then rewind twice as well.
    let mut g = start(&mut c);
    let mut hand = Hand::new(0);
    hand.play(&mut g, &mut c, 1.0);
    run(&mut g, &mut c, "sl_save");
    hand.play(&mut g, &mut c, 0.4);
    run(&mut g, &mut c, "sl_load");
    hand.play(&mut g, &mut c, 0.5);
    run(&mut g, &mut c, "rewind 0.2");
    hand.play(&mut g, &mut c, 0.3);
    let cuts = |g: &Game| g.record.tape.as_ref().unwrap().run.cuts.len();
    assert_eq!(cuts(&g), 2);
    // To before the first rewind: that one never happened.
    run(&mut g, &mut c, "rewind 0.35");
    assert_eq!(cuts(&g), 2);
    hand.play(&mut g, &mut c, 0.2);
    run(&mut g, &mut c, "rewind 0.1");
    assert_eq!(cuts(&g), 3);
    hand.play(&mut g, &mut c, 3.);
    let label = &g.course_label;
    assert!(label.contains("finished segmented"), "{label}");
    drop(g);
    // Two: the same save after a new start of the game.
    let mut g = start(&mut c);
    let mut hand = Hand::new(77_000_000);
    run(&mut g, &mut c, "sl_load");
    assert_eq!(cuts(&g), 1);
    hand.play(&mut g, &mut c, 0.3);
    run(&mut g, &mut c, "sl_save");
    // A retry of the second stage costs time, and the run goes on.
    for _ in 0..300 {
        if g.course.as_ref().unwrap().attempt().leg().1 == 2 {
            break;
        }
        hand.play(&mut g, &mut c, 0.02);
    }
    let old = g.course.as_ref().unwrap().attempt();
    assert_eq!((old.leg().1, old.running()), (2, true));
    run(&mut g, &mut c, "restart");
    let now = g.course.as_ref().unwrap().attempt();
    assert_eq!(now.clock(), old.clock());
    hand.play(&mut g, &mut c, 4.);
    let label = &g.course_label;
    assert!(label.contains("finished segmented"), "{label}");
    drop(g);
    // The first stage was flown once in one go before the load: that counts.
    let found = files(&dir.0);
    let (found, parts): (Vec<_>, Vec<_>) = found
        .into_iter()
        .partition(|f| f.to_str().unwrap().contains("-main-"));
    assert_eq!((found.len(), parts.len()), (2, 1), "{found:?} {parts:?}");
    let stage = Run::read(&parts[0]).unwrap().splits[0].time;
    assert_eq!((stage.leg, stage.kind), ((0, 1), Kind::Clean));
    let mut g = game();
    g.check_run(&parts[0]).unwrap();
    for (path, segments) in found.iter().zip([4, 2]) {
        let run = Run::read(path).unwrap();
        let time = run.time.unwrap();
        assert_eq!((time.kind, time.segments), (Kind::Segmented, segments));
        let said = g.check_run(path).unwrap();
        assert!(said.contains(&format!("in {segments} segments")), "{said}");
        eprintln!("{said}");
    }
    // The second stage of the second run began from a stand: a clean one.
    let second = Run::read(&found[1]).unwrap().splits[1].time;
    assert_eq!((second.leg, second.kind), ((0, 2), Kind::Clean));
    // In the first run it was the one with the loads, all after stage one.
    let [first, second] = Run::read(&found[0]).unwrap().splits[..] else {
        panic!()
    };
    assert_eq!((first.time.kind, first.time.segments), (Kind::Clean, 1));
    assert_eq!(
        (second.time.kind, second.time.segments),
        (Kind::Segmented, 4)
    );
    // A save whose recording is gone still loads, and its time still counts.
    fs::remove_file(saves.0.join("surf_anubis/0001.run")).unwrap();
    drop(g);
    let mut g = start(&mut c);
    run(&mut g, &mut c, "sl_load 1");
    Hand::new(0).play(&mut g, &mut c, 4.);
    assert!(g.course_label.contains("finished segmented"));
    drop(g);
    let found = files(&dir.0);
    let last = Run::read(found.last().unwrap()).unwrap();
    assert_eq!((last.data.len(), last.time.unwrap().segments), (0, 2));
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_stages_of_a_run_that_never_finished_count() {
    let _guard = MOVER.lock().unwrap();
    let dir = Folder::new("stages");
    let mut c = Console::new("surf_anubis", false);
    let mut g = game();
    g.record.map = "surf_anubis".into();
    g.record.dir = Some(dir.0.clone());
    g.restart();
    let mut hand = Hand::new(0);
    for _ in 0..300 {
        if g.course.as_ref().unwrap().attempt().leg().1 == 2 {
            break;
        }
        hand.play(&mut g, &mut c, 0.02);
    }
    hand.play(&mut g, &mut c, 0.1);
    c.run("main");
    g.actions(&mut c);
    // Other rules: neither a time nor a recording.
    c.run("sv_airaccelerate 1000");
    hand.play(&mut g, &mut c, 4.);
    assert!(g.course_label.contains("finished without a time"));
    c.run("sv_airaccelerate 150; noclip; noclip");
    g.actions(&mut c);
    assert!(g.record.tape.is_none());
    drop(g);
    let found = files(&dir.0);
    assert_eq!(found.len(), 1, "{found:?}");
    let run = Run::read(&found[0]).unwrap();
    assert_eq!((run.time, run.splits.len()), (None, 1));
    assert_eq!(run.splits[0].tick, run.ticks);
    let said = game().check_run(&found[0]).unwrap();
    assert!(said.contains("unfinished"), "{said}");
}

/// The next stage's start box is where a stage of its own ends, and where the
/// player may stand for as long as he likes.
#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_a_finished_stage_is_kept_once() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("once");
    let mut c = Console::new("surf_anubis", false);
    let mut g = game();
    g.record.map = "surf_anubis".into();
    g.record.dir = Some(dir.0.clone());
    c.run("stage 1");
    g.actions(&mut c);
    let mut hand = Hand::new(0);
    let over = |g: &Game| g.course.as_ref().unwrap().attempt().handed_over();
    let mut waited = 0;
    for _ in 0..300 {
        hand.play(&mut g, &mut c, 0.02);
        waited += u32::from(over(&g));
        if waited > 0 && !over(&g) {
            break;
        }
    }
    assert!(waited > 2, "{waited}");
    // And the stage after it has a recording of its own.
    hand.play(&mut g, &mut c, 4.);
    drop(g);
    let found = files(&dir.0);
    let legs = found
        .iter()
        .map(|p| Run::read(p).unwrap().time.unwrap().leg);
    assert_eq!(legs.collect::<Vec<_>>(), [(0, 1), (0, 2)], "{found:?}");
    for path in &found {
        let said = game().check_run(path).unwrap();
        assert!(!said.contains("unfinished"), "{said}");
    }
}

/// The mouse never rests: not between the restart and the first tick, and not
/// where a long wait is cut off.
#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_a_moving_mouse_at_the_start_changes_nothing() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    for wait in [0, 1, 40, 700, 1500] {
        let dir = Folder::new("mouse");
        let mut g = game();
        let mut c = Console::new("surf_anubis", false);
        g.record.map = "surf_anubis".into();
        g.record.dir = Some(dir.0.clone());
        g.restart();
        for i in 0..wait {
            g.player.yaw = (i * 37 % 50) as f32 - 25.;
            g.player.pitch = (i * 7 % 20) as f32;
            g.tick(&mut c);
        }
        c.run("+forward");
        g.player.yaw = 3.;
        for _ in 0..300 {
            g.tick(&mut c);
            g.player.yaw = 0.;
        }
        assert!(g.course_label.contains("finished"), "{}", g.course_label);
        drop(g);
        let found = files(&dir.0);
        assert_eq!(found.len(), 1, "{found:?}");
        let made = game().export(Run::read(&found[0]).unwrap(), None);
        let made = made.unwrap_or_else(|e| panic!("after {wait}: {e}"));
        assert!(made.tape.inputs.len() > wait, "after {wait}");
    }
}

/// Flown by a search program, from a stand to the portal: ticks, forward, side,
/// jump and turn in degrees a tick. Nobody's recording.
const GARDEN: &str = include_str!("garden.txt");

#[test]
#[ignore = "requires the local pinned surf_garden and exclusive mover access"]
fn practice_a_stage_of_another_map_can_be_checked() {
    use crate::{maps, paths};
    use wosnext::commands::{Route, Tape};
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("garden");
    let level = "surf_garden";
    let begin = || {
        let bsp = paths::maps().join(format!("{level}.bsp"));
        let mut g = Game::new(bsp.to_str().unwrap(), None).unwrap();
        g.points = maps::viewpoints(&maps::open(level).unwrap()).unwrap();
        g.course = Some(Course::load(&paths::maps(), level).unwrap());
        g
    };
    let mut g = begin();
    g.record.map = level.into();
    g.record.dir = Some(dir.0.join("runs"));
    let mut c = Console::new(level, true);
    // The line has its keys as they are, none let go at the jump.
    c.run("run_prestrafe 0; stage 1");
    g.actions(&mut c);
    assert_eq!(g.player.yaw, 0.);
    for line in GARDEN.lines() {
        let n = line.split(' ').map(|n| n.parse::<f32>().unwrap());
        let [ticks, forward, side, jump, turn] = n.collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let mut hold = |key: &str, down| c.run(&format!("{}{key}", if down { '+' } else { '-' }));
        hold("forward", forward > 0.);
        hold("moveright", side > 0.);
        hold("moveleft", side < 0.);
        hold("jump", jump > 0.);
        for _ in 0..ticks as usize {
            let yaw = g.player.yaw + turn;
            g.player.yaw = yaw - (yaw / 360.).round() * 360.;
            g.tick(&mut c);
        }
    }
    let now = g.course.as_ref().unwrap().attempt();
    assert!(now.handed_over(), "{} at {:?}", now.text(), g.player.pos);
    let shown = now.clock().unwrap();
    drop(g); // waits for the file
    let found = files(&dir.0.join("runs"));
    assert_eq!(found.len(), 1, "{found:?}");
    let to = dir.0.join("garden.wosc");
    let said = begin().export_run(&found[0], &to, None).unwrap();
    let tape = Tape::decode(&fs::read(&to).unwrap()).unwrap();
    assert_eq!(
        (tape.map.name, tape.route),
        (level, Route::stage(1).unwrap())
    );
    assert_eq!(shown, f64::from(tape.elapsed_ticks) * f64::from(0.015f32));
    assert!(said.starts_with("exported route=stage1 "), "{said}");
    #[cfg(feature = "checker")]
    {
        let mut checker = wosnext::checker::Checker::open(&paths::maps(), tape.map).unwrap();
        let done = checker.verify(&tape).unwrap();
        assert_eq!(
            (done.elapsed_ticks, done.teleports),
            (tape.elapsed_ticks, 1)
        );
        assert!(!wosnext::commands::MAPS[..5].contains(tape.map));
    }
}

/// A run of a minute; then the game is gone from one moment to the next.
#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_a_crash_costs_a_few_seconds() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("crash");
    let (runs, saves) = (dir.0.join("runs"), dir.0.join("saves"));
    let live = runs.join(LIVE_FILE);
    let begin = || {
        let mut g = game();
        g.saves.open_in("surf_anubis", &saves);
        g.record.open("surf_anubis", false);
        g.record.dir = Some(runs.clone());
        let from = g.player.pos;
        g.course = Some(walk(from, from[0] + 50_000., "hall"));
        g
    };
    let mut g = begin();
    let mut c = Console::new("surf_anubis", false);
    g.restart();
    let mut hand = Hand::new(0);
    // Too short to be worth anything.
    hand.play(&mut g, &mut c, 15.);
    g.record.writer.finish();
    assert!(!live.exists());
    hand.play(&mut g, &mut c, 45.);
    let clock = |g: &Game| g.course.as_ref().unwrap().attempt().clock().unwrap();
    let (lost, cuts) = (clock(&g), g.record.kept_now(&g.player).unwrap().cuts.len());
    let trail = g.saves.trail.clone();
    // No quitting, no last word: only what is on the disk by now.
    drop(g);
    let left = Run::read(&live).unwrap();
    let end = left.snaps.last().unwrap();
    assert_eq!((end.at, end.ticks), (left.data.len(), left.ticks));

    let mut g = begin();
    // Not while the game it belongs to still plays.
    let other = own(&runs).unwrap();
    assert!(g.recover().unwrap().is_none() && live.exists());
    drop(other);
    let said = g.recover().unwrap().unwrap();
    assert!(said.contains("Save #1"), "{said}");
    g.record.writer.finish();
    assert!(!live.exists() && files(&runs).is_empty(), "nothing left");
    // Also after one more start, from its files alone.
    g.saves.open_in("surf_anubis", &saves);
    assert!(g.recover().unwrap().is_none());
    assert_eq!(g.saves.list.len(), 1);
    c.run("sl_load");
    g.actions(&mut c);
    let now = clock(&g);
    assert!(now < lost && now > lost - 5.1, "{now} {lost}");
    assert_eq!(g.player.pos, end.player.pos);
    assert_eq!(g.player.vel, end.player.vel);
    // The line to it is the one that was flown.
    let line = &g.saves.trail;
    let n = line.points.len() - 2;
    assert!(n > 200, "{n}");
    assert!(line.ticks.abs_diff(trail.ticks) <= LIVE as u32 + 1);
    let flown = trail.pairs();
    let near = |p: V, [a, b]: [V; 2]| {
        let (way, to) = (add(b, scale(a, -1.)), add(p, scale(a, -1.)));
        let t = (dot(way, to) / dot(way, way).max(1e-6)).clamp(0., 1.);
        let off = add(to, scale(way, -t));
        dot(off, off) < 0.25
    };
    for p in &line.points[..n] {
        assert!(flown.iter().any(|&s| near(*p, s)), "{p:?}");
    }
    let (a, b) = (line.points[0], trail.points[0]);
    assert!((a[0] - b[0]).abs() < 10., "{a:?} {b:?}");
    // The run goes on from there, and it is all one recording.
    let mut hand = Hand::new(0);
    hand.play(&mut g, &mut c, 2.);
    let on = g.record.kept_now(&g.player).unwrap();
    assert_eq!(on.cuts.len(), cuts + 1);
    assert_eq!(on.cuts.last(), Some(&end.ticks));
    let said = g.replay_run(on).unwrap();
    assert!(said.contains("2 segments"), "{said}");
    // Given up or left on purpose: nothing stays behind.
    for quit in [true, false] {
        c.run("sl_load");
        g.actions(&mut c);
        hand.play(&mut g, &mut c, 6.);
        g.record.writer.finish();
        assert!(live.exists());
        if quit {
            g.leave_map();
        } else {
            g.restart();
        }
        g.record.writer.finish();
        assert!(!live.exists(), "quit {quit}");
    }
}

/// The disk is full, or whatever: what a crash would leave is all there is.
#[test]
fn the_last_copy_of_a_run_stays_when_nothing_else_could_be_written() {
    let dir = Folder::new("last-copy");
    let live = dir.0.join(LIVE_FILE);
    // A file where a folder is needed.
    let no = dir.0.join("no");
    fs::write(&no, "").unwrap();
    let mut w = super::writer::Writer::default();
    for good in [false, true] {
        w.send(Job::Live(Some(sample()), live.clone()));
        let to = if good { &dir.0 } else { &no };
        w.send(Job::Keep(sample(), Some(to.clone())));
        w.send(Job::Live(None, live.clone()));
        w.finish();
        assert_eq!(live.exists(), !good);
    }
    // Another game has the folder: nothing of its run is touched, and it is
    // said once.
    fs::write(&live, "theirs").unwrap();
    let theirs = own(&dir.0).unwrap();
    while w.done().is_some() {}
    for _ in 0..3 {
        w.send(Job::Live(Some(sample()), live.clone()));
    }
    w.send(Job::Live(None, live.clone()));
    let mut said = vec![];
    while said.is_empty() {
        said.extend(w.done());
    }
    let Said::Failed(text) = said.remove(0) else {
        panic!("no word of it");
    };
    assert!(text.contains("another game"), "{text}");
    w.finish();
    assert_eq!(fs::read(&live).unwrap(), b"theirs");
    drop(theirs);
}

/// Begin at every snapshot of it and fly on: the same way, and at each later
/// one the same state, down to the HUD. How many there were.
fn from_snapshots(g: &mut Game, run: Run, place: &str) -> usize {
    let run = Arc::new(run);
    // The HUD of the first moments remembers what was before the recording.
    let snaps = run.snaps.iter().enumerate().filter(|s| s.1.ticks > 20);
    for (i, s) in snaps.clone() {
        g.ticks = 0;
        let mut r = Replay::begin(run.clone(), Some(s), g).unwrap();
        let mut later = run.snaps[i + 1..].iter().peekable();
        while r.ticks < s.ticks + 250 {
            if let Some(next) = later.next_if(|n| n.at <= r.pos()) {
                assert_eq!(r.snap(g).text(), next.text(), "{place}, from {}", s.ticks);
            }
            let at = r.ticks;
            match r.next(g).unwrap() {
                Seen::End => break,
                Seen::Path(pos) => {
                    let way = format!("{place}: {at} from {}", s.ticks);
                    assert!(super::file::same(pos, g.player.pos), "{way}");
                }
                Seen::Mark(pos, vel) => {
                    assert_eq!((pos, vel), (g.player.pos, Some(g.player.vel)));
                }
                _ => {}
            }
        }
    }
    snaps.count()
}

/// Every start of every course: boosters, stages, teleports back, water, and
/// going back to saves in between.
#[test]
#[ignore = "requires the local reviewed maps and exclusive mover access"]
fn practice_recorded_tries_match_on_every_course() {
    use crate::maps;
    const KEYS: [(&str, i32); 6] = [
        ("W", 26),
        ("A", 4),
        ("D", 7),
        ("Space", 44),
        ("Left Ctrl", 224),
        ("Q", 20),
    ];
    let _guard = MOVER.lock().unwrap();
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut random = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let (mut tries, mut back, mut cuts, mut stored) = (0, 0, 0, 0);
    let mut snaps = 0;
    let dir = Folder::new("every-course");
    for level in ["anubis", "boreas", "demise", "tensor2", "garden", "null"] {
        let level = &format!("surf_{level}");
        let files = maps::open(level).unwrap();
        let path = maps::find(level).unwrap().1;
        let mut g = Game::new(path.to_str().unwrap(), None).unwrap();
        g.points = maps::viewpoints(&files).unwrap();
        g.course = Some(Course::load(&crate::paths::maps(), level).unwrap());
        g.saves.open_in(level, &dir.0);
        g.enable_history().unwrap();
        g.record.snap_every = Some(8);
        let starts = (1..30).map(|s| (0, s)).chain((1..12).map(|b| (b, 1)));
        for (track, stage) in starts {
            if g.place(track, stage, true).is_err() {
                continue;
            }
            let mut c = Console::new(level, false);
            let mut q = Input::new(0);
            let (mut at, mut turn) = (0, 0.);
            let mut held = vec![];
            for frame in 0..1200 {
                let mut events = vec![];
                for _ in 0..12 {
                    at += 1_000_000;
                    let mut e = Event::sample(at, 5, "");
                    (e.dx, e.dy) = (turn, random(3) as f32 - 1.);
                    events.push(e);
                }
                if frame == 0 || random(12) == 0 {
                    turn = random(21) as f32 * 0.5 - 5.;
                    // Off at once, and rarely stopping.
                    let which = if frame == 0 { 0 } else { random(24).min(5) };
                    let (key, code) = KEYS[which as usize % 6];
                    let down = !held.contains(&key);
                    if down {
                        held.push(key);
                    } else {
                        held.retain(|k| *k != key);
                    }
                    let mut e = Event::sample(at, if down { 2 } else { 3 }, key);
                    e.key = code;
                    events.push(e);
                }
                let mut events = events.into_iter();
                q.poll(|| events.next());
                q.frame(at, &mut c, &mut g, false, |g, c| {
                    g.tick(c);
                    true
                });
                if g.record.tape.is_none() || frame % 150 != 149 {
                    continue;
                }
                match frame / 150 % 4 {
                    0 => c.run("sl_save"),
                    1 => c.run("rewind 0.7"),
                    2 => {
                        // As if the game had been started again.
                        g.saves.forget_memory();
                        g.record.writer.finish();
                        stored += 1;
                        c.run("sl_load");
                    }
                    _ => c.run("sl_load"),
                }
                g.actions(&mut c);
                let said = c.lines.back().unwrap();
                assert!(!said.starts_with("error"), "{said}");
            }
            let run = g.record.so_far(&g.player).expect("no recording");
            back += g.player.teleports.min(1);
            cuts += run.cuts.len();
            let place = format!("{level} {track}/{stage}: {}", g.course_label);
            let ticks = run.ticks;
            let said = g.replay_run(run.clone());
            assert!(said.is_ok(), "{place}, {ticks} ticks: {said:?}");
            snaps += from_snapshots(&mut g, run, &place);
            tries += 1;
        }
    }
    eprintln!("{tries} tries equal, {back} with teleports, {cuts} loads, {stored} from disk");
    eprintln!("from {snaps} snapshots the same way");
    assert!(snaps > 300);
    assert!(tries > 30 && back > 10 && cuts > 40 && stored > 60);
}

#[test]
fn a_rewind_leads_back_into_the_recording_it_came_from() {
    let mut r = super::Recorder::default();
    let p = Player::default();
    let mut tape = r.new_tape(Head::default(), false);
    let fly = |t: &mut super::Tape, n: u32| {
        for _ in 0..n {
            t.put(Item::Tick);
            t.run.ticks += 1;
        }
    };
    fly(&mut tape, 40);
    r.tape = Some(tape);
    r.now = 5_000_000;
    let early = r.mark();
    fly(r.tape.as_mut().unwrap(), 20);
    let save = r.copy(&p).unwrap();
    // The run ends, the next one has its own recording.
    r.stop(60);
    let next = r.new_tape(Head::default(), false);
    r.tape = Some(next);
    fly(r.tape.as_mut().unwrap(), 5);
    let late = r.mark();
    fly(r.tape.as_mut().unwrap(), 5);
    r.rewound(late);
    let t = r.tape.as_ref().unwrap();
    assert_eq!((t.id, t.run.ticks, &t.run.cuts[..]), (2, 5, &[5][..]));
    r.rewound(early);
    let t = r.tape.as_ref().unwrap();
    assert_eq!((t.id, t.run.ticks, &t.run.cuts[..]), (1, 40, &[40][..]));
    assert_eq!(t.run.items().unwrap().len(), 41);
    assert!(r.old.is_empty(), "the later one never happened");
    // Going on from the save leaves the save itself alone.
    r.resume(Some(save.clone()), Item::Cut, &p);
    fly(r.tape.as_mut().unwrap(), 3);
    assert_eq!(r.tape.as_ref().unwrap().run.ticks, 63);
    assert_eq!((save.run.ticks, save.run.cuts.len()), (60, 0));
    assert_eq!(save.run.items().unwrap().len(), 61);
    r.rewound(None);
    assert!(r.tape.is_none());
}

#[test]
fn input_keeps_its_place_between_the_ticks() {
    let mut p = Pace::default();
    // At the beginning nobody knows; the earliest input of a tick shows it.
    assert_eq!(p.time(0, 4000), 4000. / 15000.);
    assert_eq!(p.time(1, 15_000), 1. + 4000. / 15000.);
    assert_eq!(p.time(2, 12_000), 2. + 1000. / 15000.);
    // A tick may come late, but never after input that is behind it.
    assert_eq!(p.time(2, 20_000), 3.);
    assert_eq!(p.time(3, 0), 3.);
    // From a snapshot that was made some ticks later, it is the same.
    let (mut a, mut b) = (p, p.from(7));
    assert_eq!(b.tick, 7);
    for (tick, us) in [(7, 66_000), (8, 3000), (9, i64::MAX), (9, i64::MIN)] {
        assert_eq!(a.time(tick, us), b.time(tick, us));
    }
}

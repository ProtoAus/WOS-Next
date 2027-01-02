// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    install::{Boot, Folder, safe},
    release::{Offer, Release},
    *,
};
use std::{fs, path::PathBuf};

// A note signed with a key that was thrown away.
const KEY: &str = "03baf220a3f1761362b901a6828953033f360c705638dbbb26aafc87f68c7014";
const SIGNATURE: &str = "e899223cc46853e957acfee93e44e208987e64f7009d5731e68b477afe57da7d72e848a197469949aa6b9393e91e91a6578955415f1faebd92a8e8eb7c2c4e0c";
const BODY: &str = "wos-next update 1
release 6 v0.1.0-alpha.6
linux-x86_64 7744992 ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb
windows-x64 10782999 3e23e8160039594a33894f6564e1b1348bbd7a0088d42c4acb73eeaed59c009d
";

fn release(number: u32) -> Release {
    Release {
        number,
        tag: format!("v0.1.0-alpha.{number}"),
    }
}
fn args(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

#[test]
fn only_an_unchanged_note_from_the_owner_counts() {
    let note = format!("{BODY}signature {SIGNATURE}\n");
    let other = "00".repeat(32);
    let offer = Offer::signed(&note, &[&other, KEY]).unwrap();
    assert_eq!(offer.release, release(6));
    let size = if cfg!(windows) { 10782999 } else { 7744992 };
    assert_eq!(offer.size, size);
    assert!(Offer::signed(&note, &[&other]).is_err());
    for (from, to) in [
        ("release 6", "release 7"),
        ("7744992 ca", "7744992 cb"),
        ("alpha.6", "alpha.1"),
        ("signature ", "signature 00"),
        ("signature ", ""),
        ("update 1\n", "update 1\n\n"),
    ] {
        let changed = note.replacen(from, to, 1);
        assert_ne!(changed, note);
        assert!(Offer::signed(&changed, &[KEY]).is_err(), "{from}");
    }
    // Lines after the signature were never signed, so they void it.
    assert!(Offer::signed(&format!("{note}release 9 v9\n"), &[KEY]).is_err());
    for bad in ["", "signature ", "release 6 v1", "<html>Not found</html>"] {
        assert!(Offer::signed(bad, &[KEY]).is_err());
    }
}
#[test]
fn release_names_cannot_leave_the_download_page() {
    assert_eq!(Release::parse("5 v0.1.0-alpha.5\n"), Some(release(5)));
    assert_eq!(release(5).short(), "alpha.5");
    for bad in [
        "",
        "5",
        "0 v1",
        "-1 v1",
        "x v1",
        "5 1.0",
        "5 v1/../../x",
        "5 v1?x",
        "5 v1 x",
    ] {
        assert_eq!(Release::parse(bad), None, "{bad}");
    }
    for good in [
        "README.md",
        "lib/libSDL3.so.0",
        "licenses/rooms-rust/a-1.0/LICENSE",
    ] {
        assert!(safe(good), "{good}");
    }
    for bad in [
        "",
        "/etc/passwd",
        "../wosnext",
        "lib/../../x",
        "lib//x",
        "a\\b",
        "C:x",
        ".hidden",
        "cfg/config.cfg",
        "Maps/surf_x.bsp",
        "saves/x",
        "runs/x",
        "cache/update/refused",
    ] {
        assert!(!safe(bad), "{bad}");
    }
}
#[test]
fn a_restart_keeps_the_options_and_takes_the_current_map() {
    for (before, level, after) in [
        ("", "", "--updated"),
        ("", "surf_x", "--map surf_x --updated"),
        (
            "surf_old --gamepad",
            "surf_x",
            "--map surf_x --gamepad --updated",
        ),
        ("surf_old --gamepad", "", "--gamepad --updated"),
        (
            "--map surf_old --switched --no-sound --updated",
            "surf_x",
            "--map surf_x --no-sound --updated",
        ),
        (
            "--online profile",
            "surf_x",
            "--map surf_x --online profile --updated",
        ),
    ] {
        let next = again(&args(before), level);
        assert_eq!(next, args(after));
        assert!(crate::online::public_menu(&next), "{after}");
    }
}

/// A game folder with a release, and some things of a player.
struct Game(PathBuf);
impl Game {
    fn new(name: &str) -> (Self, Folder) {
        let dir = std::env::temp_dir().join(format!("wos-update-{name}-{}", std::process::id()));
        for (file, text) in [
            (PROGRAM, "program 5"),
            ("README.md", "same"),
            ("lib/a.so", "library 5"),
            ("online/address", "their own server"),
            ("cfg/config.cfg", "mine"),
            ("maps/surf_x.bsp", "map"),
        ] {
            let path = dir.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let folder = Folder::at(&dir);
        (Self(dir), folder)
    }
    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.0.join(file)).unwrap_or_default()
    }
    fn has(&self, file: &str) -> bool {
        self.0.join(file).exists()
    }
    /// What prepare() leaves behind when all is well.
    fn stage(&self, folder: &Folder, number: u32) {
        drop(folder.lock().unwrap().unwrap());
        for (file, text) in [
            (PROGRAM, format!("program {number}")),
            ("README.md", "same".into()),
            ("lib/a.so", format!("library {number}")),
            ("lib/b.so", "another".into()),
            ("online/address", "the usual server".into()),
            ("online/host", "play.example.org".into()),
        ] {
            let path = self.0.join("cache/update/new").join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }
    fn is(&self, number: u32) {
        assert_eq!(self.read(PROGRAM), format!("program {number}"));
        assert_eq!(self.read("lib/a.so"), format!("library {number}"));
        assert_eq!(self.read("README.md"), "same");
        assert_eq!(self.read("online/address"), "their own server");
        assert_eq!(self.read("cfg/config.cfg"), "mine");
        assert_eq!(self.read("maps/surf_x.bsp"), "map");
    }
}
impl Drop for Game {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
const PROGRAM: &str = if cfg!(windows) {
    "WOS-Next.exe"
} else {
    "wosnext-rooms"
};
fn plays(boot: Boot) -> bool {
    matches!(boot, Boot::Play)
}

#[test]
fn an_update_that_starts_is_kept_and_cleans_up() {
    let (game, folder) = Game::new("good");
    assert!(plays(folder.boot(&release(5))));
    assert!(!game.has("cache"));
    game.stage(&folder, 6);
    folder.swap(&release(6)).unwrap();
    game.is(6);
    assert_eq!(game.read("lib/b.so"), "another");
    // Unchanged files were left alone.
    assert!(!game.has("cache/update/old/README.md"));
    assert_eq!(game.read("cache/update/old/lib/a.so"), "library 5");
    // A second window of the old version sees that it is outdated.
    assert_eq!(folder.installed(), Some(release(6)));
    assert!(plays(folder.boot(&release(6))));
    assert_eq!(folder.trial(), Some((6, 1)));
    folder.settle();
    assert_eq!(folder.trial(), None);
    assert!(!game.has("cache/update/old"));
    assert!(plays(folder.boot(&release(6))));
    game.is(6);
}
#[test]
fn a_second_way_to_the_server_is_added_only_for_the_same_server() {
    for (own, host) in [
        ("their own server", ""),
        ("the usual server", "play.example.org"),
    ] {
        let (game, folder) = Game::new(&format!("host-{}", host.len()));
        fs::write(game.0.join("online/address"), own).unwrap();
        game.stage(&folder, 6);
        folder.swap(&release(6)).unwrap();
        assert_eq!(game.read("online/address"), own);
        assert_eq!(game.read("online/host"), host);
    }
}

#[test]
fn a_version_that_never_starts_goes_back_and_is_not_tried_again() {
    let (game, folder) = Game::new("bad");
    game.stage(&folder, 6);
    folder.swap(&release(6)).unwrap();
    assert!(plays(folder.boot(&release(6))));
    assert!(plays(folder.boot(&release(6))));
    assert!(matches!(folder.boot(&release(6)), Boot::Again));
    game.is(5);
    assert_eq!(folder.refused(), Some(6));
    assert_eq!(folder.installed(), None);
    assert!(plays(folder.boot(&release(5))));
    // The next release gets its chance, and a failed one costs nothing.
    game.stage(&folder, 7);
    folder.swap(&release(7)).unwrap();
    assert!(plays(folder.boot(&release(7))));
    folder.settle();
    game.is(7);
}
#[test]
fn a_power_cut_at_any_file_leaves_a_game_that_starts() {
    for moved in 0..=2 {
        let (game, folder) = Game::new(&format!("cut{moved}"));
        game.stage(&folder, 6);
        // As swap() does it, until the power goes out.
        fs::write(game.0.join("cache/update/swapping"), "6").unwrap();
        for file in ["lib/a.so", PROGRAM].into_iter().take(moved) {
            let old = game.0.join("cache/update/old").join(file);
            fs::create_dir_all(old.parent().unwrap()).unwrap();
            fs::rename(game.0.join(file), old).unwrap();
            fs::rename(
                game.0.join("cache/update/new").join(file),
                game.0.join(file),
            )
            .unwrap();
        }
        let running = if moved == 2 { 6 } else { 5 };
        assert_eq!(plays(folder.boot(&release(running))), moved == 0);
        game.is(5);
        assert_eq!(folder.refused(), None);
        assert!(plays(folder.boot(&release(5))));
    }
}
#[test]
fn a_version_unpacked_by_hand_wins_over_old_notes() {
    let (game, folder) = Game::new("hand");
    game.stage(&folder, 6);
    folder.swap(&release(6)).unwrap();
    for (file, text) in [(PROGRAM, "program 5"), ("lib/a.so", "library 5")] {
        fs::write(game.0.join(file), text).unwrap();
    }
    assert!(plays(folder.boot(&release(5))));
    assert_eq!((folder.trial(), folder.installed()), (None, None));
    game.is(5);
}
#[test]
fn two_windows_do_not_share_the_work() {
    let (_game, folder) = Game::new("two");
    let first = folder.lock().unwrap();
    assert!(first.is_some());
    assert!(folder.lock().unwrap().is_none());
    drop(first);
    assert!(folder.lock().unwrap().is_some());
}
#[cfg(unix)]
#[test]
fn a_new_program_has_to_answer_first() {
    let (game, folder) = Game::new("ask");
    drop(folder.lock().unwrap().unwrap());
    let script = |text: &str| {
        let text = format!("#!/bin/sh\n{text}\n");
        vec![
            ("README.md".to_owned(), b"same".to_vec(), false),
            (PROGRAM.to_owned(), text.into_bytes(), true),
        ]
    };
    let good = release(6).report();
    folder
        .prepare(&release(6), script(&format!("echo '{good}'")))
        .unwrap();
    for bad in [
        "exit 1",
        "echo source",
        &format!("echo '{}'", release(5).report()),
    ] {
        assert!(folder.prepare(&release(6), script(bad)).is_err(), "{bad}");
    }
    let mut files = script("exit 0");
    files.push(("cfg/config.cfg".into(), vec![], false));
    assert!(folder.prepare(&release(6), files).is_err());
    assert!(folder.prepare(&release(6), vec![]).is_err());
    game.is(5);
}
/// One entry as GNU tar writes it.
fn entry(name: &str, kind: u8, mode: &str, data: &[u8]) -> Vec<u8> {
    let mut head = [0; 512];
    head[..name.len()].copy_from_slice(name.as_bytes());
    head[100..107].copy_from_slice(mode.as_bytes());
    head[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
    head[148..156].fill(b' ');
    head[156] = kind;
    head[257..265].copy_from_slice(b"ustar  \0");
    let sum: u32 = head.iter().map(|b| u32::from(*b)).sum();
    head[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    let mut out = head.to_vec();
    out.extend(data);
    out.resize(out.len().next_multiple_of(512), 0);
    out
}
#[test]
fn archives_with_long_names_unpack() {
    let long = format!("WOS-Next/licenses/{}/LICENSE", "x".repeat(100));
    let tar = [
        entry("WOS-Next/", b'5', "0000755", b""),
        entry("WOS-Next/wosnext-rooms", b'0', "0000755", &[7; 600]),
        entry(
            "././@LongLink",
            b'L',
            "0000644",
            format!("{long}\0").as_bytes(),
        ),
        entry(&long[..100], b'0', "0000644", b"text"),
        entry("WOS-Next/README.md", b'0', "0000644", b""),
        vec![0; 1024],
    ]
    .concat();
    let files = install::untar(&tar).unwrap();
    let expected = [
        ("WOS-Next/wosnext-rooms", vec![7; 600], true),
        (&long, b"text".to_vec(), false),
        ("WOS-Next/README.md", vec![], false),
    ];
    assert_eq!(files, expected.map(|(n, d, r)| (n.to_owned(), d, r)));
    assert!(install::untar(&tar[..tar.len() - 1600]).is_none());
    let mut damaged = tar.clone();
    damaged[512 + 130] ^= 1;
    assert!(install::untar(&damaged).is_none());
    let link = entry("WOS-Next/x", b'2', "0000777", b"");
    assert!(install::untar(&[link, vec![0; 1024]].concat()).is_none());
}
#[test]
fn downloads_unpack_and_damaged_ones_do_not() {
    let Some(files) = std::env::var_os("WOS_UPDATE_PACKAGES") else {
        return;
    };
    for entry in fs::read_dir(files).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_file() {
            continue;
        }
        let bytes = fs::read(path).unwrap();
        let files = install::unpack(&bytes).unwrap();
        let program = files
            .iter()
            .find(|f| matches!(f.0.as_str(), "wosnext-rooms" | "WOS-Next.exe"));
        assert!(program.unwrap().1.len() > 1 << 20 && program.unwrap().2);
        assert!(files.len() > 30 && files.iter().all(|f| safe(&f.0)));
        assert!(install::unpack(&bytes[..bytes.len() - 100]).is_err());
        assert!(install::unpack(&bytes[100..]).is_err());
    }
}

fn updater(menu: bool, state: State, now: Instant) -> Updater {
    Updater {
        shared: Arc::new(Shared {
            state: Mutex::new(state),
            progress: Default::default(),
        }),
        own: release(5),
        start: now,
        _wake: mpsc::channel().0,
        menu,
        welcome: false,
        proven: true,
        asked: None,
        failed: None,
    }
}
#[test]
fn it_restarts_by_itself_only_in_an_untouched_menu() {
    let now = Instant::now();
    let later = |s| now + Duration::from_secs(s);
    let idle = Scene {
        idle: true,
        ..Scene::default()
    };
    let mut u = updater(true, State::Loading(release(6)), now);
    assert!(!u.frame(idle, false, later(1)));
    assert_eq!(u.hint(idle, now).unwrap(), ("Updating  0%".into(), false));
    *u.shared.state() = State::Done(release(6));
    assert!(u.frame(idle, false, later(2)));
    // Somebody who already picked a map, or a slow line, gets the key instead.
    let busy = Scene::default();
    for (scene, at) in [(busy, 2), (idle, 61)] {
        let mut u = updater(true, State::Loading(release(6)), now);
        assert!(!u.frame(scene, false, later(at)));
        assert_eq!(u.hint(scene, later(at)), None);
        *u.shared.state() = State::Done(release(6));
        assert!(!u.frame(idle, false, later(at + 1)));
        let hint = u.hint(idle, later(at + 1)).unwrap();
        assert_eq!(hint, ("Update alpha.6 ready    F8".into(), true));
        assert!(u.frame(idle, true, later(at + 2)));
    }
}
#[test]
fn a_run_needs_a_second_press_and_a_tournament_is_left_alone() {
    let now = Instant::now();
    let later = |s| now + Duration::from_secs(s);
    let run = Scene {
        running: true,
        ..Scene::default()
    };
    let mut u = updater(false, State::Done(release(6)), now);
    assert!(!u.frame(run, true, later(1)));
    assert!(u.hint(run, later(1)).unwrap().0.contains("F8 again"));
    assert!(!u.frame(run, false, later(7)));
    assert!(!u.frame(run, true, later(8)));
    assert!(u.frame(run, true, later(9)));
    let cup = Scene {
        match_on: true,
        ..Scene::default()
    };
    let mut u = updater(false, State::Done(release(6)), now);
    assert!(!u.frame(cup, true, later(1)));
    assert!(!u.frame(cup, true, later(2)));
    assert_eq!(u.hint(cup, later(2)), None);
}

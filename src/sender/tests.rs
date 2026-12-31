// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

struct Program(PathBuf);
impl Program {
    /// Each start adds a line to `log` beside it.
    fn new(name: &str, body: &str) -> Self {
        let dir = env::temp_dir().join(format!("wosnext-sender-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let file = dir.join(FILE);
        let log = dir.join("log");
        let text = format!("#!/bin/sh\necho \"$1 $2\" >>'{}'\n{body}\n", log.display());
        fs::write(&file, text).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
        Self(dir)
    }
    fn starts(&self) -> usize {
        let log = fs::read_to_string(self.0.join("log")).unwrap_or_default();
        log.lines().count()
    }
}
impl Drop for Program {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Play {
    sender: Sender,
    saves: Saves,
    c: Console,
    now: Instant,
}
impl Play {
    fn new(p: &Program) -> Self {
        Self {
            sender: Sender::with(p.0.join(FILE).into()),
            saves: Saves::default(),
            c: Console::new("surf_test", false),
            now: Instant::now(),
        }
    }
    fn frame(&mut self, kept: bool) {
        self.sender
            .frame(kept, self.now, &mut self.saves, &mut self.c);
    }
    /// Frames until the program ended. The clock of the game stands.
    fn over(&mut self) {
        for _ in 0..5000 {
            self.frame(false);
            if !self.sender.busy {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("it never ended");
    }
    fn said(&self) -> Vec<&str> {
        let lines = self.c.lines.iter().map(String::as_str);
        lines.filter(|l| l.starts_with("T ")).collect()
    }
}

#[test]
fn a_saved_run_is_told_once_and_the_answer_is_shown() {
    let p = Program::new("ok", "echo 'T looking'; echo 'ok T Confirmed'");
    let mut g = Play::new(&p);
    for _ in 0..50 {
        g.frame(false);
    }
    assert_eq!(p.starts(), 0, "nothing was saved yet");
    g.frame(true);
    g.over();
    assert_eq!(p.starts(), 1);
    assert_eq!(g.said(), ["T looking", "T Confirmed"]);
    assert_eq!(g.saves.note(), Some(("T Confirmed", false)));
    assert!(g.saves.apart(), "the save window would hide it");
    let log = fs::read_to_string(p.0.join("log")).unwrap();
    let exe = env::current_exe().unwrap();
    assert_eq!(log, format!("--auto {}\n", exe.display()));
    g.now += Duration::from_secs(3600);
    g.over();
    assert_eq!(p.starts(), 1, "only a new run is a reason");
}

#[test]
fn a_run_saved_while_it_works_starts_it_once_more() {
    let p = Program::new("more", "sleep 0.2");
    let mut g = Play::new(&p);
    for _ in 0..5 {
        g.frame(true);
    }
    g.over();
    g.over();
    assert_eq!(p.starts(), 2);
}

#[test]
fn it_is_asked_again_later_and_trouble_is_shown_once() {
    let p = Program::new("later", "echo 'bad T no answer'; exit 75");
    let mut g = Play::new(&p);
    g.frame(true);
    g.over();
    for (i, wait) in [20, 60, 120, 300, 300].into_iter().enumerate() {
        g.now += Duration::from_secs(wait - 1);
        g.over();
        assert_eq!(p.starts(), i + 1);
        g.now += Duration::from_secs(1);
        g.over();
        assert_eq!(p.starts(), i + 2);
    }
    assert_eq!(g.said(), ["T no answer"]);
    g.frame(true);
    g.over();
    g.now += Duration::from_secs(20);
    g.over();
    assert_eq!(p.starts(), 8, "a new run begins with short waits again");
}

#[test]
fn off_starts_nothing_and_on_again_makes_up_for_it() {
    let p = Program::new("off", "exit 0");
    let mut g = Play::new(&p);
    g.c.run("run_send 0");
    g.frame(true);
    g.over();
    assert_eq!(p.starts(), 0);
    g.c.run("run_send 1");
    g.over();
    assert_eq!(p.starts(), 1);
}

#[test]
fn a_broken_one_costs_a_line_and_nothing_else() {
    let p = Program::new("bad", "echo before; exit 3");
    let mut g = Play::new(&p);
    g.frame(true);
    g.over();
    assert!(g.c.lines.iter().any(|l| l == "sender failed"));
    assert_eq!(g.saves.note(), None);

    let p = Program::new("odd", "printf 'ok T \\033[2J\\303\\244%0999d\\n' 0");
    let mut g = Play::new(&p);
    g.frame(true);
    g.over();
    assert_eq!(g.saves.note().unwrap().0, format!("T [2J{:0152}", 0));

    // More than is read: it must not hang either of the two.
    let p = Program::new("loud", "yes | head -c 300000; exit 0");
    let mut g = Play::new(&p);
    g.frame(true);
    g.over();
    assert_eq!(p.starts(), 1);

    fs::remove_file(p.0.join(FILE)).unwrap();
    g.frame(true);
    g.over();
    assert!(g.c.lines.back().unwrap().starts_with("sender: "));
}

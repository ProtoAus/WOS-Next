// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::{cell::RefCell, rc::Rc, sync::mpsc::channel};

const ID: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde";

/// World of Surf's answers in this order, and what it was asked.
struct Desk {
    dir: PathBuf,
    asked: Rc<RefCell<Vec<String>>>,
    answers: Rc<RefCell<VecDeque<(i32, &'static str)>>>,
    told: Receiver<Told>,
    worker: Worker<'static>,
}
impl Desk {
    fn new(name: &str, linked: bool) -> Self {
        let dir = std::env::temp_dir().join(format!("wos-official-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("runs/surf_a")).unwrap();
        if linked {
            Key::create(&dir.join("account.key")).unwrap();
        }
        let asked = Rc::new(RefCell::new(vec![]));
        let answers = Rc::new(RefCell::new(VecDeque::new()));
        let (told, heard) = channel();
        let (a, b) = (asked.clone(), answers.clone());
        let send = move |path: &str, body: Body| {
            a.borrow_mut().push(match body {
                Body::None => format!("? {path}"),
                Body::Form(form) => format!("{path} {form}"),
                Body::Tape(tape, key, sig) => {
                    assert_eq!((key.len(), sig.len()), (64, 128));
                    format!("{path} {}", tape.len())
                }
            });
            let (status, text) = b.borrow_mut().pop_front().unwrap_or_default();
            Answer::read(status, text)
        };
        let places = Places {
            key: dir.join("account.key"),
            sent: dir.join("account.sent"),
            runs: dir.join("runs"),
        };
        let mut worker = Worker::new(places, told, Box::new(send));
        worker.ask(Ask::Sending(true));
        Self {
            dir,
            asked,
            answers,
            told: heard,
            worker,
        }
    }
    fn tape(&self, group: &str, ticks: u32, last: char, map: &str, parts: u8) -> String {
        let digest = format!("{ID}{last}");
        let mut bytes = vec![0; HEADER + 24 * 3 + 32];
        bytes[..8].copy_from_slice(b"WOSLOC01");
        bytes[36..36 + map.len()].copy_from_slice(map.as_bytes());
        bytes[164] = parts;
        let name = format!("runs/surf_a/1-{group}-{ticks}-{digest}.wosl");
        fs::write(self.dir.join(name), bytes).unwrap();
        digest
    }
    fn answer(&self, answers: &[(i32, &'static str)]) {
        self.answers.borrow_mut().extend(answers);
    }
    /// Everything that is due, as if the time had passed.
    fn go(&mut self) {
        for _ in 0..40 {
            if self.answers.borrow().is_empty() {
                break;
            }
            let Some(due) = self.worker.due() else { break };
            self.worker.step(due);
        }
        assert!(
            self.answers.borrow().is_empty(),
            "{:?}",
            self.asked.borrow()
        );
    }
    fn said(&self) -> Vec<Told> {
        let quiet = |t: &Told| !matches!(t, Told::Waiting(_) | Told::State(State::Checking));
        self.told.try_iter().filter(quiet).collect()
    }
    fn paths(&self) -> Vec<String> {
        let asked = std::mem::take(&mut *self.asked.borrow_mut());
        let path = |s: &String| s.split(' ').next().unwrap().to_owned();
        asked.iter().map(path).collect()
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
const HELLO: (i32, &str) = (
    200,
    "ok 1\nserver 203.0.113.5:44033\nnonce abababababababababababababababab\n",
);
const WHO: (i32, &str) = (200, "ok 1\nstate linked\nname Lex W\nwho 01234567\n");

#[test]
fn nothing_leaves_this_computer_without_a_link() {
    let mut d = Desk::new("quiet", false);
    d.worker.step(Instant::now());
    d.tape("aa", 900, '1', "surf_a", 1);
    d.worker.ask(Ask::Kept);
    assert_eq!(d.said(), [Told::State(State::Off), Told::Hint]);
    assert!(d.worker.due().is_none() && d.paths().is_empty());
    assert!(!d.dir.join("account.key").exists());
}

#[test]
fn links_with_the_four_digits_and_sends_what_was_saved() {
    let mut d = Desk::new("link", false);
    d.worker.step(Instant::now());
    let best = d.tape("aa", 900, '1', "surf_a", 1);
    d.tape("aa", 950, '2', "surf_a", 1);
    d.tape("bb", 900, '3', "surf_a", 2); // flown on from a save
    d.tape("cc", 900, '4', "bhop_a", 1);
    d.answer(&[HELLO, (200, "ok 1\n")]);
    d.worker.ask(Ask::Link);
    let said = d.said();
    let Some(Told::State(State::Waiting(page))) = said.last() else {
        panic!("{said:?}");
    };
    assert!(page.starts_with("https://proto.bar/ftesurf/board/link?k="));
    d.answer(&[
        (200, "ok 1\nstate wait\n"),
        (0, ""),
        (200, "ok 1\nstate ready\npin 482913\nname Lex W\nwas \n"),
    ]);
    d.go();
    let number = State::Number {
        name: "Lex W".into(),
        was: String::new(),
    };
    assert_eq!(d.said(), [Told::State(number)]);
    assert!(d.worker.due().is_none(), "waits for the player");
    d.answer(&[
        WHO,
        (202, "ok 1\nstate queued\n"),
        (200, "ok 1\nstate queued\n"),
        (
            200,
            "ok 1\nstate filed\nmap surf_a\ntrack 0\nleg 0\nticks 900\ntier ranked\nrank 3\ntotal 40\nbest 13500\n",
        ),
    ]);
    d.asked.borrow_mut().clear();
    d.worker.ask(Ask::Number("0042".into()));
    d.go();
    let line = "surf_a: 0:13.500 is #3 of 40 on the official board.";
    assert_eq!(
        d.said(),
        [
            Told::Mark("01234567".into()),
            Told::State(State::Linked("Lex W".into())),
            Told::Log(line.into()),
            Told::Filed,
            Told::News(
                "1 saved time checked and sent to World of Surf.".into(),
                false
            ),
        ]
    );
    assert_eq!(d.paths(), ["/link/confirm", "/run", "?", "?"]);
    let sent = fs::read_to_string(d.dir.join("account.sent")).unwrap();
    assert_eq!(sent, format!("{best} filed\n"));
    d.worker.ask(Ask::Kept);
    assert!(d.worker.due().is_none(), "sent once");
}

#[test]
fn a_new_time_waits_for_the_server_and_then_tells_the_player() {
    let mut d = Desk::new("later", true);
    d.answer(&[(0, ""), HELLO, WHO]);
    d.go();
    let linked = Told::State(State::Linked("Lex W".into()));
    assert_eq!(
        d.said(),
        [
            Told::State(State::Problem(AWAY)),
            Told::Mark("01234567".into()),
            linked
        ]
    );
    d.paths();
    d.tape("aa", 900, '1', "surf_a", 1);
    d.worker.ask(Ask::Kept);
    d.answer(&[
        (503, "ok 0\nwhy later\n"),
        (429, "ok 0\nwhy slow\n"),
        (
            422,
            "ok 0\nstate refused\nwhy other zones\nmap surf_a\ntrack 2\nleg 0\n",
        ),
    ]);
    d.go();
    let text = "surf_a Bonus 2: not on the official board, your copy differs from the lobbies'. Get the map again in Free Play.";
    assert_eq!(d.said(), [Told::News(text.into(), true)]);
    assert_eq!(d.paths(), ["/run", "/run", "/run"]);
}

#[test]
fn a_forgotten_link_stops_everything_and_keeps_the_tapes() {
    let mut d = Desk::new("unlinked", true);
    d.tape("aa", 900, '1', "surf_a", 1);
    d.tape("bb", 900, '2', "surf_a", 1);
    d.answer(&[HELLO, WHO, (403, "ok 0\nwhy unlinked\n")]);
    d.go();
    let said = d.said();
    assert_eq!(
        said[2..],
        [Told::State(State::Off), Told::News(UNLINKED.into(), true)]
    );
    assert!(d.worker.due().is_none() && !d.dir.join("account.sent").exists());
}

#[test]
fn saved_times_are_summed_up_in_one_sentence() {
    let mut d = Desk::new("sum", true);
    for (group, last) in [("aa", '1'), ("bb", '2'), ("cc", '3')] {
        d.tape(group, 900, last, "surf_a", 1);
    }
    let no = (
        422,
        "ok 0\nstate refused\nwhy other map\nmap surf_a\ntrack 0\nleg 2\n",
    );
    let yes = (
        200,
        "ok 1\nstate filed\nmap surf_a\ntrack 0\nleg 0\nticks 900\ntier community\n",
    );
    d.answer(&[HELLO, WHO, yes, no, no]);
    d.go();
    let text = "1 saved time checked and sent to World of Surf. 2 saved times did not count, the console says why.";
    assert_eq!(d.said().pop(), Some(Told::News(text.into(), false)));
}

#[test]
fn run_send_0_sends_nothing() {
    let mut d = Desk::new("off", true);
    d.worker.ask(Ask::Sending(false));
    d.tape("aa", 900, '1', "surf_a", 1);
    d.answer(&[HELLO, WHO]);
    d.go();
    d.worker.ask(Ask::Kept);
    assert!(d.worker.due().is_none());
    assert_eq!(d.paths(), ["/hello", "/account"]);
    d.worker.ask(Ask::Sending(true));
    assert!(d.worker.due().is_some());
}

#[test]
fn a_wrong_number_or_a_late_one_says_what_to_do() {
    for (answer, text) in [
        ("ok 0\nwhy number\n", WRONG),
        ("ok 0\nwhy code\n", EXPIRED),
        ("ok 0\nwhy banned\n", BANNED),
    ] {
        let mut d = Desk::new("wrong", true);
        d.worker.at = None;
        d.answer(&[
            HELLO,
            (200, "ok 1\n"),
            (200, "ok 1\nstate ready\npin 482913\nname Lex\n"),
        ]);
        d.worker.ask(Ask::Link);
        d.go();
        d.answer(&[(403, answer)]);
        d.worker.ask(Ask::Number("0042".into()));
        assert_eq!(d.said().pop(), Some(Told::State(State::Problem(text))));
        assert!(d.worker.linking.is_none());
    }
    let mut d = Desk::new("late", true);
    d.worker.at = None;
    d.answer(&[HELLO, (200, "ok 1\n")]);
    d.worker.ask(Ask::Link);
    d.worker.step(Instant::now() + PATIENCE + LOOK);
    assert_eq!(d.said().pop(), Some(Told::State(State::Problem(EXPIRED))));
}

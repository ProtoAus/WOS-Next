// SPDX-License-Identifier: GPL-2.0-or-later
use super::super::{Account, Browser, Console, EQUIP, Event, TABS, Tab};
use super::*;

const ID: &str = "0123456789ab";
const DATA: &str = "profile 0123456789ab
stat 506c617974696d65 313268
stat 5752 37
inventory 7
item 12 65535 0 1 426c7565
item 51 0 1 0 50726f70
friends 1 1
friend wos 111111111111 3 0 c3896c69
friend steam 222222222222 3 1 416c6578
friend wos 333333333333 1 0 426f
friend wos 444444444444 2 1 43616d
friend wos 555555555555 4 0 44616e
done
";

fn pending(a: &mut Account, changing: bool) -> mpsc::SyncSender<Reply> {
    let (tx, result) = mpsc::sync_channel(1);
    a.profile_job = Some(Job {
        handle: ID.into(),
        changing,
        result,
        _cancel: mpsc::channel().0,
    });
    tx
}
impl Account {
    pub(crate) fn fixture_profile(&mut self) {
        self.enabled = true;
        self.open = true;
        self.line("linked 0123456789ab");
        self.line("row next surf_example 0 1 135 1 saves");
        self.line("done");
        pending(self, false)
            .send(reply(DATA, true, ID, None))
            .unwrap();
        assert!(self.poll_profile());
    }
}

#[test]
fn seat_labels_are_scoped_to_unambiguous_accepted_contacts() {
    let label = "ab".repeat(16);
    let body = DATA.replace("c3896c69", &format!("c3896c69 {label}"));
    let mut a = Account::default();
    a.fixture_profile();
    a.profile = parse(&body, ID);
    assert_eq!(a.friend_for_seat(&label), Some("111111111111"));
    assert!(a.friend_for_seat("111111111111").is_none());
    let collision = body.replace("416c6578", &format!("416c6578 {label}"));
    a.profile = Some(parse(&collision, ID).unwrap());
    assert!(a.friend_for_seat(&label).is_none());
    assert!(parse(&body.replace(" 3 0 ", " 2 0 "), ID).is_none());
    assert!(parse(&body.replace(&label, "not_a_label"), ID).is_none());
}

#[test]
fn only_a_complete_matching_profile_supplies_friend_handles() {
    let mut a = Account::default();
    a.fixture_profile();
    assert_eq!(a.synced_profile(), Some(ID));
    let profile = a.profile().unwrap();
    assert_eq!(profile.stats[0], ("Playtime".into(), "12h".into()));
    assert_eq!(profile.friends[0].name, "Éli");
    assert_eq!(profile.items[0].colour, 65535);
    assert!(a.is_friend("111111111111") && a.is_friend("222222222222"));
    for other in [
        "333333333333",
        "444444444444",
        "555555555555",
        "Alex",
        "22222222222",
        ID,
    ] {
        assert!(!a.is_friend(other));
    }
    let stale = pending(&mut a, true);
    // Simulate the first response of a *new* request. The previous
    // records stream is sealed against any lines following its `done`.
    a.complete = false;
    a.linked = None;
    a.line("linked aaaaaaaaaaaa");
    assert!(stale.send(reply(DATA, true, ID, None)).is_err());
    assert_eq!(a.synced_profile(), None);
    assert!(!a.is_friend("222222222222") && !a.saved && !a.poll_profile());
}

#[test]
fn no_profile_lookup_from_a_bookmark_closed_panel_or_automatic_record_update() {
    let mut b = Browser::new(false);
    b.story.public.set(ID);
    let a = &mut b.account;
    a.enabled = true;
    a.open = true;
    a.request_profile = true;
    assert!(!a.poll_profile());
    a.open = false;
    a.line("linked 0123456789ab");
    assert!(!a.poll_profile());
    a.line("failed");
    a.open = true;
    a.line("linked 0123456789ab");
    a.line("done");
    assert!(!a.poll_profile() && !a.loading_profile());
    assert!(a.synced_profile().is_none());
}

#[test]
fn profile_is_strict_about_framing_fields_and_utf8() {
    for (from, to) in [
        ("profile", "other"),
        (ID, "0123456789AB"),
        (ID, "bbbbbbbbbbbb"),
        ("313268", "a"),
        ("313268", "AA"),
        ("313268", "ff"),
        ("313268", "410a42"),
        ("inventory 7", ""),
        ("inventory 7", "inventory +1"),
        ("inventory 7", "inventory -2"),
        ("inventory 7", "inventory 9223372036854775808"),
        ("item 12", "item 0"),
        ("item 12", "item 51"),
        ("item 12", "item 65536"),
        ("111111111111", ID),
        ("111111111111", "333333333333"),
        ("222222222222 3", "222222222222 1"),
        ("65535", "65536"),
        ("65535 0 1", "65535 2 1"),
        ("65535 0 1", "65535 0 01"),
        ("friends 1 1", "friends 1"),
        ("friends 1 1", "friends 2 1"),
        ("friend wos", "friend next"),
        ("111111111111", "aaaaaaaaaaaA"),
        ("111111111111", "12345678901234567"),
        ("3 0 c389", "5 0 c389"),
        ("3 0 c389", "3 2 c389"),
        ("3 0 c389", "3 0 66 c389"),
        ("done", ""),
        ("done", "conflict"),
        ("done", "done\ndone"),
    ] {
        assert!(
            reply(&DATA.replacen(from, to, 1), true, ID, None).is_err(),
            "{from} -> {to}"
        );
    }
    for (old, max) in [
        ("506c617974696d65", 48),
        ("313268", 96),
        ("426c7565", 72),
        ("c3896c69", 96),
    ] {
        assert!(parse(&DATA.replace(old, &"61".repeat(max)), ID).is_some());
        assert!(parse(&DATA.replace(old, &"61".repeat(max + 1)), ID).is_none());
    }
    let read_only = parse(&DATA.replace("inventory 7", "inventory -1"), ID).unwrap();
    assert!(read_only.items.iter().all(|i| !i.can_change));
    assert!(
        parse(
            &format!("profile {ID}\ninventory -1\nfriends 0 0\ndone\n"),
            ID
        )
        .is_some()
    );
}

#[test]
fn maximal_snapshot_fits_but_an_extra_row_in_any_section_fails() {
    let stat = format!("stat {} {}\n", "61".repeat(48), "62".repeat(96));
    let mut body = format!(
        "profile {ID}\n{}inventory 9223372036854775807\n",
        stat.repeat(96)
    );
    for id in 1..=128 {
        body += &format!("item {id} 65535 0 1 {}\n", "63".repeat(72));
    }
    body += "friends 1 1\n";
    for id in 1..=1024 {
        let seats = (1..=4)
            .map(|n| format!(" {id:031x}{n}"))
            .collect::<String>();
        body += &format!("friend steam {id:012x} 3 1 {}{seats}\n", "64".repeat(96));
    }
    body += "done\n";
    assert!(reply(&body, true, ID, None).is_ok());
    for (before, extra) in [
        ("inventory", "stat 61 62"),
        ("friends", "item 129 1 1 1 61"),
        ("done", "friend steam aabbccddeeff 3 1 61"),
    ] {
        assert!(parse(&body.replace(before, &format!("{extra}\n{before}")), ID).is_none());
    }
}

#[test]
fn equip_requires_a_new_revision_and_requested_state_with_success_exit() {
    let change = Some(Change {
        revision: 7,
        id: 12,
        on: true,
    });
    let argv = |change| {
        command(ID, change)
            .get_args()
            .map(|s| s.to_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(argv(None), ["--account", "profile", ID]);
    assert_eq!(argv(change), ["--account", "equip", ID, "7", "12", "1"]);
    let updated = DATA.replace("65535 0", "65535 1");
    let confirmed = updated.replace("inventory 7", "inventory 8");
    for response in [
        &updated,
        &DATA.replace("inventory 7", "inventory 8"),
        &updated.replace("inventory 7", "inventory -1"),
    ] {
        assert_eq!(
            reply(response, true, ID, change).err(),
            Some(Problem::Conflict)
        );
    }
    assert!(reply(&confirmed, false, ID, change).is_err());
    let mut a = Account::default();
    a.fixture_profile();
    a.switch_tab(Tab::Items);
    a.selected_item = Some(0);
    assert_eq!(a.equip_caption(), "Equip");
    let tx = pending(&mut a, true);
    assert!(!a.can_equip() && !a.saved && !a.profile().unwrap().items[0].on);
    tx.send(reply(&confirmed, true, ID, change)).unwrap();
    assert!(a.poll_profile() && a.saved && a.selected_item.is_none());
    a.selected_item = Some(0);
    assert_eq!(a.equip_caption(), "Unequip");
    assert_eq!(argv(a.choice()), ["--account", "equip", ID, "8", "12", "0"]);
}

#[test]
fn failure_clears_all_shared_data_but_keeps_the_records() {
    for (body, problem) in [
        ("unavailable", Problem::Unavailable),
        ("unlinked", Problem::Unlinked),
        ("conflict", Problem::Conflict),
        ("failed", Problem::Failed),
        ("unknown", Problem::Failed),
    ] {
        let mut a = Account::default();
        a.fixture_profile();
        a.switch_tab(Tab::Items);
        a.selected_item = Some(0);
        pending(&mut a, true)
            .send(reply(body, false, ID, None))
            .unwrap();
        assert!(a.poll_profile() && !a.poll_profile());
        assert_eq!(a.profile_problem, Some(problem));
        assert!(a.synced_profile().is_none() && !a.can_equip() && !a.saved);
        assert!(a.selected_item.is_none() && !a.is_friend("111111111111"));
        assert_eq!(a.rows.len(), 1);
    }
}

#[test]
fn browse_select_and_disabled_buttons_never_submit_or_set_a_bookmark() {
    let mut c = Console::new("", false);
    let mut b = Browser::new(false);
    b.resize([720., 480.]);
    b.account.fixture_profile();
    c.picker.open = true;
    c.browser = Some(Box::new(b));
    let key = |name| Event::sample(0, 2, name);
    let click = |[x, y, w, h]: [f32; 4]| {
        let mut e = Event::sample(0, 6, "");
        e.key = 1;
        e.x = x + w * 0.5;
        e.y = y + h * 0.5;
        e
    };
    c.event(&key("right"));
    assert_eq!(c.browser.as_ref().unwrap().account.tab, Tab::Profile);
    c.event(&key("tab"));
    let b = c.browser.as_ref().unwrap();
    assert_eq!(b.account.tab, Tab::Items);
    let p = b.records_panel();
    let first = b.account.scroll.row(p.list, p.rows, 0);
    c.event(&key("return"));
    c.event(&click(first));
    assert!(c.browser.as_ref().unwrap().account.can_equip());
    c.event(&key("down"));
    assert!(!c.browser.as_ref().unwrap().account.can_equip());
    c.event(&key("return"));
    c.event(&click(p.controls[EQUIP].unwrap()));
    c.event(&click(p.controls[TABS + Tab::Friends as usize].unwrap()));
    let b = c.browser.as_ref().unwrap();
    assert_eq!(b.account.tab, Tab::Friends);
    assert_eq!(b.account.count(), 5);
    assert!(b.account.selected_item.is_none() && b.account.profile_job.is_none());
    assert!(b.story.public.profile.is_empty() && c.actions.is_empty() && !c.dirty);
    c.event(&key("right"));
    assert_eq!(c.browser.as_ref().unwrap().account.tab, Tab::Records);
}

#[test]
fn item_keyboard_selection_and_friend_scroll_use_the_active_count() {
    let mut c = Console::new("", false);
    let mut b = Browser::new(false);
    let size = [720., 480.];
    b.resize(size);
    let a = &mut b.account;
    a.fixture_profile();
    let extra: String = (100..140).map(|i| format!("item {i} 0 0 1 61\n")).collect();
    let data = DATA
        .replace("friends 1 1", &format!("{extra}friends 1 1"))
        .replace(
            "done",
            &((10..50)
                .map(|i| format!("friend wos {i:012x} 3 1 61\n"))
                .collect::<String>()
                + "done"),
        );
    a.profile = parse(&data, ID);
    a.switch_tab(Tab::Items);
    c.browser = Some(Box::new(b));
    c.picker.open = true;
    c.event(&Event::sample(0, 2, "end"));
    let a = &c.browser.as_ref().unwrap().account;
    assert_eq!(a.selected_item, Some(41));
    assert_eq!(a.scroll.first(), 42 - a.panel(size).rows);
    c.event(&Event::sample(0, 2, "right"));
    let mut wheel = Event::sample(0, 8, "");
    wheel.dy = -100.;
    c.event(&wheel);
    let a = &mut c.browser.as_mut().unwrap().account;
    a.animate(size, Instant::now() + Duration::from_secs(1));
    let panel = a.panel(size);
    assert_eq!(a.scroll.first(), 45 - panel.rows);
    let (top, h) = panel.thumb(a);
    assert!((top + h - panel.list[1] - panel.list[3]).abs() < 0.01);
    assert_eq!(a.rows.len(), 1);
}

#[cfg(unix)]
#[test]
fn helper_drains_more_than_a_pipe_and_kills_stalled_children() {
    fn run(script: &str, timeout: Duration) -> Option<(String, bool)> {
        let (_cancel, rx) = mpsc::channel();
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", script]).stdout(Stdio::piped());
        fetch(cmd, rx, timeout)
    }
    let (body, ok) = run("printf '%150000s' x", Duration::from_secs(5)).unwrap();
    assert!(ok && body.len() == 150000);
    assert!(
        run(
            &format!("printf '%{}s' x", MAX_BYTES + 1),
            Duration::from_secs(5)
        )
        .is_none()
    );
    assert!(run("exec sleep 5", Duration::from_millis(100)).is_none());
}

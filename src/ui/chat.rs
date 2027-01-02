// SPDX-License-Identifier: GPL-2.0-or-later
use super::{DIM, GOLD, ICE, INK, Ui, window::MINT};
use crate::{
    console::{
        browser::Browser,
        chat::{Draft, FONT, LIMIT},
    },
    social::Room,
};

// Split only the relay's header, before wrapping. A name or a second
// colon in the user's actual message must never acquire a portrait.
#[derive(Clone, Copy, Default)]
struct Row<'a> {
    tag: &'a str,
    raw: &'a str,
    name: &'a str,
    body: &'a str,
}
fn speaker(line: &str) -> Option<(&str, &str, &str)> {
    let tail = if let Some(name) = line.strip_prefix("Connected as ") {
        name
    } else if let Some(rest) = line.strip_prefix("[Global] [") {
        rest.split_once("] ")?.1
    } else {
        ["[Map] ", "[From ", "[To "]
            .iter()
            .find_map(|tag| line.strip_prefix(tag))
            .unwrap_or(line)
    };
    let end = tail.find([':', ']', ' ']).unwrap_or(tail.len());
    let (raw, body) = tail.split_at(end);
    if raw.is_empty()
        || raw.len() > 16
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    let tag = &line[..line.len() - tail.len()];
    let valid = match tag {
        "Connected as " => body.is_empty(),
        "[From " | "[To " => body.starts_with("] "),
        "" if matches!(body, " joined" | " left") => true,
        _ => body.starts_with(": "),
    };
    valid.then_some((tag, raw, body))
}
impl Ui {
    fn chat_rows<'a>(
        &self,
        browser: Option<&Browser>,
        message: &'a str,
        width: f32,
        mut push: impl FnMut(Row<'a>),
    ) {
        let mut row = Row::default();
        let mut rest = message;
        let mut room = width;
        if let Some((tag, raw, body)) = speaker(message) {
            row.tag = tag;
            row.raw = raw;
            row.name = browser.map_or(raw, |b| b.display_name(raw));
            rest = body;
            room -= self.width(15., tag) + self.width(15., row.name) + 22.;
            if room < 18. || rest.is_empty() {
                push(row);
                row = Row::default();
                room = width;
            }
        }
        while !rest.is_empty() {
            let end = self.room_break(rest, 15., room);
            row.body = &rest[..end];
            push(row);
            row = Row::default();
            rest = rest[end..].trim_start();
            room = width;
        }
    }
    fn chat_row(&mut self, browser: Option<&Browser>, row: Row, mut x: f32, y: f32, shadow: bool) {
        let color = match row.tag {
            "[From " | "[To " => GOLD,
            "[Map] " => MINT,
            _ => ICE,
        };
        for (s, fg, icon) in [
            (row.tag, color, false),
            (row.name, color, true),
            (row.body, INK, false),
        ] {
            if s.is_empty() {
                continue;
            }
            if icon {
                let slot = browser.and_then(|b| b.avatar(b.room_avatar(row.raw)?));
                self.player_icon([x, y - 14., 17., 17.], row.raw, slot, 1.);
                x += 22.;
            }
            if shadow {
                self.label(x + 1., y + 1., 15., [0., 0., 0., 0.95], s);
            }
            self.label(x, y, 15., fg, s);
            x += self.width(15., s);
        }
    }
    /// No persistent room panel: only recent lines and connection failures.
    pub(crate) fn room_feed(&mut self, room: &Room, browser: Option<&Browser>) {
        let [w, h] = self.screen;
        let width = (w - 44.).min(480.);
        if width < 100. {
            return;
        }
        let client = room.client();
        let problem = client
            // The notice of a lost connection says the same, and more.
            .filter(|c| c.status() == surf_rooms::Status::Offline && room.notice().is_none())
            .map(|c| {
                if room.retrying() {
                    "Reconnecting..."
                } else {
                    c.problem().unwrap_or("Room offline")
                }
            });
        let mut lines = [Row::default(); 8];
        let mut n = 0;
        for line in client
            .into_iter()
            .flat_map(|c| c.lines())
            .chain(room.notice())
            .chain(problem)
        {
            self.chat_rows(browser, line, width, |row| {
                lines[n % 8] = row;
                n += 1;
            });
        }
        for i in 0..n.min(8) {
            self.chat_row(
                browser,
                lines[(n - 1 - i) % 8],
                20.,
                h * 0.74 - 19. * i as f32,
                true,
            );
        }
    }

    pub(crate) fn room_chat(&mut self, draft: &Draft, room: &Room, browser: Option<&Browser>) {
        self.chat_window(
            draft,
            browser,
            room.directory(),
            room.client()
                .into_iter()
                .flat_map(|c| c.history())
                .chain(room.notice()),
        );
    }
    fn chat_window<'a>(
        &mut self,
        draft: &Draft,
        browser: Option<&Browser>,
        global: bool,
        history: impl Iterator<Item = &'a str>,
    ) {
        let p = draft.panel(self.screen);
        let [x, y, w, h] = p.frame;
        self.rect(x, y + 4., w, h, 7., [0., 0., 0., 0.3]);
        self.rect(x, y, w, h, 7., [0.065, 0.086, 0.11, 0.96]);
        self.rect(x + 12., y + 36., w - 24., 1., 0., [0.35, 0.57, 0.64, 0.55]);
        self.title(
            [x + 14., y + 24.],
            16.,
            MINT,
            if global { "Global chat" } else { "Room chat" },
            false,
        );
        let help = if global {
            "/map     /tell     /mute"
        } else {
            "/mute"
        };
        self.align_right(x + w - 50., y + 24., 14., DIM, help);
        self.button(p.close, "x", [0.14, 0.18, 0.22, 1.], INK);
        let mut rows = Vec::new();
        for message in history {
            self.chat_rows(browser, message, w - 42., |row| rows.push(row));
        }
        let capacity = ((h - 102.) / 20.) as usize;
        let max = rows.len().saturating_sub(capacity);
        let first = max.saturating_sub(draft.scroll);
        if rows.is_empty() {
            self.label(x + 16., p.input[1] - 18., 15., DIM, "No messages yet");
        }
        for (i, &row) in rows.iter().skip(first).take(capacity).rev().enumerate() {
            let baseline = p.input[1] - 16. - 20. * i as f32;
            self.chat_row(browser, row, x + 16., baseline, false);
        }
        if max > 0 {
            let track = h - 106.;
            let thumb = (track * capacity as f32 / rows.len() as f32).max(10.);
            self.rect(
                x + w - 12.,
                y + 44. + (track - thumb) * first as f32 / max as f32,
                3.,
                thumb,
                1.,
                ICE,
            );
        }
        let [ix, iy, iw, ih] = p.input;
        self.rect(ix, iy, iw, ih, 4., [0.22, 0.46, 0.53, 1.]);
        self.rect(
            ix + 1.,
            iy + 1.,
            iw - 2.,
            ih - 2.,
            3.,
            [0.03, 0.045, 0.06, 1.],
        );
        let r = p.visible;
        let pos = |ui: &Ui, index: usize| {
            ix + 10. + ui.width(FONT, &draft.text[r.start..index.clamp(r.start, r.end)])
        };
        let selection = draft.selection();
        let start = pos(self, selection.start);
        let end = pos(self, selection.end);
        if end > start {
            self.rect(
                start,
                iy + 6.,
                end - start,
                ih - 12.,
                1.,
                [0.12, 0.38, 0.65, 1.],
            );
        }
        let caret = pos(self, draft.cursor);
        self.label(ix + 10., iy + 24., FONT, INK, &draft.text[r]);
        self.rect(
            caret,
            iy + 8.,
            1.5,
            20.,
            0.,
            if draft.text.len() == LIMIT {
                GOLD
            } else {
                MINT
            },
        );
        self.button(p.send, "Send", [0.12, 0.32, 0.35, 1.], INK);
    }
}

#[test]
fn names_are_only_parsed_in_the_relay_header() {
    let mut b = Browser::new(false);
    b.linked_lobby = true;
    let ui = super::tick_tests::blank();
    for msg in [
        "Connected as Mint-0b1c2",
        "Mint-0b1c2 joined",
        "Mint-0b1c2 left",
        "Mint-0b1c2: hello",
        "[From Mint-0b1c2] hello",
        "[To Mint-0b1c2] hello",
        "[Map] Mint-0b1c2: hi",
        "[Global] [surf_123] Mint-0b1c2: another: text",
    ] {
        let mut rows = vec![];
        ui.chat_rows(Some(&b), msg, 260., |r| rows.push(r));
        assert_eq!(rows[0].name, "Mint");
        assert_eq!(rows[0].raw, "Mint-0b1c2");
        assert!(rows[1..].iter().all(|r| r.raw.is_empty()));
    }
    assert_eq!(speaker("A: [To B] Hi"), Some(("", "A", ": [To B] Hi")));
    assert!(speaker("Room offline").is_none());
}
#[test]
#[ignore = "requires private SDL/Vulkan display and clipboard, owned TMPDIR"]
fn chat_pixels_and_clipboard() {
    use crate::{
        scene::Scene,
        video::{self, Event, Video, View},
    };
    let mut scene = Scene::menu();
    let mut gpu = Video::new(&mut scene, false, 1, false, false, 0, false).unwrap();
    let mut ui = Ui::new(std::mem::take(&mut gpu.glyphs));
    let screen = gpu.canvas();
    ui.resize(screen);
    let mut d = Draft::default();
    let mut key = |name: &str, ctrl| {
        let mut e = Event::sample(0, 2, name);
        e.ctrl = ctrl;
        d.input(&e, name, screen);
    };
    video::copy("Meet me on stage three");
    key("v", 1);
    key("left", 3);
    key("x", 1);
    assert_eq!(video::paste(), "three");
    key("v", 1);
    key("left", 3);
    key("left", 3);
    key("c", 1);
    assert_eq!(video::paste(), "stage three");
    ui.chat_window(
        &d,
        None,
        true,
        [
            "Sky: Anyone working on the third stage?",
            "Pilot: Yes, which route are you taking?",
            "[Map] Sky: The upper ramp just after the first turn.",
            "[From Pilot] Want to try it together?",
        ]
        .into_iter(),
    );
    let file = std::env::temp_dir().join(format!("wosnext-{}-chat.png", std::process::id()));
    let view = View {
        fov: 90.,
        ..Default::default()
    };
    assert!(!file.exists());
    assert!((0..10).any(|_| {
        gpu.render(
            &Default::default(),
            &mut scene,
            &view,
            &ui.verts,
            file.to_str(),
            None,
        )
        .unwrap()
    }));
}

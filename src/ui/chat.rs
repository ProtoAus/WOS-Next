// SPDX-License-Identifier: GPL-2.0-or-later
use super::{DIM, GOLD, ICE, INK, Ui, window::MINT};
use crate::{
    console::chat::{Draft, FONT, LIMIT},
    social::Room,
};

impl Ui {
    /// No persistent room panel: only recent lines and connection failures.
    pub(crate) fn room_feed(&mut self, room: &Room) {
        let [w, h] = self.screen;
        let width = (w - 44.).min(480.);
        if width < 100. {
            return;
        }
        let client = room.client();
        let problem = client
            .filter(|c| c.status() == surf_rooms::Status::Offline)
            .map(|c| {
                if room.retrying() {
                    "Reconnecting..."
                } else {
                    c.problem().unwrap_or("Room offline")
                }
            });
        let mut lines = [""; 48];
        let mut n = 0;
        for mut line in client
            .into_iter()
            .flat_map(|c| c.lines())
            .chain(room.notice())
            .chain(problem)
        {
            while !line.is_empty() && n < lines.len() {
                let end = self.room_break(line, 15., width);
                lines[n] = &line[..end];
                line = line[end..].trim_start();
                n += 1;
            }
        }
        for (i, line) in lines[..n].iter().rev().take(8).enumerate() {
            let y = h * 0.74 - 19. * i as f32;
            self.label(21., y + 1., 15., [0., 0., 0., 0.95], line);
            self.label(20., y, 15., INK, line);
        }
    }

    pub(crate) fn room_chat(&mut self, draft: &Draft, room: &Room) {
        self.chat_window(
            draft,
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
        for mut message in history {
            let color = if message.starts_with("[Map]") {
                MINT
            } else if message.starts_with("[From ") || message.starts_with("[To ") {
                GOLD
            } else {
                ICE
            };
            let mut prefix = message.find(": ").map_or(0, |n| n + 1);
            while !message.is_empty() {
                let end = self.room_break(message, 15., w - 42.);
                rows.push((&message[..end], prefix.min(end), color));
                let rest = message[end..].trim_start();
                prefix = prefix.saturating_sub(message.len() - rest.len());
                message = rest;
            }
        }
        let capacity = ((h - 102.) / 20.) as usize;
        let max = rows.len().saturating_sub(capacity);
        let first = max.saturating_sub(draft.scroll);
        if rows.is_empty() {
            self.label(x + 16., p.input[1] - 18., 15., DIM, "No messages yet");
        }
        for (i, &(line, split, color)) in rows.iter().skip(first).take(capacity).rev().enumerate() {
            let baseline = p.input[1] - 16. - 20. * i as f32;
            let (name, body) = line.split_at(split);
            self.label(x + 16., baseline, 15., color, name);
            self.label(x + 16. + self.width(15., name), baseline, 15., INK, body);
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

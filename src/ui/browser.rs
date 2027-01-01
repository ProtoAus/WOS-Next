// SPDX-License-Identifier: GPL-2.0-or-later
//! Full-screen desktop map browser. Draw from the same geometry as input;
//! there is no per-map widget tree, and only visible rows produce quads.
use super::{
    DIM, GOLD, ICE, INK, PANEL, Ui, WELL, alpha,
    window::{HOVER, Look, MINT, SELECTED},
};
use crate::console::{
    Console,
    browser::{
        Browser, Connection, Hit, PAGES, Player, SOURCES, TIERS,
        layout::{part, row},
        route_name,
    },
    picker::Rect,
};
use crate::rider;
mod story;

fn clock(ms: u64) -> String {
    format!("{}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}
fn status(b: &Browser) -> &'static str {
    match b.status {
        Connection::Connecting => "Connecting to the room directory...",
        Connection::Online => "No occupied maps yet.",
        Connection::Unavailable => "No room invitation. Browse maps and times.",
        Connection::Disconnected => "Directory disconnected. Check your invitation.",
    }
}
fn mid([_, y, _, h]: Rect, size: f32) -> f32 {
    (y + (h + size * 0.70) * 0.5).round()
}
impl Ui {
    fn menu_panel(&mut self, r: Rect, [opacity, corner, blur]: Look) {
        self.quad(
            r,
            [0.; 4],
            alpha(PANEL, opacity.max(0.86)),
            [2., corner, 0., (blur != 0.) as u8 as f32],
        );
    }
    fn menu_chip(&mut self, b: &Browser, hit: Hit, rect: Rect, label: &str, active: bool) {
        let [x, y, w, h] = rect;
        let hot = hit == b.hover;
        let fg = if active {
            ICE
        } else if hot {
            INK
        } else {
            DIM
        };
        self.rect(
            x,
            y,
            w,
            h,
            6.,
            if active {
                SELECTED
            } else if hot {
                HOVER
            } else {
                WELL
            },
        );
        let mut size = (15. * b.layout.scale).round();
        while size > 12. && self.width(size, label) > w - 5. {
            size -= 1.
        }
        if self.width(size, label) > w - 5. {
            self.clipped([x + 3., mid(rect, size)], size, fg, label, w - 6.);
        } else {
            self.text(x + w / 2., mid(rect, size), size, fg, label, false, true);
        }
    }
    fn menu_image(&mut self, r: Rect, slot: usize, radius: f32) {
        self.quad(
            r,
            [0., 0., 1., if slot < 128 { 90. / 96. } else { 1. }],
            [1.; 4],
            [4., slot as f32, radius, 0.],
        );
    }
    fn portrait(&mut self, b: &Browser, r: Rect, name: &str, id: Option<&String>) {
        let [x, y, d, _] = r;
        if let Some(slot) = id.and_then(|s| b.avatar(s)) {
            self.menu_image(r, slot, d / 2.);
            return;
        }
        let col = [
            SELECTED,
            [0.23, 0.29, 0.34, 1.],
            [0.27, 0.22, 0.35, 1.],
            [0.13, 0.3, 0.29, 1.],
        ][name.bytes().next().unwrap_or_default() as usize % 4];
        self.rect(x, y, d, d, d / 2., col);
        let size = (d * 0.6).clamp(12., 19.);
        self.text(
            x + d / 2.,
            mid(r, size),
            size,
            INK,
            &name.get(..1).unwrap_or("?").to_ascii_uppercase(),
            false,
            true,
        );
    }
    fn search_box(&mut self, r: Rect, text: &str, hint: &str, size: f32, active: bool) {
        let y = mid(r, size);
        self.well(r, y, size);
        self.clipped(
            [r[0] + 30., y],
            size,
            if text.is_empty() { DIM } else { INK },
            if text.is_empty() { hint } else { text },
            r[2] - 40.,
        );
        if active {
            self.rect(r[0] + 6., r[1] + r[3] - 2., r[2] - 12., 2., 1., ICE)
        }
    }
    pub(super) fn browser(&mut self, b: &Browser, c: &Console, look: Look) {
        let l = &b.layout;
        let [w, h] = l.screen;
        let s = l.scale;
        self.rect(0., 0., w, h, 0., [0.052, 0.067, 0.112, 1.]);
        let background = if b.missions() {
            b.book().mission().and_then(|mission| b.course_map(mission))
        } else {
            b.selected()
        };
        if let Some(m) = background {
            let image = b
                .photo(m)
                .map(|(a, z)| (256, a as f32 / z as f32))
                .or_else(|| b.tile(m).map(|slot| (slot, 16. / 9.)));
            if let Some((slot, aspect)) = image {
                let u = (w / h / aspect).min(1.);
                let v = (h / w * aspect).min(1.);
                let v0 = if slot == 256 { 1. } else { 90. / 96. };
                self.quad(
                    [0., 0., w, h],
                    [(1. - u) * 0.5, (1. - v) * 0.5 * v0, u, v * v0],
                    [0.84, 0.88, 1., if slot == 256 { 0.59 } else { 0.34 }],
                    [4., slot as f32, 0., 0.],
                );
            }
        }
        self.rect(0., 0., w, l.left[1] - l.gap * 0.5, 0., alpha(WELL, 0.81));
        if l.nav[0] - l.left[0] > 100. {
            self.title(
                [l.left[0], mid(l.nav, 19. * s)],
                19. * s,
                INK,
                "World of Surf",
                false,
            )
        }
        for (i, title) in PAGES.iter().enumerate() {
            self.menu_chip(
                b,
                Hit::Page(i),
                part(l.nav, i, PAGES.len()),
                title,
                b.page == i,
            )
        }
        self.menu_chip(b, Hit::Players, l.toggle, "Players", b.people_open());
        self.menu_chip(b, Hit::Close, l.close, "X", false);
        if b.missions() {
            self.mission_page(b, look);
        } else if b.page == rider::PAGE {
            self.rider_page(b, c, look);
        } else if b.page < 2 {
            self.menu_list(b, look);
            if b.selected().is_some() {
                self.menu_detail(b, c, look)
            } else if b.page == 0 {
                if b.status == Connection::Disconnected {
                    self.menu_chip(b, Hit::Retry, l.play, "Reconnect  F6", true);
                } else {
                    self.menu_chip(b, Hit::Back, l.play, "Browse maps", true);
                }
                self.clipped(
                    [l.play[0], l.play[1] - 17. * s],
                    16. * s,
                    DIM,
                    status(b),
                    l.detail[2] - 8.,
                );
            }
        } else {
            self.menu_panel(l.left, look);
            self.title(
                [l.left[0] + 20., l.left[1] + 44. * s],
                22. * s,
                INK,
                PAGES[b.page],
                false,
            );
            self.label(
                l.left[0] + 20.,
                l.left[1] + 80. * s,
                16. * s,
                DIM,
                "Planned for a future update.",
            );
            self.menu_chip(b, Hit::Back, l.play, "Browse maps", true);
        }
        if b.people_open() {
            if b.drawer() {
                self.rect(0., l.left[1], w, l.left[3], 0., alpha(WELL, 0.65))
            }
            self.menu_people(b, look, &c.level)
        }
        let warn = c
            .picker
            .error
            .as_deref()
            .filter(|_| !c.picker.launch || b.note.is_empty())
            .unwrap_or(&b.note);
        let text = if !warn.is_empty() {
            warn
        } else if b.status == Connection::Disconnected {
            "F6  Reconnect     F10  Quit"
        } else if b.missions() && b.story.editing {
            "Public WOS handle (12 hex) or lobby mark (8 hex)     Enter  View     Esc  Cancel"
        } else if b.missions() && b.story.wos {
            "WOS results only     Enter  Practice in Next     Left / Right  Chapter     Tab  Next     F5  Refresh"
        } else if b.missions() {
            "Enter  Play     Up / Down  Mission     Left / Right  Chapter     Tab  WOS     Esc  Back"
        } else if b.page == rider::PAGE {
            if b.controls.lab {
                "T Terrain    H View    B Visor    P Pause    K Crash    Left / Right Rotate    L Finish"
            } else {
                "Left / Right  Rotate     Space  Pose     L  Rig lab     Esc  Lobbies     F10  Quit"
            }
        } else if b.page > 1 {
            "Enter  Maps     Esc  Back"
        } else if b.page == 0 && b.visible.is_empty() {
            "Enter  Browse maps     F2  Bindings     F3  HUD     F4  Rider     F5  Refresh     F10  Quit"
        } else if b.page == 0 {
            "Enter  Join map     F2  Bindings     F3  HUD     F4  Rider     F5  Refresh     F10  Quit"
        } else if b.build_switch().is_some() {
            "Ctrl + Left / Right  Map build     Enter  Play     Tab  Filter     F5  Refresh     F10  Quit"
        } else {
            "Enter  Play    Left / Right  Route    Tab  Filter    F2  Bindings    F3  HUD    F5  Refresh    F10  Quit"
        };
        self.clipped(
            [l.footer[0], mid(l.footer, 14. * s)],
            14. * s,
            if warn.is_empty() { DIM } else { GOLD },
            text,
            l.footer[2],
        );
    }
    fn rider_page(&mut self, b: &Browser, c: &Console, look: Look) {
        let l = &b.layout;
        let [stage, panel] = l.fitting();
        self.menu_panel(stage, look);
        self.menu_panel(panel, look);
        let [x, y, w, h] = panel;
        let s = l.scale.min(h / 525.);
        let left = x + 0.06 * w;
        let lab = b.controls.lab;
        self.label(
            left,
            y + h * 0.075,
            24. * s,
            INK,
            if lab { "Rig lab" } else { "Rider finish" },
        );
        self.menu_chip(
            b,
            Hit::Lab,
            l.lab_toggle(),
            if lab { "Finish" } else { "Rig lab" },
            !lab,
        );
        let [sx, sy, sw, sh] = stage;
        self.label(sx + 24. * s, sy + 32. * s, 14. * s, ICE, "RAGMAN  /  01");
        let mut unit = rider::preview_scale(sw, sh);
        if c.num("rider_gear") as u8 & 1 != 0 {
            unit = unit.min(sw / 78.);
        }
        if lab && b.controls.surface != 0 {
            unit = unit.min(sh / 92.);
        }
        if !lab || b.controls.surface == 0 || b.controls.surface == 4 {
            for (half, depth) in [(16., 1.8), (13., 1.2), (10., 0.7)] {
                self.rect(
                    sx + sw * 0.5 - half * unit,
                    sy + sh * 0.5 + (34. - depth) * unit,
                    2. * half * unit,
                    2. * depth * unit,
                    depth * unit,
                    [0.01, 0.02, 0.04, 0.25],
                );
            }
        }
        if !lab {
            self.text(
                sx + sw * 0.5,
                sy + sh - 29. * s,
                14. * s,
                DIM,
                rider::STANCES[b.stance],
                false,
                true,
            );
        }
        for right in [false, true] {
            self.menu_chip(
                b,
                Hit::Turn(right),
                l.turn(right),
                if right { ">" } else { "<" },
                false,
            );
        }
        if lab {
            let controls = b.controls;
            let gear = c.num("rider_gear") as usize;
            for (f, label) in [
                (0.138, "Equipment"),
                (0.264, "Inspect"),
                (0.393, "Aim"),
                (0.515, "Terrain"),
            ] {
                self.label(left, y + h * f, 16. * s, INK, label);
            }
            for (i, text) in ["None", "Pulse", "Pack", "Both"].iter().enumerate() {
                self.menu_chip(b, Hit::Gear(i), l.lab_row(0, i, 4), text, gear == i);
                self.menu_chip(
                    b,
                    Hit::Inspect(i),
                    l.lab_row(1, i, 4),
                    rider::MODES[i],
                    controls.mode == i,
                );
            }
            for (i, text) in rider::SURFACES.iter().enumerate() {
                self.menu_chip(
                    b,
                    Hit::Surface(i),
                    l.lab_row(4, i, rider::SURFACES.len()),
                    text,
                    controls.surface == i,
                );
            }
            for (i, text) in ["Up", "Level", "Down"].iter().enumerate() {
                self.menu_chip(
                    b,
                    Hit::Pitch(i),
                    l.lab_row(2, i, 3),
                    text,
                    controls.pitch == [-27, 0, 27][i],
                );
            }
            self.menu_chip(
                b,
                Hit::Freeze,
                l.lab_row(3, 0, 3),
                if controls.paused { "Resume" } else { "Pause" },
                controls.paused,
            );
            self.menu_chip(
                b,
                Hit::Shutter,
                l.lab_row(3, 1, 3),
                if controls.closed {
                    "Open visor"
                } else {
                    "Close visor"
                },
                controls.closed,
            );
            self.menu_chip(b, Hit::Crash, l.lab_row(3, 2, 3), "Crash", false);
        } else {
            for (row, active) in rider::paint(c).into_iter().enumerate() {
                let y = y + h * (0.151 + 0.267 * row as f32);
                self.label(
                    left,
                    y,
                    17. * s,
                    INK,
                    if row == 0 { "Armour" } else { "Visor + trim" },
                );
                let mut name = format!("#{active:06X}");
                for (i, (label, colour)) in rider::FINISHES.into_iter().enumerate() {
                    let [a, d, size, _] = l.swatch(row, i);
                    let chosen = colour == active;
                    let hot = b.hover == Hit::Paint(row, i);
                    if chosen {
                        name = format!("{label}   {name}");
                    }
                    if chosen || hot {
                        self.rect(
                            a - 2.,
                            d - 2.,
                            size + 4.,
                            size + 4.,
                            7.,
                            if chosen { INK } else { DIM },
                        );
                    }
                    let [r, g, blue] = rider::rgb(colour);
                    self.rect(a, d, size, size, 5., [r, g, blue, 1.]);
                    if chosen {
                        self.rect(
                            a + size * 0.5 - 4.,
                            d + size * 0.5 - 4.,
                            8.,
                            8.,
                            4.,
                            if r + g + blue > 1.55 { WELL } else { INK },
                        );
                    }
                }
                self.align_right(x + w * 0.93, y + 2., 14. * s, DIM, &name);
            }
            self.label(left, y + h * 0.686, 16. * s, INK, "Preview motion");
        }
        for (i, text) in rider::STANCES.iter().enumerate() {
            self.menu_chip(b, Hit::Stance(i), l.stance(i), text, b.stance == i);
        }
        let detailed = c.on("rider_model");
        self.menu_chip(
            b,
            Hit::Model,
            l.model_switch(),
            if detailed {
                "Other riders: animated"
            } else {
                "Other riders: outlines"
            },
            detailed,
        );
    }
    fn menu_list(&mut self, b: &Browser, look: Look) {
        let l = &b.layout;
        let s = l.scale;
        let catalog = b.page == 1;
        self.menu_panel(l.left, look);
        let [x, y, w, _] = l.left;
        let label = if b.classes == 0 || !catalog {
            PAGES[b.page]
        } else if b.classes == 1 {
            "Courses"
        } else {
            "Free play"
        };
        self.title(
            [x + 14. * s, y + 28. * s],
            18. * s,
            INK,
            &format!("{label}  {}", b.visible.len()),
            false,
        );
        let summary = if catalog {
            format!("Top 3  /  Main  /  {}", SOURCES[b.source])
        } else if b.status != Connection::Online {
            match b.status {
                Connection::Connecting => "Connecting...",
                Connection::Disconnected => "Disconnected",
                _ => "Not connected",
            }
            .to_string()
        } else {
            format!(
                "{} playing",
                b.players.iter().filter(|p| !p.map.is_empty()).count()
            )
        };
        self.align_right(x + w - 15. * s, y + 27. * s, 14. * s, DIM, &summary);
        if catalog {
            for (i, title) in TIERS.iter().enumerate() {
                self.menu_chip(b, Hit::Tier(i), part(l.filters, i, 12), title, b.tier == i)
            }
            self.search_box(l.find, &b.query, "Search maps", 15. * s, !b.looking);
            self.menu_chip(b, Hit::Installed, l.installed, "Installed", b.installed);
        }
        if b.visible.is_empty() {
            let message = if !b.loaded() {
                "Reading maps..."
            } else if !catalog && b.status == Connection::Unavailable {
                "Start with a lobby invitation to see live maps."
            } else if !catalog {
                "No live maps to show"
            } else if b.maps.is_empty() {
                "No maps found. Install maps and press F5."
            } else {
                "No matching maps"
            };
            self.clipped(
                [x + 15., l.list[1] + 30. * s],
                16. * s,
                DIM,
                message,
                w - 28.,
            );
        }
        for (i, m) in b.visible_maps().enumerate() {
            let hit = Hit::Map(i + b.first);
            let selected = b.selected_index == i + b.first;
            let r = row(l.list, i, l.rows);
            let [x, y, w, h] = r;
            self.row(r, selected, b.hover == hit);
            let cy = y + h / 2.;
            let thumb_h = (h - 12. * s).min(w * 0.128).min(90. * s);
            let img = [x + 9. * s, cy - thumb_h / 2., thumb_h * 16. / 9., thumb_h];
            if let Some(slot) = b.tile(m) {
                self.menu_image(img, slot, 5.)
            } else {
                self.rect(img[0], img[1], img[2], img[3], 5., WELL);
                self.title(
                    [img[0] + img[2] * 0.5, cy + 5.],
                    16. * s,
                    DIM,
                    if m.installed { "BSP" } else { "-" },
                    true,
                );
            }
            let tx = img[0] + img[2] + 10. * s;
            let right = x + w - 9. * s;
            let cut = if catalog {
                right - 117. * s
            } else {
                right - (w * 0.39).min(212. * s)
            };
            let n = b.playing(m).count();
            let title = if selected { ICE } else { INK };
            self.clipped(
                [tx, cy - if catalog { 16. * s } else { 3. * s }],
                16. * s,
                title,
                &m.name,
                cut - tx - 4.,
            );
            let mut spec = if m.tier == 0 {
                "Unrated".into()
            } else {
                format!("Tier {}", m.tier)
            };
            if catalog && m.edition.is_some() {
                spec.push_str(if m.is_css() { "  /  CS:S" } else { "  /  MOM" });
            }
            if !m.installed {
                spec.push_str("  /  Not installed")
            } else if let Some(t) = m.stages {
                spec += &if t == 0 {
                    "  /  Linear".into()
                } else {
                    format!("  /  {t} stages")
                }
            }
            self.clipped(
                [tx, cy + if catalog { 5. * s } else { 16. * s }],
                14. * s,
                if m.installed { DIM } else { GOLD },
                &spec,
                cut - tx - 3.,
            );
            if catalog {
                let live = if b.status != Connection::Online {
                    "-".into()
                } else if n == 0 {
                    "Empty".into()
                } else {
                    format!("{n} playing")
                };
                self.label(
                    tx,
                    cy + 25. * s,
                    14. * s,
                    if n > 0 { MINT } else { DIM },
                    &live,
                );
                let mut a = tx + self.width(14. * s, &live) + 6.;
                for p in b.playing(m).take(2) {
                    if cut - a < 43. * s {
                        break;
                    }
                    self.portrait(
                        b,
                        [a, cy + 12. * s, 16. * s, 16. * s],
                        &p.name,
                        p.avatar.as_ref(),
                    );
                    a += 19. * s;
                    self.clipped([a, cy + 25. * s], 14. * s, INK, &p.name, cut - a - 3.);
                    a += self.width(14. * s, &p.name) + 8.;
                }
                for (j, col) in [GOLD, DIM, [0.89, 0.57, 0.4, 1.]].into_iter().enumerate() {
                    let yc = cy + (j as f32 - 1.) * 22. * s;
                    self.label(cut + 4., yc + 5. * s, 14. * s, col, &(j + 1).to_string());
                    if let Some(rank) = m.podium[b.source].get(j) {
                        self.portrait(
                            b,
                            [cut + 17. * s, yc - 9. * s, 18. * s, 18. * s],
                            &rank.name,
                            rank.avatar.as_ref(),
                        );
                        self.align_right(
                            right,
                            yc + 5. * s,
                            14. * s,
                            if j == 0 { GOLD } else { INK },
                            &clock(rank.ms),
                        );
                    } else {
                        self.align_right(right, yc + 5. * s, 14. * s, DIM, "-")
                    }
                }
            } else {
                self.align_right(right, cy + 5. * s, 15. * s, MINT, &n.to_string());
                for (j, p) in b.playing(m).take(2).enumerate() {
                    let yc = cy
                        + if n == 1 {
                            0.
                        } else {
                            (j as f32 - 0.5) * 22. * s
                        };
                    self.portrait(
                        b,
                        [cut, yc - 9. * s, 18. * s, 18. * s],
                        &p.name,
                        p.avatar.as_ref(),
                    );
                    let stage = activity(p);
                    let end = right - 23. * s;
                    self.align_right(end, yc + 5. * s, 13. * s, ICE, &stage);
                    self.clipped(
                        [cut + 23. * s, yc + 5. * s],
                        14. * s,
                        INK,
                        &p.name,
                        end - cut - 27. * s - self.width(13. * s, &stage),
                    );
                }
            }
        }
        if b.visible.len() > l.rows {
            let [x, y, w, h] = b.thumb();
            self.rect(x, y, w, h, 2., alpha(ICE, 0.7))
        }
    }
    fn menu_detail(&mut self, b: &Browser, c: &Console, look: Look) {
        let l = &b.layout;
        let s = l.scale;
        let m = b.selected().unwrap();
        let [x, y, w, _] = l.detail;
        let n = b.playing(m).count();
        let tier = if m.tier == 0 {
            "Unrated".into()
        } else {
            format!("Tier {}", m.tier)
        };
        let mut stats = tier;
        let stages = b.routes.iter().filter(|r| r.0 == 0 && r.1 > 0).count();
        let bonuses = b.routes.iter().filter(|r| r.0 > 0 && r.1 == 0).count();
        if stages > 0 {
            stats += &format!("   /   {stages} stages")
        } else if m.stages == Some(0) {
            stats += "   /   Linear"
        }
        if bonuses > 0 {
            stats += &format!("   /   {bonuses} bonuses")
        }
        self.clipped(
            [x + 7., (l.play[1] - 51. * s).max(y + 13. * s)],
            15. * s,
            INK,
            &stats,
            w - 12.,
        );
        self.clipped(
            [x + 6., l.play[1] - 15. * s],
            (29. * s).clamp(18., 32.),
            INK,
            &m.name,
            w - 12.,
        );
        let can_play = m.installed && b.status == Connection::Online;
        let mismatched = b
            .playing(m)
            .any(|p| b.target.as_ref() == Some(&p.name) && b.incompatible(&c.level, p));
        let title = if b.status == Connection::Disconnected {
            "Reconnect  F6".into()
        } else if b.status == Connection::Connecting {
            "Connecting...".into()
        } else if mismatched {
            "Different BSP".into()
        } else if can_play && m.id.eq_ignore_ascii_case(&c.level) {
            "Resume".into()
        } else if !m.installed {
            "Not installed".into()
        } else if !can_play {
            "Room required".into()
        } else if let Some(p) = &b.target {
            format!("Join {p}")
        } else if n > 0 {
            "Join players".into()
        } else {
            "Play online".into()
        };
        if b.status == Connection::Disconnected {
            self.menu_chip(b, Hit::Retry, l.play, &title, true);
        } else {
            self.menu_chip(b, Hit::Load, l.play, &title, can_play && !mismatched);
        }
        if let Some(active_css) = b.build_switch() {
            for css in [false, true] {
                let rect = l.edition(css);
                let label = if css {
                    "CS:S"
                } else if rect[2] < 87. * s {
                    "MOM"
                } else {
                    "Momentum"
                };
                self.menu_chip(b, Hit::Edition(css), rect, label, css == active_css);
            }
        }
        if b.status == Connection::Online || b.roster {
            self.menu_chip(b, Hit::Roster, l.roster, &format!("{n} playing"), b.roster);
        }
        self.menu_panel(l.board, look);
        let top = l.board[1];
        self.title(
            [x + 12. * s, top + 27. * s],
            17. * s,
            INK,
            if b.roster {
                "In this lobby"
            } else {
                "Leaderboard"
            },
            false,
        );
        if b.roster {
            self.menu_chip(b, Hit::Roster, l.source, "Leaderboard", false);
            for (i, p) in b
                .playing(m)
                .skip(b.board_first)
                .take(l.board_rows)
                .enumerate()
            {
                self.person_row(
                    b,
                    p,
                    row(l.board_list, i, l.board_rows),
                    false,
                    true,
                    &c.level,
                )
            }
            if n == 0 {
                self.message(
                    b,
                    if b.status == Connection::Online {
                        "No players on this map"
                    } else {
                        "No active room connection"
                    },
                )
            }
            return;
        }
        self.menu_chip(
            b,
            Hit::Source,
            l.source,
            &format!("{} / Clean  >", SOURCES[b.source]),
            false,
        );
        for (j, &r) in b
            .routes
            .iter()
            .skip(b.route_first)
            .take(b.routes_visible())
            .enumerate()
        {
            self.menu_chip(
                b,
                Hit::Route(j + b.route_first),
                l.route(j, b.routes_visible()),
                &route_name(r, true),
                b.route == r,
            );
        }
        let live = b.playing(m).filter(|p| p.route == Some(b.route));
        let [lx, ly, lw, lh] = l.live;
        let caption = if b.status == Connection::Online {
            format!(
                "{}  /  {} live",
                route_name(b.route, false),
                live.clone().count()
            )
        } else {
            route_name(b.route, false)
        };
        self.label(lx, mid(l.live, 14. * s), 14. * s, MINT, &caption);
        let mut left = lx + self.width(14. * s, &caption) + 10.;
        let spare = if b.offset == 0
            && b.route == (0, 0)
            && !m.podium[b.source].is_empty()
            && !matches!(b.board(), Some(Ok(_)))
        {
            148. * s
        } else {
            66.
        };
        for p in live {
            if left > lx + lw - spare - 69. * s {
                break;
            }
            self.portrait(
                b,
                [left, ly + (lh - 18. * s) / 2., 18. * s, 18. * s],
                &p.name,
                p.avatar.as_ref(),
            );
            left += 21. * s;
            self.clipped(
                [left, mid(l.live, 14. * s)],
                14. * s,
                INK,
                &p.name,
                lx + lw - left - spare,
            );
            left += self.width(14. * s, &p.name) + 10.;
        }
        let [bx, by, bw, _] = l.board_list;
        let gap = bx + bw - 7. * s;
        let clock_x = gap - 77. * s;
        for (tx, label) in [
            (bx + 6., "#"),
            (bx + 48. * s, "Player"),
            (clock_x - 36. * s, "Time"),
            (gap - 43. * s, "To first"),
        ] {
            self.label(tx, by - 7. * s, 13. * s, DIM, label)
        }
        let fallback = &m.podium[b.source];
        let (rows, total, leader) = match b.board() {
            Some(Ok(page)) => (&page.rows, page.total, page.leader),
            reply if b.offset == 0 && b.route == (0, 0) && !fallback.is_empty() => {
                let text = match reply {
                    Some(Err(_)) => "Cached / unavailable",
                    _ if b.web => "Cached / loading",
                    _ => "Cached podium",
                };
                self.align_right(lx + lw - 3., mid(l.live, 13. * s), 13. * s, DIM, text);
                (fallback, fallback.len(), Some(fallback[0].ms))
            }
            Some(Err(e)) => {
                self.message(b, e);
                return;
            }
            None => {
                let text = if !m.public {
                    "No public board for this map"
                } else if !b.web {
                    "Start with --menu-web to see public times."
                } else {
                    "Loading times..."
                };
                self.message(b, text);
                return;
            }
        };
        if b.offset > 0 {
            self.menu_chip(b, Hit::Previous, b.page_button(false), "<", false)
        }
        if b.offset + rows.len() < total {
            self.menu_chip(b, Hit::Next, b.page_button(true), ">", false)
        }
        if rows.is_empty() {
            self.message(b, "No times recorded")
        }
        for (i, r) in rows
            .iter()
            .skip(b.board_first)
            .take(l.board_rows)
            .enumerate()
        {
            let rect = row(l.board_list, i, l.board_rows);
            let cy = mid(rect, 15. * s);
            if i % 2 == 0 {
                self.rect(rect[0], rect[1], rect[2], rect[3], 4., alpha(WELL, 0.46))
            }
            self.label(bx + 6., cy, 14. * s, DIM, &r.rank.to_string());
            self.portrait(
                b,
                [
                    bx + 41. * s,
                    rect[1] + rect[3] * 0.5 - 13. * s,
                    26. * s,
                    26. * s,
                ],
                &r.name,
                r.avatar.as_ref(),
            );
            self.clipped(
                [bx + 76. * s, cy],
                15. * s,
                INK,
                &r.name,
                clock_x - bx - 159. * s,
            );
            self.align_right(
                clock_x,
                cy,
                15. * s,
                if r.rank == 1 { GOLD } else { INK },
                &clock(r.ms),
            );
            if let Some(wr) = leader
                && r.ms >= wr
            {
                self.align_right(
                    gap,
                    cy,
                    14. * s,
                    DIM,
                    &format!("+{:.3}", (r.ms - wr) as f64 / 1000.),
                )
            }
        }
    }
    fn message(&mut self, b: &Browser, msg: &str) {
        let [x, y, w, _] = b.layout.board_list;
        self.clipped(
            [x + 9., y + 27. * b.layout.scale],
            15. * b.layout.scale,
            DIM,
            msg,
            w - 18.,
        )
    }
    fn person_row(
        &mut self,
        b: &Browser,
        p: &Player,
        r: Rect,
        hover: bool,
        roster: bool,
        level: &str,
    ) {
        let [x, y, w, h] = r;
        let s = b.layout.scale;
        let cy = y + h / 2.;
        self.row(r, b.target.as_ref() == Some(&p.name), hover);
        self.portrait(
            b,
            [x + 7. * s, cy - 16. * s, 32. * s, 32. * s],
            &p.name,
            p.avatar.as_ref(),
        );
        self.clipped([x + 49. * s, cy - 2.], 16. * s, INK, &p.name, w - 132. * s);
        let detail = if b.incompatible(level, p) {
            "Different map build"
        } else if !roster {
            if p.map.is_empty() { "In menu" } else { &p.map }
        } else if p.friend {
            "Friend"
        } else {
            "Playing"
        };
        self.clipped(
            [x + 49. * s, cy + 16. * s],
            14. * s,
            DIM,
            detail,
            w - 57. * s,
        );
        if !p.map.is_empty() {
            self.align_right(x + w - 7., cy - 2., 14. * s, ICE, &activity(p))
        }
    }
    fn menu_people(&mut self, b: &Browser, look: Look, level: &str) {
        let l = &b.layout;
        let s = l.scale;
        let [x, y, w, _] = l.social;
        self.menu_panel(l.social, look);
        self.title([x + 14. * s, y + 28. * s], 18. * s, INK, "Players", false);
        let status = match b.status {
            Connection::Online => format!("{} online", b.players.len()),
            Connection::Connecting => "Connecting".into(),
            _ => "Not connected".into(),
        };
        self.align_right(x + w - 14. * s, y + 27. * s, 14. * s, DIM, &status);
        for (i, title) in ["Friends", "All Players"].iter().enumerate() {
            self.menu_chip(
                b,
                Hit::Friends(i == 0),
                part(l.social_tabs, i, 2),
                title,
                b.friends == (i == 0),
            )
        }
        self.search_box(l.search, &b.lookup, "Search players", 15. * s, b.looking);
        for (j, &i) in b
            .people
            .iter()
            .skip(b.people_first)
            .take(l.people_rows)
            .enumerate()
        {
            self.person_row(
                b,
                &b.players[i],
                row(l.people, j, l.people_rows),
                b.hover == Hit::Person(b.people_first + j),
                false,
                level,
            )
        }
        if b.people.is_empty() {
            let note = if b.status != Connection::Online {
                "Connect to a lobby to see players"
            } else if !b.lookup.is_empty() {
                "No matching players"
            } else if b.friends {
                "No friends in this directory"
            } else {
                "No other players online"
            };
            self.clipped(
                [x + 14., l.people[1] + 28. * s],
                15. * s,
                DIM,
                note,
                w - 22.,
            );
        }
    }
}
fn activity(p: &Player) -> String {
    p.route
        .map_or_else(|| "Free play".into(), |r| route_name(r, false))
}

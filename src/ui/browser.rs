// SPDX-License-Identifier: GPL-2.0-or-later
//! Full-screen desktop map browser. Draw from the same geometry as input;
//! there is no per-map widget tree, and only visible rows produce quads.
use super::{
    DIM, GOLD, ICE, INK, Ui, WELL, alpha,
    marks::{Mark, TABS},
    text::input_range,
    window::{HOVER, Look, MINT, SELECTED},
};
use crate::console::{
    Console,
    browser::{
        Browser, Connection, Hit, Mode, PAGES, Player, SOURCES, TIERS,
        layout::{part, row},
        route_name,
    },
    picker::Rect,
};
use crate::rider;
mod story;
mod style;
use style::SEA;

fn clock(ms: u64) -> String {
    format!("{}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}
fn mid([_, y, _, h]: Rect, size: f32) -> f32 {
    (y + (h + size * 0.70) * 0.5).round()
}
impl Ui {
    fn menu_panel(&mut self, r: Rect, header: f32, [opacity, corner, blur]: Look) {
        // Opt into browser chrome on the shared window pipeline.
        self.quad(
            r,
            [header, 1., 0., 0.],
            [0.044, 0.066, 0.105, opacity.clamp(0.87, 0.96)],
            [2., corner, 0., u8::from(blur != 0.) as f32],
        );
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
        self.rect(r[0], r[1], r[2], r[3], 6., [0.032, 0.055, 0.089, 0.92]);
        self.mark(
            Mark::Search,
            [r[0] + 15., r[1] + r[3] * 0.5],
            size.min(17.),
            if active { SEA } else { DIM },
        );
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
    pub(super) fn browser_background(&mut self, b: &Browser, now: std::time::Instant) {
        let [w, h] = b.layout.screen;
        let base = [0.052, 0.067, 0.112, 1.];
        if let Some(m) = b.background() {
            let (sharp, aspect) = b.photo(now).unwrap_or((0., 1.));
            let slot = if sharp < 1. { b.tile(m) } else { None };
            if slot.is_some() || sharp > 0. {
                self.quad(
                    [0., 0., w, h],
                    [0., 0., 1., 1.],
                    base,
                    [6., slot.map_or(-1., |i| i as f32), sharp, aspect],
                );
                return;
            }
        }
        self.quad([0., 0., w, h], [0., 0., 1., 1.], [1.; 4], [7., 0., 0., 0.]);
    }
    pub(super) fn browser(&mut self, b: &Browser, c: &Console, look: Look) {
        let l = &b.layout;
        let s = l.scale;
        self.masthead(b);
        if b.missions() {
            self.mission_page(b, look, c.invited());
        } else if b.page == rider::PAGE {
            self.rider_page(b, c, look);
        } else if b.page == 0 && b.selected().is_none() {
            self.welcome(b, c.invited());
        } else if b.page < 2 {
            self.menu_list(b, look);
            if b.selected().is_some() {
                self.menu_detail(b, c, look)
            }
        } else {
            let [panel, browse] = l.placeholder();
            self.menu_panel(panel, l.header(), look);
            self.section(panel, l.header(), s, Mark::Cup, PAGES[b.page]);
            self.label(
                l.left[0] + 14. * s,
                l.left[1] + l.header() + 30. * s,
                16. * s,
                DIM,
                "Planned for a future update.",
            );
            self.menu_chip(b, Hit::Back, browse, "Browse maps", true);
        }
        if b.people_open() {
            if b.drawer() {
                self.rect(0., l.left[1], l.screen[0], l.left[3], 0., alpha(WELL, 0.65))
            }
            self.menu_people(b, look, &c.level)
        }
        let warn = c
            .picker
            .error
            .as_deref()
            .filter(|_| !c.picker.launch || b.note.is_empty())
            .unwrap_or(&b.note);
        let download = b.download_hint(c.invited());
        let text = if !warn.is_empty() {
            warn
        } else if let Some(hint) = download.as_deref() {
            hint
        } else if b.status == Connection::Disconnected {
            "F6  Reconnect     F10  Quit"
        } else if b.missions() && b.story.editing {
            "Ctrl+V  Public WOS profile link, handle or mark     Enter  Save     Esc  Cancel     No Steam codes"
        } else if b.missions() && b.story.wos {
            "WOS results only     Enter  Practice in Next     Left / Right  Chapter     Tab  Next     F5  Refresh"
        } else if b.missions() {
            "Enter  Play     Up / Down  Mission     Left / Right  Chapter     Tab  WOS     Esc  Back"
        } else if b.page == rider::PAGE {
            if b.controls.lab {
                "T  Terrain    H  View    B  Visor    P  Pause    K  Crash    Left / Right  Rotate    L  Finish"
            } else {
                "Left / Right  Rotate     Space  Pose     L  Rig lab     Esc  Lobbies     F10  Quit"
            }
        } else if b.page > 1 {
            "Enter  Maps     Esc  Back"
        } else if b.page == 0 && b.status == Connection::Online {
            "Enter  Join / Browse maps     F7  Global chat     F4  Rider     F5  Refresh     F10  Quit"
        } else if b.page == 0 && b.visible.is_empty() {
            "Enter  Browse maps     F2  Bindings     F3  HUD     F4  Rider     F5  Refresh     F10  Quit"
        } else if b.page == 0 {
            "Enter  Join map     F2  Bindings     F3  HUD     F4  Rider     F5  Refresh     F10  Quit"
        } else if b.build_switch().is_some() {
            "F1  Surf / Bhop     Ctrl + Left / Right  Map build     Enter  Play     Tab  Filter     F5  Refresh     F10  Quit"
        } else {
            "F1  Surf / Bhop    Enter  Play    Left / Right  Route    Tab  Filter    F2  Bindings    F3  HUD    F5  Refresh    F10  Quit"
        };
        if warn.is_empty() && download.is_none() {
            self.hints(l.footer, s, text);
            return;
        }
        self.clipped(
            [l.footer[0], mid(l.footer, 14. * s)],
            14. * s,
            if !warn.is_empty() {
                GOLD
            } else if download.is_some() {
                MINT
            } else {
                DIM
            },
            text,
            l.footer[2],
        );
    }
    fn rider_page(&mut self, b: &Browser, c: &Console, look: Look) {
        let l = &b.layout;
        let [stage, panel] = l.fitting();
        let header = l.fitting_header();
        self.menu_panel(stage, header, look);
        self.menu_panel(panel, header, look);
        // Under the model only, not under labels or the inspection overlay.
        let [x, y, w, h] = stage;
        self.quad(
            [x + 2., y + header + 1., w - 4., h - header - 26.],
            [0., 0., 1., 1.],
            SEA,
            [9., 0., 0., 0.],
        );
        let [x, y, w, h] = panel;
        let s = l.scale.min(h / 525.);
        let left = x + 0.06 * w;
        let lab = b.controls.lab;
        self.label(
            left,
            mid(l.lab_toggle(), 22. * s),
            22. * s,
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
        self.mark(Mark::Rider, [sx + 25. * s, sy + header * 0.5], 22. * s, SEA);
        self.title(
            [sx + 45. * s, mid(l.lab_toggle(), 16. * s)],
            16. * s,
            INK,
            "RAGMAN  /  01",
            false,
        );
        let surface = if lab { b.controls.surface } else { 0 };
        if matches!(surface, 0 | 4) {
            let ([cx, cy], unit) = rider::preview_frame(stage, c.num("rider_gear") as u8, surface);
            for (half, depth) in [(16., 1.8), (13., 1.2), (10., 0.7)] {
                self.rect(
                    cx - half * unit,
                    cy + (34. - depth) * unit,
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
        self.menu_panel(l.left, l.header(), look);
        let [x, y, w, _] = l.left;
        let label = if b.classes == 0 || !catalog {
            PAGES[b.page]
        } else if b.classes == 1 {
            "Courses"
        } else {
            "Free play"
        };
        self.section(
            l.left,
            l.header(),
            s,
            TABS[b.page],
            &format!("{label}  {}", b.visible.len()),
        );
        let summary = if catalog && b.visible_maps().any(|m| !m.podium[b.source].is_empty()) {
            format!("Top 3  /  Main  /  {}", SOURCES[b.source])
        } else if catalog {
            String::new()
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
        self.align_right(
            x + w - 15. * s,
            y + l.header() * 0.5 + 6. * s,
            14. * s,
            DIM,
            &summary,
        );
        if catalog {
            for (i, title) in TIERS.iter().enumerate() {
                self.menu_chip(b, Hit::Tier(i), part(l.filters, i, 12), title, b.tier == i)
            }
            let search = l.map_search();
            let range = input_range(&b.query, b.query.len(), 15. * s, search[2] - 40.);
            self.search_box(search, &b.query[range], "Search maps", 15. * s, !b.looking);
            for (mode, label) in [(Mode::Surf, "Surf"), (Mode::Bhop, "Bhop")] {
                self.menu_chip(b, Hit::Mode(mode), l.mode(mode), label, b.mode == mode);
            }
            self.menu_chip(b, Hit::Installed, l.installed, "Installed", b.installed);
        }
        if b.visible.is_empty() {
            let message = if !b.loaded() {
                "Reading maps..."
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
            let podium = catalog && !m.podium[b.source].is_empty();
            let cut = if catalog && !podium {
                right
            } else if catalog {
                right - 117. * s
            } else {
                right - (w * 0.39).min(212. * s)
            };
            let n = b.playing(m).count();
            let title = if selected { SEA } else { INK };
            let info_y = if catalog && b.status == Connection::Online {
                cy
            } else {
                cy + 10. * s
            };
            self.clipped(
                [tx, info_y - 16. * s],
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
            if catalog && let Some(e) = &m.edition {
                spec += &format!("  /  {} builds", e.ids.len());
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
                [tx, info_y + 5. * s],
                14. * s,
                if m.installed { DIM } else { GOLD },
                &spec,
                cut - tx - 3.,
            );
            if catalog {
                let live = if b.status != Connection::Online {
                    String::new()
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
                if !podium {
                    continue;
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
        let [x, y, w, banner_height] = l.banner;
        let n = b.playing(m).count();
        // Crop the resident thumbnail in the header only when the map does
        // not already fill the screen with a high resolution photograph.
        if let Some(slot) = b.tile(m)
            && b.photo(std::time::Instant::now()).is_none()
        {
            let v = (banner_height / w * 160. / 96.).min(90. / 96.);
            self.quad(
                l.banner,
                [0., (90. / 96. - v) * 0.5, 1., v],
                [1.; 4],
                [4., slot as f32, 11. * s, 1.],
            );
        }
        let tier = if m.tier == 0 {
            "Unrated".into()
        } else {
            format!("Tier {}", m.tier)
        };
        let mut stats = if let Some(e) = b.build_switch() {
            format!(
                "Build {}/{} {}   /   {tier}",
                e.index + 1,
                e.ids.len(),
                m.build_source()
            )
        } else {
            tier
        };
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
        let base = (l.play[1] - 51. * s).max(y + 13. * s);
        self.mark(Mark::Layers, [x + 20. * s, base - 5. * s], 18. * s, SEA);
        self.clipped([x + 36. * s, base], 15. * s, INK, &stats, w - 44. * s);
        // Keep the distinguishing suffix visible on narrow screens.
        let mut size = (31. * s).clamp(18., 36.);
        let room = w - 24. * s;
        let mut name = m.name.as_str();
        if b.build_switch().is_some() && self.width(size, name) > room {
            size = (size * room / self.width(size, name)).floor().max(15.);
            name = &name[input_range(name, name.len(), size, room)];
        }
        self.clipped([x + 12. * s, l.play[1] - 15. * s], size, INK, name, room);
        let access = b.play_access(c.invited());
        let can_play = m.installed && access.is_ok();
        let mismatched = b
            .playing(m)
            .any(|p| b.target.as_ref() == Some(&p.name) && b.incompatible(&c.level, p));
        let title = if let Err(reason) = access {
            reason.into()
        } else if mismatched {
            "Different BSP".into()
        } else if can_play && m.id.eq_ignore_ascii_case(&c.level) {
            "Resume".into()
        } else if !m.installed {
            "Not installed".into()
        } else if b.status == Connection::Unavailable {
            "Play offline".into()
        } else if let Some(p) = &b.target {
            format!("Join {p}")
        } else if n > 0 {
            "Join players".into()
        } else {
            "Play online".into()
        };
        if b.status == Connection::Disconnected {
            self.menu_chip(b, Hit::Retry, l.play, &title, true);
        } else if let Some(download) = b.download_button(c.invited()) {
            self.menu_chip(b, Hit::Load, l.play, &download, true);
        } else {
            self.menu_chip(b, Hit::Load, l.play, &title, can_play && !mismatched);
        }
        if b.build_switch().is_some() {
            for next in [false, true] {
                let rect = l.edition(next);
                let label = match (next, rect[2] >= 83. * s) {
                    (false, true) => "Prev build",
                    (true, true) => "Next build",
                    (false, false) => "< Prev",
                    (true, false) => "Next >",
                };
                self.menu_chip(b, Hit::Edition(next), rect, label, false);
            }
        }
        if b.status == Connection::Online || b.roster {
            self.menu_chip(b, Hit::Roster, l.roster, &format!("{n} playing"), b.roster);
        }
        self.menu_panel(l.board, l.header(), look);
        self.section(
            l.board,
            l.header(),
            s,
            if b.roster { Mark::People } else { Mark::Clock },
            if b.roster {
                "In this lobby"
            } else {
                "Leaderboard"
            },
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
                self.empty(
                    l.board_list,
                    Mark::People,
                    "Lobby empty",
                    if b.status == Connection::Online {
                        "No players on this map"
                    } else {
                        "No active room connection"
                    },
                    s,
                );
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
            self.message(b, "No times recorded");
        } else {
            for (tx, label) in [
                (bx + 6., "#"),
                (bx + 48. * s, "Player"),
                (clock_x - 36. * s, "Time"),
                (gap - 43. * s, "To first"),
            ] {
                self.label(tx, by - 7. * s, 13. * s, DIM, label);
            }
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
        self.empty(
            b.layout.board_list,
            Mark::Clock,
            "No times to display",
            msg,
            b.layout.scale,
        );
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
        self.menu_panel(l.social, l.header(), look);
        self.section(l.social, l.header(), s, Mark::People, "Players");
        let status = match b.status {
            Connection::Online => format!("{} online", b.players.len()),
            Connection::Connecting => "Connecting".into(),
            _ => "Not connected".into(),
        };
        self.align_right(
            x + w - 14. * s,
            y + l.header() * 0.5 + 6. * s,
            14. * s,
            DIM,
            &status,
        );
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
            self.empty(
                l.people,
                Mark::People,
                if b.lookup.is_empty() {
                    "No riders here"
                } else {
                    "No matches"
                },
                note,
                s,
            );
        }
    }
}
fn activity(p: &Player) -> String {
    p.route
        .map_or_else(|| "Free play".into(), |r| route_name(r, false))
}

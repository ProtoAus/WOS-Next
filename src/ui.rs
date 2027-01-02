// SPDX-License-Identifier: GPL-2.0-or-later
//! Screen-space UI in physical framebuffer pixels, without a scaled intermediate.
use crate::{
    console::Console,
    play::Game,
    scene::Scene,
    telemetry::Mode,
    video::{Glyph, Quad},
};
mod bindings;
mod board;
mod browser;
#[cfg(feature = "rooms")]
mod chat;
#[cfg(feature = "rooms")]
pub(crate) mod combat;
#[cfg(feature = "rooms")]
mod cup;
mod editor;
mod inspector;
mod keys;
mod lab;
mod lines;
pub(crate) mod marks;
mod pad;
mod panels;
mod photos;
mod picker;
pub(crate) mod place;
mod saves;
mod strafe;
pub(crate) mod text;
#[cfg(test)]
mod tick_tests;
mod timer;
mod watch;
mod window;

use place::{Part, Place};

// Nominal column width for allocating space; actual glyphs use hinted advances.
pub fn cell(px: f32) -> f32 {
    (px.round().clamp(12., 38.) * 0.6).round()
}
type Colour = [f32; 4];
const INK: Colour = [0.922, 0.929, 0.965, 1.];
const DIM: Colour = [0.69, 0.725, 0.82, 1.];
const ICE: Colour = [0.549, 0.769, 0.973, 1.];
const GOLD: Colour = [0.973, 0.792, 0.494, 1.];
const WELL: Colour = [0.067, 0.075, 0.106, 0.91];
const HUD_MARGIN: f32 = 16.;
const HUD_GAP: f32 = 8.;
/// Text inset of every HUD card.
const HUD_PAD: f32 = 14.;
/// Corner radius of HUD cards and text wells.
const CARD: f32 = 8.;
const FPS_HEIGHT: f32 = 38.;
const PANEL: Colour = [0.102, 0.114, 0.161, 1.];
fn alpha(mut col: Colour, a: f32) -> Colour {
    col[3] *= a;
    col
}
#[derive(Default)]
struct Cached<K> {
    key: Option<K>,
    verts: Vec<Quad>,
}
type Meter = Cached<([f32; 3], Colour, Option<f32>)>;
type Split = Cached<([f32; 4], Option<f32>)>;
#[derive(Default, PartialEq)]
struct Scrollback {
    revision: u64,
    lines: usize,
    scroll: usize,
    rect: [f32; 4],
    px: f32,
}
pub struct Ui {
    pub verts: Vec<Quad>,
    /// What lies between the world and the HUD.
    under: Vec<Quad>,
    labels: lines::Labels,
    lines_at: f32,
    screen: [f32; 2],
    hud_bg_alpha: f32,
    next_panel_y: f32,
    meters: [Meter; 2],
    splits: [Split; 2],
    grade: Cached<([f32; 4], usize, i64, [bool; 5])>,
    scrollback: Cached<Scrollback>,
    picker: Cached<(u64, u8, window::Look)>,
    search_caret: Option<browser::SearchCaret>,
    bindings: Cached<(u64, u8, window::Look)>,
    board: Cached<(u64, u8, window::Look)>,
    lab: Cached<(u64, u64, u8, window::Look)>,
    timer: Cached<timer::Key>,
    save_window: Cached<saves::Key>,
    timer_text: String,
    glyphs: Vec<Glyph>,
    panels: panels::Panels,
    simulation: Cached<(u64, u64)>,
    fps: Cached<(f32, bool, f32, [f32; 2])>,
    speeds: Cached<(f32, usize, usize, usize)>,
    flight: Cached<bool>,
    position: Cached<[f32; 7]>,
    scratch: String,
    pad: keys::Pad,
    /// The controller in use, for what names a button.
    #[cfg(feature = "rooms")]
    pad_style: Option<crate::console::pad::Style>,
    /// The browser left its last line to the controller.
    pad_footer: bool,
    /// Where the key and the mouse display are, for what must not cover them.
    pub pads: [[f32; 4]; 2],
    strafe: strafe::State,
    empty: editor::Empty,
    /// Keys and mouse panel, until a hud setting changes.
    block: Option<(u64, place::KeyBlock, [f32; 2], [f32; 4])>,
}
impl Ui {
    pub fn new(glyphs: Vec<Glyph>) -> Self {
        text::install(&glyphs);
        Self {
            screen: [1920., 1200.],
            hud_bg_alpha: 0.9,
            next_panel_y: HUD_MARGIN,
            verts: Vec::with_capacity(8192),
            under: vec![],
            labels: Default::default(),
            lines_at: 0.,
            glyphs,
            meters: Default::default(),
            splits: Default::default(),
            grade: Default::default(),
            scrollback: Default::default(),
            picker: Default::default(),
            search_caret: None,
            bindings: Default::default(),
            pads: Default::default(),
            board: Default::default(),
            lab: Default::default(),
            timer: Default::default(),
            save_window: Default::default(),
            timer_text: String::with_capacity(64),
            panels: panels::Panels::default(),
            simulation: Default::default(),
            fps: Default::default(),
            speeds: Default::default(),
            flight: Default::default(),
            position: Default::default(),
            scratch: String::with_capacity(128),
            pad: keys::Pad::default(),
            #[cfg(feature = "rooms")]
            pad_style: None,
            pad_footer: false,
            strafe: strafe::State::default(),
            empty: [true; _],
            block: None,
        }
    }
    fn quad(&mut self, rect: [f32; 4], tex: [f32; 4], colour: Colour, style: [f32; 4]) {
        if self.verts.len() >= 64000 {
            return;
        }
        let mut q = [0.; 16];
        q[..4].copy_from_slice(&rect);
        q[4..8].copy_from_slice(&colour);
        q[8..12].copy_from_slice(&tex);
        q[12..].copy_from_slice(&style);
        self.verts.push(q);
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Colour) {
        if c[3] > 0. {
            self.quad([x, y, w, h], [0.; 4], c, [1., r, 0., 0.]);
        }
    }
    /// The one background of the timer, FPS and diagnostic panels.
    fn card(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let mut colour = WELL;
        colour[3] = self.hud_bg_alpha;
        self.rect(x, y, w, h, CARD, colour);
    }
    pub fn status_banner(&mut self, text: &str) {
        let x = self.screen[0] / 2.;
        let y = (self.screen[1] * 0.12).max(132.);
        let size = if self.screen[0] < 460. { 14. } else { 18. };
        let w = self.width(size, text) + 32.;
        self.card(x - w / 2., y - 7., w, size + 16.);
        self.text(x, y + size * 0.9, size, INK, text, false, true);
    }
    /// Small, in a corner nothing else uses.
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    pub fn update_hint(&mut self, text: &str, ready: bool, menu: bool) {
        let scale = (self.screen[1] / 1080.).clamp(0.8, 2.);
        let size = 15. * scale;
        let (w, h) = (self.width(size, text) + 34. * scale, 28. * scale);
        let gap = if menu { 10. } else { 18. } * scale;
        let x = self.screen[0] - w - gap;
        let y = self.screen[1] - h - if menu { 5. * scale } else { gap };
        self.card(x, y, w, h);
        let dot = 7. * scale;
        let (ink, light) = if ready { (INK, GOLD) } else { (DIM, ICE) };
        self.rect(
            x + 12. * scale,
            y + (h - dot) / 2.,
            dot,
            dot,
            dot / 2.,
            light,
        );
        self.label(x + 25. * scale, y + h / 2. + size * 0.36, size, ink, text);
    }
    fn label(&mut self, x: f32, y: f32, size: f32, col: Colour, text: &str) {
        self.text(x, y, size, col, text, false, false)
    }
    // Cache complete glyph runs. A fade, scroll, or font size change
    // invalidates only that group; keep the original compositing order.
    fn cached<K: PartialEq>(
        &mut self,
        slot: impl Fn(&mut Self) -> &mut Cached<K>,
        key: K,
        draw: impl FnOnce(&mut Self),
    ) {
        let mut verts = std::mem::take(&mut slot(self).verts);
        if slot(self).key.as_ref() != Some(&key) {
            verts.clear();
            std::mem::swap(&mut self.verts, &mut verts);
            draw(self);
            std::mem::swap(&mut self.verts, &mut verts);
            slot(self).key = Some(key);
        }
        self.verts.extend_from_slice(
            &verts[..verts.len().min(64000usize.saturating_sub(self.verts.len()))],
        );
        slot(self).verts = verts;
    }
    fn meter(&mut self, index: usize, pos: [f32; 3], col: Colour, value: Option<f32>) {
        let [x, y, size] = pos;
        self.cached(
            |ui| &mut ui.meters[index],
            (pos, col, value.map(f32::round)),
            |ui| {
                let text = crate::play::readout(value);
                ui.text(x + 1., y + 2., size, alpha(WELL, col[3]), &text, true, true);
                ui.text(x, y, size, col, &text, true, true);
            },
        );
    }
    /// Without the diagnostic graphs; who needs those sets `mode`.
    fn place<'a>(&self, c: &'a Console) -> Place<'a> {
        Place {
            c,
            screen: self.screen,
            mode: Mode::default(),
            column: self.next_panel_y,
        }
    }
    pub fn resize(&mut self, size: [f32; 2]) {
        if size != self.screen {
            self.screen = size;
            self.reset_level();
        }
    }
    pub fn reset_level(&mut self) {
        let screen = self.screen;
        *self = Self::new(std::mem::take(&mut self.glyphs));
        self.screen = screen;
    }
    pub fn loading(&mut self, level: &str) {
        self.verts.clear();
        let [w, h] = self.screen;
        self.rect(0., 0., w, h, 0., alpha(WELL, 0.55));
        self.text(w / 2., h / 2. - 15., 48., INK, "WORLD OF SURF", true, true);
        self.text(
            w / 2.,
            h / 2. + 28.,
            18.,
            ICE,
            &format!("Loading {level}"),
            false,
            true,
        );
    }
    // Key on completed movement, not frame time. Catch-up ticks collapse
    // to the latest visible state. Inner caches still reuse unchanged text.
    fn tick_hud(&mut self, c: &Console, g: &Game) {
        self.cached(
            |ui| &mut ui.simulation,
            (g.hud_revision, c.hud_revision),
            |ui| ui.build_tick(c, g),
        );
    }
    fn build_tick(&mut self, c: &Console, g: &Game) {
        let scale = c.num("hud_scale");
        let speed = g.speed();
        let place = self.place(c);
        let [x, y] = place.spot(Part::Speed).at;
        let [board_x, board_y] = place.spot(Part::Board).at;
        let [ramp_x, ramp_y] = place.spot(Part::Boarding).at;
        let mode = c.num("hud_speed_show");
        let prev = g.prev.vel[0].hypot(g.prev.vel[1]);
        let speed_colour = if speed > prev + 0.01 {
            [0.55, 0.96, 0.66, 1.]
        } else if speed < prev - 0.01 {
            [1., 0.5, 0.44, 1.]
        } else {
            INK
        };
        if c.on("hud_speed") && mode != 2. {
            self.meter(0, [x, y, 64. * scale], speed_colour, Some(speed));
        }
        if c.on("hud_energy") && mode != 0. {
            let ey = y + if mode == 2. { 0. } else { 44. * scale };
            self.meter(1, [x, ey, 48. * scale], ICE, g.energy(c));
        }
        // Board_Alpha runs on the simulation clock, independently for each edge.
        let board_alpha = |at: f32, life: f32| {
            let life = if life <= 0. { 3. } else { life };
            let age = g.time() - at;
            if at <= 0. || life <= 0.1 || !(0.0..life).contains(&age) {
                return 0.;
            }
            let fade = 0.67 * life;
            1. - (age - fade).max(0.) / (life - fade)
        };
        if c.on("hud_board")
            && let Some(b) = g.board
        {
            let fade = board_alpha(b.at, c.num("hud_board_fade"));
            if fade > 0. {
                let [x, y] = [board_x, board_y + 46.];
                let col = [
                    [0.30, 1., 0.45, 1.],
                    [0.60, 0.95, 0.35, 1.],
                    [1., 0.85, 0.25, 1.],
                    [1., 0.55, 0.20, 1.],
                    [1., 0.30, 0.30, 1.],
                ][b.grade];
                // The cost row shows either the signed energy delta at the
                // clip or the (positive) magnitude of the speed lost.
                let words = c.on("hud_board_words");
                let energy = c.on("hud_seq_units");
                let cost = (if energy { -b.cost } else { b.loss }).round() as i64;
                let flags = [
                    c.on("hud_board_grade"),
                    c.on("hud_board_kept"),
                    c.on("hud_board_cost"),
                    words,
                    energy,
                ];
                let first = self.verts.len();
                self.cached(
                    |ui| &mut ui.grade,
                    ([x, y, scale, b.kept], b.grade, cost, flags),
                    |ui| {
                        let mut text = String::new();
                        if flags[0] {
                            text.push_str(["perfect", "good", "okay", "bad", "terrible"][b.grade]);
                        }
                        if flags[1] {
                            if !text.is_empty() {
                                text.push_str("  ");
                            }
                            text.push_str(&format!("{:.1}%", b.kept));
                            if words {
                                text.push_str(" kept");
                            }
                        }
                        ui.text(x, y, 20. * scale, col, &text, false, true);
                        if flags[2] {
                            let label = if energy {
                                format!("{}{cost:+}e", if words { "board " } else { "" })
                            } else {
                                format!("{}{cost}", if words { "cost " } else { "" })
                            };
                            ui.text(
                                x,
                                y + 24. * scale,
                                20. * scale,
                                [0.8, 0.8, 0.8, 0.9],
                                &label,
                                false,
                                true,
                            );
                        }
                    },
                );
                self.fade(first, fade);
            }
        }
        if c.on("hud_boarding") {
            let [x, y] = [ramp_x, ramp_y];
            let mut line = |label: &str, dy: f32, at: f32, h: f32, e: Option<f32>| {
                let a = board_alpha(at, c.num("hud_boarding_fade"));
                if a > 0. {
                    let first = self.verts.len();
                    let key = ([x, y + dy, scale, h.round()], e.map(f32::round));
                    self.cached(
                        |ui| &mut ui.splits[usize::from(dy != 0.)],
                        key,
                        |ui| {
                            let value = crate::play::readout(e);
                            let h = h.round() as i64;
                            ui.label(
                                x,
                                y + dy,
                                17. * scale,
                                INK,
                                &format!("{label}  {h:4} u/s    {value} E"),
                            );
                        },
                    );
                    self.fade(first, a);
                }
            };
            if c.on("hud_boarding_enter")
                && let Some(b) = g.board
            {
                let e = g.boarding_energy(c, b.energy, Some(b.absolute_energy));
                line("Enter", 0., b.at, b.horizontal, e);
            }
            if c.on("hud_boarding_leave")
                && let Some((t, h, e, level)) = g.leave
            {
                line("Leave", 24. * scale, t, h, g.boarding_energy(c, e, level));
            }
        }
        if let Some(course) = &g.course
            && !g.noclip
            && c.on("hud_timer")
        {
            self.timer(c, course);
        }
    }
    // Fade only the copy in this tick's batch. Changing alpha need not
    // reformat or relayout an otherwise unchanged boarding event.
    fn fade(&mut self, first: usize, opacity: f32) {
        if opacity < 1. {
            for quad in &mut self.verts[first..] {
                quad[7] *= opacity;
            }
        }
    }
    pub fn draw(&mut self, c: &Console, g: &Game, s: &Scene, fps: f32, t: f32, hud: bool) {
        self.verts.clear();
        self.verts.append(&mut self.under);
        self.hud_bg_alpha = c.num("hud_bg_alpha");
        // Only visible rows consume space. The right-hand chart has its own origin.
        self.next_panel_y = HUD_MARGIN;
        self.pads = Default::default();
        let show_fps = if hud { c.num("cl_showfps") } else { 0. };
        let mut fps_at = [0.; 2];
        if show_fps != 0. {
            let place = self.place(c);
            fps_at = place.spot(Part::Fps).at;
            self.next_panel_y += place.fps_row();
        }
        if c.hud.open {
            self.note_empty(c, g, hud);
        }
        let p = g.player;
        if hud && c.on("cl_drawhud") {
            let spectating = g.finder.observing() && !g.watching() && !c.hud.open;
            if c.chase.crashed() && !spectating && !c.captured() {
                self.text(
                    self.screen[0] * 0.5,
                    self.screen[1] - 34.,
                    17.,
                    ICE,
                    "Mouse to orbit     Press a key to return",
                    false,
                    true,
                );
            } else if (!spectating || g.finder.camera == crate::play::finder::Mode::First)
                && ((!c.chase.following() && !c.chase.orbiting()) || g.watching())
                && c.on("crosshair")
                && c.on("hud_crosshair")
            {
                let [x, y] = self.screen.map(|s| s * 0.5);
                self.rect(x - 4., y - 4., 8., 8., 4., WELL);
                self.rect(x - 2.5, y - 2.5, 5., 5., 2.5, INK);
            }
            // Leave a clear view of the model during orbit or a crash.
            // Keep the actual run timer visible: the simulation hasn't paused.
            if spectating || c.chase.orbiting() && !g.watching() && !c.hud.open {
                if let Some(course) = &g.course
                    && (!spectating || course.attempt().running())
                    && !g.noclip
                    && c.on("hud_timer")
                {
                    self.timer(c, course);
                }
            } else {
                self.tick_hud(c, g);
                self.strafe(c, g);
                self.keys(c, g, t);
            }
            if g.noclip && !spectating {
                // The level is fixed for the lifetime of this UI.
                self.cached(
                    |ui| &mut ui.flight,
                    g.camera.is_some(),
                    |ui| {
                        let [w, h] = ui.screen;
                        ui.text(
                            w / 2.,
                            h - 30.,
                            17.,
                            ICE,
                            if g.camera.is_some() {
                                "Preview     Space up     Ctrl down     Shift fast     R spawn"
                            } else {
                                "Noclip"
                            },
                            false,
                            true,
                        );
                    },
                );
            }
            if c.on("cl_showpos") {
                let [x, y, z] = p.pos;
                let speed = g.speed();
                let top = self.next_panel_y;
                self.next_panel_y += 22.;
                self.cached(
                    |ui| &mut ui.position,
                    [x, y, z, p.pitch, p.yaw, speed, top],
                    |ui| {
                        use std::fmt::Write;
                        let mut text = std::mem::take(&mut ui.scratch);
                        text.clear();
                        write!(
                            text,
                            "Position   {x:.1}   {y:.1}   {z:.1}     Aim   {:.1}   {:.1}     Speed   {speed:.0}",
                            p.pitch, p.yaw
                        )
                        .unwrap();
                        ui.label(HUD_MARGIN + 2., top + 14., 16., INK, &text);
                        ui.scratch = text;
                    },
                );
            }
            if c.on("r_speeds") {
                let top = self.next_panel_y;
                self.next_panel_y += 22.;
                let key = (top, s.triangles(), s.batches(), s.sprite_count);
                self.cached(
                    |ui| &mut ui.speeds,
                    key,
                    |ui| {
                        let (_, tris, batches, sprites) = key;
                        ui.label(
                            HUD_MARGIN + 2.,
                            top + 14.,
                            16.,
                            DIM,
                            &format!("{tris} triangles    {batches} draws    {sprites} sprites"),
                        );
                    },
                );
            }
            if g.camera.is_none() && !g.watching() {
                self.saves(c, g);
            }
        } else {
            self.strafe.hide();
        }
        // Diagnostics remain readable on bright skies and with the gameplay
        // HUD hidden. Explicit --no-hud still gives clean reference captures.
        if show_fps != 0. {
            let detail = show_fps >= 2.;
            self.cached(
                |ui| &mut ui.fps,
                (fps, detail, self.hud_bg_alpha, fps_at),
                |ui| ui.frame_rate(fps, detail, fps_at),
            );
        }
    }
    fn frame_rate(&mut self, fps: f32, detail: bool, [x, y]: [f32; 2]) {
        let rate = if fps > 0. {
            format!("{fps:.0} FPS")
        } else {
            "-- FPS".into()
        };
        let w = if detail { 202. } else { 118. };
        self.card(x, y, w, FPS_HEIGHT);
        self.label(x + HUD_PAD, y + 26., 21., INK, &rate);
        if detail {
            let ms = if fps > 0. {
                format!("{:.2} ms", 1000. / fps)
            } else {
                "-- ms".into()
            };
            self.align_right(x + w - HUD_PAD, y + 25., 17., ICE, &ms);
        }
    }
    fn leaderboard(&mut self, c: &Console, look: window::Look) {
        self.cached(
            |ui| &mut ui.board,
            (c.board.revision, c.hover, look),
            |ui| ui.board(&c.board, c.browser.as_deref(), c.hover, look),
        );
    }
    pub fn foreground(
        &mut self,
        c: &Console,
        g: &Game,
        t: f32,
        stats: &crate::telemetry::Telemetry,
    ) {
        #[cfg(feature = "rooms")]
        {
            self.pad_style = c.pad.style.filter(|_| c.pad.active);
        }
        if let Some(browser) = c.front_browser() {
            let look = window::look(c);
            // Animate the backdrop and caret without rebuilding the list or text.
            self.browser_background(browser, std::time::Instant::now());
            self.cached(
                |ui| &mut ui.picker,
                (browser.revision.wrapping_add(c.picker.revision), 0, look),
                |ui| ui.browser(browser, c, look),
            );
            self.draw_search_caret(t);
            #[cfg(feature = "rooms")]
            self.cup_overlay(browser, t);
            self.pad_overlay(c);
            return;
        }
        if stats.mode.active() {
            self.diagnostics(stats, c);
        }
        self.watch(c, g);
        if c.board.open && !c.board.pinned {
            // Only a look: the game goes on, and stays bright.
            self.leaderboard(c, window::look(c));
        } else if c.windowed() {
            let look = window::look(c);
            if c.hud.open {
                // The world stays bright: the HUD is placed against it.
                self.hud_editor(c, look);
                self.pad_overlay(c);
                return;
            }
            // One solid instance in the existing UI draw. No copy, blur or extra pass.
            self.rect(
                0.,
                0.,
                self.screen[0],
                self.screen[1],
                0.,
                [0.006, 0.009, 0.021, 0.28],
            );
            if c.bindings.open {
                self.cached(
                    |ui| &mut ui.bindings,
                    (c.bindings.revision, c.hover, look),
                    |ui| ui.key_bindings(&c.bindings, c.hover, look),
                );
                self.pad_sticks(c);
            } else if c.lab.open {
                self.cached(
                    |ui| &mut ui.lab,
                    (c.lab.revision, g.tas.revision, c.hover, look),
                    |ui| ui.surf_lab(&c.lab, &g.tas, c.hover, look),
                );
            } else if c.board.open && !c.visible && !c.picker.open {
                self.leaderboard(c, look);
            } else if c.picker.open {
                self.cached(
                    |ui| &mut ui.picker,
                    (c.picker.revision, c.hover, look),
                    |ui| ui.map_picker(&c.picker, c.hover, look),
                );
            } else {
                self.console(c, t, look);
            }
        }
        self.pad_overlay(c);
    }
    fn console(&mut self, c: &Console, t: f32, look: window::Look) {
        let r = c.rect();
        let [x, y, w, h] = r;
        let size = c.num("con_textsize").round();
        let step = (size * 1.37).ceil();
        let line = y + h - step - 15.;
        self.window(r, "Console", (&c.level, DIM), c.hover, look);
        let key = Scrollback {
            revision: c.lines_revision,
            lines: c.lines.len(),
            scroll: c.scroll,
            rect: r,
            px: size,
        };
        self.cached(
            |ui| &mut ui.scrollback,
            key,
            |ui| {
                let mut baseline = line - step * 0.38;
                'lines: for entry in c.lines.iter().rev().skip(c.scroll) {
                    let col = if entry.starts_with('>') {
                        ICE
                    } else if entry.starts_with("error") || entry.starts_with("Unknown") {
                        GOLD
                    } else {
                        INK
                    };
                    let mut end = entry.len();
                    loop {
                        if baseline < y + 49. + size {
                            break 'lines;
                        }
                        let start = entry.ceil_char_boundary(
                            text::input_range(&entry[..end], end, size, w - 52.).start,
                        );
                        ui.label(x + 21., baseline, size, col, &entry[start..end]);
                        baseline -= step;
                        if start == 0 || start >= end {
                            break;
                        }
                        end = start;
                    }
                }
            },
        );
        let rows = ((h - 120.) / step).floor().max(1.);
        let count = (c.lines.len() as f32).max(rows);
        let bar = ((h - 123.) * rows / count).max(12.);
        let frac = 1. - c.scroll as f32 / (count - 1.).max(1.);
        self.scrollbar(
            [x + w - 13., y + 52., 4., h - 123.],
            (y + 52. + (h - 123. - bar) * frac, bar),
            false,
        );
        let base = line + step * 0.78 + 1.;
        self.well([x + 12., line, w - 24., step + 5.], base, size);
        let (offset, range) = c.input_layout();
        let input_x = x + offset;
        let (start, end) = (range.start, range.end);
        let sel = c.selected();
        let a = sel.start.max(start);
        let b = sel.end.min(end);
        if a < b {
            self.rect(
                input_x + self.width(size, &c.input[start..a]),
                line + 3.,
                self.width(size, &c.input[a..b]),
                step - 1.,
                2.,
                alpha(ICE, 0.42),
            );
        }
        self.label(input_x, base, size, INK, &c.input[start..end]);
        if (t * 2.).fract() < 0.62 {
            self.rect(
                input_x + self.width(size, &c.input[start..c.cursor]),
                line + 5.,
                2.,
                step - 5.,
                1.,
                ICE,
            );
        }
        if let Some(m) = c.menu() {
            let s = &c.suggestions;
            let height = m.count as f32 * m.row;
            self.rect(
                m.x - 1.,
                m.y - 4.,
                m.w + 2.,
                height + 8.,
                CARD + 1.,
                [0.19, 0.24, 0.31, 1.],
            );
            self.rect(
                m.x,
                m.y - 3.,
                m.w,
                height + 6.,
                CARD,
                [0.065, 0.076, 0.107, 0.99],
            );
            let font = size.min((m.w / 22.).floor());
            let cw = cell(font);
            let cols = ((m.w - 32.) / cw) as usize;
            let nc = if cols >= 52 {
                26
            } else {
                cols.saturating_sub(10)
            };
            let hovered = m.hit(c.mouse);
            for (row, i) in (m.first..m.first + m.count).enumerate() {
                let y = m.y + row as f32 * m.row;
                let focus =
                    s.selected == Some(i) || s.selected.is_none() && hovered.unwrap_or(0) == i;
                self.row([m.x + 5., y, m.w - 10., m.row], focus, hovered == Some(i));
                let name = &s.names[i];
                let (value, desc) = c.suggestion_info(name);
                let base = y + (m.row + font * 0.69) * 0.5;
                let left = m.x + 15.;
                // Aliases may have come from a config, not the ASCII
                // keyboard. Truncate only at UTF-8 boundaries.
                let at = name.to_ascii_lowercase().find(&s.query).unwrap_or(0);
                let start =
                    name.floor_char_boundary((at + s.query.len()).saturating_sub(nc).min(at));
                let end = name.floor_char_boundary((start + nc).min(name.len()));
                self.clipped([left, base], font, INK, &name[start..end], nc as f32 * cw);
                if !s.query.is_empty() && at < end {
                    let offset = self.width(font, &name[start..at]);
                    self.clipped(
                        [left + offset, base],
                        font,
                        GOLD,
                        &name[at..(at + s.query.len()).min(end)],
                        nc as f32 * cw - offset,
                    );
                }
                let value = value
                    .chars()
                    .take(8)
                    .map(|ch| if ch.is_ascii_graphic() { ch } else { ' ' })
                    .collect::<String>();
                self.clipped(
                    [left + cw * (nc + 1) as f32, base],
                    font,
                    ICE,
                    &value,
                    8. * cw,
                );
                if cols > nc + 12 {
                    let room = cols - nc - 11;
                    let fit = ((room as f32) / (desc.len().max(1) as f32)).clamp(0.76, 0.91);
                    // The description uses its own hinted pixel size, so
                    // extrapolating the main cell by `fit` can overrun the row.
                    let end = (room as f32 * cw / cell(font * fit)).floor() as usize;
                    let desc = if desc.len() > end {
                        format!(
                            "{}..",
                            &desc[..desc.floor_char_boundary(end.saturating_sub(2))]
                        )
                    } else {
                        desc.to_owned()
                    };
                    self.clipped(
                        [left + cw * (nc + 11) as f32, base],
                        font * fit,
                        DIM,
                        &desc,
                        room as f32 * cw,
                    );
                }
            }
            if s.names.len() > m.count {
                let unit = height / s.names.len() as f32;
                let h = (m.count as f32 * unit).max(6.);
                let pos = (height - h) * m.first as f32 / (s.names.len() - m.count) as f32;
                self.rect(m.x + m.w - 6., m.y + pos, 3., h, 1., ICE);
            }
        }
    }
}

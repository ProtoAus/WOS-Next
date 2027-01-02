// SPDX-License-Identifier: GPL-2.0-or-later
//! Desktop browser styling. Use the existing physical layout, font atlas
//! and ordered quads; no separate retained tree or per-frame animation.
use super::*;
use crate::ui::Colour;

pub(super) const SEA: Colour = [0.43, 0.91, 0.88, 1.];
pub(super) const DEEP: Colour = [0.036, 0.091, 0.123, 1.];
const ACTIVE: Colour = [0.125, 0.242, 0.32, 0.96];
const CONTROL: Colour = [0.045, 0.073, 0.113, 0.80];

impl Ui {
    pub(super) fn menu_chip(&mut self, b: &Browser, hit: Hit, r: Rect, label: &str, active: bool) {
        let [x, y, w, h] = r;
        let hot = hit == b.hover;
        let s = b.layout.scale;
        let cy = y + h * 0.5;
        let primary = active && matches!(hit, Hit::Load | Hit::Retry | Hit::Back);
        #[cfg(feature = "rooms")]
        let primary = primary || hit == Hit::Name(true);
        #[cfg(all(feature = "rooms", feature = "menu-web"))]
        let primary =
            primary || hit == Hit::Link(crate::console::browser::link::Button::Yes) && active;
        let page = matches!(hit, Hit::Page(_));
        let fg = if primary {
            DEEP
        } else if hot {
            INK
        } else if active {
            SEA
        } else {
            DIM
        };
        let bg = if primary {
            if hot { [0.66, 1., 0.96, 1.] } else { SEA }
        } else if active {
            if hot { [0.14, 0.29, 0.38, 1.] } else { ACTIVE }
        } else if hot {
            HOVER
        } else {
            CONTROL
        };
        if !page || hot || active {
            self.rect(x, y, w, h, 6. * s, bg);
        }
        if page && active {
            self.rect(x + w * 0.25, y + h - 2., w * 0.5, 2., 1., SEA);
        }
        #[cfg(feature = "menu-web")]
        if hit == Hit::Load
            && let Some(progress) = b.download_progress()
        {
            let track = (w - 12.).max(0.);
            self.rect(x + 6., y + h - 5., track, 3., 1.5, alpha(DEEP, 0.22));
            if progress > 0. {
                self.rect(x + 6., y + h - 5., track * progress, 3., 1.5, DEEP);
            }
        }
        let symbol = match hit {
            Hit::Close => Some(Mark::Close),
            Hit::Turn(true) => Some(Mark::Right),
            Hit::Turn(false) => Some(Mark::Left),
            _ => None,
        };
        if let Some(symbol) = symbol {
            self.mark(symbol, [x + w * 0.5, cy], (21. * s).min(h * 0.78), fg);
            return;
        }
        let mut size = ((if primary { 17. } else { 15. }) * s).round();
        let icon = match hit {
            Hit::Back => Some(Mark::Map),
            Hit::Load
                if active
                    && matches!(
                        label,
                        "Play online" | "Play offline" | "Play mission" | "Join players" | "Resume"
                    ) =>
            {
                Some(Mark::Play)
            }
            Hit::Page(i) if b.layout.nav[2] >= s * 782. => Some(TABS[i]),
            Hit::Players => Some(Mark::People),
            _ => None,
        };
        let width = self.width(size, label);
        let d = (size * 1.18).round();
        if let Some(icon) = icon
            && width + d + 13. * s <= w
        {
            let start = x + (w - width - d - 7. * s) * 0.5;
            self.mark(icon, [start + d * 0.5, cy], d, fg);
            self.label(start + d + 7. * s, mid(r, size), size, fg, label);
            return;
        }
        while size > 12. && self.width(size, label) > w - 5. {
            size -= 1.;
        }
        if self.width(size, label) > w - 5. {
            self.clipped([x + 3., mid(r, size)], size, fg, label, w - 6.);
        } else {
            self.text(x + w * 0.5, mid(r, size), size, fg, label, false, true);
        }
    }

    pub(super) fn masthead(&mut self, b: &Browser) {
        let l = &b.layout;
        let s = l.scale;
        let x = l.left[0];
        let w = l.screen[0];
        let cy = l.nav[1] + l.nav[3] * 0.5;
        self.rect(0., 0., w, l.left[1] - 6., 0., [0.032, 0.051, 0.082, 0.92]);
        self.rect(0., l.left[1] - 6., w, 1., 0., alpha(ICE, 0.15));
        if l.nav[0] - x > 100. {
            self.mark(Mark::Wave, [x + 18. * s, cy], 39. * s, SEA);
            self.title(
                [x + 43. * s, mid(l.nav, 18. * s)],
                18. * s,
                INK,
                "World of Surf",
                false,
            );
        }
        for (i, label) in PAGES.iter().enumerate() {
            self.menu_chip(
                b,
                Hit::Page(i),
                part(l.nav, i, PAGES.len()),
                label,
                i == b.page,
            );
        }
        self.menu_chip(b, Hit::Players, l.toggle, "Players", b.people_open());
        self.menu_chip(b, Hit::Close, l.close, "Close", false);
    }

    pub(super) fn welcome(&mut self, b: &Browser, invited: bool) {
        let l = &b.layout;
        let s = l.scale;
        let [x, y, w, h] = l.welcome();
        let [tx, ty, _, _] = l.play;
        let (tag, title, description) = match b.status {
            Connection::Unavailable if !invited => (
                "OFFLINE",
                "Play without a lobby",
                "Choose a map and press Enter to play offline.",
            ),
            Connection::Unavailable => (
                "OFFLINE",
                "Explore the maps",
                "This invitation is for a single map.",
            ),
            Connection::Connecting => (
                "CONNECTING",
                "Finding lobbies",
                "Browse maps while the directory connects.",
            ),
            Connection::Online => (
                "CONNECTED",
                "No active lobbies",
                "Choose a map to be the first rider in a lobby.",
            ),
            Connection::Disconnected => (
                "DISCONNECTED",
                "Connection lost",
                "Maps, Story Mode and Events still work.",
            ),
        };
        self.quad(
            [x + w * 0.26, y + h * 0.09, w * 0.74, h * 0.82],
            [0., 0., 1., 1.],
            SEA,
            [8., 0., 0., 0.],
        );
        let size = (43. * s).clamp(27., 38.);
        let base = ty - 67. * s;
        self.mark(
            Mark::Radio,
            [tx + 11. * s, base - size - 23. * s],
            22. * s,
            SEA,
        );
        self.title(
            [tx + 31. * s, base - size - 18. * s],
            15. * s,
            SEA,
            &format!("LOBBIES  /  {tag}"),
            false,
        );
        self.label(tx, base, size, INK, title);
        self.clipped([tx, ty - 30. * s], 17. * s, INK, description, w * 0.75);
        let (hit, text) = if b.status == Connection::Disconnected {
            (Hit::Retry, "Reconnect  F6")
        } else {
            (Hit::Back, "Browse maps")
        };
        self.menu_chip(b, hit, l.play, text, true);
    }

    pub(super) fn empty(&mut self, area: Rect, icon: Mark, title: &str, note: &str, s: f32) {
        let [x, y, w, h] = area;
        if h < 88. * s {
            self.clipped([x + 9., y + 20. * s], 14. * s, DIM, note, w - 18.);
            return;
        }
        let cx = x + w * 0.5;
        let cy = y + (h * 0.37).min(154. * s).max(39. * s);
        self.mark(icon, [cx, cy - 14. * s], 31. * s, alpha(ICE, 0.76));
        self.text(cx, cy + 22. * s, 16. * s, INK, title, false, true);
        let mut px = (14. * s).max(12.);
        while px > 12. && self.width(px, note) > w - 14. {
            px -= 1.;
        }
        if self.width(px, note) > w - 14. {
            self.clipped([x + 7., cy + 46. * s], px, DIM, note, w - 14.);
        } else {
            self.text(cx, cy + 46. * s, px, DIM, note, false, true);
        }
    }

    pub(super) fn section(&mut self, rect: Rect, height: f32, s: f32, icon: Mark, title: &str) {
        let [x, y, _, _] = rect;
        self.mark(icon, [x + 24. * s, y + height * 0.5], 20. * s, SEA);
        self.title(
            [x + 43. * s, y + height * 0.5 + 7. * s],
            17. * s,
            INK,
            title,
            false,
        );
    }

    /// A key is a keycap, not part of the action label. Fallback to the
    /// original compact hint where the whole strip cannot fit.
    pub(super) fn hints(&mut self, [mut x, y, w, h]: Rect, s: f32, text: &str) {
        let size = (14. * s).round().max(12.);
        let entries = || text.split("    ").filter_map(|s| s.trim().split_once("  "));
        let width = entries()
            .map(|(k, v)| self.width(size, k) + self.width(size, v) + 38. * s)
            .sum::<f32>();
        if width > w || entries().count() != text.split("    ").count() || entries().count() < 2 {
            self.clipped([x, y + h * 0.69], size, DIM, text, w);
            return;
        }
        for (key, label) in entries() {
            let kw = self.width(size, key) + 13. * s;
            let cy = y + h * 0.5;
            let base = cy + size * 0.35;
            self.rect(
                x,
                cy - 11. * s,
                kw,
                22. * s,
                4. * s,
                [0.135, 0.189, 0.259, 0.90],
            );
            self.label(x + 6. * s, base, size, INK, key);
            x += kw + 6. * s;
            self.label(x, base, size, DIM, label);
            x += self.width(size, label) + 19. * s;
        }
    }
}

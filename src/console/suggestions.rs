// SPDX-License-Identifier: GPL-2.0-or-later
//! Build matches on edits, not during drawing. Preserve the other tokens of
//! a line when completing inside a command, including after `;`.
use super::{Console, storage};
use std::ops::Range;

#[derive(Default)]
pub struct Suggestions {
    pub names: Vec<String>,
    pub query: String,
    pub selected: Option<usize>,
    replace: Range<usize>,
    cycling: bool,
    maps: bool,
}

#[derive(Clone, Copy)]
pub struct Menu {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub row: f32,
    pub first: usize,
    pub count: usize,
}
impl Menu {
    pub fn hit(self, [x, y]: [f32; 2]) -> Option<usize> {
        let row = (y - self.y) / self.row;
        (x >= self.x && x < self.x + self.w && row >= 0. && row < self.count as f32)
            .then_some(self.first + row as usize)
    }
}
impl Console {
    pub(super) fn suggest(&mut self, explicit: bool) {
        self.suggestions = Suggestions::default();
        #[cfg(feature = "rooms")]
        if self.invited
            && self.input.split_whitespace().next().is_some_and(|word| {
                ["say", "say_map", "tell"]
                    .iter()
                    .any(|cmd| word.eq_ignore_ascii_case(cmd))
            })
        {
            return;
        }
        let input = &self.input;
        let mut begin = 0;
        let mut quoted = false;
        for (i, b) in input[..self.cursor].bytes().enumerate() {
            match b {
                b'"' => quoted = !quoted,
                b';' if !quoted => begin = i + 1,
                b'/' if !quoted && input[i..].starts_with("//") => return,
                _ => (),
            }
        }
        if quoted {
            return;
        }
        let start = input[..self.cursor].rfind([' ', ';']).map_or(0, |i| i + 1);
        let end = input[self.cursor..]
            .find([' ', ';'])
            .map_or(input.len(), |i| i + self.cursor);
        let head = input[begin..start].trim().to_ascii_lowercase();
        let query = input[start..end].to_ascii_lowercase();
        let maps = head == "map";
        let vars = matches!(
            head.as_str(),
            "set" | "seta" | "toggle" | "incrementvar" | "cvarlist"
        );
        if !(head.is_empty()
            || maps
            || vars
            || matches!(head.as_str(), "find" | "help" | "cmdlist"))
            || query.is_empty() && !explicit && !maps
        {
            return;
        }
        let mut names = if maps {
            self.map_names
                .get_or_insert_with(|| {
                    crate::maps::catalog()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|p| p.0)
                        .collect()
                })
                .iter()
                .filter(|n| n.to_ascii_lowercase().contains(&query))
                .cloned()
                .collect::<Vec<_>>()
        } else {
            self.commands()
                .into_iter()
                .filter(|n| {
                    let var = self.vars.contains_key(storage(n));
                    (!vars || var) && (head != "cmdlist" || !var) && n.contains(&query)
                })
                .collect()
        };
        names.retain(|n| n.is_ascii());
        let component = format!("_{query}");
        names.sort_by_cached_key(|name| {
            let s = name.to_ascii_lowercase();
            if s == query {
                0
            } else if s.starts_with(&query) {
                1
            } else if s.contains(&component) {
                2
            } else {
                3
            }
        });
        self.suggestions = Suggestions {
            names,
            query,
            replace: start..end,
            maps,
            ..Default::default()
        };
    }
    pub fn menu(&self) -> Option<Menu> {
        let n = self.suggestions.names.len();
        if n == 0 {
            return None;
        }
        let [x, y, w, h] = self.rect();
        let size = self.num("con_textsize");
        let row = (size * 1.5).ceil() + 5.;
        let available = (self.screen()[1] - y - h - 14.).max(y + h - (size * 1.37).ceil() - 31.);
        let count = n.min(8).min(((available / row).floor() as usize).max(1));
        let first = self
            .suggestions
            .selected
            .unwrap_or(0)
            .saturating_sub(count - 1)
            .min(n - count);
        let below = y + h + 8.;
        let height = count as f32 * row;
        let top = if below + height + 6. <= self.screen()[1] {
            below
        } else {
            y + h - (size * 1.37).ceil() - 25. - height
        };
        Some(Menu {
            x: x + 12.,
            y: top,
            w: w - 24.,
            row,
            first,
            count,
        })
    }
    pub fn suggestion_info<'a>(&'a self, name: &str) -> (&'a str, &'static str) {
        if self.suggestions.maps {
            return ("map", "Open installed map");
        }
        let value = self.vars.get(storage(name)).map_or_else(
            || {
                if self.aliases.contains_key(name) {
                    "alias"
                } else {
                    "cmd"
                }
            },
            |v| v.text.as_str(),
        );
        (value, self.describe(name))
    }
    pub(super) fn advance(&mut self, back: bool) {
        let s = &mut self.suggestions;
        let n = s.names.len();
        if n == 0 {
            return;
        }
        s.selected = Some(match (s.selected, back) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        });
        s.cycling = false;
    }
    pub(super) fn accept(&mut self, index: usize, cycle: bool) {
        let s = &mut self.suggestions;
        let Some(name) = s.names.get(index) else {
            return;
        };
        let mut replacement = name.clone();
        if s.replace.end == self.input.len() {
            replacement.push(' ');
        }
        if self.input.len() - s.replace.len() + replacement.len() > 512 {
            return;
        }
        self.input.replace_range(s.replace.clone(), &replacement);
        self.cursor = s.replace.start + replacement.len();
        self.selection = None;
        if cycle {
            s.selected = Some(index);
            s.replace.end = self.cursor;
            s.cycling = true;
        } else {
            *s = Suggestions::default();
        }
    }
    pub(super) fn suggestion_key(&mut self, name: &str, mods: i32) -> bool {
        match name {
            "tab" => {
                if self.suggestions.names.is_empty() {
                    self.suggest(true);
                }
                if self.suggestions.cycling || self.suggestions.selected.is_none() || mods & 2 != 0
                {
                    self.advance(mods & 2 != 0);
                }
                if let Some(i) = self.suggestions.selected {
                    self.accept(i, true);
                }
            }
            "up" | "down" if !self.suggestions.names.is_empty() => self.advance(name == "up"),
            "return" | "enter"
                if !self.suggestions.cycling && self.suggestions.selected.is_some() =>
            {
                self.accept(self.suggestions.selected.unwrap(), false)
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_splits_are_opt_in_and_results_are_not_limited_to_the_viewport() {
        let mut c = Console::new("surf_tensor2", true);
        assert!(!c.on("hud_boarding"));
        c.run("hud_boarding 1; seta my_hud_limit 75");
        assert!(c.on("hud_boarding"));
        c.insert("hud");
        assert!(c.suggestions.names.len() > c.menu().unwrap().count);
        let n = c.suggestions.names.len();
        for _ in 0..n {
            c.typing("down", 0);
        }
        let m = c.menu().unwrap();
        assert_eq!(m.first + m.count, n);
        assert!(c.suggestions.names.iter().any(|x| x == "my_hud_limit"));
        c.typing("down", 0);
        assert_eq!(c.suggestions.selected, Some(0));
        c.typing("a", 1);
        c.insert("seta _limit");
        assert!(c.suggestions.names.contains(&"my_hud_limit".to_string()));
    }
    #[test]
    fn live_substring_search_and_cycling() {
        let mut c = Console::new("surf_tensor2", true);
        c.run("set test_mid_substring 42; alias test_mid_cmd echo");
        c.insert("MID");
        assert_eq!(c.suggestions.names, ["test_mid_cmd", "test_mid_substring"]);
        c.typing("down", 0);
        c.typing("down", 0);
        c.typing("return", 0);
        assert_eq!(c.input, "test_mid_substring ");
        c.typing("a", 1);
        c.insert("owfp");
        assert!(c.suggestions.names.iter().any(|k| k == "cl_showfps"));
        c.typing("tab", 0);
        let first = c.input.clone();
        c.typing("tab", 0);
        assert_ne!(c.input, first);
        c.typing("tab", 2);
        assert_eq!(c.input, first);
        c.insert("2");
        assert!(c.menu().is_none());
        c.typing("return", 0);
        assert_eq!(c.num("cl_showfps"), 2.);
    }
    #[test]
    fn preserves_other_tokens_and_fits_small_console() {
        let mut c = Console::new("surf_demise", true);
        c.run("con_height 220; con_y 980; con_textsize 38");
        c.insert("echo \"a;b\"; toggle ed_s 1 0");
        assert!(c.menu().is_none());
        for _ in 0..4 {
            c.typing("left", 0);
        }
        let i = c
            .suggestions
            .names
            .iter()
            .position(|n| n == "hud_speed_show")
            .unwrap();
        c.accept(i, false);
        assert_eq!(c.input, "echo \"a;b\"; toggle hud_speed_show 1 0");
        c.typing("a", 1);
        c.insert("hud");
        c.typing("up", 0);
        let m = c.menu().unwrap();
        assert!(m.y > 0. && m.y + m.row * (m.count as f32) < 1200.);
        assert_eq!(m.hit([m.x, m.y + 1.]), Some(m.first));
        c.typing("a", 1);
        c.typing("backspace", 0);
        assert!(c.menu().is_none());
    }
}

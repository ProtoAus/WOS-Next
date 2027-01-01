// SPDX-License-Identifier: GPL-2.0-or-later
//! Tab uses the menu's exact catalogue identity, never its highlighted map,
//! alternate edition, source or page. Public results are display-only.
use super::{Board, Console, Duration, Game, Instant, Line, Replay, behind, clock};
use crate::console::browser::Browser;

pub(super) fn current_leg(g: &Game) -> (usize, usize) {
    let Some(course) = &g.course else {
        return (0, 0);
    };
    let a = course.attempt();
    let (track, stage) = a.leg();
    if track == 0 && a.single() && course.staged() {
        (0, stage)
    } else {
        (track, 0)
    }
}

impl Console {
    /// Warm the current course even when Tab has never been opened. Once
    /// pinned, inspecting another stage takes precedence over the run.
    pub fn board_frame(&mut self, g: &Game) {
        let front = self.front_browser().is_some();
        let b = &mut self.board;
        let browser = self
            .browser
            .as_deref_mut()
            .filter(|m| cfg!(feature = "menu-web") && m.web && !self.level.is_empty());
        if browser.is_some() && b.map_id.is_empty() {
            b.map_id = self.level.to_ascii_lowercase();
        }
        let available = browser
            .as_ref()
            .is_some_and(|m| m.ranked_map(&b.map_id).is_some());
        if available != b.has_ranked {
            b.has_ranked = available;
            b.seen = None;
            b.ranked_seen = None;
            if !available && g.course.is_none() {
                b.legs.clear();
                b.lines.clear();
                b.side.n = 0;
                b.list.n = 0;
            }
            if b.open {
                b.layout(self.windows.menu);
            }
        }
        if b.legs.is_empty()
            && let Some(map) = browser.as_ref().and_then(|m| m.ranked_map(&b.map_id))
        {
            b.set_legs(g.course.as_ref().map_or_else(
                || {
                    map.routes()
                        .into_iter()
                        .map(|(t, s)| (t as usize, s as usize))
                        .collect()
                },
                |course| course.legs(),
            ));
        }
        let opening = b.fresh;
        if b.open {
            b.sync(g);
        }
        let Some(browser) = browser else { return };
        let showing = b.open && b.ranked();
        let leg = if showing {
            b.legs[b.leg].leg
        } else {
            current_leg(g)
        };
        if !front && !g.quit {
            let manual = std::mem::take(&mut b.refresh);
            let inspect = opening || b.ranked_seen.is_none_or(|(i, ..)| i != b.leg);
            let refresh = showing
                && (manual
                    || (inspect
                        && browser
                            .ranked_page(&b.map_id, leg)
                            .is_some_and(|(at, _)| at.elapsed() > Duration::from_secs(90))));
            browser.service_board(Instant::now(), b, leg, refresh);
        }
        // A background page or portrait can change without changing the
        // inspected page. Do not reset the row selection or scroll for it.
        if b.public_revision != Some(browser.revision)
            || (showing && (opening || b.ranked_seen.is_none()))
        {
            // A hosted map may have no local zones or stage metadata. The
            // validated Main board also enumerates its public routes.
            if g.course.is_none()
                && b.has_ranked
                && b.legs.len() == 1
                && let Some((_, Ok(main))) = browser.ranked_page(&b.map_id, (0, 0))
                && main.routes.iter().any(|r| *r != (0, 0))
            {
                let mut legs = vec![(0, 0)];
                legs.extend(main.routes.iter().map(|&(t, s)| (t as usize, s as usize)));
                legs.sort_unstable();
                legs.dedup();
                b.set_legs(legs);
            }
            b.public_revision = Some(browser.revision);
            for route in &mut b.legs {
                if let Some((_, page)) = browser.ranked_page(&b.map_id, route.leg) {
                    route.ranked_best = Some(page.as_ref().ok().and_then(|p| p.leader));
                }
                if showing {
                    route.best = route.ranked_best.flatten().map(time);
                }
            }
            if showing {
                b.touch();
            }
        }
        if showing {
            b.sync_ranked(g, browser, leg);
        }
    }
}

fn time(ms: u64) -> String {
    clock(ms as f64 / 1000.)
}

impl Board {
    fn sync_ranked(&mut self, g: &Game, browser: &Browser, leg: (usize, usize)) {
        let page = browser.ranked_page(&self.map_id, leg);
        let key = (
            self.leg,
            g.times.revision,
            g.demolines.revision,
            page.map(|(at, _)| at),
        );
        if self.ranked_seen == Some(key) {
            return;
        }
        self.ranked_seen = Some(key);
        self.lines.clear();
        self.summary = "WOS ranked clean".into();
        self.empty = match page {
            None if leg.0 > 63 || leg.1 > 63 => "No public board for this route.",
            None => "Loading WOS times...",
            Some((_, Err(_))) => "WOS times unavailable. F5 to retry.",
            Some((_, Ok(page))) => {
                if let Some(wr) = page.leader {
                    self.summary.push_str(&format!("   /   WR {}", time(wr)));
                    self.lines.extend(page.rows.iter().map(|row| Line {
                        replay: Replay::Ranked(row.rank),
                        recording: row.recording,
                        player: row.name.clone(),
                        avatar: row.avatar.clone(),
                        time: time(row.ms),
                        behind: if row.ms == wr {
                            "WR".into()
                        } else {
                            behind(row.ms.saturating_sub(wr) as f64 / 1000.)
                        },
                        parts: String::new(),
                        date: Default::default(),
                        playable: false,
                        demoline: row.recording.and_then(|r| r.colour(&g.demolines, leg)),
                    }));
                }
                if page.total > self.lines.len() {
                    self.summary.push_str(&format!(
                        "   /   Top {} of {}",
                        self.lines.len(),
                        page.total
                    ));
                }
                "No WOS ranked times here yet."
            }
        };
        if let Some(pb) = g.times.clean_pb(leg) {
            self.summary
                .push_str(&format!("   /   Local PB {}", clock(pb)));
        }
        self.summary.push_str("   /   F5 refresh");
        self.finish_list();
    }
}

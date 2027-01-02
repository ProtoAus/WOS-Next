// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Colour, DIM, GOLD, ICE, INK, Ui, WELL};
use crate::{
    combat::{Knock, Picture, threat},
    video::View,
};
use surf_rooms::{
    Client,
    arena::{Flight, Kind, Mode, Phase, Snapshot, Weapon, sim::bomb_window},
};
const RED: Colour = [1., 0.43, 0.29, 1.];
const BLUE: Colour = [0.34, 0.77, 1., 1.];
const GREEN: Colour = [0.39, 0.98, 0.68, 1.];
fn tint(team: u8) -> Colour {
    match team {
        1 => RED,
        2 => BLUE,
        _ => INK,
    }
}
fn side(team: u8) -> &'static str {
    match team {
        1 => "RED",
        2 => "BLUE",
        _ => "DRAW",
    }
}
impl Ui {
    fn notice(&mut self, y: f32, col: Colour, line: &str) {
        let x = self.screen[0] * 0.5;
        let size = if self.screen[0] < 640. { 13. } else { 16. };
        let w = self.width(size, line) + 28.;
        self.rect(x - w * 0.5, y - 20., w, 29., 7., WELL);
        self.text(x, y, size, col, line, true, true);
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn combat<'a>(
        &mut self,
        s: &Snapshot,
        id: u32,
        client: Option<&Client>,
        view: &View,
        scores: bool,
        picture: Picture,
        feed: impl DoubleEndedIterator<Item = &'a Knock>,
    ) {
        let Some(r) = s.rider(id) else { return };
        let [w, h] = self.screen;
        let x = w / 2.;
        let y = h / 2.;
        let left = s.until_ms.saturating_sub(s.now_ms).div_ceil(1000);
        let names = |who| {
            client
                .and_then(|c| {
                    // The roster is everyone else.
                    let other = c.members().iter().find(|p| p.id() == who);
                    other.map(|m| m.name()).or(c.name().filter(|_| who == id))
                })
                .unwrap_or("Rider")
        };
        let short = |id| names(id).chars().take(18).collect::<String>();
        let alive = |team| {
            s.riders
                .iter()
                .filter(|p| p.alive && p.team == team)
                .count()
        };
        self.rect(x - 154., 15., 308., 53., 10., WELL);
        for (i, n) in [1, 2].into_iter().enumerate() {
            let cx = x + if i == 0 { -104. } else { 104. };
            if s.ffa {
                let line = if i == 0 {
                    "FFA".into()
                } else {
                    format!("{} IN", alive(1) + alive(2))
                };
                self.title([cx, 45.], 17., GOLD, &line, true);
                continue;
            }
            self.rect(cx - 34., 15., 68., 3., 1., tint(n));
            self.title(
                [cx, 40.],
                19.,
                tint(n),
                &format!("{}  {}", side(n), s.score[i]),
                true,
            );
            self.text(
                cx,
                57.,
                13.,
                INK,
                &format!("{} alive", alive(n)),
                false,
                true,
            );
        }
        let clock = match s.phase {
            Phase::Warmup => "WARM-UP".into(),
            Phase::Freeze => format!("READY  {left}"),
            Phase::Live => format!("{}:{:02}", left / 60, left % 60),
            Phase::Result => format!("NEXT  {left}"),
        };
        self.title([x, 40.], 18., INK, &clock, true);
        self.text(x, 57., 12., DIM, s.mode.title(), false, true);
        // Newest at the bottom. Yours stand out.
        for (i, k) in feed.enumerate() {
            let col = |who| {
                s.rider(who)
                    .map_or(INK, |p| if s.ffa { INK } else { tint(p.team) })
            };
            let top = 15. + 25. * i as f32;
            let (by, out) = (short(k.killer), short(k.victim));
            let size = 14.;
            let mid = if k.killer == 0 { "fell" } else { "KO" };
            let [a, m, b] = [by.as_str(), mid, out.as_str()].map(|x| self.width(size, x));
            let wide = if k.killer == 0 {
                m + b + 28.
            } else {
                a + m + b + 38.
            };
            let mut at = w - 15. - wide;
            self.rect(at, top, wide, 22., 6., WELL);
            if k.killer == id || k.victim == id {
                self.rect(at, top, 3., 22., 1., GOLD);
            }
            at += 10.;
            if k.killer == 0 {
                self.label(at, top + 16., size, col(k.victim), &out);
                self.label(at + b + 8., top + 16., size, DIM, mid);
            } else {
                self.label(at, top + 16., size, col(k.killer), &by);
                self.label(at + a + 9., top + 16., size, DIM, mid);
                self.label(at + a + m + 18., top + 16., size, col(k.victim), &out);
            }
        }
        if scores {
            let width = 400f32.min(w - 20.);
            let right = x + width / 2.;
            let high = 78. + s.riders.len() as f32 * 23.;
            let top = 82f32.max(y - high * 0.5);
            self.rect(x - width / 2., top, width, high, 10., WELL);
            self.label(
                x - width / 2. + 15.,
                top + 24.,
                14.,
                DIM,
                "COURTYARD     /     RIDERS",
            );
            for (at, head) in [(148., "KO"), (103., "OUT"), (55., "PING")] {
                self.label(right - at, top + 24., 14., DIM, head);
            }
            for (i, p) in s.riders.iter().enumerate() {
                let ty = top + 48. + 23. * i as f32;
                let name = short(p.id);
                self.label(
                    x - width / 2. + 15.,
                    ty,
                    15.,
                    if s.ffa { INK } else { tint(p.team) },
                    &format!("{} {}", if p.id == id { ">" } else { " " }, name),
                );
                if !p.alive {
                    self.label(right - 185., ty, 13., DIM, "out");
                }
                self.label(right - 148., ty, 15., INK, &p.kos.to_string());
                self.label(right - 103., ty, 15., INK, &p.deaths.to_string());
                self.label(right - 55., ty, 15., DIM, &p.ping.to_string());
            }
            let votes = s.riders.iter().filter(|p| p.vote_ffa).count();
            self.text(
                x,
                top + high - 13.,
                13.,
                GOLD,
                &format!(
                    "F: vote for {}   /   FFA {votes} of {}",
                    if r.vote_ffa { "teams" } else { "FFA" },
                    s.riders.len()
                ),
                false,
                true,
            );
            return;
        }
        if s.phase == Phase::Result {
            let y = if picture == Picture::Own {
                y - 61.
            } else {
                99.
            };
            if s.ffa && s.champion != 0 {
                self.notice(y, GOLD, &format!("{} WINS", names(s.champion)))
            } else if s.winner == 0 {
                self.notice(y, INK, "DRAW")
            } else {
                self.notice(y, tint(s.winner), &format!("{} WINS", side(s.winner)))
            }
        }
        match picture {
            Picture::Replay { killer, victim } => {
                let line = if killer == 0 {
                    format!("KO REPLAY    /    {}    /    Click to skip", short(victim))
                } else {
                    let (a, b) = (short(killer), short(victim));
                    format!("KO REPLAY    /    {a} on {b}    /    Click to skip")
                };
                self.notice(h - 48., GOLD, &line);
                return;
            }
            Picture::Down(killer) => {
                let line = if killer == 0 {
                    "KNOCKED OUT".into()
                } else {
                    format!("KNOCKED OUT BY {}", short(killer))
                };
                self.notice(h - 48., GOLD, &line);
                return;
            }
            _ => {}
        }
        if !r.alive {
            self.notice(
                h - 48.,
                ICE,
                &if s.phase == Phase::Warmup {
                    "Knocked out  /  Respawning".into()
                } else if let Picture::Watching(who) = picture {
                    format!(
                        "Watching {}    /    Click: next    /    You play next round",
                        short(who)
                    )
                } else {
                    "You play next round".into()
                },
            );
            return;
        }
        let ready = r.ready_ms.saturating_sub(s.now_ms);
        let weapon = match r.weapon {
            Weapon::Bat => "Bat",
            Weapon::Stick => "Stick",
            Weapon::Lance => "Lance",
        };
        let mut text = format!(
            "{}   /   {weapon}",
            if s.ffa { "FFA" } else { side(r.team) }
        );
        if s.mode == Mode::Battle && r.weapon != Weapon::Lance {
            text.push_str(&format!("     {} balls   {} fire", r.balls, r.fires));
        }
        if ready > 0 {
            text.push_str(&format!("    {:.1}s", ready as f32 / 1000.));
        }
        self.notice(h - 39., if s.ffa { GOLD } else { tint(r.team) }, &text);
        self.rect(x - 3., y - 3., 6., 6., 3., WELL);
        self.rect(
            x - 2.,
            y - 2.,
            4.,
            4.,
            2.,
            if ready == 0 { INK } else { GOLD },
        );
        if r.dizzy_until > s.now_ms {
            self.notice(
                h - 78.,
                GOLD,
                &format!("DIZZY   {:.1}s", (r.dizzy_until - s.now_ms) as f32 / 1000.),
            );
            return;
        }
        if s.mode == Mode::Bomb {
            if let Some(o) = s
                .objects
                .iter()
                .find(|o| o.kind == Kind::Bomb && o.state == Flight::Held)
            {
                let secs = o.deadline_ms.saturating_sub(s.now_ms) as f32 / 1000.;
                if o.target == id {
                    self.notice(
                        y + 65.,
                        GOLD,
                        &format!("YOUR SERVE   /   Swing   {secs:.1}s"),
                    )
                } else {
                    self.notice(
                        99.,
                        ICE,
                        &format!("{} serves   {secs:.1}s", names(o.target)),
                    )
                }
            } else if let Some((eta, o)) = threat(s, id) {
                let d = [o.pos[0] - r.pos[0], o.pos[1] - r.pos[1]];
                let a = d[1].atan2(d[0]) - view.yaw.to_radians();
                let (si, co) = a.sin_cos();
                let bearing = if co < -0.7 {
                    "BEHIND"
                } else if si > 0.5 {
                    "LEFT"
                } else if si < -0.5 {
                    "RIGHT"
                } else {
                    "AHEAD"
                };
                let (early, late) = bomb_window(o.hits, o.hot, 0.);
                let col = if eta <= early && eta >= late && ready == 0 {
                    GREEN
                } else {
                    RED
                };
                self.notice(
                    y + 66.,
                    col,
                    &format!(
                        "{}   /   {bearing}   /   {} hits",
                        if o.hot { "SUPER" } else { "INCOMING" },
                        o.hits
                    ),
                );
                if eta <= 1.1 {
                    let at = |seconds: f32| x + 110. - 200. * seconds.clamp(0., 1.1);
                    self.rect(x - 111., y + 80., 222., 10., 4., WELL);
                    self.rect(
                        at(early),
                        y + 81.,
                        (at(late) - at(early)).max(2.),
                        8.,
                        3.,
                        GREEN,
                    );
                    self.rect(at(eta) - 2., y + 77., 4., 16., 2., INK);
                }
            }
        } else if r.toss_ms != 0 && s.now_ms.saturating_sub(r.toss_ms) < 700 {
            let age = s.now_ms.saturating_sub(r.toss_ms) as f32;
            self.rect(x - 71., y + 55., 142., 8., 3., WELL);
            self.rect(x - 18., y + 56., 46., 6., 3., GREEN);
            self.rect(x - 72. + age * 0.2, y + 52., 4., 14., 2., INK);
        } else if s.phase == Phase::Warmup {
            self.notice(
                99.,
                ICE,
                "M1 Swing    /    M2 Toss    /    M1 to hit the toss",
            );
        }
    }
}

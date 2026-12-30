// SPDX-License-Identifier: GPL-2.0-or-later
//! All that the game remembers at one moment of a recording: showing a run can
//! begin there, without the hours before it. One line of text in the file.
use super::file::{Pace, Trace};
use crate::{
    course::{Attempt, Kind},
    play::{Player, history::Local, saves::file::Carried},
};
use std::{fmt::Display, str::FromStr};

#[derive(Clone, Default)]
pub struct Snap {
    /// Bytes and ticks of the recording before it.
    pub at: usize,
    pub ticks: u32,
    pub player: Player,
    pub carried: Carried,
    pub(in crate::play) local: Local,
    // What a reader knows from the part before.
    pub look: [f32; 3],
    pub trace: Trace,
    pub pace: Pace,
}

/// Positions and speeds, as everywhere in a recording. Energies are squares.
const FAR: f32 = 1e6;
pub const HIGH: f32 = 1e12;

/// Writes a list of values, or reads the same list back.
pub trait Words {
    fn word<T: Display + FromStr>(&mut self, x: &mut T) -> Option<()>;
    /// Whether there is one.
    fn some<T: Default>(&mut self, x: &mut Option<T>) -> Option<bool>;
    /// No more than this, either way.
    fn float(&mut self, x: &mut f32, most: f32) -> Option<()> {
        self.word(x)?;
        (x.abs() <= most).then_some(())
    }
    fn floats(&mut self, x: &mut [f32], most: f32) -> Option<()> {
        x.iter_mut().try_for_each(|x| self.float(x, most))
    }
    fn maybe(&mut self, x: &mut Option<f32>, most: f32) -> Option<()> {
        self.some(x)?;
        x.as_mut().map_or(Some(()), |x| self.float(x, most))
    }
}
struct Writer(String);
impl Words for Writer {
    fn word<T: Display + FromStr>(&mut self, x: &mut T) -> Option<()> {
        self.0.push_str(&format!("{x} "));
        Some(())
    }
    fn some<T: Default>(&mut self, x: &mut Option<T>) -> Option<bool> {
        self.0.push_str(if x.is_some() { "+ " } else { "- " });
        Some(x.is_some())
    }
}
struct Reader<'a>(&'a str);
impl Reader<'_> {
    fn next(&mut self) -> Option<&str> {
        let (word, rest) = self.0.split_once(' ')?;
        self.0 = rest;
        Some(word)
    }
}
impl Words for Reader<'_> {
    fn word<T: Display + FromStr>(&mut self, x: &mut T) -> Option<()> {
        *x = self.next()?.parse().ok()?;
        Some(())
    }
    fn some<T: Default>(&mut self, x: &mut Option<T>) -> Option<bool> {
        *x = match self.next()? {
            "+" => Some(T::default()),
            "-" => None,
            _ => return None,
        };
        Some(x.is_some())
    }
}

impl Snap {
    /// Everything but the timer.
    fn words(&mut self, w: &mut impl Words) -> Option<()> {
        let p = &mut self.player;
        w.word(&mut self.at)?;
        w.word(&mut self.ticks)?;
        w.floats(&mut p.pos, FAR)?;
        w.floats(&mut p.vel, FAR)?;
        w.float(&mut p.pitch, 90.)?;
        w.float(&mut p.yaw, 360.)?;
        w.float(&mut p.eye, 128.)?;
        w.word(&mut p.grounded)?;
        w.word(&mut p.ducked)?;
        w.floats(&mut self.carried, FAR)?;
        w.floats(&mut self.look, FAR)?;
        self.trace.0[0].iter_mut().try_for_each(|x| w.word(x))?;
        w.word(&mut self.pace.late)?;
        self.local.words(w)
    }

    pub fn text(&self) -> String {
        let mut w = Writer(String::new());
        self.clone().words(&mut w);
        let a = self.local.attempt.unwrap_or_default();
        let [run, stage] = a.kinds().map(|k| k as u8);
        format!("{}{run} {stage} {}", w.0, a.text())
    }

    pub fn parse(s: &str) -> Option<Self> {
        let mut out = Self::default();
        let mut r = Reader(s);
        out.words(&mut r)?;
        let kinds = [Kind::parse(r.next()?)?, Kind::parse(r.next()?)?];
        out.local.attempt = Some(Attempt::parse(r.0)?.of(kinds));
        out.local.ticks = out.ticks.into();
        out.trace.0[1] = Trace::at(out.player.pos).0[1];
        out.pace.tick = out.ticks;
        Some(out)
    }

    /// The same moment of the same run. Not what only the HUD remembers: that
    /// may have begun before the recording.
    pub fn same(&self, other: &Self) -> bool {
        let numbers = |s: &Self| {
            let (p, c) = (&s.player, &s.local.cmd);
            let mut out = vec![p.pitch, p.yaw, p.eye, p.grounded as f32, p.ducked as f32];
            out.extend([c.forward, c.side, c.up]);
            out.extend([c.jump, c.duck, c.walk].map(|x| x as f32));
            out.extend(super::file::rules(c));
            out.extend(p.pos.iter().chain(&p.vel).chain(&s.look).chain(&s.carried));
            out.into_iter().map(f32::to_bits).collect::<Vec<_>>()
        };
        let timer = |s: &Self| s.local.attempt.map(|a| (a.kinds(), a.text()));
        let place = |s: &Self| (s.at, s.ticks, s.trace);
        place(self) == place(other)
            && numbers(self) == numbers(other)
            && timer(self) == timer(other)
    }
}

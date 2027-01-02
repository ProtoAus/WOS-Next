// SPDX-License-Identifier: GPL-2.0-or-later
//! Maps give their player a name and ask for it later: whoever comes back to
//! the first ramp after the third one is sent to the start. Outputs of triggers
//! set the name, filters ask. Everything is looked up while the map loads.
use super::*;
use crate::pack::check;
use std::{collections::BTreeMap, sync::Arc};

const WAITING: usize = 256;
/// A filter of filters of filters. Maps can also point two at each other.
const DEPTH: usize = 5;

/// Who gets through.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Filter {
    Always(bool),
    /// Collected this many things.
    Collected(u32),
    /// By the number of the player's name.
    Named(Arc<[bool]>),
    Any(Vec<Filter>),
    All(Vec<Filter>),
    Not(Box<Filter>),
}
impl Filter {
    pub fn met(&self, name: usize, collected: u32) -> bool {
        match self {
            Self::Always(yes) => *yes,
            Self::Collected(count) => collected >= *count,
            Self::Named(yes) => yes[name],
            Self::Any(of) => of.iter().any(|f| f.met(name, collected)),
            Self::All(of) => of.iter().all(|f| f.met(name, collected)),
            Self::Not(f) => !f.met(name, collected),
        }
    }
    /// Whether the player's name matters.
    pub fn named(&self) -> bool {
        match self {
            Self::Always(_) | Self::Collected(_) => false,
            Self::Named(_) => true,
            Self::Any(of) | Self::All(of) => of.iter().any(Self::named),
            Self::Not(f) => f.named(),
        }
    }
    /// A trigger with this filter stayed out before names were simulated.
    pub fn newer(&self) -> bool {
        match self {
            Self::Collected(_) => false,
            Self::Not(f) => f.newer(),
            _ => true,
        }
    }
    fn not(self, turned: bool) -> Self {
        if turned {
            Self::Not(Box::new(self))
        } else {
            self
        }
    }
}

/// When a trigger does something about the name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum When {
    In,
    Out,
    /// Again and again while someone is inside, with this pause.
    Inside(f64),
    Land,
}
#[derive(Debug)]
enum Act {
    Name(usize),
    /// Ask a filter, which has outputs for either answer.
    Ask(usize),
}
#[derive(Debug)]
struct Row {
    delay: f64,
    /// How often at most.
    times: u32,
    act: Act,
}
struct Question {
    filter: Filter,
    yes: Vec<usize>,
    no: Vec<usize>,
}
#[derive(Default)]
struct Plan {
    rows: Vec<Row>,
    questions: Vec<Question>,
}
#[derive(Clone, Default)]
pub(crate) struct State {
    time: f64,
    pub name: usize,
    /// Triggers the player's box is in, and those of them that let them in.
    over: Vec<usize>,
    inside: Vec<usize>,
    /// No output before this time.
    resting: Vec<(usize, f64)>,
    waiting: Vec<(f64, usize)>,
    used: BTreeMap<usize, u32>,
}
#[derive(Default)]
pub(crate) struct Names {
    plan: Arc<Plan>,
    /// Whoever comes into the map gets this name before they are at the start.
    pub first: usize,
    pub state: State,
}

/// Everything in a map that has to do with names, before its triggers are read.
pub(super) struct Reader<'a> {
    ents: &'a [Entity<'a>],
    names: BTreeMap<String, usize>,
    plan: Plan,
    /// For each entity, what its outputs do.
    rows: BTreeMap<usize, Vec<(When, usize)>>,
    /// A name can change in a way that isn't simulated here. Then nobody is
    /// asked for it: the triggers stay out as if there were no such filter.
    unknown: bool,
}
fn lower(e: &Entity, key: &str) -> String {
    e.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map_or(String::new(), |(_, v)| v.trim().to_ascii_lowercase())
}
/// A `*` ends the part that has to match.
fn matches(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        Some((start, _)) => name.starts_with(start),
        None => pattern == name,
    }
}
struct Output<'a> {
    to: &'a str,
    what: String,
    with: &'a str,
    delay: f64,
    times: u32,
}
fn output(value: &str) -> Option<Output<'_>> {
    let mut part = value.split(['\u{1b}', ',']).map(str::trim);
    let (to, what, with) = (part.next()?, part.next()?, part.next()?);
    let delay = part.next()?.parse::<f64>().unwrap_or(0.);
    let times = part.next().and_then(|n| n.parse::<i32>().ok());
    Some(Output {
        to,
        what: what.to_ascii_lowercase(),
        with,
        delay: delay.clamp(0., 3600.),
        // Neither -1 nor 0 is a limit.
        times: times.filter(|&n| n > 0).map_or(u32::MAX, |n| n as u32),
    })
}
fn is_player(to: &str) -> bool {
    ["!activator", "!player", "player"]
        .iter()
        .any(|p| p.eq_ignore_ascii_case(to))
}
impl Output<'_> {
    /// The name this gives the player.
    fn name(&self) -> Option<String> {
        let (key, name) = self.with.split_once(' ').unwrap_or((self.with, ""));
        (self.what == "addoutput" && key.eq_ignore_ascii_case("targetname"))
            .then(|| name.trim().to_ascii_lowercase())
    }
}
impl<'a> Reader<'a> {
    pub fn new(ents: &'a [Entity<'a>]) -> Result<Self> {
        let mut r = Self {
            ents,
            names: BTreeMap::from([(String::new(), 0)]),
            plan: Plan::default(),
            rows: BTreeMap::new(),
            unknown: false,
        };
        for (_, value) in ents.iter().flat_map(|e| e.iter()) {
            if let Some(o) = output(value)
                && let Some(name) = o.name()
                && is_player(o.to)
            {
                let next = r.names.len();
                r.names.entry(name).or_insert(next);
            }
        }
        if r.names.len() == 1 {
            return Ok(r);
        }
        check(r.names.len() <= 4096, "too many player names")?;
        // Triggers that other outputs switch on and off are not simulated.
        let switched: Vec<String> = ents
            .iter()
            .flat_map(|e| e.iter())
            .filter_map(|(_, value)| output(value))
            .filter(|o| ["enable", "disable", "toggle", "kill"].contains(&o.what.as_str()))
            .map(|o| o.to.to_ascii_lowercase())
            .collect();
        let mut asked = BTreeMap::new();
        for (at, e) in ents.iter().enumerate() {
            let class = field(e, "classname");
            for (key, value) in e.iter() {
                let Some(o) = output(value) else { continue };
                let question = o.what == "testactivator";
                let name = o.name().filter(|_| is_player(o.to));
                if !question && name.is_none() {
                    continue;
                }
                if class.starts_with("filter_") {
                    continue; // With the question that leads here.
                }
                let once = class == "trigger_once";
                let when = match key.to_ascii_lowercase().as_str() {
                    _ if !class.starts_with("trigger_") => None,
                    "onstarttouch" | "onstarttouchall" => Some(When::In),
                    "onendtouch" | "onendtouchall" => Some(When::Out),
                    "onland" => Some(When::Land),
                    "ontrigger" if class == "trigger_multiple" || once => {
                        let wait = number(e, "wait").filter(|&w| w != 0.).unwrap_or(0.2);
                        Some(When::Inside(if once || wait < 0. {
                            f64::INFINITY
                        } else {
                            f64::from(wait)
                        }))
                    }
                    _ => None,
                };
                let act = match name {
                    Some(name) => Some(Act::Name(r.names[&name])),
                    None => r.question(o.to, &mut asked, 0)?.map(Act::Ask),
                };
                let (Some(when), Some(act)) = (when, act) else {
                    // Motes are no trigger: their outputs never fire.
                    r.unknown |= class != "func_dustmotes" && (!question || r.renames(o.to, 0));
                    continue;
                };
                let own = lower(e, "targetname");
                if lower(e, "startdisabled") == "1"
                    || !own.is_empty() && switched.iter().any(|s| matches(s, &own))
                {
                    r.unknown = true;
                }
                let row = r.row(&o, act, if once { 1 } else { o.times })?;
                r.rows.entry(at).or_default().push((when, row));
            }
        }
        // Nor can a name be known that depends on a filter which isn't.
        let filter = |r: &Self, at: usize| r.filter(field(&ents[at], "filtername"), 0);
        r.unknown |= r.rows.keys().any(|&at| filter(&r, at).is_none());
        let asked = (0..ents.len())
            .filter(|&at| field(&ents[at], "classname").starts_with("trigger_"))
            .any(|at| filter(&r, at).is_some_and(|f| f.named()));
        if !asked {
            r.rows.clear();
            r.plan = Plan::default();
        }
        Ok(r)
    }
    fn row(&mut self, o: &Output, act: Act, times: u32) -> Result<usize> {
        check(self.plan.rows.len() < 65536, "too many name outputs")?;
        self.plan.rows.push(Row {
            delay: o.delay,
            times: times.min(o.times),
            act,
        });
        Ok(self.plan.rows.len() - 1)
    }
    /// The first thing of this name, if it is a filter.
    fn find(&self, name: &str) -> Option<&'a Entity<'a>> {
        self.ents
            .iter()
            .find(|e| field(e, "targetname").eq_ignore_ascii_case(name))
            .filter(|e| field(e, "classname").starts_with("filter_"))
    }
    /// Whether one of a filter's outputs gives the player a name.
    fn renames(&self, filter: &str, depth: usize) -> bool {
        depth < DEPTH
            && self.find(filter).is_some_and(|e| {
                e.iter().filter_map(|(_, value)| output(value)).any(|o| {
                    o.name().is_some() || o.what == "testactivator" && self.renames(o.to, depth + 1)
                })
            })
    }
    fn question(
        &mut self,
        name: &str,
        asked: &mut BTreeMap<String, Option<usize>>,
        depth: usize,
    ) -> Result<Option<usize>> {
        let key = name.to_ascii_lowercase();
        if let Some(&known) = asked.get(&key) {
            return Ok(known);
        }
        let Some(e) = self.find(name).filter(|_| self.renames(name, depth)) else {
            return Ok(None);
        };
        let Some(filter) = self.filter(name, 0) else {
            self.unknown = true;
            return Ok(None);
        };
        let at = self.plan.questions.len();
        check(at < 4096, "too many filters")?;
        self.plan.questions.push(Question {
            filter,
            yes: vec![],
            no: vec![],
        });
        asked.insert(key, Some(at));
        for (key, value) in e.iter() {
            let yes = key.eq_ignore_ascii_case("OnPass");
            if !yes && !key.eq_ignore_ascii_case("OnFail") {
                continue;
            }
            let Some(o) = output(value) else { continue };
            let act = match o.name().filter(|_| is_player(o.to)) {
                Some(name) => Some(Act::Name(self.names[&name])),
                None if o.what == "testactivator" => {
                    self.question(o.to, asked, depth + 1)?.map(Act::Ask)
                }
                None => None,
            };
            if let Some(act) = act {
                let row = self.row(&o, act, o.times)?;
                let q = &mut self.plan.questions[at];
                if yes { &mut q.yes } else { &mut q.no }.push(row);
            }
        }
        Ok(Some(at))
    }
    /// `None` for a filter that isn't simulated. One that doesn't exist lets
    /// everybody through.
    pub fn filter(&self, name: &str, depth: usize) -> Option<Filter> {
        let Some(e) = self.find(name) else {
            return Some(Filter::Always(true));
        };
        let filter = match field(e, "classname") {
            "filter_momentum_collectibles" => {
                Filter::Collected(number(e, "player_collectibles")?.max(0.) as u32)
            }
            "filter_activator_name" => {
                let wanted = lower(e, "filtername");
                if wanted == "!player" {
                    Filter::Always(true)
                } else if self.unknown {
                    return None;
                } else {
                    let mut yes = vec![false; self.names.len()];
                    for (name, &i) in &self.names {
                        yes[i] = matches(&wanted, name);
                    }
                    Filter::Named(yes.into())
                }
            }
            "filter_activator_class" => Filter::Always(matches(&lower(e, "filterclass"), "player")),
            "filter_multi" if depth < DEPTH => {
                let of = (1..=8)
                    .map(|i| lower(e, &format!("filter0{i}")))
                    .filter(|name| !name.is_empty())
                    .map(|name| self.filter(&name, depth + 1))
                    .collect::<Option<Vec<_>>>()?;
                if of.is_empty() {
                    return Some(Filter::Always(true));
                }
                if lower(e, "filtertype") == "1" {
                    Filter::Any(of)
                } else {
                    Filter::All(of)
                }
            }
            _ => return None,
        };
        Some(filter.not(lower(e, "negated") == "1"))
    }
    /// What an entity's outputs do about the name.
    pub fn take(&mut self, at: usize) -> Vec<(When, usize)> {
        self.rows.remove(&at).unwrap_or_default()
    }
    pub fn finish(self) -> Names {
        Names {
            plan: Arc::new(self.plan),
            first: 0,
            state: State::default(),
        }
    }
}
impl Names {
    /// Who is where at the end of a move. `over` holds every trigger that the
    /// player's box is in, also those which their filter keeps them out of.
    pub fn touch(
        &mut self,
        over: &[usize],
        events: &[triggers::Trigger],
        collected: u32,
        dt: f32,
        landed: bool,
    ) {
        // Outputs without a delay come at the end of this tick.
        let now = self.state.time + f64::from(dt);
        let over: Vec<usize> = over
            .iter()
            .copied()
            .filter(|&i| !events[i].calls.is_empty())
            .collect();
        for &i in &over {
            let t = &events[i];
            let name = self.state.name;
            if t.need.as_ref().is_some_and(|f| !f.met(name, collected)) {
                continue;
            }
            if !self.state.over.contains(&i) {
                self.state.inside.push(i);
                self.call(&t.calls, |w| w == When::In, now);
            }
            if landed {
                self.call(&t.calls, |w| w == When::Land, now);
            }
            let pause = t.calls.iter().find_map(|(w, _)| match w {
                When::Inside(pause) => Some(*pause),
                _ => None,
            });
            self.state.resting.retain(|&(_, until)| until > now);
            if let Some(pause) = pause
                && self.state.resting.iter().all(|&(r, _)| r != i)
            {
                self.state.resting.push((i, now + pause));
                self.call(&t.calls, |w| matches!(w, When::Inside(_)), now);
            }
        }
        // Whoever steps from one into the next is out last.
        for i in std::mem::take(&mut self.state.inside) {
            if over.contains(&i) {
                self.state.inside.push(i);
            } else {
                self.call(&events[i].calls, |w| w == When::Out, now);
            }
        }
        self.state.over = over;
    }
    fn call(&mut self, calls: &[(When, usize)], when: impl Fn(When) -> bool, now: f64) {
        for &(w, row) in calls {
            if when(w) {
                self.wait(row, now);
            }
        }
    }
    fn wait(&mut self, row: usize, now: f64) {
        let Row { delay, times, .. } = self.plan.rows[row];
        if times != u32::MAX {
            let used = self.state.used.entry(row).or_default();
            if *used >= times {
                return;
            }
            *used += 1;
        }
        if self.state.waiting.len() < WAITING {
            self.state.waiting.push((now + delay, row));
        }
    }
    /// The end of a tick.
    pub fn tick(&mut self, dt: f32, collected: u32) {
        if self.is_empty() {
            return;
        }
        self.state.time += f64::from(dt);
        let now = self.state.time;
        // Filters can ask each other in a circle.
        for _ in 0..WAITING {
            // In the order in which they fall due, then as they came.
            let Some(i) = (0..self.state.waiting.len())
                .filter(|&i| self.state.waiting[i].0 <= now)
                .min_by(|&a, &b| self.state.waiting[a].0.total_cmp(&self.state.waiting[b].0))
            else {
                break;
            };
            let (_, row) = self.state.waiting.remove(i);
            let plan = Arc::clone(&self.plan);
            match plan.rows[row].act {
                Act::Name(name) => self.state.name = name,
                Act::Ask(question) => {
                    let q = &plan.questions[question];
                    let yes = q.filter.met(self.state.name, collected);
                    for &row in if yes { &q.yes } else { &q.no } {
                        self.wait(row, now);
                    }
                }
            }
        }
    }
    pub fn is_empty(&self) -> bool {
        self.plan.rows.is_empty()
    }
    pub fn restart(&mut self) {
        self.state = State {
            name: self.first,
            ..State::default()
        };
    }
}

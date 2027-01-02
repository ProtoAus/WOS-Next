// SPDX-License-Identifier: GPL-2.0-or-later
//! Keeps a downloaded game current: looks for a signed newer release, fetches
//! it in the background and swaps the program files. Maps, settings, saves and
//! runs are never touched, and a release that does not start is taken back.
//! What people build themselves is not marked as a release and never changes.
mod install;
mod release;
mod source;
#[cfg(test)]
mod tests;

pub use install::Boot;
use release::Release;
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;

/// How long after its start the game may still restart itself in the menu.
const BOOT: Duration = Duration::from_secs(60);
/// Running this long proves that a new version starts.
const PROVEN: Duration = Duration::from_secs(5);
const AGAIN: Duration = Duration::from_secs(20 * 60);
const RETRY: Duration = Duration::from_secs(5 * 60);
const ASK: Duration = Duration::from_secs(5);
const WELCOME: Duration = Duration::from_secs(8);

pub fn report() -> String {
    Release::own().map_or_else(|| "source".into(), |r| r.report())
}
/// Before anything else of the game is open. Ordinary play only.
pub fn boot(args: &[String]) -> Boot {
    match Release::own() {
        Some(own) if crate::online::public_menu(args) => install::boot(&own),
        _ => Boot::Play,
    }
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Idle,
    Loading(Release),
    Ready(Release),
    /// The files were swapped. Only a restart is missing.
    Done(Release),
}
struct Shared {
    state: Mutex<State>,
    progress: crate::maps::install::Progress,
}
impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the game is doing, as far as an update could disturb it.
#[derive(Clone, Copy, Default)]
pub struct Scene {
    /// No map is loaded and nothing was started yet.
    pub idle: bool,
    /// A run is being timed.
    pub running: bool,
    /// In a tournament or an arena. Leaving those costs other people too.
    pub match_on: bool,
}

pub struct Updater {
    shared: Arc<Shared>,
    own: Release,
    start: Instant,
    /// Dropping it ends the worker.
    _wake: mpsc::Sender<()>,
    menu: bool,
    welcome: bool,
    proven: bool,
    asked: Option<Instant>,
    failed: Option<(String, Instant)>,
}
impl Updater {
    /// None for anything but a released game in ordinary online play.
    pub fn start(args: &[String], menu: bool, now: Instant) -> Option<Self> {
        let own = Release::own().filter(|_| crate::online::public_menu(args))?;
        if !install::possible() {
            return None;
        }
        let updated = args.iter().any(|a| a == "--updated");
        let shared = Arc::new(Shared {
            state: Mutex::new(State::Idle),
            progress: Default::default(),
        });
        let (wake, ended) = mpsc::channel();
        let (s, mine) = (shared.clone(), own.clone());
        std::thread::Builder::new()
            .name("update".into())
            .spawn(move || work(&s, &mine, &ended))
            .ok()?;
        Some(Self {
            shared,
            own,
            start: now,
            _wake: wake,
            menu: menu && !updated,
            welcome: updated,
            proven: false,
            asked: None,
            failed: None,
        })
    }

    /// True once the game should end and come back as the new version.
    pub fn frame(&mut self, scene: Scene, key: bool, now: Instant) -> bool {
        let age = now.saturating_duration_since(self.start);
        if !self.proven && age > PROVEN {
            self.proven = true;
            install::settle();
        }
        self.menu &= scene.idle && age < BOOT;
        self.asked = self.asked.filter(|t| now.duration_since(*t) < ASK);
        self.failed
            .take_if(|(_, t)| now.saturating_duration_since(*t) > WELCOME);
        let state = self.shared.state().clone();
        let release = match state {
            State::Ready(r) | State::Done(r) => r,
            _ => return false,
        };
        if scene.match_on {
            return false;
        }
        if !self.menu {
            if !key {
                return false;
            }
            if scene.running && self.asked.is_none() {
                self.asked = Some(now);
                return false;
            }
        }
        self.menu = false;
        match self.install() {
            Ok(()) => true,
            Err(e) => {
                eprintln!("update to {}: {e}", release.tag);
                self.failed = Some((format!("Update failed: {e}"), now));
                false
            }
        }
    }
    fn install(&self) -> Result<()> {
        let mut state = self.shared.state();
        if let State::Ready(release) = &*state {
            let release = release.clone();
            let result = install::swap(&release);
            *state = match result {
                Ok(()) => State::Done(release),
                Err(_) => State::Idle,
            };
            return result;
        }
        Ok(())
    }
    /// The game is closing anyway: next time it starts as the new version.
    pub fn finish(mut self) {
        self.shared.progress.cancel();
        if !self.proven {
            self.proven = true;
            install::settle();
        }
        if let Err(e) = self.install() {
            eprintln!("update: {e}");
        }
    }

    /// The line for the corner of the screen, and whether it deserves a colour.
    pub fn hint(&self, scene: Scene, now: Instant) -> Option<(String, bool)> {
        if let Some((text, _)) = &self.failed {
            return Some((text.clone(), false));
        }
        let state = self.shared.state().clone();
        match state {
            State::Loading(_) if self.menu => {
                let n = self.shared.progress.percent();
                Some((format!("Updating  {n}%"), false))
            }
            State::Ready(_) if self.menu => Some(("Updating  100%".into(), false)),
            State::Ready(_) | State::Done(_) if scene.match_on => None,
            State::Ready(_) | State::Done(_) if self.asked.is_some() => {
                Some(("This ends your run. F8 again to update".into(), true))
            }
            State::Ready(r) | State::Done(r) => {
                Some((format!("Update {} ready    F8", r.short()), true))
            }
            _ if self.welcome && now.saturating_duration_since(self.start) < WELCOME => {
                Some((format!("Updated to {}", self.own.short()), true))
            }
            _ => None,
        }
    }
}

fn work(shared: &Shared, own: &Release, ended: &mpsc::Receiver<()>) {
    // Held until the game ends, so that two windows never prepare one folder.
    let mut lock = None;
    let mut have = own.number;
    loop {
        let wait = match check(shared, &mut have, &mut lock) {
            Ok(()) if source::TEST.is_some() => Duration::from_secs(3),
            Ok(()) => AGAIN,
            Err(e) => {
                eprintln!("update check: {e}");
                let mut state = shared.state();
                if matches!(*state, State::Loading(_)) {
                    *state = State::Idle;
                }
                RETRY
            }
        };
        if ended.recv_timeout(wait) != Err(mpsc::RecvTimeoutError::Timeout) {
            return;
        }
    }
}
fn check(shared: &Shared, have: &mut u32, lock: &mut Option<std::fs::File>) -> Result<()> {
    // Another window may have swapped the files under this one.
    if let Some(release) = install::installed().filter(|r| r.number > *have) {
        *have = release.number;
        *shared.state() = State::Done(release);
        return Ok(());
    }
    let offer = source::latest(&shared.progress)?;
    if offer.release.number <= *have || install::refused() == Some(offer.release.number) {
        return Ok(());
    }
    if lock.is_none() {
        *lock = install::lock()?;
    }
    // The other window downloads it. Look again later.
    if lock.is_none() || install::on_trial() {
        return Ok(());
    }
    {
        let mut state = shared.state();
        if matches!(*state, State::Done(_)) {
            return Ok(());
        }
        *state = State::Loading(offer.release.clone());
    }
    let package = source::package(&offer, &shared.progress)?;
    install::prepare(&offer.release, &package)?;
    *have = offer.release.number;
    *shared.state() = State::Ready(offer.release);
    Ok(())
}

static NEXT: Mutex<Option<Vec<String>>> = Mutex::new(None);
/// Start over with these options once everything of this game is closed.
pub fn plan(args: Vec<String>) {
    *NEXT.lock().unwrap_or_else(PoisonError::into_inner) = Some(args);
}
/// Does not return if that was planned and works.
pub fn follow() -> Result<()> {
    let next = NEXT.lock().unwrap_or_else(PoisonError::into_inner).take();
    next.map_or(Ok(()), |args| Err(install::launch(&args)))
}

/// The same game again: same options, but on the map it was just on.
pub fn again(args: &[String], level: &str) -> Vec<String> {
    let mut out = vec![];
    let mut it = args.iter().enumerate();
    while let Some((i, arg)) = it.next() {
        match arg.as_str() {
            "--map" => {
                it.next();
            }
            "--updated" | "--switched" => (),
            name if i == 0 && !name.starts_with('-') => (),
            _ => out.push(arg.clone()),
        }
    }
    if !level.is_empty() {
        out.splice(0..0, ["--map".into(), level.into()]);
    }
    out.push("--updated".into());
    out
}

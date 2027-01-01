// SPDX-License-Identifier: GPL-2.0-or-later
//! Opt-in local fixture writer. Practice saves and the regular recorder are
//! independent. An interrupted attempt can start again, never splice inputs.
use crate::{console::Console, pack::*, play::Game};
use std::{fs::File, io::Write, path::PathBuf, thread::JoinHandle};
use wosnext::{
    commands::{Input, MAPS, MAX_TICKS, Route, Tape},
    simulation::Cmd,
};

pub struct Request {
    pub route: Route,
    pub path: PathBuf,
}

impl Request {
    pub fn parse(args: &[String]) -> Result<Option<Self>> {
        let mut found = None;
        for (i, arg) in args.iter().enumerate() {
            let (route, file) = match arg.as_str() {
                "--capture-main" => (Route::MAIN, i + 1),
                "--capture-stage" => {
                    let n = args.get(i + 1).ok_or("--capture-stage needs N FILE")?;
                    (Route::stage(n.parse()?)?, i + 2)
                }
                _ => continue,
            };
            MAPS[0].has(route)?;
            check(found.is_none(), "choose only one capture route")?;
            let path = args
                .get(file)
                .filter(|p| !p.is_empty() && !p.starts_with('-'))
                .ok_or("capture needs a new output path")?;
            found = Some(Self {
                route,
                path: path.into(),
            });
        }
        if let Some(request) = &found {
            // Parse before diagnostic modes take their early returns. Do not
            // let shutdown logs or a view dump replace a successful capture.
            for arg in args {
                if matches!(
                    arg.as_str(),
                    "--materials"
                        | "--compat"
                        | "--mounts"
                        | "--maps"
                        | "--gallery"
                        | "--survey"
                        | "--help"
                        | "--commands"
                        | "--preview"
                        | "--replay"
                        | "--check-run"
                        | "--export-run"
                        | "--trace"
                        | "--views"
                        | "--drops"
                        | "--shot"
                        | "--bench"
                        | "--import"
                        | "--inventory"
                        | "--load-check"
                ) {
                    return Err(format!("cannot combine capture with {arg}").into());
                }
            }
            check(
                request.path.extension().is_some_and(|ext| ext == "wosc"),
                "capture output must end in .wosc",
            )?;
        }
        Ok(found)
    }
}

#[cfg(feature = "shadow")]
struct Session {
    directory: PathBuf,
    completed: usize,
    last_reset: u64,
}

struct Capture {
    #[cfg(feature = "shadow")]
    session: Option<Session>,
    request: Request,
    // None means discard samples until a new, explicit reset of this route.
    boundary: Option<(u64, u64)>,
    running: bool,
    rules: Cmd,
    inputs: Vec<Input>,
}

impl Capture {
    fn before_tick(&mut self, g: &Game, c: &mut Console) {
        let here = (g.hud_revision, g.ticks);
        if self.boundary == Some(here) {
            return;
        }
        // A held save or viewer may consume a tick without advancing either
        // counter. Do not retry that placement on release.
        #[cfg(feature = "shadow")]
        if let Some(session) = &mut self.session
            && g.course_reset == Some(g.hud_revision)
        {
            if session.last_reset == g.hud_revision {
                return;
            }
            session.last_reset = g.hud_revision;
        }
        // Only Game::restart records this marker, never an automatic timer
        // reset, replay seek or slot restore. Ignore all abandoned suffixes.
        if g.course_reset == Some(g.hud_revision)
            && !g.noclip
            && !g.watching()
            && let Some(course) = &g.course
            && let Some(route) = self.start_route(course)
        {
            self.request.route = route;
            self.inputs.clear();
            self.running = false;
            self.boundary = Some(here);
            c.log(&format!("Recording {route} from restart"));
        } else if self.boundary.is_some() {
            self.interrupt(c, "placement or rewind");
        }
    }

    fn start_route(&self, course: &wosnext::course::Course) -> Option<Route> {
        #[cfg(feature = "shadow")]
        if self.session.is_some() {
            let attempt = course.attempt();
            let route = if attempt.single() {
                Route::stage(attempt.leg().1.try_into().ok()?).ok()?
            } else {
                Route::MAIN
            };
            MAPS[0].has(route).ok()?;
            return route.at_start(course).then_some(route);
        }
        let route = self.request.route;
        route.at_start(course).then_some(route)
    }

    fn interrupt(&mut self, c: &mut Console, why: &str) {
        self.boundary = None;
        self.inputs.clear();
        let route = self.request.route;
        // Retrying the current stage in a main preserves its clock. Exit
        // that main first to guarantee a genuinely standalone attempt.
        let retry = if route == Route::MAIN {
            "main".into()
        } else {
            format!("main; {route}")
        };
        c.log(&format!(
            "Capture paused: {why}. Use '{retry}' to try again."
        ));
    }

    fn sample(&mut self, g: &Game, c: &Console, view: Option<[f32; 2]>) -> Result<Option<u32>> {
        let Some((revision, ticks)) = self.boundary else {
            return Ok(None);
        };
        check(
            g.hud_revision == revision.wrapping_add(1) && g.ticks == ticks + 1,
            "movement was interrupted",
        )?;
        check(c.standard("host_timescale"), "nonstandard time scale")?;
        let course = g.course.as_ref().ok_or("course changed")?;
        let finished = self.request.route.finished(self.running, course)?;
        check(self.inputs.len() < MAX_TICKS, "capture limit reached")?;
        let input = Input::capture(view.ok_or("no movement command")?, &g.cmd)?;
        let mut expected = self.rules;
        let mut player = g.prev;
        input.apply(&mut player, &mut expected);
        expected.noclipspeed = g.cmd.noclipspeed;
        check(g.cmd == expected, "nonstandard movement rules")?;
        self.inputs.push(input);
        self.boundary = Some((g.hud_revision, g.ticks));
        let a = course.attempt();
        self.running = a.running();
        if !finished {
            return Ok(None);
        }
        let seconds = a.clock().ok_or("missing finish time")?;
        Ok(Some((seconds / f64::from(self.rules.dt)).round() as u32))
    }
}

type WriteJob = JoinHandle<std::result::Result<PathBuf, String>>;

impl Drop for Recorder {
    fn drop(&mut self) {
        for writer in self.writers.drain(..) {
            let _ = writer.join();
        }
    }
}

#[derive(Default)]
pub struct Recorder {
    #[cfg(feature = "shadow")]
    pub(crate) shadow: crate::shadow::Shadow,
    active: Option<Capture>,
    writers: Vec<WriteJob>,
}

impl Recorder {
    pub fn start(request: Request, g: &mut Game, c: &mut Console) -> Result<Self> {
        let Request { route, ref path } = request;
        check(!path.try_exists()?, "capture file already exists")?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            check(parent.is_dir(), "missing capture directory")?;
        }
        check(g.ticks == 0, "expected a fresh session")?;
        g.place(0, route.start(), route != Route::MAIN)?;
        let course = g.course.as_ref().ok_or("missing course")?;
        check(
            route.at_start(course) && g.course_reset == Some(g.hud_revision),
            "missing route start",
        )?;
        let mut rules = Cmd::native_defaults();
        rules.maxvelocity = course.max_velocity();
        c.log(&format!(
            "Recording {route}. Restart to retry; the first finish saves the file."
        ));
        Ok(Self {
            #[cfg(feature = "shadow")]
            shadow: Default::default(),
            active: Some(Capture {
                #[cfg(feature = "shadow")]
                session: None,
                request,
                rules,
                running: false,
                boundary: Some((g.hud_revision, g.ticks)),
                inputs: Vec::with_capacity(MAX_TICKS),
            }),
            writers: Vec::new(),
        })
    }

    #[cfg(feature = "shadow")]
    pub fn invite(&mut self, invitation: crate::shadow::Invitation<'_>, c: &mut Console) {
        use crate::shadow::Invitation;
        match invitation {
            Invitation::Once(dir) => self.shadow.arm(dir, c),
            Invitation::Session(dir) => {
                let active = self.active.as_mut().expect("live session requires capture");
                active.session = Some(Session {
                    directory: dir.to_owned(),
                    completed: 0,
                    last_reset: active.boundary.expect("initial placement").0,
                });
                c.log("Live session: sharing inputs from fresh main and standalone stage starts.");
            }
        }
    }

    #[inline]
    pub fn tick(&mut self, g: &mut Game, c: &mut Console) {
        let Some(active) = &mut self.active else {
            g.tick_with_view(c);
            return;
        };
        #[cfg(feature = "shadow")]
        if active.boundary != Some((g.hud_revision, g.ticks)) {
            self.shadow.cancel(c);
        }
        active.before_tick(g, c);
        let view = g.tick_with_view(c);
        let outcome = match active.sample(g, c, view) {
            Ok(outcome) => outcome,
            Err(e) => {
                #[cfg(feature = "shadow")]
                self.shadow.cancel(c);
                active.interrupt(c, &e.to_string());
                return;
            }
        };
        #[cfg(feature = "shadow")]
        if active.boundary.is_some()
            && let Some(angles) = view
        {
            // Arm only after the first command from this placement passed
            // the local checks. A lost receiver cannot resume mid-attempt.
            if active.inputs.len() == 1
                && let Some(session) = &active.session
            {
                self.shadow
                    .begin(&session.directory, active.request.route, c);
            }
            self.shadow.sample(c, angles, &g.cmd, outcome);
        }
        let Some(elapsed_ticks) = outcome else { return };
        let route = active.request.route;
        let path = active.request.path.clone();
        let inputs = std::mem::take(&mut active.inputs);
        #[cfg(feature = "shadow")]
        let number = if let Some(session) = &mut active.session {
            active.boundary = None;
            active.inputs = Vec::with_capacity(MAX_TICKS);
            session.completed += 1;
            session.completed
        } else {
            0
        };
        #[cfg(not(feature = "shadow"))]
        let number = 0;
        if number == 0 {
            self.active = None;
        }
        // Never join an unfinished file write on the simulation thread.
        if self.writers.len() >= 4 {
            c.log("Cannot write capture: previous writes still pending");
            return;
        }
        let job = std::thread::Builder::new()
            .name("route-capture".into())
            .spawn(move || {
                let bytes = (Tape {
                    map: &MAPS[0],
                    route,
                    from: None,
                    inputs,
                    elapsed_ticks,
                })
                .encode()
                .map_err(|e| e.to_string())?;
                let (mut file, path) = create_capture(path, number).map_err(|e| e.to_string())?;
                if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(error.to_string());
                }
                Ok(path)
            });
        match job {
            Ok(handle) => self.writers.push(handle),
            Err(e) => c.log(&format!("Cannot write capture: {e}")),
        }
    }

    #[inline]
    pub fn poll(&mut self, c: &mut Console) {
        #[cfg(feature = "shadow")]
        self.shadow.poll(c);
        while let Some(i) = self.writers.iter().position(JoinHandle::is_finished) {
            Self::finish_writer(self.writers.swap_remove(i), c);
        }
    }

    pub fn finish(&mut self, c: &mut Console) {
        #[cfg(feature = "shadow")]
        self.shadow.close(c);
        if self
            .active
            .take()
            .is_some_and(|active| active.boundary.is_some())
        {
            c.log("Capture stopped: unfinished");
        }
        for writer in self.writers.drain(..) {
            Self::finish_writer(writer, c);
        }
    }

    fn finish_writer(handle: WriteJob, c: &mut Console) {
        match handle.join() {
            Ok(Ok(path)) => c.log(&format!("Capture written: {}", path.display())),
            Ok(Err(e)) => c.log(&format!("Cannot write capture: {e}")),
            Err(_) => c.log("Capture writer stopped"),
        }
    }
}

fn create_capture(path: PathBuf, number: usize) -> std::io::Result<(File, PathBuf)> {
    if number <= 1 {
        return Ok((File::create_new(&path)?, path));
    }
    let stem = path.file_stem().expect(".wosc path");
    for suffix in number.. {
        let mut name = stem.to_owned();
        name.push(format!("-{suffix}.wosc"));
        let next = path.with_file_name(name);
        match File::create_new(&next) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            result => return Ok((result?, next)),
        }
    }
    unreachable!()
}

#[test]
fn route_options_are_explicit_and_exclusive() {
    let parse =
        |s: &str| Request::parse(&s.split_whitespace().map(str::to_owned).collect::<Vec<_>>());
    assert!(parse("--practice").unwrap().is_none());
    for invalid in [
        "--capture-main",
        "--capture-stage 2",
        "--capture-stage 4 x",
        "--capture-stage 0 x",
        "--capture-stage 1 x.wosc --capture-main y.wosc",
        "--capture-main x.wosc --capture-main x.wosc",
        "--frames 10 --capture-stage 3 logs/frame-ms.txt",
        "--maps --capture-stage 2 x.wosc",
    ] {
        assert!(parse(invalid).is_err(), "{invalid}");
    }
    let r = parse("--capture-stage 1 new.wosc").unwrap().unwrap();
    assert_eq!(r.route, Route::stage(1).unwrap());
    assert_ne!(r.route, Route::MAIN);
}

#[cfg(all(test, feature = "shadow"))]
#[test]
fn session_capture_names_skip_existing_files() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("wos-suffix-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let path = dir.join("my.run.wosc");
    let (_, first) = create_capture(path.clone(), 1)?;
    assert_eq!(first, path);
    assert!(create_capture(path.clone(), 1).is_err());
    let existing = dir.join("my.run-2.wosc");
    std::fs::write(&existing, b"keep")?;
    let (_, second) = create_capture(path, 2)?;
    assert_eq!(second, dir.join("my.run-3.wosc"));
    assert_eq!(std::fs::read(&existing)?, b"keep");
    for file in [first, existing, second] {
        std::fs::remove_file(file)?;
    }
    std::fs::remove_dir(dir)?;
    Ok(())
}

#[cfg(all(test, feature = "shadow"))]
#[test]
fn session_requires_a_fresh_clean_main_or_standalone_stage_reset() -> Result<()> {
    use wosnext::course::{
        Kind,
        display_tests::{fixture, step},
    };
    let mut g = Game::new("", Some(([0.; 3], [0.; 3])))?;
    g.noclip = false;
    let mut c = Console::new("surf_anubis", true);
    let mut capture = Capture {
        request: Request {
            route: Route::MAIN,
            path: "new.wosc".into(),
        },
        session: Some(Session {
            directory: PathBuf::new(),
            completed: 0,
            last_reset: 0,
        }),
        boundary: None,
        running: false,
        rules: Cmd::native_defaults(),
        inputs: Vec::new(),
    };
    let mut reset = |course, marker: bool| {
        g.hud_revision += 1;
        g.course_reset = marker.then_some(g.hud_revision);
        g.course = Some(course);
        capture.before_tick(&g, &mut c);
        let result = capture.boundary.take().map(|_| capture.request.route);
        // Even if an interrupted tick did not move, never reuse its marker.
        capture.before_tick(&g, &mut c);
        assert!(capture.boundary.is_none());
        result
    };
    for n in [1, 3, 2] {
        let mut course = fixture();
        assert!(course.arm(0, n));
        assert_eq!(reset(course, true), Some(Route::stage(n as u32)?));
    }
    let mut main = fixture();
    main.restart();
    assert_eq!(reset(main, true), Some(Route::MAIN));
    let mut late = fixture();
    late.restart();
    assert_eq!(reset(late, false), None);
    let mut partial = fixture();
    step(&mut partial, 0., 100.);
    step(&mut partial, 100., 200.);
    partial.restart();
    assert!(partial.attempt().running());
    assert_eq!(reset(partial, true), None);
    for kind in [Kind::Practice, Kind::Segmented] {
        let mut course = fixture();
        course.restart();
        course.at_best(kind);
        assert_eq!(reset(course, true), None);
    }
    let mut bonus = fixture();
    assert!(bonus.arm(1, 1));
    assert_eq!(reset(bonus, true), None);
    Ok(())
}

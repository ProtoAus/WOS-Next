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

struct Capture {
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
        let route = self.request.route;
        // Only Game::restart records this marker, never an automatic timer
        // reset, replay seek or slot restore. Ignore all abandoned suffixes.
        if g.course_reset == Some(g.hud_revision)
            && !g.noclip
            && g.course
                .as_ref()
                .is_some_and(|course| route.at_start(course))
        {
            self.inputs.clear();
            self.running = false;
            self.boundary = Some(here);
            c.log(&format!("Recording {route} from restart"));
        } else if self.boundary.is_some() {
            self.interrupt(c, "placement or rewind");
        }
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
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

#[derive(Default)]
pub struct Recorder {
    #[cfg(feature = "shadow")]
    pub(crate) shadow: crate::shadow::Shadow,
    active: Option<Capture>,
    writer: Option<WriteJob>,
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
                request,
                rules,
                running: false,
                boundary: Some((g.hud_revision, g.ticks)),
                inputs: Vec::with_capacity(MAX_TICKS),
            }),
            writer: None,
        })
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
            self.shadow.sample(c, angles, &g.cmd, outcome);
        }
        let Some(elapsed_ticks) = outcome else { return };
        let Capture {
            request: Request { route, path },
            inputs,
            ..
        } = self.active.take().unwrap();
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
                let mut file = File::create_new(&path).map_err(|e| e.to_string())?;
                if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(error.to_string());
                }
                Ok(path)
            });
        match job {
            Ok(handle) => self.writer = Some(handle),
            Err(e) => c.log(&format!("Cannot write capture: {e}")),
        }
    }

    #[inline]
    pub fn poll(&mut self, c: &mut Console) {
        #[cfg(feature = "shadow")]
        self.shadow.poll(c);
        if self.writer.as_ref().is_some_and(JoinHandle::is_finished) {
            self.finish_writer(c);
        }
    }

    pub fn finish(&mut self, c: &mut Console) {
        #[cfg(feature = "shadow")]
        self.shadow.close(c);
        if self.active.take().is_some() {
            c.log("Capture stopped: unfinished");
        }
        self.finish_writer(c);
    }

    fn finish_writer(&mut self, c: &mut Console) {
        if let Some(handle) = self.writer.take() {
            match handle.join() {
                Ok(Ok(path)) => c.log(&format!("Capture written: {}", path.display())),
                Ok(Err(e)) => c.log(&format!("Cannot write capture: {e}")),
                Err(_) => c.log("Capture writer stopped"),
            }
        }
    }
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

// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{console::Console, course::Kind, pack::*, scene::*, video::View};
use std::{ffi::c_void, ptr::NonNull};
#[cfg(test)]
mod backend_tests;
pub mod board;
pub mod demoline;
pub mod finder;
mod history;
#[cfg(test)]
mod history_tests;
pub(crate) mod local_job;
pub(crate) mod local_tape;
pub mod medals;
pub mod record;
pub mod saves;
pub mod tas;
// Serialize tests that activate the single native collision world.
#[cfg(test)]
pub(crate) static MOVER: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub(crate) mod surf;
pub mod watch;
pub use wosnext::simulation::{Cmd, Player};

/// What must stand at its default for a time to count.
const RULES: [&str; 7] = [
    "host_timescale",
    "sv_gravity",
    "sv_airaccelerate",
    "sv_accelerate",
    "sv_friction",
    "sv_stopspeed",
    "sv_maxspeed",
];
pub fn look_settings(c: &Console) -> [f32; 3] {
    ["sensitivity", "m_yaw", "m_pitch"].map(|k| c.num(k))
}
/// The one place where mouse movement becomes view. A recorded run is checked
/// with it, bit for bit.
pub fn turn(p: &mut Player, [dx, dy]: [f32; 2], [sensitivity, yaw, pitch]: [f32; 3]) {
    p.yaw = (p.yaw - dx * sensitivity * yaw) % 360.;
    p.pitch = (p.pitch + dy * sensitivity * pitch).clamp(-89., 89.);
}

unsafe extern "C" {
    fn motion_prepare(bytes: *mut u8, size: usize) -> *mut c_void;
    fn motion_discard(candidate: *mut c_void);
    fn motion_activate(candidate: *mut c_void);
    fn motion_shutdown();
    fn motion_ramp_normal(normal: *mut f32);
    fn motion_contacts(out: *mut i32, capacity: i32) -> i32;
    fn motion_restart(p: *mut Player);
}
#[derive(Default, Clone, Copy)]
pub struct Board {
    pub at: f32,
    pub grade: usize,
    pub kept: f32,
    pub loss: f32,
    pub cost: f32,
    pub angle: f32,
    pub horizontal: f32,
    pub energy: Option<f32>,
    pub absolute_energy: f32,
}
#[derive(Default, Clone, Copy)]
struct Anchor {
    floor: Option<f32>,
    // Arrival height and the first grounded tick, if already settling.
    settling: Option<(f32, Option<u64>)>,
    replay: bool,
}

#[cfg(feature = "rooms")]
type CupState = (
    V,
    V,
    [i32; 2],
    Option<((usize, usize), Option<u64>, bool, Kind)>,
);

pub struct Game {
    history: Option<history::History>,
    pub saves: saves::Saves,
    pub record: record::Recorder,
    pub times: board::Times,
    pub watch: Option<Box<watch::Watch>>,
    /// Lines of runs to fly along.
    pub demolines: demoline::Demolines,
    pub finder: finder::Finder,
    // Bind a local guide to the mounted BSP and optional timer, even offline.
    pub(crate) guide_files: Option<finder::LocalFiles>,
    pub tas: tas::Board,
    /// The rewind key was pressed in a clean run: once more, and it is no longer.
    asked: Option<std::time::Instant>,
    /// The way of the last watched run, and its number.
    pub run_line: Option<(u64, Vec<saves::Line>)>,
    // The last tick ended in a map teleport.
    warped: bool,
    pub gamepad: crate::input::Gamepad,
    pub player: Player,
    pub prev: Player,
    pub cmd: Cmd,
    pub board: Option<Board>,
    pub jump_z: Option<f32>,
    anchor: Anchor,
    pub leave: Option<(f32, f32, Option<f32>, Option<f32>)>,
    last_contact: Option<u64>,
    valid_ride: bool,
    pub ticks: u64,
    // Presentation-only, never restored from a practice slot. A new state
    // can have the same simulation tick number as the one it replaced.
    pub hud_revision: u64,
    /// Only a real course restart, never a practice save or rewind, can
    /// re-arm an interrupted input capture. Record its exact boundary.
    pub(crate) course_reset: Option<u64>,
    #[cfg(feature = "rooms")]
    pub(crate) cup_view: Option<[f32; 2]>,
    /// Restarts since the last judged tick: 1 this leg, 2 the main start.
    #[cfg(feature = "rooms")]
    pub(crate) cup_restart: u8,
    /// Where the last tick left the rider and the run.
    #[cfg(feature = "rooms")]
    cup_last: Option<CupState>,
    /// Something a tournament server cannot follow has happened: noclip, a
    /// save, setpos, changed rules, or any other move between two ticks.
    #[cfg(feature = "rooms")]
    pub(crate) cup_moved: bool,
    /// The server waits for a main start, so the next restart goes there.
    #[cfg(feature = "rooms")]
    pub(crate) cup_stray: bool,
    pub(crate) strafe_epoch: u64,
    pub(crate) render_alpha: f32,
    // Only a live input tick has a key-turn increment. Replays supply absolute angles.
    live_turn: Option<f32>,
    pub shot: bool,
    pub quit: bool,
    pub shotname: Option<String>,
    pub perf: String,
    pub noclip: bool,
    pub course: Option<crate::course::Course>,
    // Maps without timing zones have one start per spawn/restart.
    free_jumped: bool,
    pub course_label: String,
    pub camera: Option<Player>,
    pub(crate) surf: Option<Box<surf::Surf>>,
    pub(crate) crash_map: Option<Box<surf::Hulls>>,
    pub points: Vec<(String, V, V)>,
    pub change: Option<String>,
    ramp: V,
}
// Shared by the actual HUD and the replay oracle export. Unknown is not zero.
pub fn readout(value: Option<f32>) -> String {
    value.map_or_else(|| "--".into(), |v| (v.round() as i64).to_string())
}
/// A same-BSP change of match is still a new admission, not a local restart.
fn changing_arena(_c: &Console) -> bool {
    #[cfg(feature = "rooms")]
    return _c.combat.is_some() || _c.browser.as_ref().is_some_and(|b| b.arena_join.is_some());
    #[cfg(not(feature = "rooms"))]
    false
}
pub const PREVIEW_EYE: f32 = 64.;

// A prepared mover owns no live player state. NonNull keeps the handle on
// the main thread. Until activation, a failed GPU upload just drops it.
pub struct Spawn {
    viewer: Option<(V, V)>,
    collision: Option<NonNull<c_void>>,
}
impl Spawn {
    pub fn local(p: Player) -> Self {
        Self {
            viewer: Some((p.pos, [p.pitch, p.yaw, 0.])),
            collision: None,
        }
    }
    pub fn prepare(mut bsp: Vec<u8>, viewer: Option<(V, V)>) -> Result<Self> {
        let collision = if viewer.is_none() {
            // The plugin copies its inputs into a separate map allocation.
            let ptr = unsafe { motion_prepare(bsp.as_mut_ptr(), bsp.len()) };
            Some(NonNull::new(ptr).ok_or("could not load collision")?)
        } else {
            None
        };
        Ok(Self { viewer, collision })
    }
}
impl Drop for Spawn {
    fn drop(&mut self) {
        if let Some(candidate) = self.collision {
            unsafe { motion_discard(candidate.as_ptr()) }
        }
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        // The headless replay process must never start a recorder or a disk writer.
        #[cfg(not(local_replay_only))]
        {
            self.close_watch();
            // Stages of a run that ends here still count. Without leave_map() this
            // is an error or a panic: the copy on the disk stays for the next start.
            self.record.leave();
        }
        if self.camera.is_none() && self.surf.is_none() {
            unsafe { motion_shutdown() }
        }
    }
}
impl Game {
    pub(crate) fn begin_surf(&mut self, world: Box<surf::Surf>) {
        self.camera = None;
        self.surf = Some(world);
        self.restart();
    }
    #[cfg(test)]
    pub fn new(map: &str, viewer: Option<(V, V)>) -> Result<Self> {
        let bsp = if viewer.is_none() {
            bounded(map, 512 << 20)?
        } else {
            vec![]
        };
        Ok(Self::spawn(Spawn::prepare(bsp, viewer)?))
    }
    pub fn spawn(mut spawn: Spawn) -> Self {
        let viewer = spawn.viewer;
        let c = Cmd::native_defaults();
        let mut p = Player::default();
        if let Some((pos, angles)) = viewer {
            p.pos = pos;
            p.eye = PREVIEW_EYE;
            p.pitch = angles[0].clamp(-89., 89.);
            p.yaw = angles[1];
        } else if let Some(candidate) = spawn.collision.take() {
            unsafe {
                motion_activate(candidate.as_ptr());
                motion_restart(&mut p);
            }
        }
        eprintln!("spawn {:?} yaw {} dt {}", p.pos, p.yaw, c.dt);
        let mut game = Self {
            history: None,
            saves: Default::default(),
            record: Default::default(),
            times: Default::default(),
            watch: None,
            demolines: Default::default(),
            finder: Default::default(),
            guide_files: None,
            tas: Default::default(),
            run_line: None,
            asked: None,
            warped: false,
            gamepad: Default::default(),
            player: p,
            prev: p,
            cmd: c,
            jump_z: None,
            anchor: Anchor::default(),
            leave: None,
            last_contact: None,
            valid_ride: false,
            ticks: 0,
            hud_revision: 0,
            course_reset: None,
            #[cfg(feature = "rooms")]
            cup_view: None,
            #[cfg(feature = "rooms")]
            cup_restart: 0,
            #[cfg(feature = "rooms")]
            cup_last: None,
            #[cfg(feature = "rooms")]
            cup_moved: false,
            #[cfg(feature = "rooms")]
            cup_stray: false,
            strafe_epoch: 0,
            render_alpha: 0.,
            live_turn: Some(0.),
            board: None,
            shot: false,
            quit: false,
            shotname: None,
            perf: String::new(),
            noclip: viewer.is_some(),
            course: None,
            free_jumped: false,
            course_label: String::with_capacity(96),
            camera: viewer.map(|_| p),
            surf: None,
            crash_map: None,
            points: vec![],
            change: None,
            ramp: [0.; 3],
        };
        game.update_anchor(true);
        game
    }
    pub fn contacts(&self) -> Vec<i32> {
        if let Some(world) = &self.surf {
            return world.contacts.clone();
        }
        let mut out = [0; 512];
        let n = unsafe { motion_contacts(out.as_mut_ptr(), out.len() as i32) };
        out[..n.max(0) as usize].to_vec()
    }
    pub fn place(&mut self, track: usize, stage: usize, single: bool) -> Result<()> {
        let course = self
            .course
            .as_mut()
            .ok_or("Only available on practice courses")?;
        let name = course
            .restart_target(track, stage)
            .ok_or("No such stage or bonus on this map")?;
        if let Some(world) = self.surf.as_ref() {
            check(
                world
                    .course_start(course, &self.points, track, stage)
                    .is_some(),
                "No clear start for this route",
            )?;
        } else {
            check(
                self.points
                    .iter()
                    .any(|(n, ..)| n.eq_ignore_ascii_case(name)),
                "missing BSP destination",
            )?;
        }
        if single {
            course.arm(track, stage);
        } else {
            course.reset();
        }
        #[cfg(feature = "rooms")]
        let stray = std::mem::take(&mut self.cup_stray);
        self.restart();
        #[cfg(feature = "rooms")]
        if single {
            // A stage or bonus of its own. The server only knows the main.
            self.cup_restart = 0;
            self.cup_moved = true;
            self.cup_stray = stray;
        } else {
            self.cup_restart = 2;
        }
        Ok(())
    }
    #[cfg(feature = "rooms")]
    fn cup_state(&self) -> CupState {
        let p = &self.player;
        let run = self.course.as_ref().map(|course| {
            let a = course.attempt();
            (
                a.leg(),
                a.clock().map(|t| f64::from(t).to_bits()),
                a.single(),
                a.kinds()[0],
            )
        });
        (p.pos, p.vel, [p.grounded, p.ducked], run)
    }
    /// Stand at the main start with nothing left over from practice.
    #[cfg(feature = "rooms")]
    pub(crate) fn cup_start(&mut self) -> Result<()> {
        (self.cup_last, self.cup_view) = (None, None);
        (self.cup_moved, self.cup_stray) = (false, false);
        self.place(0, 1, false)
    }
    fn reset_strafe(&mut self) {
        self.strafe_epoch = self.strafe_epoch.wrapping_add(1);
        self.live_turn = self.live_turn.map(|_| 0.);
    }
    pub fn restart(&mut self) {
        #[cfg(feature = "rooms")]
        {
            if std::mem::take(&mut self.cup_stray) && self.place(0, 1, false).is_ok() {
                return;
            }
            self.cup_restart = self.cup_restart.max(1);
        }
        self.free_jumped = false;
        self.reset_strafe();
        self.ramp = [0.; 3];
        self.hud_revision = self.hud_revision.wrapping_add(1);
        self.clear_rewind();
        self.saves.new_line();
        if let Some(world) = &mut self.surf {
            self.player = world.restart();
            if let Some(course) = &mut self.course {
                let (track, stage) = course.restart_leg();
                if let Some(p) = world.course_start(course, &self.points, track, stage) {
                    self.player = p;
                    course.restart();
                    self.record.restart_local(course, self.hud_revision);
                } else {
                    // A missing destination must not start a clock back at spawn.
                    course.reset();
                }
                course.write_label(&mut self.course_label);
            }
        } else if let Some(spawn) = self.camera {
            self.player = spawn
        } else {
            unsafe { motion_restart(&mut self.player) }
            if let Some(course) = self.course.as_mut() {
                self.course_reset = None;
                if let Some((_, pos, angles)) = self
                    .points
                    .iter()
                    .find(|(n, ..)| n.eq_ignore_ascii_case(course.current_target()))
                {
                    self.player.at_destination(*pos, angles[0], angles[1]);
                    self.course_reset = Some(self.hud_revision);
                }
                course.restart();
                course.write_label(&mut self.course_label);
            }
        }
        self.prev = self.player;
        self.reset_readouts(None);
        self.noclip = self.camera.is_some();
        #[cfg(not(local_replay_only))]
        self.record_retry();
    }
    pub fn time(&self) -> f32 {
        self.ticks as f32 * self.cmd.dt
    }
    pub fn speed(&self) -> f32 {
        self.player.speed()
    }
    fn clear_board(&mut self) {
        self.board = None;
        self.leave = None;
        self.last_contact = None;
        self.valid_ride = false;
    }
    pub(crate) fn reset_readouts(&mut self, replay: Option<(usize, usize)>) {
        self.clear_board();
        self.jump_z = None;
        self.anchor = Anchor {
            replay: replay.is_some(),
            floor: replay
                .and_then(|(track, segment)| self.course.as_ref()?.energy_floor(track, segment)),
            settling: None,
        };
        self.update_anchor(true);
    }
    fn update_anchor(&mut self, arrival: bool) {
        if self.camera.is_some() {
            return;
        }
        let p = self.player;
        let z = p.pos[2];
        let zone = self
            .course
            .as_ref()
            .and_then(|course| course.energy_zone(p.pos));
        if let Some((floor, _)) = zone {
            self.anchor.floor = Some(floor);
        }
        // HUD_UpdateJumpRef starts live play at spawn feet. HUD_AnchorFresh
        // cannot know a watched body's last jump until it has stood on ground.
        if arrival {
            self.anchor.settling = Some((z, None));
            if !self.anchor.replay || self.jump_z.is_some() {
                self.jump_z = Some(z);
            }
        }
        if p.grounded != 0 {
            if let Some((base, first)) = &mut self.anchor.settling {
                // A recording may begin thousands of units above its first
                // known ground. The airborne seed was not a takeoff point.
                self.jump_z.get_or_insert(z);
                if (-16.0..=128.).contains(&(*base - z)) {
                    self.jump_z = Some(z);
                }
                if (self.ticks - *first.get_or_insert(self.ticks)) as f32 * self.cmd.dt >= 0.25 {
                    self.anchor.settling = None;
                }
            }
            if let Some((_, true)) = zone {
                self.jump_z = Some(z);
            }
        } else if !arrival && self.prev.grounded != 0 {
            self.anchor.settling = None;
            if p.vel[2] > 0. {
                self.jump_z = Some(self.prev.pos[2]);
            }
        }
    }
    fn energy_ref(&self, jump: bool) -> Option<f32> {
        if jump {
            self.jump_z
        } else {
            self.anchor.floor.or(self.jump_z)
        }
    }
    /// The height from which the speedometer counts.
    pub fn energy_zero(&self, c: &Console) -> Option<f32> {
        self.energy_ref(c.on("hud_energy_ref"))
    }
    pub fn relative_energy(&self, gravity: f32) -> Option<f32> {
        Some(self.player.mechanical_energy(gravity) - self.energy_ref(false)?)
    }
    pub fn energy(&self, c: &Console) -> Option<f32> {
        let gravity = c.num("sv_gravity").max(1.);
        let energy =
            self.player.mechanical_energy(gravity) - self.energy_ref(c.on("hud_energy_ref"))?;
        Some(if c.num("hud_energy") >= 2. {
            (2. * gravity * energy.abs()).sqrt().copysign(energy)
        } else {
            energy
        })
    }
    // BD_Zero: live rows retain the zero at the edge. Replay rows use the
    // viewer's current zero, even if it changed while the row was fading.
    pub fn boarding_energy(
        &self,
        c: &Console,
        stamped: Option<f32>,
        level: Option<f32>,
    ) -> Option<f32> {
        if self.anchor.replay {
            Some(level? - self.energy_ref(c.on("hud_energy_ref"))?)
        } else {
            stamped
        }
    }
    pub fn actions(&mut self, c: &mut Console) {
        #[cfg(feature = "rooms")]
        if c.combat.is_some() {
            c.board.line_request = None;
            c.actions.retain(|a| {
                matches!(
                    a.split_whitespace().next(),
                    Some("map" | "quit" | "perf" | "screenshot" | "getpos" | "viewpos")
                )
            });
        }
        self.local_consent(c);
        if let Some(choice) = c.board.line_request.take()
            && let Err(e) = self.public_demoline(choice)
        {
            c.board_note(&e.to_string());
        }
        while let Some(action) = c.actions.pop_front() {
            let revision = self.hud_revision;
            let (cmd, args) = action.split_once(' ').unwrap_or((&action, ""));
            let mut p = self.player;
            let xyz = args
                .split_whitespace()
                .map(str::parse::<f32>)
                .collect::<std::result::Result<Vec<_>, _>>();
            let a = xyz.as_deref().unwrap_or_default();
            let good = a.iter().all(|x| x.abs() < 1e6);
            // What moves the player belongs to the game, not to a replay.
            const STAYS: [&str; 13] = [
                "surfline",
                "refresh_tas",
                "watch",
                "demoline",
                "viewer",
                "map",
                "quit",
                "course",
                "getpos",
                "viewpos",
                "perf",
                "screenshot",
                "spots",
            ];
            // Without a number it is a view of its own, see watch/again.rs.
            let back = cmd == "rewind" && args.is_empty();
            if self.watching() && !STAYS.contains(&cmd) && !back {
                self.close_watch();
                c.watch.show(false);
                p = self.player;
            }
            match cmd {
                "watch" => {
                    let n = args.split(' ').flat_map(str::parse::<usize>);
                    let done = match n.collect::<Vec<_>>()[..] {
                        [file, tick, track, stage] => self.watch(file, tick as u32, (track, stage)),
                        _ => Err("no such run".into()),
                    };
                    match done {
                        Ok(()) => {
                            c.watch.show(false);
                            c.watch.show(true);
                            c.board_done();
                        }
                        Err(e) => {
                            c.watch.show(self.watching());
                            c.log(&format!("error: {e}"));
                            c.board_failed(&e.to_string());
                        }
                    }
                }
                "surfline" if args == "submit" => {
                    if !c.board.open && self.finder.can_submit() {
                        c.show_scores(true, true);
                    }
                    if let Err(e) = self.submit_tas(c) {
                        c.log(&format!("TAS: {e}"));
                        c.board_note(&e.to_string());
                    }
                }
                "refresh_tas" => {
                    self.tas.refresh();
                    c.board.note = None;
                }
                "watch_tas" => {
                    if let Ok(index) = args.parse() {
                        self.watch_tas(c, index);
                    }
                }
                "surfline" => self.find_line(c, args),
                "lab_find" => {
                    if let Some((route, mode)) = args.split_once(' ') {
                        self.find_line(c, route);
                        if self.finder.active()
                            && let Some(view) =
                                finder::Mode::ALL.into_iter().find(|m| m.id() == mode)
                        {
                            self.finder.set_camera(view);
                        }
                    }
                }
                "guide_practice" => {
                    if self.course.is_none() && self.surf.is_some() && self.finder.active() {
                        self.restart();
                        self.finder.set_camera(finder::Mode::Player);
                        self.finder.cursor = 0.;
                        self.finder.paused = false;
                    } else if let Some(target) = self.finder.target
                        && let Some(course) = self.course.as_mut()
                    {
                        // A retry on the same leg normally preserves a running
                        // main. This button explicitly starts a fresh drill.
                        let (track, stage) = target.leg();
                        course.reset();
                        self.finder.set_camera(finder::Mode::Player);
                        match self.place(track, stage.max(1), track != 0 || stage > 0) {
                            Ok(()) => {
                                self.course.as_mut().unwrap().at_best(Kind::Practice);
                                self.finder.cursor = 0.;
                                self.finder.paused = false;
                                c.log(&format!(
                                    "Surf Finder: practising {} (unranked).",
                                    target.label()
                                ));
                            }
                            Err(e) => c.log(&e.to_string()),
                        }
                    }
                }
                "demoline" if args == "clear" => {
                    self.demolines.clear();
                }
                "demoline" => {
                    let n = args.split(' ').flat_map(str::parse::<usize>);
                    let done = match n.collect::<Vec<_>>()[..] {
                        [file, tick, track, stage, place] => {
                            self.demoline(file, tick as u32, (track, stage), place)
                        }
                        _ => Err("no such run".into()),
                    };
                    if let Err(e) = done {
                        c.log(&format!("error: {e}"));
                        c.board_failed(&e.to_string());
                    }
                }
                "viewer" if c.watch.tas && !self.watching() => self.finder.transport(args),
                "viewer" if args == "close" => {
                    self.close_watch();
                    c.watch.show(false);
                }
                "viewer" if matches!(args, "go" | "save") => {
                    let result = if args == "go" {
                        self.play_from_here()
                    } else {
                        self.save_here()
                    };
                    if !self.watching() {
                        c.watch.show(false);
                        (c.dx, c.dy, c.wheel) = (0., 0., false);
                    }
                    self.answer(c, result);
                }
                "viewer" => self.watch_command(args),
                "rewind" if back => {
                    let was = self.watching();
                    let result = self.rewind_key(c);
                    if self.watching() {
                        c.open_viewer();
                    } else if was {
                        c.watch.show(false);
                    }
                    if let Some(result) = result.transpose() {
                        self.answer(c, result);
                    }
                }
                "savepos" | "loadpos" | "rewind" | "sl_save" | "sl_load" | "sl_goto"
                | "sl_next" | "sl_prev" | "sl_first" | "sl_last" | "sl_del" | "sl_delall" => {
                    let epoch = self.hud_revision;
                    let result = if cmd == "rewind" {
                        self.rewind(args)
                    } else {
                        self.save_command(cmd, args, c.down("+sl_hold"))
                    };
                    // Moved: an older mouse step or wheel jump belongs to the past.
                    if self.hud_revision != epoch {
                        self.reset_strafe();
                        c.dx = 0.;
                        c.dy = 0.;
                        c.wheel = false;
                    }
                    self.answer(c, result);
                }
                "course" if self.course.is_some() => c.log(&self.course_label),
                "course" => c.log("No practice course on this map."),
                "main" | "stage" | "bonus" => {
                    let n = args.parse::<usize>().unwrap_or(0);
                    let result = match cmd {
                        "main" => self.place(0, 1, false),
                        "stage" => self.place(0, n, true),
                        "bonus" if n > 0 => self.place(n, 1, true),
                        _ => Err("Use bonus <number>".into()),
                    };
                    match result {
                        Ok(()) => c.log(&self.course_label),
                        Err(e) => c.log(&e.to_string()),
                    }
                }
                "spots" | "spot"
                    if self.camera.is_none() && self.course.is_none() && self.surf.is_none() =>
                {
                    c.log("Course cameras are available in preview mode only.")
                }
                "spots" => {
                    for (i, (name, _, _)) in self.points.iter().enumerate() {
                        if name
                            .to_ascii_lowercase()
                            .contains(&args.to_ascii_lowercase())
                        {
                            c.log(&format!("{i}: {name}"));
                        }
                    }
                    c.log("spot <number> to move, R to return to the entrance");
                }
                "spot" => {
                    if let Some((label, pos, angles)) =
                        args.parse::<usize>().ok().and_then(|i| self.points.get(i))
                    {
                        if let Some(course) = &mut self.course {
                            course.reset();
                            course.at_best(Kind::Practice);
                            self.noclip = true;
                        }
                        if let Some(world) = &mut self.surf {
                            world.restart();
                        }
                        self.player = Player {
                            pos: *pos,
                            pitch: angles[0].clamp(-89., 89.),
                            yaw: angles[1],
                            eye: 64.,
                            ..Default::default()
                        };
                        self.prev = self.player;
                        c.log(&format!("Camera: {label}"));
                        self.reset_strafe();
                        self.ramp = [0.; 3];
                        self.reset_readouts(None);
                        self.hud_revision = self.hud_revision.wrapping_add(1);
                        self.clear_rewind();
                        self.new_line();
                    } else {
                        c.log("Use spots [filter], then spot <number>");
                    }
                }
                "reload_timer" if self.course.is_none() && !c.level.is_empty() => {
                    self.change = Some(c.level.clone());
                    self.quit = true;
                }
                "map" if !args.eq_ignore_ascii_case(&c.level) || changing_arena(c) => {
                    match crate::maps::name(args) {
                        Ok(name) => {
                            self.change = Some(name);
                            self.quit = true;
                        }
                        Err(e) if c.picker.launch => {
                            c.refresh_maps();
                            c.load_failed(&e.to_string());
                        }
                        Err(e) => c.log(&e.to_string()),
                    }
                }
                "map" | "restart" => {
                    self.restart();
                    c.log(&format!("{}   /   restart", c.level));
                }
                "quit" => self.quit = true,
                "noclip" if self.camera.is_some() => {
                    c.log("Render preview: free flight only. R returns to spawn.")
                }
                "noclip" => {
                    self.noclip = !self.noclip;
                    self.new_line();
                    self.reset_strafe();
                    self.ramp = [0.; 3];
                    self.hud_revision = self.hud_revision.wrapping_add(1);
                    if let Some(course) = &mut self.course {
                        course.reset();
                        course.at_best(Kind::Practice);
                        course.write_label(&mut self.course_label);
                    }
                    c.log(if self.noclip {
                        "noclip on"
                    } else {
                        "noclip off"
                    });
                }
                "getpos" | "viewpos" => {
                    let [x, y, z] = p.pos;
                    let (pitch, yaw) = (p.pitch, p.yaw);
                    c.log(&format!(
                        "setpos {x} {y} {z}; setang {pitch} {yaw} 0 // eye +{}",
                        p.eye
                    ));
                }
                "setpos" if good && a.len() == 3 => {
                    self.reset_strafe();
                    self.ramp = [0.; 3];
                    self.hud_revision = self.hud_revision.wrapping_add(1);
                    self.clear_rewind();
                    self.new_line();
                    if let Some(course) = &mut self.course {
                        course.reset();
                        course.at_best(Kind::Practice);
                        course.write_label(&mut self.course_label);
                    }
                    p.pos.copy_from_slice(a);
                    p.vel = [0.; 3];
                    p.grounded = 0;
                    let delta = add(p.pos, scale(self.player.pos, -1.));
                    self.prev = self.player;
                    self.player = p;
                    self.clear_board();
                    self.update_anchor(dot(delta, delta).sqrt() > 512.);
                    self.prev = p;
                }
                "setang" if good && (2..=3).contains(&a.len()) => {
                    self.reset_strafe();
                    self.player.pitch = a[0].clamp(-89., 89.);
                    self.player.yaw = a[1] % 360.;
                }
                "run_keep" => {
                    let done = self.record_keep();
                    c.log(&done.unwrap_or_else(|e| format!("error: {e}")));
                }
                "perf" => c.log(if self.perf.is_empty() {
                    "No complete sample yet"
                } else {
                    &self.perf
                }),
                "screenshot" => {
                    self.shot = true;
                    if !args.is_empty()
                        && args.len() < 64
                        && args
                            .chars()
                            .all(|a| a.is_ascii_alphanumeric() || a == '_' || a == '-')
                    {
                        self.shotname = Some(args.to_string())
                    }
                }
                _ => c.log("Expected finite coordinates: setpos x y z / setang pitch yaw"),
            }
            if wosnext::SURF_TRIAL && self.hud_revision != revision {
                // A placement must not inherit taps from the previous pose.
                self.discard_taps(c);
            }
        }
    }

    fn discard_taps(&mut self, c: &mut Console) {
        c.taps = [false; 3];
    }

    // A save hold may begin and end entirely between simulation ticks. Keep
    // genuinely held owners, but don't fire a completed tap on resume.
    pub(crate) fn discard_parked_taps(&mut self, c: &mut Console) {
        if self.saves.held() && c.down("+sl_hold") {
            self.discard_taps(c);
        }
    }

    /// On the screen for a moment, and in the console.
    fn answer(&mut self, c: &mut Console, result: Result<String>) {
        match result {
            Ok(msg) => {
                self.saves.say(&msg, false);
                // A save is logged once it is on the disk.
                if !msg.starts_with(saves::SAVING) {
                    c.log(&msg);
                }
            }
            Err(e) => {
                let e = e.to_string();
                self.saves.say(&e, true);
                c.log(&format!("error: {e}"));
            }
        }
    }
    /// The player quits or takes another map: the run is given up.
    pub fn leave_map(&mut self) {
        self.finder = Default::default();
        self.record.stop(self.ticks);
    }
    /// A placement, map restart or noclip: a new line and a new recording.
    fn new_line(&mut self) {
        self.saves.new_line();
        self.record.stop(self.ticks);
    }
    pub fn look(&mut self, c: &mut Console) {
        if self.watching() {
            let [sensitivity, yaw, pitch] = look_settings(c);
            let turn = [c.dy * sensitivity * pitch, -c.dx * sensitivity * yaw];
            self.watch_look(turn);
            (c.dx, c.dy) = (0., 0.);
            return;
        }
        if self.finder.observing() {
            let [s, y, p] = look_settings(c);
            self.finder.look([c.dy * s * p, -c.dx * s * y]);
            (c.dx, c.dy) = (0., 0.);
            return;
        }
        if self.parked(c) {
            c.dx = 0.;
            c.dy = 0.;
            return;
        }
        turn(&mut self.player, [c.dx, c.dy], look_settings(c));
        c.dx = 0.;
        c.dy = 0.;
    }
    #[cfg(test)]
    pub fn tick(&mut self, c: &mut Console) {
        self.tick_with_view(c);
    }
    /// Sample the actual movement view. `prev` is render history and may
    /// already have been replaced by the landing pose on a teleport tick.
    pub fn tick_with_view(&mut self, c: &mut Console) -> Option<[f32; 2]> {
        // Sample once, even if this interval is parked or belongs to a camera.
        let [jump_tap, duck_tap, walk_tap] = std::mem::take(&mut c.taps);
        self.local_consent(c);
        if self.watching() || self.parked(c) {
            return None;
        }
        self.record_boundary();
        #[cfg(feature = "rooms")]
        if self.noclip
            || self.cup_restart == 0 && self.cup_last.is_some_and(|last| last != self.cup_state())
        {
            self.cup_moved = true;
        }
        // Keep the real clock running. Camera input never drives the player.
        let observing = self.finder.observing();
        let held = |k: &str| (!observing && c.down(k)) as i32;
        let dt = self.cmd.dt;
        let key_turn = if observing { 0. } else { c.turning() * dt };
        self.player.yaw = (self.player.yaw + key_turn) % 360.;
        let pad = crate::input::Settings::read(c);
        let mut pad_turn = [0.; 2];
        if !observing && !c.chase.orbiting() {
            let [turn, tilt] = self.gamepad.look(&pad, dt);
            if turn != 0. || tilt != 0. {
                let pitch = self.player.pitch;
                self.player.yaw = (self.player.yaw + turn) % 360.;
                self.player.pitch = (pitch + tilt).clamp(-89., 89.);
                pad_turn = [turn, self.player.pitch - pitch];
            }
        }
        let [strafe, back] = if observing {
            [0.; 2]
        } else {
            let fall = c.num("sv_gravity") * dt;
            let free = self.noclip || self.camera.is_some();
            self.gamepad
                .movement(&pad, &self.player, &self.prev, fall, free)
        };
        let forward_speed = c.num("cl_forwardspeed");
        let back_speed = c.num("cl_backspeed");
        let forward = held("+forward") as f32 * forward_speed - held("+back") as f32 * back_speed;
        let side = (held("+moveright") - held("+moveleft")) as f32;
        let cmd = Cmd {
            dt,
            forward: (forward - back * if back > 0. { back_speed } else { forward_speed })
                .clamp(-back_speed, forward_speed),
            side: (side + strafe).clamp(-1., 1.) * c.num("cl_sidespeed"),
            up: (held("+moveup") - held("+movedown")) as f32 * 450.,
            jump: i32::from(!observing && (c.down("+jump") || c.wheel || jump_tap)),
            duck: i32::from(!observing && (c.down("+duck") || duck_tap)),
            walk: i32::from(!observing && (c.down("+speed") || walk_tap)),
            noclip: self.noclip as i32,
            version: if wosnext::SURF_TRIAL { 25 } else { 24 },
            gravity: c.num("sv_gravity"),
            airaccelerate: c.num("sv_airaccelerate"),
            accelerate: c.num("sv_accelerate"),
            friction: c.num("sv_friction"),
            stopspeed: c.num("sv_stopspeed"),
            maxspeed: c.num("sv_maxspeed"),
            maxvelocity: self
                .course
                .as_ref()
                .map_or_else(|| c.num("sv_maxvelocity"), |course| course.max_velocity()),
            noclipspeed: c.num("pm_noclipspeed"),
        };
        c.wheel = false;
        #[cfg(feature = "rooms")]
        if c.combat.is_some() {
            // Sample the same keyboard, pad and look as free surf. Combat
            // predicts this command separately, never opening a timed attempt.
            self.cmd = Cmd {
                forward: cmd.forward.clamp(-450., 450.),
                side: cmd.side.clamp(-450., 450.),
                jump: cmd.jump,
                duck: cmd.duck,
                walk: cmd.walk,
                ..Cmd::native_defaults()
            };
            self.gamepad.turned(pad_turn);
            return Some([self.player.pitch, self.player.yaw]);
        }
        // Other rules, or slow motion: a try like that has no time.
        if let Some(course) = &mut self.course
            && RULES.iter().any(|k| !c.standard(k))
        {
            course.at_best(Kind::Practice);
            #[cfg(feature = "rooms")]
            {
                self.cup_moved = true;
            }
        }
        if !wosnext::SURF_TRIAL {
            self.record_tick(&cmd, c);
        }
        let view = [self.player.pitch, self.player.yaw];
        #[cfg(feature = "rooms")]
        {
            self.cup_view = Some(view);
        }
        let teleports = self.player.teleports;
        // Keep the launch command intact. Only the live digital input for
        // subsequent ticks changes; stick axes and replay commands do not.
        if self.step_observed(cmd, None, c.on("hud_energy_ref")) && c.on("run_prestrafe") {
            c.release_forward();
        }
        self.trail();
        if !wosnext::SURF_TRIAL {
            self.record_result(c);
        }
        #[cfg(feature = "rooms")]
        {
            self.cup_last = Some(self.cup_state());
        }
        let stayed = self.player.teleports == teleports;
        self.live_turn = Some(if stayed { key_turn } else { 0. });
        self.gamepad.turned(if stayed { pad_turn } else { [0.; 2] });
        Some(view)
    }
    pub fn step(&mut self, cmd: Cmd) {
        self.step_observed(cmd, None, false);
    }
    /// Returns true on the first accepted jump of this main or stage attempt.
    pub(crate) fn step_observed(
        &mut self,
        cmd: Cmd,
        before: Option<&mut Player>,
        jump_ref: bool,
    ) -> bool {
        self.live_turn = None;
        self.cmd = cmd;
        self.prev = self.player;
        self.ticks += 1;
        self.hud_revision = self.hud_revision.wrapping_add(1);
        // Only the renderer preview has a free camera. All player modes,
        // including noclip, go through the same Surf command integration.
        if self.camera.is_some() {
            let p = &mut self.player;
            let (sp, cp) = p.pitch.to_radians().sin_cos();
            let (sy, cy) = p.yaw.to_radians().sin_cos();
            let forward = scale([cp * cy, cp * sy, -sp], cmd.forward / 450.);
            let right = scale([sy, -cy, 0.], cmd.side / 450.);
            let mut wish = add(forward, right);
            wish[2] += cmd.up / 450. + (cmd.jump - cmd.duck) as f32;
            let speed = cmd.maxspeed * cmd.noclipspeed * if cmd.walk != 0 { 3. } else { 1. };
            p.vel = scale(wish, speed / dot(wish, wish).sqrt().max(1.));
            p.pos = add(p.pos, scale(p.vel, cmd.dt));
            if let Some(out) = before {
                *out = *p;
            }
            return false;
        }
        let jumped = if let Some(world) = &mut self.surf {
            let jumped = world.step(&mut self.player, cmd, before) && cmd.noclip == 0;
            if let Some(course) = self.course.as_mut().filter(|_| cmd.noclip == 0) {
                let first = jumped && course.first_jump(self.prev.pos);
                course.tick(&self.prev, &self.player, cmd.dt);
                first
            } else {
                jumped
            }
        } else {
            // Game owns the active native map until a switch or drop.
            unsafe {
                wosnext::simulation::step(&mut self.player, &cmd, self.course.as_mut(), before)
            }
        };
        let first_jump =
            jumped && (self.course.is_some() || !std::mem::replace(&mut self.free_jumped, true));
        let p = self.player;
        let dt = self.cmd.dt;
        // Landing in a start zone can re-arm both clocks as clean. Apply the
        // trial's practice floor after that transition, including on a rewind.
        if wosnext::SURF_TRIAL
            && let Some(course) = &mut self.course
        {
            course.at_best(Kind::Practice);
        }
        if cmd.noclip == 0
            && let Some(course) = &self.course
        {
            course.write_label(&mut self.course_label);
        }
        // HUD_EnergyRef: a large discontinuity starts a new local zero;
        // short landmark seams must keep the previous jump reference.
        let delta = add(p.pos, scale(self.prev.pos, -1.));
        let displaced = dot(delta, delta) > 512. * 512.;
        self.update_anchor(displaced);
        let zero = self.energy_ref(jump_ref);
        let energy = p.mechanical_energy(cmd.gravity);
        let warp = p.teleports != self.prev.teleports;
        self.warped = warp;
        let was_riding = self.last_contact.is_some() && self.prev.grounded == 0;
        if p.boarding != 0 {
            self.last_contact = Some(self.ticks);
        } else if self
            .last_contact
            .is_some_and(|tick| warp || displaced || (self.ticks - tick) as f32 * dt > 0.08)
        {
            // Board_LineBroke ends the hold immediately. Before the edge,
            // grounded takes priority over a held ramp (no open ride level).
            let level = self.valid_ride.then_some(energy);
            self.leave = Some((
                self.time(),
                self.speed(),
                level.zip(zero).map(|(e, z)| e - z),
                level,
            ));
            self.last_contact = None;
        }
        // Board_Frame reads the old segment on the leave edge, then voids
        // a continuous ride displaced over 512 units before the next sample.
        self.valid_ride = self.last_contact.is_some()
            && p.grounded == 0
            && (!was_riding || (self.valid_ride && !displaced));
        if warp {
            self.reset_strafe();
            self.ramp = [0.; 3];
            self.prev = p;
        }
        if p.normal != [0.; 3] {
            self.ramp = p.normal;
            let v = p.incoming;
            let speed = dot(v, v).sqrt().max(0.001);
            let into = dot(v, p.normal).abs();
            let d = (into / speed).min(1.);
            let kept = (1. - d * d).sqrt();
            let loss = d * d / (1. + kept);
            let angle = d.acos().to_degrees();
            let factor = (speed / 1500.).sqrt().max(1.);
            let grade = [(0.005, 85.), (0.015, 80.), (0.030, 75.), (0.050, 60.)]
                .iter()
                .position(|&(limit, min)| loss <= limit * factor && angle >= min)
                .unwrap_or(4);
            if speed >= 100. && into >= 25. {
                // Board_StepE restores the energy clipped on this contact,
                // evaluated at the same feet position as the outgoing reading.
                let cost = into * into / (2. * cmd.gravity);
                self.board = Some(Board {
                    at: self.time(),
                    grade,
                    kept: kept * 100.,
                    loss: speed * loss,
                    cost,
                    angle,
                    horizontal: (v[0] * v[0] + v[1] * v[1]).sqrt(),
                    energy: zero.map(|z| energy + cost - z),
                    absolute_energy: energy + cost,
                });
            }
        }
        first_jump
    }
    pub(crate) fn board_normal(&self) -> Option<V> {
        (self.ramp != [0.; 3]).then_some(self.ramp)
    }
    pub(crate) fn ramp_normal(&self) -> Option<V> {
        if let Some(normal) = self.watched_normal() {
            return normal;
        }
        if self.noclip || self.camera.is_some() || self.player.boarding == 0 {
            return None;
        }
        let n = if let Some(world) = &self.surf {
            world.ramp_normal
        } else {
            let mut n = [0.; 3];
            // This game owns the active mover. Read only the current plane;
            // the board normal in the recorded Player is latched on entry.
            unsafe { motion_ramp_normal(n.as_mut_ptr()) };
            n
        };
        (dot(n, n) > 0.9).then_some(n)
    }
    pub(crate) fn strafe_input(&self, c: &Console) -> [f32; 2] {
        let movement = [self.cmd.forward, self.cmd.side];
        if movement != [0.; 2] || self.live_turn.is_none() || c.captured() {
            return movement;
        }
        // HUD_WishDir: bridge an empty command with held movement (never turn) keys.
        let axis = |a, b| (c.down(a) as i32 - c.down(b) as i32) as f32;
        [axis("+forward", "+back"), axis("+moveright", "+moveleft")]
    }
    fn turn_held(&self, c: &Console) -> bool {
        let turn = self.live_turn.unwrap_or_default();
        turn != 0.
            && !c.captured()
            && c.down("+left") == (turn > 0.)
            && c.down("+right") == (turn < 0.)
    }
    pub(crate) fn release_turn(&mut self, c: &Console) {
        // Do not revive the previous increment on a release/re-press within one tick.
        if !self.turn_held(c) {
            self.live_turn = self.live_turn.map(|_| 0.);
        }
    }
    /// A new tick: the picture has caught up with the last one's turn. If this
    /// tick is held back, nothing is left over to swing the view with.
    pub(crate) fn turn_done(&mut self) {
        self.gamepad.turned([0.; 2]);
        self.live_turn = self.live_turn.map(|_| 0.);
    }
    pub(crate) fn render_yaw(&self, c: &Console, alpha: f32) -> f32 {
        // The command already committed the whole turn. Interpolate only that
        // contribution, never mouse samples, teleports or recorded angles.
        let mut yaw = self.player.yaw;
        let rest = 1. - alpha.clamp(0., 1.);
        if self.turn_held(c) {
            yaw = (yaw - self.live_turn.unwrap_or_default() * rest) % 360.;
        }
        // The stick turns in ticks too, and would shake on a faster screen.
        let behind = self.gamepad.behind()[0];
        if behind != 0. {
            yaw = (yaw - behind * rest) % 360.;
        }
        yaw
    }
    /// The same for looking up and down. Only a stick does that in ticks.
    pub(crate) fn render_pitch(&self, alpha: f32) -> f32 {
        self.player.pitch - self.gamepad.behind()[1] * (1. - alpha.clamp(0., 1.))
    }
    /// The right stick where there is no player to turn: replays, the line
    /// viewer and the orbit. False if it is the player's own view.
    pub(crate) fn pad_camera(&mut self, c: &mut Console, [yaw, pitch]: [f32; 2]) -> bool {
        if self.watching() {
            self.watch_look([pitch, yaw]);
        } else if self.finder.observing() {
            self.finder.look([pitch, yaw]);
        } else if c.chase.orbiting() {
            c.chase.orbit([-yaw, pitch], [1.; 3]);
        } else {
            return false;
        }
        true
    }
    /// Where the player stands, between the last two ticks.
    pub(crate) fn feet(&self, alpha: f32) -> V {
        add(
            scale(self.prev.pos, 1. - alpha),
            scale(self.player.pos, alpha),
        )
    }
    pub(crate) fn eye_height(&self, alpha: f32) -> f32 {
        self.prev.eye + (self.player.eye - self.prev.eye) * alpha
    }
    pub fn view(&self, c: &Console, alpha: f32, t: f32) -> View {
        let mut eye = self.feet(alpha);
        eye[2] += self.eye_height(alpha);
        let own = watch::Camera {
            eye,
            pitch: self.render_pitch(alpha),
            yaw: self.render_yaw(c, alpha),
        };
        let watch::Camera { eye, pitch, yaw } = self.watch_view().unwrap_or(own);
        View {
            eye,
            pitch,
            yaw,
            roll: 0.,
            fov: c.num("fov"),
            t,
            wire: c.on("r_wireframe"),
            bright: c.on("r_fullbright"),
            specular: c.on("mat_specular"),
            vsync: c.on("vid_vsync"),
            lock: c.on("r_lockpvs"),
            world: c.on("r_drawworld"),
            props: c.on("r_drawentities"),
            particles: c.on("r_drawparticles"),
            flat_cubes: !c.on("r_cubeparallax"),
            flat_water: !c.on("r_waterreflect"),
            all_water: c.num("r_waterreflect") >= 2.,
            water_rate: c.num("r_waterrate"),
        }
    }
}

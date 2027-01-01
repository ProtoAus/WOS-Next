// SPDX-License-Identifier: GPL-2.0-or-later
//! The worker prepares immutable map data. Only the SDL thread owns the live
//! scene, input, GPU objects and the single native collision world.
use crate::{
    console::Console,
    course::Course,
    input::Gamepad,
    maps,
    pack::*,
    play::{Game, Spawn, surf::Surf},
    scene::{Scene, V},
    video::Video,
};
use std::{thread, time::Duration};
#[cfg(test)]
mod survey;

// CLI launches and interactive switches must agree about which maps can
// use native collision, including explicit preview on a known course.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Preview,
    Surf,
    Hallway,
    Practice,
}
impl Mode {
    pub fn native(self) -> bool {
        matches!(self, Self::Hallway | Self::Practice)
    }
    pub fn for_play(self, level: &str) -> Self {
        if self == Self::Practice
            && level.eq_ignore_ascii_case("surf_null")
            && maps::compat::local_revision(&crate::paths::course_maps("surf_null"), level)
        {
            Self::Surf
        } else {
            self
        }
    }
    pub fn select(level: &str, preview: bool, practice: bool) -> Result<Self> {
        check(!preview || !practice, "choose --practice or --preview")?;
        let known = maps::compat::course(level);
        check(
            !practice || known,
            "no reviewed practice profile; omit --practice for free play",
        )?;
        Ok(if preview {
            Self::Preview
        } else if !known {
            Self::Surf
        } else if level == "surf_anubis" && !practice {
            Self::Hallway
        } else {
            Self::Practice
        })
    }
}

pub struct Start {
    pub practice: bool,
    pub zone_id: Option<[u8; 32]>,
    camera: Option<(V, V)>,
    surf: Option<Box<Surf>>,
    crash_map: Option<Box<crate::play::surf::Hulls>>,
    points: Vec<(String, V, V)>,
    course: Option<Course>,
    warning: Option<String>,
}
impl Start {
    pub fn read(files: &Files, level: &str, mode: Mode, live_anubis: bool) -> Result<Self> {
        if level.is_empty() {
            return Ok(Self {
                practice: false,
                zone_id: None,
                surf: None,
                crash_map: None,
                camera: Some(([0.; 3], [0.; 3])),
                points: vec![],
                course: None,
                warning: None,
            });
        }
        let practice = mode == Mode::Practice;
        let surf = if mode == Mode::Surf {
            let world = Surf::read(files)?;
            preview_cluster(files, world.spawn.pos)?;
            Some(Box::new(world))
        } else {
            None
        };
        let camera = if mode == Mode::Preview {
            let (pos, angles) = maps::spawn(files)?;
            preview_cluster(files, pos)?;
            Some((pos, angles))
        } else {
            None
        };
        let points = if mode != Mode::Hallway || live_anubis {
            maps::viewpoints(files)?
        } else {
            vec![]
        };
        let mut warning = None;
        let mut zone_id = None;
        let course = if practice || live_anubis {
            let courses = crate::paths::course_maps(level);
            match Course::load(&courses, level).and_then(|course| {
                course.validate_targets(&points)?;
                check(
                    course.restart_target(0, 1).is_some(),
                    "missing course start",
                )?;
                Ok(course)
            }) {
                Ok(course) => Some(course),
                Err(_)
                    if !courses
                        .join(format!("zones/local/{level}.json"))
                        .try_exists()? =>
                {
                    warning = Some(format!(
                        "Untimed: no maps/zones/local/{level}.json installed."
                    ));
                    None
                }
                Err(err) if !practice => {
                    warning = Some(format!("Timer unavailable: {err}"));
                    None
                }
                Err(err) => return Err(err),
            }
        } else if surf.is_some() {
            // The local BSP mover isn't the replay checker. Never extend the
            // published list of verified maps on the strength of a zone file.
            let id = level.to_ascii_lowercase();
            let root = crate::paths::course_maps(&id);
            match Course::local_identified(&root, &id) {
                Ok((course, zone)) => {
                    zone_id = Some(zone);
                    warning = Some("Local timer. Next replay submissions require a matching server build. R retry, main, stage <n>, bonus <n>.".into());
                    Some(course)
                }
                Err(e) => {
                    warning = Some(
                        if e.downcast_ref::<std::io::Error>()
                            .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                        {
                            "Free play: no zones installed. R returns to spawn.".into()
                        } else {
                            format!("Free play: timer unavailable ({e}). R returns to spawn.")
                        },
                    );
                    None
                }
            }
        } else {
            None
        };
        Ok(Self {
            practice,
            zone_id,
            camera,
            surf,
            crash_map: if mode.native() {
                Surf::scenery(files)
                    .map_err(|e| eprintln!("No crash scenery: {e}"))
                    .ok()
            } else {
                None
            },
            points,
            course,
            warning,
        })
    }
    pub fn stage(&self, bsp: Vec<u8>) -> Result<Spawn> {
        if let Some(world) = &self.surf {
            return Ok(Spawn::local(world.spawn));
        }
        Spawn::prepare(bsp, self.camera)
    }
    pub fn spawn(self, spawn: Spawn, c: &mut Console) -> Game {
        let mut g = Game::spawn(spawn);
        if let Some(world) = self.surf {
            g.begin_surf(world);
        }
        g.crash_map = self.crash_map;
        g.points = self.points;
        if let Some(mut course) = self.course {
            if self.practice {
                course.reset(); // main start and its destination were checked in read()
            }
            g.cmd.maxvelocity = course.max_velocity();
            course.write_label(&mut g.course_label);
            g.course = Some(course);
            if self.practice || g.surf.is_some() {
                g.restart();
            }
            c.log(&g.course_label);
        }
        if let Some(msg) = self.warning {
            c.log(&msg);
        }
        // A map name alone cannot distinguish free play from --preview.
        if self.camera.is_some() {
            c.log("Map preview: WASD fly, Space up, Ctrl down, Shift fast. Type maps, then map <name>.");
        } else if !c.level.is_empty() {
            c.log("WASD move   SPACE jump   CTRL duck   V noclip   R restart   F9 shot   F10 quit");
        }
        g
    }
}

// Check the first render's BSP traversal before committing the GPU scene.
fn preview_cluster(files: &Files, mut pos: V) -> Result<i32> {
    pos[2] += crate::play::PREVIEW_EYE;
    crate::scene::cluster(files, pos)
}

#[test]
fn launch_and_switch_modes() {
    use Mode::*;
    assert_eq!(Mode::select("surf_anubis", false, false).unwrap(), Hallway);
    assert_eq!(Mode::select("surf_anubis", true, false).unwrap(), Preview);
    assert_eq!(Mode::select("surf_anubis", false, true).unwrap(), Practice);
    assert_eq!(Mode::select("surf_null", false, false).unwrap(), Practice);
    for id in [
        "surf_kitsune",
        "SuRf_unknown",
        "new_map",
        "ahop_arena",
        "bhop_start",
        "df_test",
    ] {
        assert_eq!(Mode::select(id, false, false).unwrap(), Surf);
        assert_eq!(Mode::select(id, true, false).unwrap(), Preview);
        assert!(Mode::select(id, false, true).is_err());
    }
    assert!(Mode::select("surf_garden", true, true).is_err());
}

#[test]
fn preview_validates_selected_camera_before_staging() {
    // Origin z=12: the preview eye must cross this horizontal split,
    // but the feet and a zero-vector placeholder must not.
    let mut plane = vec![0; 20];
    plane[8..12].copy_from_slice(&1f32.to_le_bytes());
    plane[12..16].copy_from_slice(&70f32.to_le_bytes());
    let mut root = vec![0; 32];
    root[4..8].copy_from_slice(&(-2i32).to_le_bytes());
    root[8..12].copy_from_slice(&(-1i32).to_le_bytes());
    let mut f = Files::from([
        ("0".into(), b"{\n\"classname\" \"worldspawn\"\n}\n{\n\"classname\" \"info_player_start\"\n\"origin\" \"-4 10 12\"\n}\n".to_vec()),
        ("1".into(), plane),
        ("5".into(), root),
        ("10".into(), vec![0; 64]),
    ]);
    let read = |files: &Files| Start::read(files, "preview_sample", Mode::Preview, false);
    let preview = read(&f).unwrap();
    let mut c = Console::new("preview_sample", false);
    let spawn = preview.stage(vec![]).unwrap();
    let _game = preview.spawn(spawn, &mut c);
    assert!(c.lines.iter().any(|s| s.contains("WASD fly")));
    assert!(!c.lines.iter().any(|s| s.contains("SPACE jump")));
    f.get_mut("10").unwrap().truncate(32); // only the feet's leaf remains
    assert!(read(&f).is_err());
    for bad in [1i32, 0] {
        // missing node or cycle in the eye branch
        f.get_mut("5").unwrap()[4..8].copy_from_slice(&bad.to_le_bytes());
        assert!(read(&f).is_err());
    }
    f.get_mut("5").unwrap()[4..8].copy_from_slice(&(-1i32).to_le_bytes());
    assert!(read(&f).is_ok());
}

pub struct Prepared {
    pub start: Start,
    pub scene: Scene,
    pub files: Files,
    pub report: String,
    pub identity: [u8; 32],
    bsp: Vec<u8>,
}
impl Prepared {
    fn load(level: &str, preview: bool, force_practice: bool, directory: bool) -> Result<Self> {
        let mode = Mode::select(level, preview, force_practice)?.for_play(level);
        check(
            !wosnext::SURF_TRIAL || mode == Mode::Practice,
            "enhanced practice requires a reviewed native map revision",
        )?;
        let mut identity = [0; 32];
        let (mut files, bsp) = maps::load_identified(
            level,
            mode.native(),
            mode == Mode::Surf,
            (directory || mode == Mode::Surf).then_some(&mut identity),
        )?;
        let start = Start::read(&files, level, mode, mode == Mode::Hallway)?;
        let mut scene = Scene::load(&files)?;
        if let Some(course) = &start.course {
            scene.prepare_zones(&files, course);
        }
        let report = maps::report(level, &files, &scene);
        files.retain(|k, _| matches!(k.as_str(), "1" | "5" | "10" | "@version"));
        Ok(Self {
            start,
            scene,
            files,
            report,
            identity,
            bsp,
        })
    }
}

// No movement, held inputs or wall-clock catch-up across the loading screen.
// Honour close and F10 even if a large map is still being prepared.
pub fn quit_requested(gpu: &Video, gamepad: &mut Gamepad) -> bool {
    for _ in 0..16384 {
        let Some(e) = gpu.event() else { break };
        if crate::input::while_loading(gamepad, &e) {
            return true;
        }
    }
    false
}
#[allow(clippy::too_many_arguments)]
pub fn prepare(
    gpu: &mut Video,
    gamepad: &mut Gamepad,
    level: &str,
    preview: bool,
    practice: bool,
    directory: bool,
    #[cfg(feature = "rooms")] admit: impl FnOnce([u8; 32]) -> Result<()>,
) -> Result<Option<(Prepared, Spawn)>> {
    gamepad.release();
    let next = thread::scope(|scope| -> Result<Option<Prepared>> {
        let load =
            || Prepared::load(level, preview, practice, directory).map_err(|e| e.to_string());
        let Ok(handle) = thread::Builder::new()
            .name("wos-level".into())
            .spawn_scoped(scope, load)
        else {
            return Ok(Some(load()?));
        };
        let mut close = false;
        while !handle.is_finished() {
            close |= quit_requested(gpu, gamepad);
            thread::sleep(Duration::from_millis(8));
        }
        let result = handle.join().map_err(|_| "map loader failed")?;
        if close || quit_requested(gpu, gamepad) {
            return Ok(None);
        }
        Ok(Some(result?))
    })?;
    let Some(mut map) = next else { return Ok(None) };
    // Neither stage is allowed to invalidate the old scene on failure.
    let spawn = map.start.stage(std::mem::take(&mut map.bsp))?;
    #[cfg(feature = "rooms")]
    if directory {
        admit(map.identity)?
    }
    if quit_requested(gpu, gamepad) {
        return Ok(None);
    }
    gpu.replace(&mut map.scene)?;
    Ok(Some((map, spawn)))
}

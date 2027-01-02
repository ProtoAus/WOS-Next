// SPDX-License-Identifier: GPL-2.0-or-later
mod audio;
mod capture;
mod console;
#[cfg(feature = "goose")]
mod goose;
mod input;
#[path = "../tools/surflab/src/desktop.rs"]
mod labworker;
// Same module paths used when compiling the standalone SurfLab tool.
use labworker::{adviser, atlas, contact, cutoff, landmarks, search, sim};
#[cfg(feature = "rooms")]
mod combat;
mod loading;
mod maps;
mod material;
#[cfg(feature = "menu-web")]
mod menu_web;
mod mounts;
#[cfg(all(feature = "rooms", feature = "menu-web"))]
mod official;
mod online;
mod pace;
mod pack;
mod paths;
mod photos;
mod play;
mod replay;
mod rider;
mod scene;
mod sender;
#[cfg(feature = "shadow")]
mod shadow;
#[cfg(feature = "rooms")]
mod social;
#[cfg(feature = "rooms")]
mod spectator;
mod telemetry;
#[cfg(feature = "rooms")]
mod tournament;
mod transition;
mod ui;
#[cfg(all(feature = "rooms", feature = "menu-web"))]
mod update;
mod video;
mod zstd;
use crate::{console::Console, pack::*, replay::Replay, scene::Scene, video::Video};
use std::{
    fs,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use wosnext::course;
fn opt<'a>(args: &'a [String], k: &str) -> Option<&'a str> {
    args.iter()
        .position(|x| x == k)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}
fn stats(timings: &[f64]) -> String {
    if timings.is_empty() {
        return "no frames".into();
    }
    let mut sorted = timings.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let mut result = format!(
        "{} frames | {:.0} fps",
        n,
        1000. * n as f64 / sorted.iter().sum::<f64>()
    );
    for (label, q) in [("median", 0.5), ("p95", 0.95), ("p99", 0.99), ("worst", 1.)] {
        result += &format!(
            " | {label} {:.3} ms",
            sorted[((n - 1) as f64 * q).round() as usize]
        );
    }
    result
}
// The trial executable has a closed argument list, before any worker,
// recording, profile or room options can be interpreted.
fn trial_args(args: &[String]) -> Result<Vec<String>> {
    let (name, settings) = match args {
        [] => ("surf_anubis", "--factory"),
        [name] => (name.as_str(), "--factory"),
        [flag, name] if flag == "--practice" => (name.as_str(), "--no-log"),
        _ => return Err("use ./wosnext --practice [reviewed map name] only".into()),
    };
    let map = wosnext::commands::Map::named(maps::stem(name))
        .ok_or("enhanced practice needs a reviewed map name; try ./wosnext --standard")?
        .name;
    Ok(["--map", map, "--offline", "--practice", settings]
        .map(String::from)
        .into())
}

#[test]
fn trial_only_accepts_pinned_maps() {
    let expected = [
        "--map",
        "surf_anubis",
        "--offline",
        "--practice",
        "--factory",
    ];
    assert_eq!(trial_args(&[]).unwrap(), expected);
    for name in wosnext::commands::MAPS.iter().map(|m| m.name) {
        assert_eq!(trial_args(&[name.to_owned()]).unwrap()[1], name);
        assert_eq!(trial_args(&[format!("{name}.BSP")]).unwrap()[1], name);
        assert_eq!(
            trial_args(&["--practice".into(), name.into()]).unwrap(),
            ["--map", name, "--offline", "--practice", "--no-log"]
        );
    }
    for name in [
        "--online",
        "--trace",
        "--check-run",
        "--local-job",
        "--surf-worker",
        "../surf_demise.bsp",
        "surf_demise.bsp.bsp",
        "my_map",
    ] {
        assert!(trial_args(&[name.into()]).is_err());
        assert!(trial_args(&["--practice".into(), name.into()]).is_err());
        assert!(trial_args(&["--practice".into(), "surf_anubis".into(), name.into()]).is_err());
        assert!(trial_args(&["surf_anubis".into(), name.into()]).is_err());
    }
}

fn run() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    if args == ["--release"] {
        println!("{}", update::report());
        return Ok(());
    }
    if wosnext::SURF_TRIAL {
        args = trial_args(&args)?;
    } else if args.iter().any(|s| s == "--surf-trial") {
        return Err("use the launcher: ./wosnext --surf-trial [map]".into());
    }
    // Inbox mode: no player config, auto-join, network or GPU initialization.
    if args.first().is_some_and(|s| s.starts_with("--local-job")) {
        return play::local_job::command(&args);
    }
    // Only the isolated solver yields CPU priority, never the renderer.
    #[cfg(target_os = "linux")]
    if matches!(
        args.first().map(String::as_str),
        Some("--surf-worker" | "--surf-local-worker")
    ) {
        unsafe extern "C" {
            fn nice(increment: i32) -> i32;
        }
        // Best effort: a sandbox can deny priority changes.
        unsafe {
            nice(10);
        }
    }
    if let [option, name, stage] = args.as_slice()
        && option == "--surf-worker"
    {
        return play::finder::worker(|memory| {
            labworker::run(std::path::Path::new("."), name, stage, memory)
        });
    }
    paths::init(&mut args)?;
    if args.first().is_some_and(|s| s == "--surf-study") {
        return play::finder::study(&args);
    }
    if args.first().is_some_and(|s| s == "--surf-local-worker") {
        return play::finder::worker(|memory| play::finder::local_worker(&args, memory));
    }
    if args.first().is_some_and(|s| s == "--surf-search") {
        return play::finder::headless(&args);
    }
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    let launched = args.clone();
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    if matches!(update::boot(&args), update::Boot::Again) {
        update::plan(args);
        return Ok(());
    }
    #[cfg(feature = "rooms")]
    let remember = social::auto::configure(&mut args)?;
    let has = |k: &str| args.iter().any(|a| a == k);
    if has("--offline") {
        check(
            !args.iter().any(|a| {
                matches!(
                    a.as_str(),
                    "--online"
                        | "--lobby"
                        | "--lan-lobby"
                        | "--room"
                        | "--lan-room"
                        | "--menu-web"
                        | "--live-session-dir"
                        | "--shadow-dir"
                )
            }),
            "--offline cannot be combined with network options",
        )?;
    }
    #[cfg(feature = "rooms")]
    if has("--forget-online") {
        return social::auto::forget();
    }
    #[cfg(feature = "rooms")]
    if has("--room-version") {
        // The ordinary room launcher can rebuild this binary without shadow.
        // Test the exact capability before opening an operator connection.
        check(
            args.len() == 1
                || (cfg!(feature = "shadow")
                    && (args == ["--room-version", "--require-shadow"]
                        || args == ["--room-version", "--require-live-session"])),
            "use --room-version by itself, or rebuild the shadow desktop",
        )?;
        println!("{}", env!("COURSE_ID"));
        return Ok(());
    }
    #[cfg(feature = "rooms")]
    if has("--check-lan-room")
        || has("--check-lan-lobby")
        || has("--check-online")
        || has("--set-online")
    {
        check(
            args.len() == 2
                && matches!(
                    args[0].as_str(),
                    "--check-lan-room" | "--check-lan-lobby" | "--check-online" | "--set-online"
                )
                && !args[1].starts_with('-'),
            "use --check-online [DIR], --set-online DIR, --check-lan-room DIR or --check-lan-lobby DIR by itself",
        )?;
        return social::check_invitation(&args[1], &args[0]);
    }
    #[cfg(not(feature = "rooms"))]
    check(
        !has("--room")
            && !has("--lan-room")
            && !has("--check-lan-room")
            && !has("--check-lan-lobby")
            && !has("--check-online")
            && !has("--set-online")
            && !has("--forget-online")
            && !has("--online")
            && !has("--room-version")
            && !has("--lobby")
            && !has("--lan-lobby"),
        "use the optional wosnext-rooms build for room options",
    )?;
    let capture = capture::Request::parse(&args)?;
    #[cfg(not(feature = "shadow"))]
    check(
        !has("--shadow-dir") && !has("--live-session-dir"),
        "--shadow-dir and --live-session-dir need the optional shadow build",
    )?;
    #[cfg(feature = "shadow")]
    let shadow_dir = shadow::directory(&args, capture.as_ref())?;
    paths::prepare()?;
    let profile_load = has("--load-profile");
    let threads = if has("--load-threads") {
        opt(&args, "--load-threads")
            .ok_or("missing --load-threads count")?
            .parse::<usize>()?
    } else {
        0
    };
    loading::configure(threads, profile_load)?;
    let _cache_watch = pack::configure_cpu_caches(&args)?;
    let cache_mib = if has("--texture-cache-mib") {
        opt(&args, "--texture-cache-mib")
            .ok_or("missing --texture-cache-mib size")?
            .parse::<usize>()?
    } else {
        128
    };
    check(cache_mib <= 512, "--texture-cache-mib expects 0..512")?;
    if has("--photo-queue") {
        return photos::run(&args, cache_mib << 20);
    }
    if has("--materials") {
        let prefix = opt(&args, "--materials")
            .filter(|s| !s.starts_with('-'))
            .unwrap_or("");
        return material::audit::survey(prefix);
    }
    if has("--compat") {
        return maps::compat::survey(opt(&args, "--compat").unwrap_or(""));
    }
    if has("--mounts") {
        let asset = opt(&args, "--mounts")
            .filter(|s| !s.starts_with('-'))
            .unwrap_or("");
        println!("{}", mounts::report(asset)?);
        return Ok(());
    }
    if has("--maps") {
        for (name, _) in maps::catalog()? {
            println!("{name}")
        }
        return Ok(());
    }
    if let Some(group) = opt(&args, "--gallery") {
        let shots = paths::screenshots();
        fs::create_dir_all(format!("{shots}/gallery"))?;
        let mut renderer: Option<Video> = None;
        for raw in group.split(',') {
            let id = maps::name(raw)?;
            eprintln!("preview {id}");
            let mut files = maps::open(&id)?;
            let (mut eye, angles) = maps::spawn(&files)?;
            eye[2] += 64.;
            let mut scene = Scene::load(&files)?;
            let report = maps::report(&id, &files, &scene);
            files.retain(|k, _| matches!(k.as_str(), "1" | "5" | "10" | "@version"));
            let gpu = match &mut renderer {
                Some(gpu) => {
                    gpu.replace(&mut scene)?;
                    gpu
                }
                None => renderer.insert(Video::new(
                    &mut scene,
                    has("--validate"),
                    4,
                    false,
                    true,
                    cache_mib << 20,
                    false,
                )?),
            };
            let view = video::View {
                eye,
                pitch: angles[0],
                yaw: angles[1],
                fov: 95.,
                t: 0.15,
                world: true,
                props: true,
                particles: true,
                specular: true,
                ..Default::default()
            };
            let file = format!("{shots}/gallery/{id}.png");
            let mut shown = false;
            for _ in 0..120 {
                while let Some(event) = gpu.event() {
                    if event.kind == 1 {
                        return Err("preview cancelled".into());
                    }
                }
                if gpu.render(&files, &mut scene, &view, &[], Some(&file), None)? {
                    shown = true;
                    break;
                }
            }
            check(shown, "no preview surface available")?;
            println!("{report}");
        }
        return Ok(());
    }
    if has("--survey") {
        return maps::survey(opt(&args, "--survey").unwrap_or(""));
    }
    let recorded = opt(&args, "--check-run")
        .or_else(|| opt(&args, "--export-run"))
        .map(|path| play::record::map(path.as_ref()))
        .transpose()?;
    let selected = opt(&args, "--map")
        .or_else(|| {
            args.first()
                .filter(|s| !s.starts_with('-'))
                .map(String::as_str)
        })
        .or(recorded.as_deref())
        .or_else(|| opt(&args, "--inventory").filter(|s| !s.starts_with('-')))
        .or_else(|| opt(&args, "--import").filter(|s| !s.starts_with('-')));
    let directory = has("--lobby") || has("--lan-lobby") || has("--online");
    // Even direct online launches start in the menu. Never spawn or publish a
    // pose until admission, map validation and the ordinary GPU swap succeed.
    let menu = (selected.is_none() || directory)
        && ![
            "--load-check",
            "--inventory",
            "--import",
            "--help",
            "--commands",
            "--views",
            "--shot",
            "--trace",
            "--check-run",
            "--export-run",
            "--replay",
            "--drops",
            "--frames",
            "--exec",
            "--practice",
            "--preview",
        ]
        .iter()
        .any(|flag| has(flag));
    let raw = selected.unwrap_or("surf_anubis");
    let path = paths::is_path(raw);
    check(
        !path || opt(&args, "--import") == Some(raw),
        "use a map name, not a path",
    )?;
    let mut level = if menu {
        String::new()
    } else if path || raw == "surf_anubis" {
        "surf_anubis".to_string()
    } else {
        maps::name(raw)?
    };
    let anubis = level == "surf_anubis";
    let web = online::public_menu(&args);
    let mode = transition::Mode::select(
        &level,
        has("--preview"),
        has("--practice") || (web && !has("--preview") && !menu && maps::compat::course(&level)),
    )?;
    // Export and check must always run the strict pinned loader.
    let mode = if recorded.is_some() {
        mode
    } else {
        mode.for_play(&level)
    };
    let practice = mode == transition::Mode::Practice;
    check(
        !wosnext::SURF_TRIAL || practice,
        "the Surf trial requires a reviewed native map revision",
    )?;
    check(
        !directory
            || menu
                && !has("--classic-menu")
                && capture.is_none()
                && (!has("--map") || selected.is_some()),
        "use [MAP] --online / --lobby / --lan-lobby DIRECTORY without scripts, capture, preview or practice flags",
    )?;
    #[cfg(feature = "rooms")]
    let invitation = social::invitation(&args, anubis && practice)?;
    let playable = mode != transition::Mode::Preview;
    if capture.is_some() {
        check(
            anubis && practice,
            "capture requires surf_anubis --practice",
        )?;
    }
    let diagnostics = [
        "--commands",
        "--help",
        "--trace",
        "--drops",
        "--inventory",
        "--load-check",
        "--import",
    ];
    let mut c = if has("--no-log") || has("--factory") || diagnostics.iter().any(|k| has(k)) {
        Console::new(&level, practice)
    } else {
        let kib = opt(&args, "--log-kib")
            .map(str::parse::<u64>)
            .transpose()?
            .unwrap_or(2048);
        check((64..=65536).contains(&kib), "--log-kib expects 64..65536")?;
        Console::logged(
            &level,
            practice,
            kib * 1024,
            has("--switched"),
            has("--history"),
        )
    };
    c.picker.preview = has("--preview");
    if has("--commands") {
        if let Some(line) = opt(&args, "--exec") {
            c.run(line);
        }
        for name in c.commands() {
            println!("{name}");
        }
        return Ok(());
    }
    if has("--help") {
        println!(
            "--offline skips networking; --set-online DIR tests and remembers a server, --check-online [DIR] tests it, --forget-online clears it."
        );
        println!(
            "4K map photography: --photo-queue [--menu-web] [--map NAME] [--list]  (see PHOTOS.md)"
        );
        println!(
            "Run without a map for Lobbies / Maps. See MENU.md for [MAP] --online DIR, [MAP] --lobby DIR, [MAP] --lan-lobby DIR, --menu-web and --classic-menu. Put trusted .bsp files in maps/ and press F5 to rescan.\nwosnext [map_name] [--preview | --practice [--capture-main FILE | --capture-stage N FILE]] [--gamepad] [--mounts [asset] | --materials [prefix] | --maps | --compat [prefix] | --survey [prefix] | --gallery name,name | --import [BSP] | --inventory | --commands | --trace INPUT.rec | --check-run RUN.run | --export-run RUN.run NEW.wosc [--stage N] | --replay INPUT.rec | --shot | --views poses.txt [--bench-views]] [--exec 'command; ...'] [--sound | --no-sound] [--validate] [--no-hud] [--frames N] [--profile-ui] [--profile-frames] [--no-log | --log-kib N] [--history] [--cold-gpu] [--load-threads 0..8] [--load-profile] [--light-cache-mib 0..256] [--vtf-cache-mib 0..256] [--texture-cache-mib 0..512] [--load-check] [--drops FILE [--contacts] [--winner]]\nCPU light and VTF caches: automatic by RAM unless specified; 0 disables that cache."
        );
        #[cfg(feature = "shadow")]
        println!(
            "Anubis practice captures: --live-session-dir PRIVATE_DIR to share each fresh main or standalone stage; --shadow-dir PRIVATE_DIR for one main attempt only."
        );
        return Ok(());
    }
    check(
        playable || (!has("--trace") && !has("--drops") && !has("--replay")),
        "collision and recorded inputs require a playable map",
    )?;
    let load_start = Instant::now();
    let moving = playable && !has("--inventory") && !has("--load-check") && !has("--import");
    let mut local_id = [0; 32];
    let (mut files, bsp) = if menu {
        (Files::new(), vec![])
    } else if anubis {
        let input = if path {
            std::path::PathBuf::from(raw)
        } else {
            maps::find(&level)?.1
        };
        let (files, bsp) = if has("--inventory") || has("--import") {
            pack::verified(input, has("--import"))?
        } else {
            pack::open(input, false)?
        };
        (files, if moving { bsp } else { vec![] })
    } else {
        let local = moving && mode == transition::Mode::Surf;
        maps::load_identified(
            &level,
            moving && mode.native(),
            local,
            local.then_some(&mut local_id),
        )?
    };
    if profile_load {
        eprintln!(
            "load_files_ms {:.3}",
            load_start.elapsed().as_secs_f64() * 1000.
        );
    }
    if has("--load-check") {
        let scene = Scene::load(&files)?;
        if profile_load {
            eprintln!(
                "load_to_scene_ms {:.3}",
                load_start.elapsed().as_secs_f64() * 1000.
            );
        }
        println!("{}", scene.loader_report());
        return Ok(());
    }
    if has("--inventory") || has("--import") {
        let scene = Scene::load(&files)?;
        if anubis && (!scene.missing.is_empty() || scene.skipped_props > 0) {
            return Err(format!(
                "incomplete Anubis inventory: {} skipped props, unresolved materials: {:?}",
                scene.skipped_props,
                scene.missing.keys().collect::<Vec<_>>()
            )
            .into());
        }
        println!(
            "{}",
            if anubis {
                pack::inventory(&files)?
            } else {
                maps::report(&level, &files, &scene)
            }
        );
        return Ok(());
    }
    // Live Anubis keeps the original hallway spawn. Attach the clock without
    // placing the player; --practice still starts directly in the main box.
    // Original reference traces and camera comparisons remain unmodified.
    let live_anubis = anubis
        && !["--preview", "--trace", "--drops", "--views", "--replay"]
            .iter()
            .any(|flag| has(flag));
    let setup = transition::Start::read(&files, &level, mode, live_anubis)?;
    let motion_start = Instant::now();
    let spawn = setup.stage(bsp)?;
    let zone_id = setup.zone_id;
    let mut g = setup.spawn(spawn, &mut c);
    g.mount_guide(local_id, zone_id);
    let recording_requested = capture.is_some();
    let mut recording = capture
        .map(|request| capture::Recorder::start(request, &mut g, &mut c))
        .transpose()?
        .unwrap_or_default();
    if profile_load {
        eprintln!(
            "load_motion_ms {:.3}",
            motion_start.elapsed().as_secs_f64() * 1000.
        );
    }
    if let Some(path) = opt(&args, "--check-run") {
        println!("{}", g.check_run(path.as_ref())?);
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--export-run") {
        let [from, to] = args
            .get(i + 1..i + 3)
            .ok_or("--export-run needs FILE.run NEW.wosc")?
        else {
            unreachable!()
        };
        let stage = opt(&args, "--stage").map(str::parse).transpose()?;
        println!("{}", g.export_run(from.as_ref(), to.as_ref(), stage)?);
        return Ok(());
    }
    if let Some(path) = opt(&args, "--trace") {
        return Replay::read(path, &level)?.dump(&mut g);
    }
    if let Some(path) = opt(&args, "--drops") {
        let contacts = has("--contacts");
        for (id, line) in fs::read_to_string(path)?.lines().enumerate() {
            let vals = line
                .split_whitespace()
                .map(str::parse::<f32>)
                .collect::<std::result::Result<Vec<_>, _>>()?;
            check(
                matches!(vals.len(), 3 | 6) && vals.iter().all(|x| x.abs() < 32768.),
                "bad drop",
            )?;
            g.restart();
            g.player.pos.copy_from_slice(&vals[..3]);
            // Explicit velocity probes measure exactly one movement tick.
            // Keep the original ten-tick drop window for legacy fixtures.
            let steps = if vals.len() == 6 {
                g.player.vel.copy_from_slice(&vals[3..]);
                1
            } else {
                g.player.vel = [0., 0., -50.];
                10
            };
            for _ in 0..steps {
                g.step(g.cmd);
                if g.player.teleports > 0 {
                    break;
                }
            }
            let p = g.player;
            let [x, y, z] = p.pos;
            let [u, v, w] = p.vel;
            let mut extra = String::new();
            if contacts {
                let ids = g.contacts();
                extra.push(' ');
                if ids.is_empty() {
                    extra.push('-')
                } else {
                    extra.push_str(&ids.iter().map(i32::to_string).collect::<Vec<_>>().join(","))
                }
            }
            if has("--winner") {
                // motion_after_move records the fired volume first, before
                // collecting the other eligible overlaps at the old origin.
                let winner = g.contacts().first().copied().unwrap_or(-1);
                extra.push_str(&format!(" {winner}"));
            }
            println!(
                "{id} {x} {y} {z} {} {} {u} {v} {w} {} {}{extra}",
                p.pitch, p.yaw, p.teleports, p.grounded
            );
        }
        return Ok(());
    }
    let replay = opt(&args, "--replay")
        .map(|p| Replay::read(p, &level))
        .transpose()?;
    if mode.native() && replay.is_none() {
        g.try_history(&mut c);
    }
    if replay.is_none() {
        open_session(&mut g, &level, !has("--factory"), &mut c);
    }
    if has("--menu-web") && !cfg!(feature = "menu-web") {
        return Err("--menu-web requires a build with --features menu-web".into());
    }
    // Direct play needs the catalogue even with the picker closed. Only a
    // known public map may cause Tab to request a leaderboard.
    if (menu || web) && !has("--classic-menu") {
        let mut browser = console::browser::Browser::new(web);
        if !directory && !has("--room") && !has("--lan-room") {
            browser.start_maps();
        }
        browser.enable_menu_cache(!has("--factory"));
        browser.story.allow_public = cfg!(feature = "menu-web") && !has("--offline");
        // Without the helper the panel could only say that it is missing.
        browser.account.enabled = cfg!(unix)
            && std::path::Path::new("./sender").is_file()
            && !has("--offline")
            && !has("--factory")
            && !has("--frames")
            && !has("--bench-views")
            && !has("--capture-stage")
            && !has("--capture-main")
            && replay.is_none();
        if directory {
            browser.status = console::browser::Connection::Connecting;
            if let Some(raw) = selected {
                match maps::name(raw) {
                    Ok(name) => browser.start_map = Some(name),
                    #[cfg(feature = "menu-web")]
                    Err(_) if browser.request_hosted(raw) => (),
                    Err(e) => return Err(e),
                }
            }
        }
        c.browser = Some(Box::new(browser));
    }
    if menu {
        c.picker.launch = true;
        c.refresh_maps();
    }
    if !has("--factory") {
        c.startup();
        if has("--switched") || has("--updated") || directory || wosnext::SURF_TRIAL {
            c.actions.retain(|s| !s.starts_with("map "));
        }
    }
    // Looks while the rest of the game loads. Nothing below waits for it.
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    let mut updater = if c.on("cl_autoupdate") {
        update::Updater::start(&args, menu, Instant::now())
    } else {
        None
    };
    if let Some(commands) = opt(&args, "--exec") {
        c.run(commands);
        g.actions(&mut c);
    }
    if menu && !c.captured() {
        c.picker.open = true;
    }
    if g.quit {
        if let Some(next) = g.change.take() {
            drop(g);
            drop(c);
            return switch(&next, &args);
        }
        return Ok(());
    }
    if let Some(r) = &replay {
        r.prepare(&mut g)?;
    }
    let mut scene = if menu {
        Scene::menu()
    } else {
        Scene::load(&files)?
    };
    if let Some(course) = &g.course {
        scene.prepare_zones(&files, course);
    }
    // The camera is the only consumer of BSP bytes in the frame loop.
    if !menu {
        eprintln!("{}", maps::report(&level, &files, &scene));
    }
    files.retain(|k, _| matches!(k.as_str(), "1" | "5" | "10" | "@version"));
    let mut display_start = Instant::now();
    video::prepare(has("--profile-frames"));
    #[cfg(feature = "rooms")]
    let warm_riders = invitation.is_some() && c.on("rider_model");
    #[cfg(not(feature = "rooms"))]
    let warm_riders = false;
    let mut gpu = Video::new(
        &mut scene,
        has("--validate"),
        c.num("vid_multisample") as i32,
        c.on("vid_vsync"),
        c.on("m_rawinput"),
        cache_mib << 20,
        warm_riders,
    )?;
    // Without asking, so that a controller works the moment it is plugged in.
    if c.on("joystick")
        && replay.is_none()
        && !has("--views")
        && !has("--shot")
        && !input::Gamepad::init()
    {
        c.log("Controllers are not available. Keyboard and mouse still work.");
    }
    if profile_load {
        eprintln!(
            "load_video_ms {:.3}",
            display_start.elapsed().as_secs_f64() * 1000.
        );
        eprintln!(
            "load_to_video_ms {:.3}",
            load_start.elapsed().as_secs_f64() * 1000.
        );
    }
    let mut ui = ui::Ui::new(std::mem::take(&mut gpu.glyphs));
    c.resize(gpu.canvas());
    ui.resize(c.screen());
    let mut telemetry = telemetry::Telemetry::default();
    let profile = has("--profile-ui");
    let mut open = c.captured();
    gpu.focus(open);
    let shots = paths::screenshots();
    fs::create_dir_all(shots)?;
    let limit = opt(&args, "--frames")
        .map(str::parse::<usize>)
        .transpose()?
        .unwrap_or(usize::MAX);
    let mut frame_profile = has("--profile-frames").then(|| telemetry::FrameProfile::new(limit));
    let still = has("--shot");
    let hud = !has("--no-hud");
    let mut stamps = Vec::new();
    let step = telemetry::STEP;
    let mut ri = 0;
    let mut poses = vec![];
    if let Some(path) = opt(&args, "--views") {
        for line in fs::read_to_string(path)?.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (name, vals) = line
                .split_once(' ')
                .ok_or("expected shot name, x y z pitch yaw [fov]")?;
            check(
                name.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                "shot name",
            )?;
            let coords = vals
                .split_whitespace()
                .map(str::parse::<f32>)
                .collect::<std::result::Result<Vec<_>, _>>()?;
            check(
                (5..=6).contains(&coords.len()) && coords.iter().all(|x| x.abs() < 1e6),
                "bad pose",
            )?;
            poses.push((name.to_string(), coords));
        }
        check(!poses.is_empty(), "empty pose file")?;
    }
    let bench = has("--bench-views");
    check(
        !bench || !poses.is_empty(),
        "--bench-views requires --views",
    )?;
    let capture = has("--frames") || replay.is_some() || bench;
    if capture {
        fs::create_dir_all("logs")?;
    }
    // The driver defers pipeline setup to the first *presented* draw. Submit
    // the initial view with a loading overlay before starting input, physics
    // or replay. Keep its entire cost separate from the untrimmed intervals.
    if !menu && !still && poses.is_empty() && limit > 0 && !has("--cold-gpu") {
        let loading = Instant::now();
        let view = g.view(&c, 0., 0.);
        ui.loading(&level);
        let presented = gpu.render(&files, &mut scene, &view, &ui.verts, None, None)?;
        eprintln!(
            "loading view: {:.3} ms presented={presented}",
            loading.elapsed().as_secs_f64() * 1000.
        );
    }
    // Device construction is optional, after all headless early returns.
    // Ordinary interactive play has audio. Keep scripted benchmarks and
    // one-shot captures silent unless explicitly requested.
    let mut sound = if !has("--no-sound")
        && (has("--sound")
            || (!has("--frames") && !still && !capture && poses.is_empty() && replay.is_none()))
    {
        audio::Audio::open()
    } else {
        None
    };
    #[cfg(feature = "rooms")]
    let mut retiring = None;
    #[cfg(feature = "rooms")]
    let mut cup = tournament::Session::default();
    #[cfg(feature = "rooms")]
    let mut arena: Option<combat::Session> = None;
    #[cfg(feature = "rooms")]
    let mut room = invitation.map(|(dir, scope)| {
        c.invited = true;
        c.log(if directory {
            "Lobby: map, route, rider and poses shared. Y/F7 global chat, /map TEXT, /tell NAME TEXT. Type leave to disconnect."
        } else {
            "Room enabled: sharing poses and typed chat while connected. Type leave to disconnect."
        });
        // Only an ordinary default guest launch can upgrade itself. Explicit
        // destinations, private tickets, diagnostic runs and LAN stay literal.
        if cfg!(target_os = "linux") && !remember && !has("--factory") && directory && scope == surf_rooms::Scope::Internet
            && std::env::var_os("WOS_ONLINE").is_none_or(|v| v.is_empty())
            && std::path::Path::new(dir).join("guest").is_file()
            && !std::path::Path::new(dir).join("ticket").try_exists().unwrap_or(true)
            && std::path::Path::new("./sender").is_file() {
            social::Room::automatic(dir)
        } else {
            social::Room::open(dir, scope, directory)
        }
    });
    #[cfg(feature = "rooms")]
    if menu
        && directory
        && !has("--factory")
        && !has("--frames")
        && !has("--exec")
        && !std::path::Path::new("./sender").is_file()
        && room.as_mut().is_some_and(|r| r.unnamed(&mut c))
    {
        c.greet();
    }
    #[cfg(feature = "shadow")]
    if let Some(invitation) = shadow_dir {
        recording.invite(invitation, &mut c);
    }
    let mut first_submit = None;
    let mut startup_samples = Vec::with_capacity(3);
    let mut index = 0;
    let mut epoch = Instant::now();
    let mut begin = None;
    let mut benchlog = String::new();
    let mut fps = 0.;
    let mut frames = 0;
    let mut start = Instant::now();
    let mut input = input::Input::new(video::ticks_ns());
    let mut last_present = None;
    let mut sample_at = 0;
    let mut sample_ms = 0.;
    // Fixed views are for pictures and for measuring the card alone.
    let playing = !still && poses.is_empty();
    // The player explicitly requests a public board or an upload. Never
    // start a TAS browser or read in offline, factory or capture sessions.
    let allow_tas = cfg!(target_os = "linux")
        && playing
        && !capture
        && !recording_requested
        && !has("--factory")
        && !has("--offline");
    g.tas.allowed = allow_tas;
    let mut crashes = rider::Crashes::default();
    let mut pace = pace::Pace::default();
    let mut waited = Duration::ZERO;
    let mut sender = sender::Sender::open(allow_tas && !has("--exec"), &mut c);
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    let mut official = official::Official::open(
        playing
            && !capture
            && !recording_requested
            && !wosnext::SURF_TRIAL
            && !has("--factory")
            && !has("--offline")
            && !has("--exec"),
        "runs/local".into(),
    );
    let mut told = playing && !capture && !has("--factory") && borrowed(&scene, &mut g);
    // The best of each route keeps its inputs, sender or not. A time alone can
    // never be checked later, and so never get on a board. It stays here.
    let taping = playing && !capture && !recording_requested && !has("--factory") && !has("--exec");
    if taping {
        g.enable_submissions(&level, local_id, zone_id);
    }
    // A run with a time was saved that the sender does not know of.
    let mut kept = false;
    while !g.quit && frames < limit {
        // Service between frames, before acquiring a swapchain image. Photo
        // maps never become the player's level or enter a room.
        if let Some(request) = c.photos.take() {
            #[cfg(feature = "rooms")]
            let in_room = !level.is_empty() && room.as_ref().is_some_and(|r| r.connected());
            #[cfg(not(feature = "rooms"))]
            let in_room = false;
            if has("--offline") && request == photos::Request::Online {
                c.log("Online photos disabled by --offline. Use photos local.");
            } else if capture || !playing || recording_requested || g.watching() {
                c.log("Finish capture or playback before opening photos.");
            } else if in_room {
                c.log("Leave the active room before opening photos.");
            } else if g
                .course
                .as_ref()
                .is_some_and(|course| course.attempt().running())
            {
                c.log("Finish or restart the timed run before opening photos.");
            } else {
                c.release();
                g.gamepad.release();
                if let Some(audio) = &mut sound {
                    audio.silence();
                }
                let result = request.open(&mut gpu, &mut ui, &mut g.gamepad, &mut g.quit);
                if g.quit {
                    break;
                }
                scene.forget_mirror();
                #[cfg(feature = "menu-web")]
                if request == photos::Request::Online {
                    c.photos_installed();
                }
                if let Err(error) = result {
                    if !c.visible {
                        c.toggle();
                    }
                    c.log(&format!("error: {error}"));
                }
                open = c.captured();
                gpu.focus(open);
                // Neither the shutter nor elapsed studio time is game input.
                input = input::Input::new(video::ticks_ns());
                last_present = None;
                stamps.clear();
                sample_at = 0;
                sample_ms = 0.;
                fps = 0.;
            }
        }
        let now = Instant::now();
        gpu.mark(false);
        let t = (now - start).as_secs_f32();
        input.poll(|| gpu.event());
        c.resize(gpu.canvas());
        ui.resize(c.screen());
        c.account_frame();
        c.browser_frame();
        let mode = if hud {
            telemetry::Mode::read(&c)
        } else {
            telemetry::Mode::default()
        };
        telemetry.configure(mode);
        // net_graph alone only consumes input counters. No driver timing,
        // histogram or per-tick Instant calls unless explicitly profiling.
        let measured = mode.frame_metrics() || profile || frame_profile.is_some();
        let frame = input.frame(video::ticks_ns(), &mut c, &mut g, measured, |g, c| {
            #[cfg(feature = "rooms")]
            if cup.frozen()
                // Only an arena is moved by the server. Everything else goes on
                // without it, and a race as well.
                || arena.is_some() && room.as_ref().is_none_or(|r| !r.connected())
            {
                return true;
            }
            #[cfg(feature = "rooms")]
            if let Some(session) = &mut arena {
                session.tick(
                    g,
                    c,
                    room.as_ref().and_then(social::Room::client),
                    sound.as_mut(),
                );
                return true;
            }
            let progress = g.course.as_ref().map(course::Course::progress);
            let mut impact = None;
            if let Some(r) = &replay {
                if ri == r.inputs.len() {
                    return false;
                }
                r.apply(ri, g);
                ri += 1;
            } else {
                recording.tick(g, c);
                #[cfg(feature = "rooms")]
                if cup.hud() {
                    cup.tick(g, c, now);
                }
                impact = crashes.observe(g, c, t);
                if impact.is_some() {
                    crashes.impact_camera(c);
                }
            }
            if let Some(audio) = &mut sound {
                audio.tick(g, progress);
                if let Some(broken) = impact {
                    audio.crash(broken);
                }
            }
            true
        });
        recording.poll(&mut c);
        kept |= g.new_times(&mut c);
        #[cfg(all(feature = "rooms", feature = "menu-web"))]
        official.frame(kept, &mut g.saves, &mut c);
        sender.frame(std::mem::take(&mut kept), now, &mut g.saves, &mut c);
        // The hand on the mouse, in degrees: the player's, or in a replay the
        // recorded one.
        let hand = g.watch_frame(&mut c, frame.elapsed).map_or_else(
            || {
                let [sensitivity, yaw, pitch] = play::look_settings(&c);
                let [x, y] = frame.mouse;
                let [right, down] = frame.stick;
                [
                    x * sensitivity * yaw.abs() + right,
                    y * sensitivity * pitch.abs() + down,
                ]
            },
            |[yaw, pitch]| [-yaw, pitch],
        );
        #[cfg(feature = "rooms")]
        if let Some(room) = &mut room {
            let at = Instant::now();
            room.frame(&g, &mut c, at);
            cup.frame(room, &mut g, &mut c, at);
            if let Some(session) = &mut arena {
                session.receive(&mut g, &mut c, room.client(), at, sound.as_mut());
            }
            if directory
                && !g.quit
                // The map of the command line waits for the first answer only.
                && (room.connected() || room.failed())
                && c.picker.launch
                && c.front_browser().is_some()
                && let Some(next) = c.browser.as_mut().and_then(|b| b.start_map.take())
            {
                g.change = Some(next);
                g.quit = true;
            }
            if arena.is_some() && !room.connected() && !c.captured() && !g.quit {
                c.show_browser();
            }
        } else {
            c.room_actions.clear();
        }
        #[cfg(all(feature = "rooms", feature = "menu-web"))]
        if let Some(u) = &mut updater {
            let scene = update_scene(&g, &c, &level, arena.is_some());
            let key = std::mem::take(&mut c.update_key);
            if u.frame(scene, key, now) && !g.quit {
                update::plan(update::again(&launched, &level));
                g.change = None;
                g.quit = true;
            }
            c.update_hint = u.hint(scene, now);
        }
        g.finder_frame(&mut c, t);
        if c.lab.open {
            c.lab.sync(&g);
        }
        c.board_frame(&g);
        if g.quit {
            // Keep scripted captures/replays on their original one-shot path.
            if capture || still || !poses.is_empty() {
                break;
            }
            let Some(next) = g.change.take() else { break };
            // An arena, somebody's lobby and a kept tournament place need the
            // server. An own map does not.
            #[cfg(feature = "rooms")]
            if directory
                && room.as_ref().is_none_or(|r| !r.connected())
                && (cup.holding()
                    || c.browser
                        .as_ref()
                        .is_some_and(|b| b.arena_join.is_some() || b.pending_join.is_some()))
            {
                if let Some(b) = c.browser.as_mut() {
                    b.story.pending = None;
                    b.arena_join = None;
                    b.pending_join = None;
                }
                g.quit = false;
                c.load_failed(if cup.holding() {
                    "Your tournament place is kept. Reconnecting. F6 tries again now."
                } else {
                    "The lobby server does not answer. F6 tries again. Your own maps still work."
                });
                continue;
            }
            let switching = Instant::now();
            #[cfg(feature = "rooms")]
            let joining = c.browser.as_mut().and_then(|b| b.pending_join.take());
            #[cfg(feature = "rooms")]
            let entering = c.browser.as_mut().and_then(|b| b.arena_join.take());
            #[cfg(feature = "rooms")]
            let combat_load = entering.is_some();
            #[cfg(not(feature = "rooms"))]
            let combat_load = false;
            c.log(&format!("Switching to {next}"));
            if let Some(audio) = &mut sound {
                audio.silence();
            }
            gpu.focus(true);
            ui.loading(&next);
            gpu.blur = false;
            gpu.fitting = None;
            gpu.render(
                &files,
                &mut scene,
                &g.view(&c, 0., t),
                &ui.verts,
                None,
                None,
            )?;
            // Ordinary Anubis loads use the hallway. A timed offline mission
            // needs Practice just like a directory start, or its pending
            // main/bonus would be discarded by enter_level.
            let mission = c
                .browser
                .as_ref()
                .and_then(|b| b.story.pending.as_ref())
                .is_some_and(|(map, _)| map.eq_ignore_ascii_case(&next));
            match transition::prepare(
                &mut gpu,
                &mut g.gamepad,
                &next,
                has("--preview"),
                !combat_load
                    && (has("--practice")
                        || ((directory || mission || web) && maps::compat::course(&next))),
                directory,
                #[cfg(feature = "rooms")]
                |build| {
                    let room = room.as_mut().ok_or("Lobby disconnected")?;
                    // Alone: whoever is there hears of it with the next connection.
                    if !room.connected() && entering.is_none() && joining.is_none() {
                        return Ok(());
                    }
                    let destination = entering.map_or(next.as_str(), |mode| mode.key());
                    room.admit(destination, build, joining.as_ref())?;
                    if let Some(client) = room.client() {
                        if let Some(mode) = entering {
                            check(
                                next == surf_rooms::arena::MAP
                                    && build == surf_rooms::arena::BUILD
                                    && !has("--preview"),
                                "Courtyard arena build required",
                            )?;
                            check(client.arena_available(mode), "Arena unavailable")?;
                            check(
                                client
                                    .members()
                                    .iter()
                                    .filter(|p| {
                                        p.activity().map == mode.key()
                                            && p.id() != client.arena_id()
                                    })
                                    .count()
                                    < surf_rooms::arena::LIMIT,
                                "Arena is full",
                            )?;
                            check(
                                client.cup().is_none_or(|s| s.room.is_none()),
                                "Leave the tournament before joining an arena",
                            )?;
                        }
                        cup.admission(&next, client, build)?;
                    }
                    Ok(())
                },
            ) {
                Ok(None) => break,
                Err(e) => {
                    // Failed CPU, collision or GPU stage: old map is still live.
                    g.quit = false;
                    c.load_failed(&format!("Cannot load {next}: {e}"));
                }
                Ok(Some((prepared, spawn))) => {
                    #[cfg(feature = "rooms")]
                    if directory {
                        if let Some(b) = c.browser.as_mut() {
                            b.start_map = None;
                            b.current_build = Some(prepared.identity);
                            b.target = None;
                        }
                        if let Some(active) = room.as_mut() {
                            active.enter(
                                entering.map_or(next.as_str(), |m| m.key()),
                                prepared.identity,
                            );
                        }
                    } else {
                        // A successful switch ends the original one-map invitation.
                        if let Some(old) = room.take() {
                            retiring = old.disconnect();
                            c.log("Room closed on map change.");
                        }
                        c.invited = false;
                        c.room_actions.clear();
                    }
                    // All fallible stages succeeded. Retire the old mover
                    // before activating the new one, keeping device state.
                    let gamepad = std::mem::take(&mut g.gamepad);
                    recording.finish(&mut c);
                    #[cfg(feature = "shadow")]
                    {
                        recording.shadow.label = None;
                    }
                    g.leave_map();
                    kept |= g.last_times(&mut c);
                    drop(g);
                    display_start = switching;
                    level = next;
                    files = prepared.files;
                    scene = prepared.scene;
                    let practice = prepared.start.practice;
                    c.enter_level(&level, practice);
                    let zone_id = prepared.start.zone_id;
                    g = prepared.start.spawn(spawn, &mut c);
                    g.gamepad = gamepad;
                    if practice || (level == "surf_anubis" && !has("--preview")) {
                        g.try_history(&mut c);
                    }
                    #[cfg(feature = "rooms")]
                    {
                        c.combat = entering;
                        arena = entering.map(combat::Session::new);
                        if let Some(b) = c.browser.as_mut() {
                            b.arena_current = entering;
                        }
                        if let Some(m) = entering {
                            g.course = None;
                            g.course_label.clear();
                            c.log(&format!(
                                "{} / Courtyard  -  M1 swing, M2 toss or backhand, Tab scores",
                                m.title()
                            ));
                        }
                    }
                    if !combat_load {
                        open_session(&mut g, &level, !has("--factory"), &mut c);
                        told |= !told && borrowed(&scene, &mut g);
                        if taping {
                            g.enable_submissions(&level, prepared.identity, zone_id);
                        }
                        g.mount_guide(prepared.identity, zone_id);
                        g.tas.allowed = allow_tas;
                    }
                    ui.reset_level();
                    telemetry = telemetry::Telemetry::default();
                    start = Instant::now();
                    eprintln!("{}", prepared.report);
                    eprintln!(
                        "level ready: {level} in {:.3} ms (reused device)",
                        switching.elapsed().as_secs_f64() * 1000.
                    );
                }
            }
            if transition::quit_requested(&gpu, &mut g.gamepad) {
                break;
            }
            open = c.captured();
            gpu.focus(open);
            input = input::Input::new(video::ticks_ns());
            crashes = rider::Crashes::default();
            stamps.clear();
            sample_at = 0;
            sample_ms = 0.;
            last_present = None;
            fps = 0.;
            if !c.visible {
                first_submit = None;
            }
            continue;
        }
        if open != c.captured() {
            open = c.captured();
            gpu.focus(open)
        }
        gpu.queue = mode.pipeline != 0;
        gpu.metrics = measured.then(telemetry::Driver::default);
        gpu.blur = c.windowed() && c.on("scr_conblur");
        ui.mouse_input(&c, &g, t, hand);
        let sim = frame.sim_ms;
        if measured || mode.graph != 0 {
            telemetry.moved(&frame, step);
        }
        if let Some(why) = g.demoline_frame(g.feet(g.render_alpha), c.captured()) {
            c.log(&format!("error: {why}"));
            c.board_note(&why);
        }
        let mut view = g.view(&c, g.render_alpha, t);
        if !poses.is_empty() {
            let (name, coords) = &poses[index];
            view.eye.copy_from_slice(&coords[..3]);
            view.pitch = coords[3];
            view.yaw = coords[4];
            if let Some(f) = coords.get(5) {
                view.fov = *f
            }
            if !bench {
                g.shotname = Some(name.clone());
                g.shot = true;
            }
        }
        gpu.fitting = gpu
            .studio
            .show(c.front_browser().and_then(|b| b.fitting(&c, t)));
        #[cfg(feature = "rooms")]
        if let Some(session) = &mut arena {
            session.present(
                &g,
                &c,
                &mut scene,
                &mut view,
                Instant::now(),
                sound.as_mut(),
            );
        }
        if let Some(audio) = &mut sound {
            let audition = gpu.fitting.as_ref().filter(|p| p.lab && p.crash.is_some());
            if let Some(broken) = audition.and_then(|p| p.cue) {
                audio.crash(broken);
            }
            audio.submit(&c, audition.is_some());
        }
        if poses.is_empty() && replay.is_none() {
            #[cfg(feature = "rooms")]
            let own = arena.as_ref().is_none_or(combat::Session::own_eyes);
            #[cfg(not(feature = "rooms"))]
            let own = true;
            crashes.present(&g, &mut c, &mut view, &mut scene, own);
            if !g.watching() {
                g.finder.apply(&mut view);
                #[cfg(feature = "rooms")]
                if let Some(room) = &room {
                    cup.camera(room, &g, &mut c, &mut view, &mut scene, Instant::now());
                }
            }
        }
        let browser_only = c.front_browser().is_some()
            && (!gpu.blur || gpu.fitting.is_some())
            && !still
            && !g.shot;
        if !browser_only {
            let logic = g.surf.as_ref().filter(|_| poses.is_empty());
            scene.follow(
                logic.map(|world| &world.logic),
                g.render_alpha,
                view.eye,
                g.feet(g.render_alpha),
            );
        }
        if still {
            g.shot = true;
            g.shotname = Some(if anubis {
                "first".into()
            } else {
                level.clone()
            });
        }
        let preparing = g.watch.as_ref().is_some_and(|w| w.loading().is_some());
        let hud = hud && !preparing && !browser_only;
        let ui_start = measured.then(Instant::now);
        if !browser_only {
            scene.configure_zones(&c, hud && poses.is_empty());
            scene.configure_trails(&c, &mut g, hud && poses.is_empty());
            let guide = if !g.watching() && poses.is_empty() && replay.is_none() {
                g.finder
                    .rider(view.eye)
                    .map(|d| g.finder.avatar.animate(d, g.finder.cursor, &c))
            } else {
                None
            };
            scene.finder_rider(guide);
        }
        if hud && poses.is_empty() {
            ui.over_world(&c, &g, &view, t);
        }
        let local_hud = hud && !level.is_empty();
        #[cfg(feature = "rooms")]
        let local_hud = local_hud && !cup.hide_local() && arena.is_none();
        ui.draw(&c, &g, &scene, fps, t, local_hud);
        #[cfg(feature = "rooms")]
        {
            let visible = room
                .as_ref()
                .filter(|_| poses.is_empty() && !g.watching() && !preparing && !level.is_empty());
            if !browser_only {
                let probe = c.num("rider_probe") as u8;
                let limit = if probe != 0 && visible.is_some() {
                    let (s, co) = view.yaw.to_radians().sin_cos();
                    let (sp, cp) = view.pitch.to_radians().sin_cos();
                    let end = scene::add(view.eye, scene::scale([co * cp, s * cp, -sp], 4096.));
                    g.scenery()
                        .and_then(|map| map.visual_contact(view.eye, end))
                        .map_or(4096., |(point, _)| {
                            let v = scene::add(point, scene::scale(view.eye, -1.));
                            scene::dot(v, v).sqrt()
                        })
                } else {
                    0.
                };
                let instances = scene.room_ghosts(!c.on("rider_model"), probe, limit);
                if let Some(room) = visible {
                    // Interpolate once; the HUD and mesh see the same transform.
                    let ghosts = room
                        .ghosts(Instant::now(), view.eye)
                        .filter(|(_, _, g)| Some(g.id) != cup.hidden());
                    if hud && c.on("cl_drawhud") {
                        ui.room(&view, c.browser.as_deref(), ghosts, |rgb, g| {
                            instances.push((rgb, g))
                        });
                        if c.room_draft.is_none() {
                            ui.room_feed(room, c.browser.as_deref());
                        }
                    } else {
                        instances.extend(ghosts.map(|(_, rgb, g)| (rgb, g)));
                    }
                }
            }
        }
        #[cfg(feature = "rooms")]
        {
            c.cup_ready = None;
            if hud
                && c.on("cl_drawhud")
                && !c.windowed()
                && let Some(session) = &arena
            {
                session.hud(
                    &mut ui,
                    &c,
                    room.as_ref().and_then(social::Room::client),
                    &view,
                );
            }
            if hud
                && cup.hud()
                && c.on("cl_drawhud")
                && !c.windowed()
                && let Some(b) = c.browser.as_deref()
                && let Some(s) = &b.cup.snapshot
            {
                ui.cup_hud(b, s, b.cup.received.elapsed(), cup.caption(), t);
                c.cup_ready = ui.cup_ready_rect(s);
            }
        }
        c.watch.pads = ui.pads;
        ui.foreground(&c, &g, t, &telemetry);
        #[cfg(feature = "rooms")]
        if let (Some(text), Some(room)) = (&c.room_draft, room.as_ref()) {
            ui.room_chat(text, room, c.browser.as_deref());
        }
        #[cfg(feature = "shadow")]
        if let Some(text) = recording.shadow.label {
            ui.status_banner(text);
        }
        if wosnext::SURF_TRIAL {
            ui.status_banner("Enhanced practice  /  Offline  /  No recording");
        }
        #[cfg(all(feature = "rooms", feature = "menu-web"))]
        if let Some((text, ready)) = &c.update_hint {
            ui.update_hint(&c.pad_update(text), *ready, c.front_browser().is_some());
        }
        if let Some(preview) = gpu.fitting.as_mut() {
            ui.inspect(preview, c.mouse);
        }
        let ui_ms = telemetry::since(ui_start);
        let filename = g.shot.then(|| {
            format!(
                "{shots}/{}.png",
                g.shotname.clone().unwrap_or_else(|| SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
                    .to_string())
            )
        });
        gpu.mark(true);
        let drawing = measured.then(Instant::now);
        let presented = if browser_only {
            gpu.render_browser(view.vsync, &ui.verts)?
        } else {
            gpu.render(
                &files,
                &mut scene,
                &view,
                &ui.verts,
                filename.as_deref(),
                g.scenery(),
            )?
        };
        if !presented {
            if let Some(p) = &mut frame_profile {
                p.missed_swap(now);
            }
            continue;
        }
        let render = telemetry::since(drawing);
        let mut interval = None;
        // Only successful frames count. Retain time spent blocked on a
        // missing swapchain image, but don't count the retries as frames.
        if first_submit.is_none() {
            first_submit = Some(Instant::now());
        }
        if let Some(previous) = last_present.replace(now) {
            let ms = now.duration_since(previous).as_secs_f64() * 1000.;
            interval = Some(ms);
            stamps.push(ms);
            sample_ms += ms;
            if sample_ms >= 250. {
                let window = &stamps[sample_at..];
                fps = (window.len() as f64 * 1000. / sample_ms) as f32;
                g.perf = stats(window);
                if !capture && stamps.len() >= 32768 {
                    stamps.clear();
                }
                sample_at = stamps.len();
                sample_ms = 0.;
            }
        }
        if let Some(p) = &mut frame_profile {
            p.finish_interval(now, interval, waited.as_secs_f64() * 1000.);
            if frames % 32 == 0 {
                p.driver_times(gpu.driver_times());
            }
        }
        frames += 1;
        if bench {
            let elapsed = epoch.elapsed().as_secs_f32();
            if elapsed >= 0.25 && begin.is_none() {
                begin = Some(stamps.len());
            }
            if elapsed >= 1.05 {
                let sample = &stamps[begin.unwrap_or(stamps.len())..];
                let summary = format!(
                    "{} {} | {} draws | {} triangles\n",
                    poses[index].0,
                    stats(sample),
                    scene.batches(),
                    scene.triangles()
                );
                print!("{summary}");
                benchlog.push_str(&summary);
                index += 1;
                if index == poses.len() {
                    break;
                }
                epoch = Instant::now();
                begin = None;
            }
        } else if !poses.is_empty() {
            index += 1;
        }
        if let Some(path) = filename {
            c.log(&format!(
                "{path}: cluster {} | {} triangles | {} batches",
                scene.cluster,
                scene.triangles(),
                scene.batches()
            ));
            g.shot = false;
            g.shotname = None;
            if still || frames == poses.len() {
                break;
            }
        }
        // Don't burn an uncapped GPU on a stationary menu after joining.
        // Keep the simulation running, and respect lower user caps.
        let configured = c.num("cl_maxfps");
        let cap = if level.is_empty() {
            60.
        } else if browser_only && !(1.0..=120.0).contains(&configured) {
            120.
        } else {
            configured
        };
        let target = if cap >= 1. {
            Duration::from_secs_f64(1. / f64::from(cap))
        } else {
            Duration::ZERO
        };
        if let Some(w) = &mut g.watch {
            w.frame_took(target, now.elapsed());
        }
        let resting = measured.then(Instant::now);
        let low = if playing && !level.is_empty() {
            c.num("r_lowlatency") as u8
        } else {
            0
        };
        waited = pace.wait(&mut gpu, target, view.vsync, low)?;
        let sleep = (telemetry::since(resting) - waited.as_secs_f64() * 1000.).max(0.);
        if let Some(driver) = gpu.metrics {
            let input = ui_start.unwrap().duration_since(now).as_secs_f64() * 1000. - sim;
            if profile && frames <= 3 {
                startup_samples.push((frames, input, render, driver));
            }
            let (rider_draws, rider_triangles) = if let Some(preview) = gpu.fitting.as_ref() {
                rider::cost(1, 1, u32::from(preview.gear != 0))
            } else if browser_only {
                (0, 0)
            } else {
                let batch = scene.riders();
                rider::cost(
                    batch.instances.len(),
                    batch.palettes.len() as u32,
                    batch.equipped,
                )
            };
            let mut sample = telemetry::Work {
                input: input.max(0.),
                sim,
                ui: ui_ms,
                render,
                sleep,
                driver,
                draws: rider_draws
                    + if browser_only {
                        0
                    } else {
                        scene.batches() + usize::from(!scene.effects.is_empty())
                    },
                triangles: rider_triangles
                    + if browser_only {
                        0
                    } else {
                        scene.triangles() + scene.effects.len() / 3
                    },
                quads: ui.verts.len(),
                index_bytes: gpu.index_bytes,
            };
            if let Some(p) = &mut frame_profile {
                p.record(frames, sample, gpu.visibility_ms, frame.ticks);
            }
            // The HUD counts every wait for the card or the screen together.
            sample.driver.acquire += waited.as_nanos() as u64;
            telemetry.submit(sample, interval, [cap, view.vsync as u8 as f32]);
        }
    }
    if capture || profile {
        telemetry.report();
    }
    if let Some(p) = frame_profile {
        pace.report();
        p.report();
    }
    for (frame, input, render, d) in startup_samples {
        eprintln!(
            "startup {frame}: input {input:.3} render {render:.3} acquire {:.3} copy {:.3} encode {:.3} submit {:.3} ms",
            d.acquire as f64 / 1e6,
            d.upload as f64 / 1e6,
            d.encode as f64 / 1e6,
            d.submit as f64 / 1e6
        );
    }
    if let Some(first) = first_submit {
        eprintln!(
            "display startup to first scene submit: {:.3} ms; first gameplay submit: {:.3} ms",
            (first - display_start).as_secs_f64() * 1000.,
            (first - start).as_secs_f64() * 1000.
        );
    }
    #[cfg(feature = "rooms")]
    if let Some(active) = room {
        if remember
            && active.connected()
            && let Some((dir, surf_rooms::Scope::Internet)) = invitation
            && social::auto::remember(dir).is_err()
        {
            eprintln!("Unable to remember this server. Check cfg/ permissions.");
        }
        retiring = active.disconnect();
    }
    recording.finish(&mut c);
    g.leave_map();
    kept |= g.last_times(&mut c);
    sender.finish(kept, &c);
    c.finish_history();
    // At process exit only: give QUIC time to release the ticket. No wait on
    // the render path, interactive leave, or a successful map change.
    #[cfg(feature = "rooms")]
    if let Some(worker) = retiring {
        let _ = worker.join();
    }
    if c.dirty && !has("--factory") {
        c.save("config")?;
    }
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    if let Some(u) = updater {
        u.finish();
    }
    println!(
        "{} | {ri} playback ticks | pos {:?} velocity {:?}",
        stats(&stamps),
        g.player.pos,
        g.player.vel
    );
    if g.course.is_some() {
        println!("{} | {} teleports", g.course_label, g.player.teleports);
    }
    if bench {
        fs::write("logs/bench-views.txt", benchlog)?;
    }
    if capture {
        fs::write(
            "logs/frame-ms.txt",
            stamps
                .iter()
                .map(|x| format!("{x:.6}\n"))
                .collect::<String>(),
        )?;
    }
    if let Some(next) = g.change.take() {
        drop(sound);
        drop(gpu);
        drop(g);
        drop(c);
        return switch(&next, &args);
    }
    Ok(())
}
// Enhanced saves and rewind belong to this session only. Never open the
// standard run catalogue, recovery files or recorder, even after a map swap.
/// Most maps use things from Counter-Strike: Source, and not everybody has it.
/// Say once why this one looks plain and that it can be helped.
fn borrowed(scene: &scene::Scene, g: &mut play::Game) -> bool {
    // A few are missing on many maps, with everything installed too.
    if scene.missing.len() + scene.skipped_props < 8 {
        return false;
    }
    g.saves.news(
        "This map uses Counter-Strike: Source. Install it in Steam to see and hear all of it.",
        false,
    );
    true
}

fn open_session(g: &mut play::Game, level: &str, disk: bool, c: &mut console::Console) {
    g.open_saves(level, disk && !wosnext::SURF_TRIAL, c);
    if wosnext::SURF_TRIAL {
        c.log("Enhanced practice: offline, no recordings or submissions. Saves last until you leave this map.");
    } else {
        g.open_runs(level, disk, c);
    }
}

// Pre-video commands and one-shot captures only: strip the original input
// script and re-enter through normal startup under the same launcher lock.
fn switch(level: &str, args: &[String]) -> Result<()> {
    #[cfg(unix)]
    use std::os::unix::process::CommandExt;
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    cmd.args(["--map", level, "--switched"]);
    if let Some(n) = opt(args, "--load-threads") {
        cmd.args(["--load-threads", n]);
    }
    if let Some(mib) = opt(args, "--light-cache-mib") {
        cmd.args(["--light-cache-mib", mib]);
    }
    if let Some(mib) = opt(args, "--vtf-cache-mib") {
        cmd.args(["--vtf-cache-mib", mib]);
    }
    if let Some(mib) = opt(args, "--texture-cache-mib") {
        cmd.args(["--texture-cache-mib", mib]);
    }
    if let Some(kib) = opt(args, "--log-kib") {
        cmd.args(["--log-kib", kib]);
    }
    for flag in [
        "--validate",
        "--offline",
        "--preview",
        "--practice",
        "--gamepad",
        "--factory",
        "--no-hud",
        "--no-log",
        "--history",
        "--cold-gpu",
        "--profile-frames",
        "--load-profile",
        "--sound",
        "--no-sound",
    ] {
        if args.iter().any(|x| x == flag) {
            cmd.arg(flag);
        }
    }
    #[cfg(unix)]
    {
        Err(cmd.exec().into())
    }
    #[cfg(windows)]
    {
        check(cmd.status()?.success(), "map switch failed")
    }
}
/// What an update may interrupt, and what it may not.
#[cfg(all(feature = "rooms", feature = "menu-web"))]
fn update_scene(g: &play::Game, c: &console::Console, level: &str, arena: bool) -> update::Scene {
    let b = c.browser.as_deref();
    let cup = b.is_some_and(|b| b.cup.room().is_some());
    update::Scene {
        idle: level.is_empty()
            && g.change.is_none()
            && c.room_draft.is_none()
            && !c.visible
            && b.is_some_and(|b| !b.occupied()),
        running: g.course.as_ref().is_some_and(|c| c.attempt().running()),
        match_on: arena || cup,
    }
}
fn main() {
    let result = run();
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    let result = result.and_then(|()| Ok(update::follow()?));
    if let Err(e) = result {
        eprintln!("wosnext: {e}");
        std::process::exit(1)
    }
}

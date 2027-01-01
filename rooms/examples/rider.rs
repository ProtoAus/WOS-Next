// SPDX-License-Identifier: GPL-2.0-or-later
//! A deterministic local display peer for the isolated room tests. Not a game client.
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};
use surf_rooms::{Activity, Client, Pose, Scope, Status};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let [_, key, rev, options @ ..] = args.as_slice() else {
        panic!("rider DIR REV [--stay | --demo-lobby ANUBIS_SHA256]")
    };
    let demo = match options {
        [flag, hash] if flag == "--demo-lobby" => {
            let mut build = [0; 32];
            assert!(hash.len() == 64 && hash.is_ascii());
            for (i, b) in build.iter_mut().enumerate() {
                *b = u8::from_str_radix(&hash[2 * i..2 * i + 2], 16).unwrap();
            }
            Some(Activity {
                map: "surf_anubis".into(),
                build,
                route: Some((0, 1)),
                paint: [0x353d4c, 0xffc345],
                gear: 0,
                epoch: 1,
            })
        }
        _ => None,
    };
    let stay = options == ["--stay"] || demo.is_some();
    let mut client = if demo.is_some() {
        Client::connect_directory(Path::new(key), rev, Scope::Local)
    } else {
        Client::connect(Path::new(key), rev)
    }
    .unwrap();
    let start = Instant::now();
    let mut hello = false;
    let mut lines = 0;
    let mut peak = 0;
    let mut displays = 0;
    let mut tick = 0;
    while stay || start.elapsed() < Duration::from_secs(40) {
        let t = start.elapsed().as_secs_f32();
        let feet = [235., 80. * (t * 1.2).sin(), -80.];
        client.frame(
            Instant::now(),
            Some(Pose {
                tick,
                feet,
                yaw: 180.,
                pitch: 0.,
                ducked: false,
                cut: 0,
            }),
        );
        tick += 1;
        if client.status() == Status::Offline {
            break;
        }
        peak = peak.max(client.members().len());
        // Count only the desktop player's live run, not other simulated
        // riders or a stationary tick-zero HUD benchmark using this ticket.
        if client.members().iter().any(|m| {
            m.name() == "rider0" && m.ghost(Instant::now()).is_some_and(|g| g.pose.tick > 0)
        }) {
            displays += 1;
        }
        if let Some(activity) = &demo
            && client.activity().epoch == 0
        {
            client.publish(activity.clone());
        }
        if !hello
            && client.members().iter().any(|m| {
                m.name() == "rider0" && (demo.is_none() || client.activity().same_map(m.activity()))
            })
        {
            hello = client.say(if demo.is_some() {
                "Hello! This is a local test peer."
            } else {
                "See you at the next ramp!"
            });
        }
        if lines == 0
            && client
                .lines()
                .any(|line| line == "rider0: hello from flight" || line == "rider0: hello")
        {
            lines = 1;
            if stay {
                client.say("Hello! This is a local test peer.");
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    println!("peak={peak} visible={displays} chat={lines}");
    client.shutdown();
}

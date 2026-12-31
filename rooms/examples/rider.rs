// SPDX-License-Identifier: GPL-2.0-or-later
//! A deterministic local display peer for the isolated room tests. Not a game client.
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};
use surf_rooms::{Client, Pose, Status};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let [_, key, rev, options @ ..] = args.as_slice() else {
        panic!("rider DIR REV [--stay]")
    };
    let stay = options == ["--stay"];
    let mut client = Client::connect(Path::new(key), rev).unwrap();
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
        if !hello && client.members().iter().any(|m| m.name() == "rider0") {
            hello = client.say("See you at the next ramp!");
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

// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn step(m: &mut Movement, tick: u64, a: Player, b: Player, cmd: Cmd) -> u16 {
    assert!(m.tick(tick, &a, &b, &cmd));
    let pending = std::mem::take(&mut m.pending);
    assert!(!m.tick(tick, &a, &b, &cmd));
    assert_eq!(m.pending, 0);
    pending
}

#[test]
fn ground_steps_are_tick_driven_and_require_input() {
    let cmd = Cmd {
        dt: 0.01,
        forward: 450.,
        ..Cmd::default()
    };
    for (speed, expected) in [(100., 2), (200., 5), (400., 7), (2000., 0)] {
        let mut m = Movement::default();
        let p = Player {
            grounded: 1,
            vel: [speed, 0., 0.],
            ..Player::default()
        };
        let steps = (1..=210)
            .filter(|&t| step(&mut m, t, p, p, cmd) == STEP)
            .count();
        assert_eq!(steps, expected);
        // Faster than a run is a slide, heard like one on a ramp.
        assert_eq!((m.sliding, m.riding), (speed > 430., speed > 430.));
        for tick in 211..=310 {
            assert_eq!(step(&mut m, tick, p, p, Cmd { forward: 0., ..cmd }), 0);
        }
    }
}

#[test]
fn contact_material_is_captured_on_the_correct_tick_before_mixer_submission() {
    use crate::play::{Spawn, surf::Hulls};
    let floor = Player {
        grounded: 1,
        pos: [0., 0., 16.],
        vel: [200., 0., 0.],
        ..Default::default()
    };
    let mut g = Game::spawn(Spawn::local(floor));
    g.crash_map = Some(Box::new(Hulls::sound_fixture()));
    let mut m = Movement::default();
    g.prev = floor;
    g.player = Player {
        pos: [0., 0., 26.],
        vel: [0., 0., 260.],
        ..Default::default()
    };
    g.cmd.jump = 1;
    assert!(m.observe(&g));
    assert_eq!(m.pending, TAKEOFF);
    assert_eq!(
        m.surfaces().to_le_bytes(),
        [6, 0, 0, 0, 0, 0, 0, 0],
        "takeoff should have used previous panel floor"
    );
    g.ticks += 1;
    g.prev = g.player;
    assert!(m.observe(&g));
    assert_eq!(
        m.surfaces() & 255,
        6,
        "air tick should not recolor the pending jump"
    );
    g.prev.vel[2] = -500.;
    g.player = floor;
    g.ticks += 1;
    m = Movement::default();
    assert!(m.observe(&g));
    assert_eq!((m.pending, m.surfaces()), (LAND, 6 << 8));
    g.prev = Player {
        pos: [53., 0., 0.],
        vel: [-600., 0., 0.],
        ..Default::default()
    };
    g.player = Player {
        pos: [48.03125, 0., 0.],
        ..Default::default()
    };
    g.ticks += 1;
    assert!(m.observe(&g));
    assert_eq!(m.pending, LAND | IMPACT);
    assert_eq!(
        m.surfaces().to_le_bytes(),
        [0, 6, 0, 2, 0, 0, 0, 0],
        "independent wall and foot"
    );
    g.ticks += 1;
    g.prev = floor;
    g.player = floor;
    g.cmd.forward = 450.;
    g.cmd.jump = 0;
    m = Movement {
        stride: 0.999,
        ..Default::default()
    };
    assert!(m.observe(&g));
    assert_eq!((m.pending, m.surfaces()), (STEP, 6 << 16));
    // A render stall can coalesce two different foot cues.
    g.cmd.dt = 0.015;
    for _ in 0..9 {
        g.ticks += 1;
        assert!(m.observe(&g));
    }
    g.cmd.jump = 1;
    g.prev.pos = [180., 0., 16.];
    g.player = Player {
        pos: [182., 0., 21.],
        vel: [200., 0., 280.],
        ..Default::default()
    };
    g.ticks += 1;
    assert!(m.observe(&g));
    assert_eq!((m.pending, m.surfaces()), (STEP | TAKEOFF, 6 << 16));
    m.ramp_sound = Footing::Silent;
    assert_eq!(m.surfaces().to_le_bytes(), [0, 0, 6, 0, 255, 0, 0, 0]);
}

#[test]
fn stride_and_immediate_jump_do_not_stack_before_submit() {
    let mut m = Movement {
        stride: 0.99,
        ..Movement::default()
    };
    let mut cmd = Cmd {
        dt: 0.015,
        forward: 450.,
        ..Cmd::default()
    };
    let run = Player {
        grounded: 1,
        vel: [250., 0., 0.],
        ..Player::default()
    };
    let jump = Player {
        vel: [250., 0., 290.],
        ..Player::default()
    };
    assert!(m.tick(1, &run, &run, &cmd));
    cmd.jump = 1;
    assert!(m.tick(2, &run, &jump, &cmd));
    assert_eq!(m.pending, STEP);
}

#[test]
fn ordinary_jump_has_only_a_takeoff_even_when_ground_contact_clips_speed() {
    let cmd = Cmd {
        dt: 0.01,
        jump: 1,
        ..Cmd::default()
    };
    for speed in [0., 250., 1800.] {
        let mut m = Movement::default();
        let ground = Player {
            grounded: 1,
            ..Player::default()
        };
        let mut air = Player {
            vel: [speed, 0., 294.],
            ..Player::default()
        };
        assert_eq!(step(&mut m, 1, ground, air, cmd), TAKEOFF);
        for tick in 2..=75 {
            let mut next = air;
            next.vel[2] -= 8.;
            assert_eq!(step(&mut m, tick, air, next, cmd), 0);
            air = next;
        }
        assert_eq!(step(&mut m, 76, air, ground, cmd), 0);
        air.vel[2] = 294.;
        assert_eq!(step(&mut m, 77, ground, air, cmd), TAKEOFF);
    }
}

#[test]
fn only_hard_falls_land_and_a_close_rejump_is_one_contact() {
    let cmd = Cmd {
        dt: 0.01,
        ..Cmd::default()
    };
    let ground = Player {
        grounded: 1,
        ..Player::default()
    };
    for (z, cue) in [(-100., 0), (-350., 0), (-351., LAND), (-800., LAND)] {
        let mut m = Movement::default();
        let air = Player {
            vel: [1600., 0., z],
            ..Player::default()
        };
        assert_eq!(step(&mut m, 1, air, ground, cmd), cue);
        assert_eq!(step(&mut m, 2, ground, ground, cmd), 0);
        let jump = Player {
            vel: [0., 0., 294.],
            ..air
        };
        assert_eq!(
            step(&mut m, 3, ground, jump, Cmd { jump: 1, ..cmd }),
            if cue == LAND { 0 } else { TAKEOFF }
        );
        for tick in 4..=20 {
            assert_eq!(step(&mut m, tick, jump, jump, cmd), 0);
        }
        assert_eq!(step(&mut m, 21, air, ground, cmd), cue);
    }
}

#[test]
fn ramp_gaps_and_brush_edges_do_not_fake_landings_or_impacts() {
    let mut m = Movement::default();
    let cmd = Cmd {
        dt: 0.01,
        ..Cmd::default()
    };
    let air = Player {
        vel: [200., 0., -700.],
        ..Player::default()
    };
    let ramp = Player {
        boarding: 1,
        vel: [900., 0., -700.],
        ..air
    };
    let floor = Player {
        grounded: 1,
        vel: [900., 0., 0.],
        ..Player::default()
    };
    assert_eq!(step(&mut m, 1, air, ramp, cmd), 0);
    assert_eq!(step(&mut m, 2, ramp, air, cmd), 0);
    assert_eq!(step(&mut m, 3, air, ramp, cmd), 0);
    assert_eq!(step(&mut m, 4, ramp, air, cmd), 0);
    assert_eq!(step(&mut m, 5, air, floor, cmd), 0);
    assert_eq!(step(&mut m, 6, floor, air, cmd), 0);
    for tick in 7..=16 {
        assert_eq!(step(&mut m, tick, air, air, cmd), 0);
    }
    assert_eq!(step(&mut m, 17, air, ramp, cmd), 0);
    assert_eq!(step(&mut m, 18, ramp, air, cmd), 0);
    for tick in 19..=28 {
        assert_eq!(step(&mut m, tick, air, air, cmd), 0);
    }
    assert_eq!(step(&mut m, 29, air, floor, cmd), LAND);
}

#[test]
fn moving_contacts_strafes_and_discontinuities() {
    let mut m = Movement::default();
    let mut cmd = Cmd {
        dt: 0.01,
        ..Cmd::default()
    };
    let air = Player {
        vel: [800., 0., -200.],
        ..Player::default()
    };
    let board = Player { boarding: 1, ..air };
    let ground = Player {
        grounded: 1,
        vel: [200., 0., 0.],
        ..air
    };
    let stop = Player {
        vel: [0.; 3],
        ..ground
    };
    assert_eq!(step(&mut m, 1, air, board, cmd), 0);
    assert!(m.riding && m.speed > 0);
    assert_eq!(step(&mut m, 2, board, board, cmd), 0);
    assert_eq!(step(&mut m, 3, board, ground, cmd), 0);
    assert!(!m.riding && m.speed == 200);
    assert_eq!(step(&mut m, 4, ground, stop, cmd), IMPACT);
    assert_eq!(step(&mut m, 5, ground, stop, cmd), 0);
    let jump = Player {
        vel: [200., 0., 250.],
        ..air
    };
    assert_eq!(
        step(&mut m, 6, ground, jump, Cmd { jump: 1, ..cmd }),
        TAKEOFF
    );
    cmd.side = -450.;
    assert_eq!(step(&mut m, 7, air, air, cmd), 0);
    for tick in 8..=21 {
        assert_eq!(step(&mut m, tick, air, air, cmd), 0);
    }
    cmd.side = 450.;
    assert_eq!(step(&mut m, 22, air, air, cmd), 0);
    let arrival = Player {
        teleports: 1,
        ..ground
    };
    assert_eq!(step(&mut m, 23, arrival, arrival, cmd), WARP);
    m.pending = STEP | BREAK;
    assert_eq!(step(&mut m, 3, stop, stop, cmd), 0); // rewind
}

#[test]
fn strafe_uses_pre_push_projection_not_left_or_right_edges() {
    let mut m = Movement::default();
    let mut cmd = Cmd {
        side: 450.,
        ..Cmd::native_defaults()
    };
    let air = Player {
        vel: [800., 0., 0.],
        ..Default::default()
    };
    for tick in 1..=20 {
        cmd.side = -cmd.side;
        assert_eq!(step(&mut m, tick, air, air, cmd), 0);
        assert_eq!(m.surf(0.), 0, "perpendicular input is not loss");
    }
    let mut early = Player {
        vel: [800., 12., 0.],
        ..air
    };
    assert_eq!(strafe_level(&early, &cmd), 0., "grade exactly 0.35");
    early.vel[1] = 30.;
    let filled = Player {
        vel: [800., -30., 0.],
        ..air
    };
    assert_eq!(step(&mut m, 21, early, filled, cmd), 0);
    let neutral = 0.05f32 + 0.30 * (0.15f32 / 0.65).sqrt();
    assert!((m.strafe - neutral).abs() < 0.0001);
    assert_eq!(step(&mut m, 22, filled, filled, cmd), 0);
    assert_eq!(m.surf(0.), 0);
    let loss = Player { yaw: -90., ..air };
    for tick in 23..=40 {
        assert_eq!(step(&mut m, tick, loss, loss, cmd), 0);
        assert_eq!(m.surf(0.), 255, "sustained loss, not a one-shot");
    }
    cmd.side = -450.;
    assert!((strafe_level(&Player { yaw: 90., ..air }, &cmd) - 0.35).abs() < 0.0001);
    assert_eq!(strafe_level(&loss, &cmd), 0.);
    cmd.side = 0.;
    cmd.forward = -450.;
    for (speed, gain) in [(100., 0.), (250., 0.175), (400., 0.35)] {
        let p = Player {
            vel: [speed, 0., 0.],
            ..air
        };
        assert!((strafe_level(&p, &cmd) - gain).abs() < 0.0001);
    }
    cmd.airaccelerate = 5.;
    let rising = Player {
        vel: [800., 0., 140.],
        ..air
    };
    assert!((strafe_level(&rising, &cmd) - 0.35 * 4.875 / 30.).abs() < 0.0001);
}

#[test]
fn ramp_contact_and_short_gaps_suppress_strafe() {
    let mut m = Movement::default();
    let cmd = Cmd {
        side: 450.,
        ..Cmd::native_defaults()
    };
    let air = Player {
        vel: [0., 800., 0.],
        ..Default::default()
    };
    let ramp = Player { boarding: 1, ..air };
    assert_eq!(step(&mut m, 1, air, ramp, cmd), 0);
    assert!(m.riding && m.strafe == 0. && m.surf(0.) == 127);
    m.ramp_normal = [0., -0.8];
    assert_eq!(m.surf(0.), 25);
    assert_eq!(m.surf(90.), 127);
    assert_eq!(m.surf(180.), 229);
    for tick in 2..=6 {
        assert_eq!(
            step(&mut m, tick, if tick == 2 { ramp } else { air }, air, cmd),
            0
        );
        assert_eq!(m.surf(0.), 0, "contact gap <= 75ms");
    }
    assert_eq!(step(&mut m, 7, air, air, cmd), 0);
    assert_eq!(m.surf(0.), 255, "90ms off ramp");
    let ground = Player { grounded: 1, ..air };
    assert_eq!(step(&mut m, 8, air, ground, cmd), 0);
    assert_eq!(m.surf(0.), 0);
}

fn wave(bits: u16, channels: u16, data: &[u8]) -> Vec<u8> {
    let mut wav = b"RIFF\0\0\0\0WAVEJUNK\x01\0\0\0a\0fmt \x10\0\0\0\x01\0".to_vec();
    let stride = bits / 8 * channels;
    wav.extend(channels.to_le_bytes());
    wav.extend(12000u32.to_le_bytes());
    wav.extend((12000u32 * stride as u32).to_le_bytes());
    wav.extend(stride.to_le_bytes());
    wav.extend(bits.to_le_bytes());
    wav.extend(b"data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    if data.len() % 2 == 1 {
        wav.push(0);
    }
    let len = (wav.len() - 8) as u32;
    wav[4..8].copy_from_slice(&len.to_le_bytes());
    wav
}

#[test]
fn pcm_decodes_padded_chunks_mono_stereo_and_loops() {
    let mono = wave(8, 1, &[64, 192].repeat(600));
    let clip = pcm::decode(0, &mono).unwrap();
    assert_eq!(clip.len(), 4800);
    assert_eq!(&clip[240..245], &[-0.5, -0.25, 0., 0.25, 0.5]);
    assert_eq!((clip[0], clip[4799]), (0., 0.));
    let stereo = wave(16, 2, &[0, 0x40, 0, 0xe0].repeat(1200));
    let ramp = pcm::decode(sounds::SCRAPE, &stereo).unwrap();
    assert_eq!(ramp.len(), 4800 - 960);
    assert!(ramp.iter().all(|&x| x == 0.125));
    let wind = pcm::decode(sounds::STRAFE, &wave(8, 1, &[192; 12000])).unwrap();
    assert_eq!(wind.len(), 48000 - 960);
    assert!(wind.iter().all(|&x| x == 0.5));
}

const BANK_LIMIT: usize = 10 * (1 << 20); // 10 MiB

#[test]
fn surface_bank_has_bounded_steps_impacts_and_loops() {
    let short = wave(8, 1, &[192; 24000]);
    let long = wave(8, 1, &[192; 60000]);
    let air = wave(8, 1, &[192; 132000]);
    assert_eq!((sounds::STEPS, sounds::COUNT), (17 * 4, 76));
    let mut frames = 0;
    for i in 0..sounds::COUNT {
        let bytes = if i < sounds::SCRAPE {
            &short
        } else if i == sounds::AIR {
            &air
        } else {
            &long
        };
        let clip = pcm::decode(i, bytes).unwrap();
        frames += clip.capacity();
        if i < sounds::SCRAPE {
            let ms = if i < sounds::STEPS { 300 } else { 500 };
            assert_eq!(clip.len(), ms * 48);
            assert_eq!((clip[0], clip[clip.len() - 1]), (0., 0.));
            assert_eq!(clip[clip.len() / 2], 0.5);
        } else {
            let seconds = if i == sounds::AIR { 11 } else { 5 };
            assert_eq!(clip.len(), seconds * 48000 - 960);
            assert!(clip.iter().all(|&x| x == 0.5));
        }
    }
    assert!(frames * 4 < BANK_LIMIT);
    assert!(pcm::decode(sounds::COUNT, &short).is_none());
}

#[test]
fn malformed_or_oversized_wav_falls_back() {
    let mut wav = wave(16, 1, &[0; 600]);
    for end in 0..wav.len() {
        assert!(pcm::decode(0, &wav[..end]).is_none());
    }
    for offset in [4, 16, 26, 30, 32, 34, 38, 42, 44, 50] {
        let original = wav[offset];
        wav[offset] = 255;
        assert!(pcm::decode(0, &wav).is_none());
        wav[offset] = original;
    }
    assert!(pcm::decode(0, &wave(16, 1, &[0; 601])).is_none());
    assert!(pcm::decode(0, &wave(8, 1, &[0; 24001])).is_none());
    assert!(pcm::decode(sounds::SCRAPE, &wave(8, 1, &[0; 60001])).is_none());
}

#[test]
#[ignore = "requires local CS:S or equivalent Steam sound VPKs"]
fn steam_movement_bank() {
    let mut calls = [0; sounds::COUNT];
    let bank = sounds::load(|slot, bytes| {
        calls[slot] += 1;
        pcm::decode(slot, bytes)
    });
    assert_eq!(calls, [1; sounds::COUNT]);
    let frames: usize = bank.iter().map(Vec::len).sum();
    assert!(bank.iter().map(Vec::capacity).sum::<usize>() * 4 < BANK_LIMIT);
    for clip in bank {
        assert!(clip.iter().all(|s| s.abs() <= 1.));
        assert!(clip.iter().any(|s| s.abs() > 0.01));
    }
    eprintln!(
        "{} local effects ({} footsteps): {} bytes decoded",
        sounds::COUNT,
        sounds::STEPS,
        frames * 4
    );
}

#[test]
fn speed_bed_uses_full_speed_including_falls_floors_and_ramps() {
    let mut m = Movement::default();
    let slide = Player {
        vel: [2000., 0., 0.],
        grounded: 1,
        ..Player::default()
    };
    let drop = Player {
        vel: [1200., 0., -1600.],
        ..Player::default()
    };
    assert_eq!(step(&mut m, 1, slide, slide, Cmd::default()), 0);
    assert_eq!(m.speed, 2000);
    assert_eq!(step(&mut m, 2, drop, drop, Cmd::default()), 0);
    assert_eq!(m.speed, 2000);
    let ride = Player {
        boarding: 1,
        ..drop
    };
    assert_eq!(step(&mut m, 3, ride, ride, Cmd::default()), 0);
    assert!(m.riding && m.speed == 2000);
}

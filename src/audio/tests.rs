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
    for (speed, expected) in [(100., 2), (200., 5), (2000., 7)] {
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
        for tick in 211..=310 {
            assert_eq!(step(&mut m, tick, p, p, Cmd { forward: 0., ..cmd }), 0);
        }
    }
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
    assert_eq!(step(&mut m, 1, air, ramp, cmd), BOARD);
    assert_eq!(step(&mut m, 2, ramp, air, cmd), 0);
    assert_eq!(step(&mut m, 3, air, ramp, cmd), 0);
    assert_eq!(step(&mut m, 4, ramp, air, cmd), 0);
    assert_eq!(step(&mut m, 5, air, floor, cmd), 0);
    assert_eq!(step(&mut m, 6, floor, air, cmd), 0);
    for tick in 7..=16 {
        assert_eq!(step(&mut m, tick, air, air, cmd), 0);
    }
    assert_eq!(step(&mut m, 17, air, ramp, cmd), BOARD);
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
    assert_eq!(step(&mut m, 1, air, board, cmd), BOARD);
    assert!(m.riding && m.speed > 0);
    assert_eq!(step(&mut m, 2, board, board, cmd), 0);
    assert_eq!(step(&mut m, 3, board, ground, cmd), 0);
    assert!(!m.riding && m.speed == 0);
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
    assert_eq!(step(&mut m, 7, air, air, cmd), LEFT);
    for tick in 8..=21 {
        assert_eq!(step(&mut m, tick, air, air, cmd), 0);
    }
    cmd.side = 450.;
    assert_eq!(step(&mut m, 22, air, air, cmd), RIGHT);
    let arrival = Player {
        teleports: 1,
        ..ground
    };
    assert_eq!(step(&mut m, 23, arrival, arrival, cmd), WARP);
    m.pending = STEP | BREAK;
    assert_eq!(step(&mut m, 3, stop, stop, cmd), 0); // rewind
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
    let ramp = pcm::decode(6, &stereo).unwrap();
    assert_eq!(ramp.len(), 4800 - 960);
    assert!(ramp.iter().all(|&x| x == 0.125));
    let whoosh = pcm::decode(5, &wave(8, 1, &[192; 12000])).unwrap();
    assert_eq!((whoosh.len(), whoosh[0], whoosh[9599]), (9600, 0., 0.));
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
    assert!(pcm::decode(6, &wave(8, 1, &[0; 72001])).is_none());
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
    assert!(frames * 4 < 5 << 20);
    for clip in bank {
        assert!(clip.iter().all(|s| s.abs() <= 1.));
        assert!(clip.iter().any(|s| s.abs() > 0.01));
    }
    eprintln!(
        "{} local effects: {} bytes decoded",
        sounds::COUNT,
        frames * 4
    );
}

#[test]
fn wind_uses_airborne_speed_including_falls() {
    let mut m = Movement::default();
    let slide = Player {
        vel: [1000., 0., 0.],
        grounded: 1,
        ..Player::default()
    };
    let drop = Player {
        vel: [0., 0., -1000.],
        ..Player::default()
    };
    assert_eq!(step(&mut m, 1, slide, slide, Cmd::default()), 0);
    assert_eq!(m.speed, 0);
    assert_eq!(step(&mut m, 2, drop, drop, Cmd::default()), 0);
    assert!(m.speed > 0);
}

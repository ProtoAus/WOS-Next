// SPDX-License-Identifier: GPL-2.0-or-later
#![no_main]

use libfuzzer_sys::fuzz_target;
use wosnext::{
    commands::{Input, Route, Tape},
    digest,
    simulation::Cmd,
};

// The parser never needs a game installation. Keep direct coverage of arbitrary
// bytes, and exercise the frame decoder with an internally consistent envelope.
fuzz_target!(|bytes: &[u8]| {
    if let Ok(tape) = Tape::decode(bytes) {
        assert_eq!(tape.encode().unwrap(), bytes);
    }
    let Some((&selector, commands)) = bytes.split_first() else {
        return;
    };
    let route = match selector % 4 {
        0 => Route::MAIN,
        stage => Route::stage(stage.into()).unwrap(),
    };
    let neutral = Input::capture([0.; 2], &Cmd::default()).unwrap();
    let valid = Tape {
        route,
        inputs: vec![neutral; commands.len().div_ceil(24).clamp(2, 64)],
        elapsed_ticks: 1,
    };
    let mut tape = valid.encode().unwrap();
    let decoded = Tape::decode(&tape).unwrap();
    assert_eq!(decoded.route, valid.route);
    assert_eq!(decoded.elapsed_ticks, valid.elapsed_ticks);
    assert_eq!(decoded.inputs, valid.inputs);
    let end = tape.len() - 32;
    let (body, checksum) = tape.split_at_mut(end);
    let frames = &mut body[36..];
    let n = frames.len().min(commands.len());
    frames[..n].copy_from_slice(&commands[..n]);
    checksum.copy_from_slice(&digest(body));
    if let Ok(decoded) = Tape::decode(&tape) {
        assert_eq!(decoded.route, route);
        assert_eq!(decoded.encode().unwrap(), tape);
    }
});

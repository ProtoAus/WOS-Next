// SPDX-License-Identifier: GPL-2.0-or-later
#![no_main]

use libfuzzer_sys::fuzz_target;
use wosnext::{
    commands::{Input, MAPS, MAX_TICKS, Recording, Route, Tape},
    digest,
    simulation::Cmd,
};

fn decode(bytes: &[u8]) -> wosnext::Result<Tape> {
    let decoded = Tape::decode(bytes);
    let stream = Recording::open(std::io::Cursor::new(bytes), MAX_TICKS);
    assert_eq!(decoded.is_ok(), stream.is_ok());
    decoded
}

// The parser never needs a game installation. Keep direct coverage of arbitrary
// bytes, and exercise the frame decoder with an internally consistent envelope.
fuzz_target!(|bytes: &[u8]| {
    if let Ok(tape) = decode(bytes) {
        assert_eq!(tape.encode().unwrap(), bytes);
    }
    let Some((&selector, commands)) = bytes.split_first() else {
        return;
    };
    let map = &MAPS[usize::from(selector >> 4) % MAPS.len()];
    let route = match u32::from(selector & 15) % (map.stages + 1) {
        stage if stage == 0 || map.stages == 1 => Route::MAIN,
        stage => Route::stage(stage).unwrap(),
    };
    // One go, or a longer line that may hold restarts.
    let from = [None, Some(Route::MAIN), Some(route)][commands.len() % 3];
    let neutral = Input::capture([0.; 2], &Cmd::default()).unwrap();
    let valid = Tape {
        map,
        route,
        from,
        inputs: vec![neutral; commands.len().div_ceil(24).clamp(2, 64)],
        elapsed_ticks: 1,
    };
    let mut tape = valid.encode().unwrap();
    let decoded = decode(&tape).unwrap();
    assert_eq!((decoded.map, decoded.route), (valid.map, valid.route));
    assert_eq!(decoded.from, valid.from);
    assert_eq!(decoded.elapsed_ticks, valid.elapsed_ticks);
    assert_eq!(decoded.inputs, valid.inputs);
    let end = tape.len() - 32;
    let (body, checksum) = tape.split_at_mut(end);
    let frames = &mut body[36..];
    let n = frames.len().min(commands.len());
    frames[..n].copy_from_slice(&commands[..n]);
    checksum.copy_from_slice(&digest(body));
    if let Ok(decoded) = decode(&tape) {
        assert_eq!((decoded.map, decoded.route), (map, route));
        assert_eq!(decoded.encode().unwrap(), tape);
    }
});

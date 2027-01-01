// SPDX-License-Identifier: GPL-2.0-or-later
use std::{fs::File, io::Read, os::unix::fs::OpenOptionsExt, path::Path};
use wosnext::{
    Result,
    commands::{MAX_BYTES, Tape},
};

pub fn load(path: &Path) -> Result<Tape> {
    // Reject pipes without waiting for a writer. Linux O_NONBLOCK is ignored for regular files.
    const O_NONBLOCK: i32 = 0o4000;
    let file = File::options()
        .read(true)
        .custom_flags(O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err("recording must be a regular file".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err("recording exceeds SurfLab size limit".into());
    }
    Tape::decode(&bytes)
}

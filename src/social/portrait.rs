// SPDX-License-Identifier: GPL-2.0-or-later
//! The sender returns the linked WOS handle, never a Steam ID. Look only in
//! avatarcache, on the login worker. No most-recent account or prefix matches.
use std::path::Path;

pub(super) fn cached(handle: &str) -> Option<Vec<u8>> {
    let home = std::env::var_os("HOME")?;
    let mut visited = Vec::new();
    for root in [
        ".local/share/Steam",
        ".steam/steam",
        ".steam/root",
        ".steam/debian-installation",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    ] {
        let Ok(dir) = Path::new(&home)
            .join(root)
            .join("config/avatarcache")
            .canonicalize()
        else {
            continue;
        };
        if visited.contains(&dir) {
            continue;
        }
        if let Some(pixels) = find(&dir, handle) {
            return Some(pixels);
        }
        visited.push(dir);
    }
    None
}

fn find(dir: &Path, handle: &str) -> Option<Vec<u8>> {
    for file in dir.read_dir().ok()?.take(4096).flatten() {
        let name = file.file_name();
        let Some(id) = name.to_str().and_then(|s| s.strip_suffix(".png")) else {
            continue;
        };
        if id.len() != 17
            || !id.bytes().all(|b| b.is_ascii_digit())
            || &wosnext::hash(id.as_bytes())[..12] != handle
            || !file.file_type().ok()?.is_file()
        {
            continue;
        }
        return decode(&wosnext::bounded(file.path(), 512 << 10).ok()?);
    }
    None
}

fn decode(data: &[u8]) -> Option<Vec<u8>> {
    unsafe extern "C" {
        fn decode_avatar_png(data: *const u8, len: usize, out: *mut u8) -> i32;
    }
    let mut rgba = vec![0; 512 * 512 * 4];
    // SAFETY: the decoder bounds both dimensions before writing RGBA and
    // retains no pointer to either slice. Steam stores square PNG files.
    let d = unsafe { decode_avatar_png(data.as_ptr(), data.len(), rgba.as_mut_ptr()) } as usize;
    if !(1..=512).contains(&d) {
        return None;
    }
    let mut pixels = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let pixel = ((y * 2 + 1) * d / 128 * d + (x * 2 + 1) * d / 128) * 4;
            pixels.extend_from_slice(&rgba[pixel..pixel + 4]);
        }
    }
    Some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_link_only() {
        let dir = std::env::temp_dir().join(format!("wos-portrait-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        // One opaque green pixel encoded as RGB PNG.
        let png = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 2, 0, 0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 144, 236,
            73, 6, 0, 1, 202, 1, 9, 220, 68, 145, 84, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
        ];
        let handle = wosnext::hash(b"11111111111111111");
        std::fs::write(dir.join("11111111111111111.png"), png).unwrap();
        assert!(find(&dir, &handle[..5]).is_none());
        assert!(find(&dir, &format!("{}0000000", &handle[..5])).is_none());
        assert_eq!(
            find(&dir, &handle[..12]).unwrap(),
            [25, 140, 99, 255].repeat(64 * 64)
        );
        assert!(decode(&png[..25]).is_none());
        std::fs::remove_file(dir.join("11111111111111111.png")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}

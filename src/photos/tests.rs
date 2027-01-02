// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::{
    io::Write,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "wos-photo-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
// The production encoder independently decodes both sizes; these tiny markers
// exercise the storage protocol without a GPU or a map installation.
fn marker(path: &str, w: u32, h: u32) -> Result<()> {
    let mut f = fs::File::create_new(path)?;
    f.write_all(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")?;
    f.write_all(&w.to_be_bytes())?;
    f.write_all(&h.to_be_bytes())?;
    f.write_all(&[0; 40])?;
    Ok(())
}
fn mock(master: &str, preview: &str) -> Result<()> {
    marker(master, 3840, 2160)?;
    marker(preview, 384, 216)
}
fn cam() -> Camera {
    Camera {
        eye: [100., -5., 256.],
        pitch: 3.5,
        yaw: 85.,
        fov: 93.,
    }
}
#[test]
fn console_opens_a_review_not_a_batch_or_shell() {
    let mut c = crate::console::Console::new("", false);
    c.toggle();
    c.event(&Event::sample(0, 4, "phot"));
    assert!(c.suggestions.names.iter().any(|name| name == "photos"));
    c.event(&Event::sample(0, 4, "os"));
    c.event(&Event::sample(0, 2, "return"));
    assert_eq!(c.photos.take(), Some(Request::Local));
    c.run("photos --map ../../file");
    assert!(c.photos.is_none());
    c.run("photos online");
    assert_eq!(
        c.photos.take(),
        cfg!(feature = "menu-web").then_some(Request::Online)
    );
    c.run("photos DRAFTS");
    assert_eq!(c.photos, Some(Request::Drafts));
    c.enter_level("other", false);
    assert!(c.photos.is_none());
}

#[test]
fn interrupted_failed_wrong_size_and_tampered_takes_stay_pending() {
    let tmp = Scratch::new();
    let dir = tmp.0.join("surf_example");
    let digest = "0".repeat(64);
    assert!(
        storage::save(&dir, "a", &digest, cam(), |m, _| {
            marker(m, 3840, 2160)?;
            Err("disk full".into())
        })
        .is_err()
    );
    assert!(
        storage::save(&dir, "a", &digest, cam(), |m, p| {
            marker(m, 1920, 1080)?;
            marker(p, 384, 216)
        })
        .is_err()
    );
    assert!(storage::latest(&dir).is_none());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    let t = storage::save(&dir, "a", &digest, cam(), mock).unwrap();
    assert_eq!(t.number, 1);
    fs::write(dir.join("take-0001/4k.png"), b"short").unwrap();
    assert!(storage::latest(&dir).is_none());
    assert_eq!(
        storage::save(&dir, "a", &digest, cam(), mock)
            .unwrap()
            .number,
        2
    );
}
#[test]
fn retakes_keep_camera_and_never_clobber_previous_work() {
    let tmp = Scratch::new();
    let dir = tmp.0.join("surf_a_css");
    let digest = "f".repeat(64);
    storage::save(&dir, "a", &digest, cam(), mock).unwrap();
    let mut adjusted = cam();
    adjusted.fov = 70.;
    storage::save(&dir, "b", &digest, adjusted, mock).unwrap();
    assert!(dir.join("take-0001/4k.png").is_file());
    let last = storage::latest(&dir).unwrap();
    assert_eq!(last.camera, adjusted);
    assert_eq!(last.stamp, "b");
    assert_eq!(last.digest, digest);
    storage::gallery(&tmp.0, &storage::index(&tmp.0).unwrap()).unwrap();
    let html = fs::read_to_string(tmp.0.join("index.html")).unwrap();
    assert!(html.contains("surf_a_css/take-0002/4k.png"));
    assert!(!html.contains("take-0001") && !html.contains("https:"));
    assert!(storage::latest(&tmp.0.join("surf_a")).is_none());
}
#[test]
fn require_fresh_press_and_explicit_photography_flags() {
    let mut e = Event::sample(0, 2, "F9");
    e.key = 66;
    assert_eq!(action(&e), Some(Action::Shoot));
    e.clicks = 1;
    assert_eq!(action(&e), None);
    e.kind = 6;
    e.key = 1;
    assert_eq!(action(&e), Some(Action::Shoot));
    e.clicks = 2;
    assert_eq!(action(&e), None);
    let options =
        |s: &str| Options::parse(&s.split_whitespace().map(str::to_owned).collect::<Vec<_>>());
    for line in [
        "--photo-queue --drafts --menu-web",
        "--photo-queue --map ../bad",
        "--photo-queue --lobby DIR",
        "--photo-queue --map",
        "--photo-queue --map bad.html",
        "--photo-queue --map a --map b",
        "--photo-queue --vtf-cache-mib",
        "--photo-queue --light-cache-mib -1",
    ] {
        assert!(options(line).is_err());
    }
    assert!(options("--photo-queue --light-cache-mib 0 --vtf-cache-mib 128").is_ok());
    assert_eq!(
        options("--photo-queue --map SURF_A.bsp")
            .unwrap()
            .map
            .as_deref(),
        Some("surf_a")
    );
    assert!(!slug("..") && !slug("<img>") && !slug("a;b"));
}
#[test]
fn output_folders_cannot_be_symlinks() {
    let tmp = Scratch::new();
    let target = tmp.0.join("photos");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&tmp.0, &target).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&tmp.0, &target).unwrap();
    assert!(storage::directory(&target).is_err());
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Use handle identity, not a pathname, size or last-write timestamp: a map
//! or a save may have been replaced while we were reading it.
use super::Version;
use std::{
    ffi::c_void,
    fs::{File, Metadata, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
};

const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const REPARSE_POINT: u32 = 0x400;

#[repr(C)]
#[derive(Default)]
struct ByHandleFileInformation {
    attributes: u32,
    times: [[u32; 2]; 3],
    volume: u32,
    size: [u32; 2],
    links: u32,
    index_high: u32,
    index_low: u32,
}
#[repr(C)]
#[derive(Default)]
struct FileBasicInfo {
    created: i64,
    accessed: i64,
    written: i64,
    changed: i64,
    attributes: u32,
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFileInformationByHandle(handle: *mut c_void, info: *mut ByHandleFileInformation) -> i32;
    fn GetFileInformationByHandleEx(
        handle: *mut c_void,
        class: i32,
        info: *mut c_void,
        size: u32,
    ) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
}

fn info(file: &File) -> io::Result<ByHandleFileInformation> {
    let mut info = ByHandleFileInformation::default();
    // SAFETY: the file owns this live handle and the output has Win32 layout.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.attributes & REPARSE_POINT != 0 || !file.metadata()?.is_file() {
        return Err(io::Error::other("expected a regular local file"));
    }
    Ok(info)
}

pub fn links(file: &File) -> io::Result<u32> {
    Ok(info(file)?.links)
}

pub fn version(file: &File) -> io::Result<Version> {
    let id = info(file)?;
    let mut times = FileBasicInfo::default();
    // SAFETY: FileBasicInfo (class 0) and its size match the output buffer.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            0,
            (&raw mut times).cast(),
            size_of::<FileBasicInfo>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Version {
        id: (
            id.volume.into(),
            (u64::from(id.index_high) << 32) | u64::from(id.index_low),
        ),
        changed: (times.changed, times.written),
    })
}

pub fn directory(meta: &Metadata) -> bool {
    meta.is_dir() && meta.file_attributes() & REPARSE_POINT == 0
}

pub fn no_follow(options: &mut OpenOptions) {
    options.custom_flags(OPEN_REPARSE_POINT);
}

// LockFileEx works on a file, not on its parent directory. Keep one stable
// name, without FILE_SHARE_DELETE, even when the game exits abnormally.
pub fn lock_file(dir: &Path) -> io::Result<File> {
    if !directory(&dir.symlink_metadata()?) {
        return Err(io::Error::other("expected a local directory"));
    }
    let mut options = File::options();
    no_follow(&mut options);
    let file = options
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(3)
        .open(dir.join(".wos-lock"))?;
    if links(&file)? != 1 {
        return Err(io::Error::other("expected a private lock file"));
    }
    Ok(file)
}

// A stale temporary file after a crash is reusable, but never truncate a
// hard link or a reparse target. Keep the handle exclusive through the flush.
pub fn recording_temp(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    no_follow(&mut options);
    let file = options
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(path)?;
    if links(&file)? != 1 {
        return Err(io::Error::other(
            "expected a private recording temporary file",
        ));
    }
    file.set_len(0)?;
    Ok(file)
}

// No directory fsync on Windows. Publish the flushed file with a same-volume
// write-through rename. Never delete the previous save or copy over it.
pub fn publish(from: &Path, to: &Path) -> io::Result<()> {
    let wide = |path: &Path| {
        let mut name: Vec<_> = path.as_os_str().encode_wide().collect();
        if name.contains(&0) {
            return Err(io::Error::other("NUL in path"));
        }
        name.push(0);
        Ok(name)
    };
    let (from, to) = (wide(from)?, wide(to)?);
    const REPLACE_EXISTING: u32 = 1;
    const WRITE_THROUGH: u32 = 8;
    // SAFETY: both NUL-terminated UTF-16 buffers remain live for this call.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), REPLACE_EXISTING | WRITE_THROUGH) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

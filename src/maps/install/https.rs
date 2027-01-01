// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    io::Write,
};

unsafe extern "C" {
    fn menu_map_get(
        url: *const c_char,
        limit: usize,
        ctx: *mut c_void,
        write: unsafe extern "C" fn(*mut c_char, usize, usize, *mut c_void) -> usize,
        progress: unsafe extern "C" fn(*mut c_void, i64, i64, i64, i64) -> i32,
        location: *mut c_char,
        capacity: usize,
    ) -> i32;
}
struct Transfer<'a> {
    progress: &'a Progress,
    out: &'a mut File,
    limit: usize,
    received: usize,
    error: Option<std::io::Error>,
}
unsafe extern "C" fn progress(ctx: *mut c_void, _: i64, _: i64, _: i64, _: i64) -> i32 {
    // SAFETY: synchronous libcurl callbacks borrow the stack context only during get.
    let t = unsafe { &*ctx.cast::<Transfer>() };
    t.progress.stop.load(Relaxed) as i32
}
unsafe extern "C" fn write(buf: *mut c_char, size: usize, n: usize, ctx: *mut c_void) -> usize {
    // SAFETY: libcurl supplies one valid byte slice, with no concurrent callbacks.
    let t = unsafe { &mut *ctx.cast::<Transfer>() };
    let Some(len) = size.checked_mul(n) else {
        return 0;
    };
    if len == 0 || len > t.limit - t.received || t.progress.stop.load(Relaxed) {
        return 0;
    }
    let data = unsafe { std::slice::from_raw_parts(buf.cast::<u8>(), len) };
    if let Err(e) = t.out.write_all(data) {
        t.error = Some(e);
        return 0;
    }
    t.received += len;
    if t.limit > ZONE_LIMIT && t.progress.percent.load(Relaxed) < 100 {
        t.progress.percent.store(
            ((t.received as u64 * 100 / t.limit as u64) as usize).min(99),
            Relaxed,
        );
    }
    len
}
pub(super) fn get(
    url: &str,
    out: &mut File,
    limit: usize,
    state: &Progress,
) -> Result<Option<String>> {
    state.check()?;
    crate::menu_web::init()?;
    let url = CString::new(url).map_err(|_| "Invalid map URL")?;
    let mut location = [0 as c_char; 256];
    let mut ctx = Transfer {
        progress: state,
        out,
        limit,
        received: 0,
        error: None,
    };
    // SAFETY: owned URL, stack context and location buffer live across this blocking call.
    let status = unsafe {
        menu_map_get(
            url.as_ptr(),
            limit,
            (&mut ctx as *mut Transfer).cast(),
            write,
            progress,
            location.as_mut_ptr(),
            location.len(),
        )
    };
    state.check()?;
    if let Some(e) = ctx.error {
        return Err(disk(e));
    }
    match status {
        200 => Ok(None),
        // SAFETY: the 302 branch copies only a bounded NUL-terminated URL.
        302 => unsafe { CStr::from_ptr(location.as_ptr()) }
            .to_str()
            .map(|s| Some(s.to_owned()))
            .map_err(|_| "Invalid redirect".into()),
        0 => Err("Map transfer interrupted or too large. Retry".into()),
        n => Err(format!("Map service: HTTP {n}")),
    }
}

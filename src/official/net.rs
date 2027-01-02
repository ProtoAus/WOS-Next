// SPDX-License-Identifier: GPL-2.0-or-later
//! The one address official times go to. Only for the worker: every call waits.
use std::ffi::{CString, c_char, c_void};

const SERVICE: &str = "https://play.proto.bar/ftesurf/next/v1";
const ANSWER: usize = 16 << 10;

unsafe extern "C" {
    fn menu_post(
        url: *const c_char,
        headers: *const *const c_char,
        count: usize,
        body: *const c_void,
        size: usize,
        data: *mut u8,
        capacity: usize,
        used: *mut usize,
    ) -> i32;
}

pub enum Body<'a> {
    None,
    Form(&'a str),
    /// A command tape, with who sends it and their signature.
    Tape(&'a [u8], &'a str, &'a str),
}

#[derive(Default, Debug)]
pub struct Answer {
    pub status: i32,
    lines: Vec<(String, String)>,
}
impl Answer {
    pub fn read(status: i32, text: &str) -> Self {
        let lines = text.lines().filter_map(|l| l.split_once(' '));
        Self {
            status,
            lines: lines.map(|(k, v)| (k.into(), v.into())).collect(),
        }
    }
    pub fn get(&self, name: &str) -> &str {
        let line = self.lines.iter().find(|l| l.0 == name);
        line.map_or("", |l| &l.1)
    }
    pub fn number(&self, name: &str) -> u64 {
        self.get(name).parse().unwrap_or(0)
    }
}

/// Status 0: nobody there.
pub fn send(path: &str, body: Body) -> Answer {
    if crate::menu_web::init().is_err() {
        return Answer::default();
    }
    let text = |s: String| CString::new(s).unwrap_or_default();
    let url = text(format!("{SERVICE}{path}"));
    // No wait for a "go on" before a recording.
    let mut headers = vec![text("Accept: text/plain".into()), text("Expect:".into())];
    let bytes = match body {
        Body::None => None,
        Body::Form(form) => Some(form.as_bytes()),
        Body::Tape(tape, key, signature) => {
            headers.push(text("Content-Type: application/octet-stream".into()));
            headers.push(text(format!("X-Wos-Key: {key}")));
            headers.push(text(format!("X-Wos-Signature: {signature}")));
            Some(tape)
        }
    };
    let pointers = headers.iter().map(|h| h.as_ptr()).collect::<Vec<_>>();
    let mut data = vec![0; ANSWER];
    let mut used = 0;
    // SAFETY: every buffer outlives this blocking call, and curl writes at most ANSWER bytes.
    let status = unsafe {
        menu_post(
            url.as_ptr(),
            pointers.as_ptr(),
            pointers.len(),
            bytes.map_or(std::ptr::null(), |b| b.as_ptr().cast()),
            bytes.map_or(0, <[u8]>::len),
            data.as_mut_ptr(),
            ANSWER,
            &mut used,
        )
    };
    data.truncate(used);
    Answer::read(status, &String::from_utf8_lossy(&data))
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Optional, synchronous public reads. Only call on a worker after consent.
use std::{
    ffi::{CString, c_char},
    sync::OnceLock,
};

#[derive(Clone, Debug)]
pub struct Row {
    pub recording: Option<crate::play::demoline::Recording>,
    pub rank: u32,
    pub ms: u64,
    pub name: String,
    pub avatar: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Board {
    pub rows: Vec<Row>,
    pub routes: Vec<(u16, u16)>,
    pub total: usize,
    pub leader: Option<u64>,
    pub placement: Option<(u32, u64)>,
}

// Zero-filled by the caller: absent avatar flags leave an empty string.
#[repr(C)]
struct Entry {
    rank: u32,
    ms: u32,
    replay: u32,
    parent: u32,
    ticks: u32,
    name: [u8; 257],
    avatar: [u8; 13],
}
#[repr(C)]
struct Page {
    routes: [u64; 64],
    total: u32,
    leader: u32,
    count: u32,
    pb_rank: u32,
    pb_ms: u32,
    rows: [Entry; 50],
}

unsafe extern "C" {
    fn menu_web_init() -> i32;
    fn curl_easy_init() -> *mut std::ffi::c_void;
    fn curl_easy_cleanup(session: *mut std::ffi::c_void);
    fn menu_web_get(
        session: *mut std::ffi::c_void,
        url: *const c_char,
        data: *mut u8,
        capacity: usize,
        used: *mut usize,
        retry: *mut i64,
    ) -> i32;
    fn menu_web_page(
        data: *const u8,
        size: usize,
        map: *const c_char,
        tier: *const c_char,
        track: i32,
        leg: i32,
        offset: i32,
        page: *mut Page,
    ) -> i32;
    fn menu_web_jpeg(data: *const u8, size: usize, rgba: *mut u8, w: *mut u32, h: *mut u32) -> i32;
}

fn http_status(status: i32, retry: i64) -> Result<(), String> {
    match status {
        200 => Ok(()),
        0 => Err("Request failed".into()),
        429 if retry > 0 => Err(format!("HTTP 429 Retry-After: {retry}")),
        _ => Err(format!("HTTP {status}")),
    }
}

pub(crate) fn init() -> Result<(), String> {
    static READY: OnceLock<bool> = OnceLock::new();
    if !READY.get_or_init(|| unsafe { menu_web_init() != 0 }) {
        return Err("HTTPS unavailable".into());
    }
    Ok(())
}

// Retain only the worker's TLS/connection pool between public reads. The C
// shim resets all options (including the borrowed buffer) after every call.
struct Session(*mut std::ffi::c_void);
impl Drop for Session {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: this thread exclusively owns this curl easy handle.
            unsafe { curl_easy_cleanup(self.0) };
        }
    }
}
fn get(url: &str, cap: usize) -> Result<Vec<u8>, String> {
    init()?;
    let url = CString::new(url).map_err(|_| "Invalid URL")?;
    let mut data = vec![0; cap];
    let (mut used, mut retry) = (0, 0);
    thread_local! {
        // SAFETY: init() succeeded on entry, and the handle never crosses threads.
        static HTTP: Session = Session(unsafe { curl_easy_init() });
    }
    // SAFETY: curl's bounded writer completes before returning; no references escape.
    let status = HTTP.with(|session| unsafe {
        menu_web_get(
            session.0,
            url.as_ptr(),
            data.as_mut_ptr(),
            cap,
            &mut used,
            &mut retry,
        )
    });
    http_status(status, retry)?;
    data.truncate(used);
    Ok(data)
}

pub(crate) mod story;

const CATALOGUE_BYTES: usize = 2 << 20;
const BOARD_BYTES: usize = 512 << 10;
const SITE: &str = "https://proto.bar/ftesurf/board";

// This is the transport envelope only. The catalogue owner validates each record.
fn mapdl(data: Vec<u8>) -> Result<Vec<u8>, String> {
    if data.len() > CATALOGUE_BYTES
        || data.contains(&0)
        || std::str::from_utf8(&data)
            .ok()
            .and_then(|s| s.lines().next())
            != Some("FTESURF-MAPDL 1")
    {
        return Err("Invalid catalogue".into());
    }
    Ok(data)
}

pub fn replay(id: u32) -> Result<Vec<u8>, String> {
    get(&format!("https://play.proto.bar/api/replay/{id}"), 32 << 20)
}

pub fn catalogue() -> Result<Vec<u8>, String> {
    mapdl(get(
        "https://play.proto.bar/api/board?maps=1",
        CATALOGUE_BYTES,
    )?)
}

struct Request {
    map: String,
    track: u16,
    leg: u16,
    tier: &'static str,
    offset: usize,
}

impl Request {
    fn new(map: &str, track: u16, leg: u16, source: usize, offset: usize) -> Result<Self, String> {
        let tier = *["ranked", "ksf", "momentum"]
            .get(source)
            .ok_or("Invalid source")?;
        if map.is_empty()
            || map.len() > 64
            || !map.as_bytes()[0].is_ascii_alphanumeric()
            || map.contains("..")
            || !map
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b))
            || track > 63
            || leg > 63
            || offset > 200_000
        {
            return Err("Invalid board key".into());
        }
        Ok(Self {
            map: map.to_ascii_lowercase(),
            track,
            leg,
            tier,
            offset,
        })
    }

    fn url(&self) -> String {
        let Self {
            map,
            track,
            leg,
            tier,
            offset,
        } = self;
        let map = map.replace('+', "%2B");
        format!(
            "{SITE}/api/map?map={map}&track={track}&leg={leg}&style=clean&tier={tier}&offset={offset}&summary=1"
        )
    }

    fn parse(&self, data: &[u8]) -> Result<Board, String> {
        // json-c uses NUL-terminated object keys. Reject ambiguous escaped keys too.
        if data.len() > BOARD_BYTES || data.contains(&0) || data.windows(6).any(|s| s == br"\u0000")
        {
            return Err("Invalid board data".into());
        }
        let map = CString::new(self.map.as_str()).map_err(|_| "Invalid map")?;
        let tier = CString::new(self.tier).map_err(|_| "Invalid tier")?;
        // SAFETY: Page contains only integers and fixed arrays, valid when zeroed.
        // The reader borrows these buffers for the call and copies at most 50 entries.
        let mut page: Page = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            menu_web_page(
                data.as_ptr(),
                data.len(),
                map.as_ptr(),
                tier.as_ptr(),
                self.track.into(),
                self.leg.into(),
                self.offset as i32,
                &mut page,
            )
        };
        if ok == 0 {
            return Err("Invalid board response".into());
        }
        let mut rows = Vec::with_capacity(page.count as usize);
        for entry in &page.rows[..page.count as usize] {
            let avatar = text(&entry.avatar)?;
            if !avatar.is_empty() && !handle(avatar) {
                return Err("Invalid portrait handle".into());
            }
            use crate::play::demoline::Recording;
            let recording = match (entry.replay, entry.parent) {
                (0, 0) => None,
                (id, parent) => Some(Recording::Ranked {
                    id: id.max(parent),
                    parent: parent != 0,
                    ticks: entry.ticks,
                    ms: entry.ms.into(),
                }),
            };
            rows.push(Row {
                recording,
                rank: entry.rank,
                ms: entry.ms.into(),
                name: display_name(text(&entry.name)?),
                avatar: (!avatar.is_empty()).then(|| avatar.to_owned()),
            });
        }
        let mut routes = Vec::new();
        for (track, mut bits) in page.routes.into_iter().enumerate() {
            while bits != 0 {
                routes.push((track as u16, bits.trailing_zeros() as u16));
                bits &= bits - 1;
            }
        }
        Ok(Board {
            rows,
            routes,
            total: page.total as usize,
            leader: (page.leader != 0).then_some(page.leader.into()),
            placement: (page.pb_rank > 0).then_some((page.pb_rank, page.pb_ms.into())),
        })
    }
}

/// `map` must come from the public catalogue, never from a local filename.
pub fn board(
    map: &str,
    track: u16,
    leg: u16,
    source: usize,
    offset: usize,
) -> Result<Board, String> {
    let request = Request::new(map, track, leg, source, offset)?;
    request.parse(&get(&request.url(), BOARD_BYTES)?)
}

/// Only a resolved WOS ladder profile, never a Steam ID or lobby name.
pub fn placement(map: &str, track: u16, viewer: &str) -> Result<Board, String> {
    if !handle(viewer) {
        return Err("Invalid viewer".into());
    }
    let request = Request::new(map, track, 0, 0, 0)?;
    let url = format!("{}&viewer={viewer}", request.url());
    request.parse(&get(&url, BOARD_BYTES)?)
}

fn text(buf: &[u8]) -> Result<&str, String> {
    let n = buf.iter().position(|&b| b == 0).ok_or("Invalid string")?;
    std::str::from_utf8(&buf[..n]).map_err(|_| "Invalid UTF-8".into())
}

// Strip the board's Quake colour codes, controls and directional overrides,
// keeping escaped carets and multilingual names intact.
fn display_name(mut name: &str) -> String {
    let mut plain = String::new();
    while let Some(c) = name.chars().next() {
        name = &name[c.len_utf8()..];
        if c == '^' {
            let skip = match name.as_bytes() {
                [b'^', ..] => {
                    plain.push('^');
                    1
                }
                [code, ..] if b"0123456789abhmrsu".contains(code) => 1,
                [b'x', r, g, b, ..] if [r, g, b].into_iter().all(u8::is_ascii_hexdigit) => 4,
                [b'&', f, b, ..]
                    if [f, b]
                        .into_iter()
                        .all(|c| *c == b'-' || c.is_ascii_hexdigit()) =>
                {
                    3
                }
                _ => 0,
            };
            if skip != 0 {
                name = &name[skip..];
                continue;
            }
        }
        if !c.is_control()
            && !matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        {
            plain.push(c);
        }
    }
    plain
}

fn handle(s: &str) -> bool {
    s.len() == 12
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn jpeg(data: &[u8], mut w: u32, mut h: u32) -> Result<(u32, u32, Vec<u8>), String> {
    if w > 1920 || h > 1080 {
        return Err("Invalid image limit".into());
    }
    let mut pixels = vec![0; (w * h * 4) as usize];
    // SAFETY: w and h are fixed decode limits, checked against the header and
    // actual output size before libjpeg writes any pixels. No Rust callbacks.
    if unsafe {
        menu_web_jpeg(
            data.as_ptr(),
            data.len(),
            pixels.as_mut_ptr(),
            &mut w,
            &mut h,
        )
    } == 0
    {
        return Err("Invalid JPEG".into());
    }
    pixels.truncate((w * h * 4) as usize);
    Ok((w, h, pixels))
}

/// Optional public art index for portable installs without the legacy metadata.
/// Art only: no map admission, edition associations or local DDS coordinates.
pub fn photo_index() -> Result<std::collections::BTreeMap<String, String>, String> {
    let raw = get(
        "https://play.proto.bar/ftesurf/media/mapmeta.txt",
        CATALOGUE_BYTES,
    )?;
    let text = std::str::from_utf8(&raw).map_err(|_| "Invalid map art index")?;
    let mut lines = text.lines();
    if lines.next() != Some("FTESURF-MAPMETA 1") {
        return Err("Invalid map art index".into());
    }
    let mut photos = std::collections::BTreeMap::new();
    for line in lines.take(32768).filter(|s| s.len() <= 1024) {
        let mut f = line.split_ascii_whitespace();
        if let (Some("meta"), Some(name), Some(id)) = (f.next(), f.next(), f.nth(6))
            && name.len() <= 64
            && uuid(id)
        {
            photos.insert(name.to_ascii_lowercase(), id.to_owned());
        }
    }
    Ok(photos)
}

pub fn photo(id: &str) -> Result<(u32, u32, Vec<u8>), String> {
    if !uuid(id) {
        return Err("Invalid photo ID".into());
    }
    let url = format!("https://dl.proto.bar/ftesurf/mapshots/{id}-bg.jpg");
    jpeg(&get(&url, 1 << 20)?, 1920, 1080)
}

pub fn avatar(who: &str) -> Result<Vec<u8>, String> {
    if !handle(who) {
        return Err("Invalid portrait handle".into());
    }
    portrait(&get(&format!("{SITE}/avatar/{who}"), 256 << 10)?)
}

fn portrait(data: &[u8]) -> Result<Vec<u8>, String> {
    let (w, h, pixels) = jpeg(data, 512, 512)?;
    let mut out = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let mut sum = [0u32; 3];
            let mut count = 0;
            let (x0, y0) = (x * w / 64, y * h / 64);
            for v in y0..((y + 1) * h / 64).max(y0 + 1) {
                for u in x0..((x + 1) * w / 64).max(x0 + 1) {
                    let start = ((v * w + u) * 4) as usize;
                    for i in 0..3 {
                        sum[i] += u32::from(pixels[start + i]);
                    }
                    count += 1;
                }
            }
            out.extend(sum.map(|c| ((c + count / 2) / count) as u8));
            out.push(255);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"{
        "v":1,"map":"surf_test","track":2,"leg":3,"style":"clean","tier":"ranked",
        "offset":0,"limit":50,"n":2,"counts":{"ranked":2},"summary":{"total":2,"leader_ms":123},
        "boards":[{"track":0,"leg":0},{"track":0,"leg":7},{"track":2,"leg":3},
                  {"track":0,"leg":7},{"track":63,"leg":63}],
        "rows":[{"r":1,"name":"^1Å^xabc山^&f-^^\n\u202e","ms":123,"who":"abcdef123456","av":1},
                {"r":2,"name":"B","ms":123,"who":"bbbbbb000000"}]
    }"#;

    #[test]
    fn clean_board_preserves_ties_sparse_routes_and_public_portraits() {
        for (source, tier) in ["ranked", "ksf", "momentum"].into_iter().enumerate() {
            let request = Request::new("surf_Test", 2, 3, source, 0).unwrap();
            assert_eq!(
                request.url(),
                format!(
                    "https://proto.bar/ftesurf/board/api/map?map=surf_test&track=2&leg=3&style=clean&tier={tier}&offset=0&summary=1"
                )
            );
            let page = request
                .parse(PAGE.replace("ranked", tier).as_bytes())
                .unwrap();
            assert_eq!(page.total, 2);
            assert_eq!(page.leader, Some(123));
            assert_eq!(page.routes, [(0, 0), (0, 7), (2, 3), (63, 63)]);
            assert_eq!(page.rows.len(), 2);
            assert_eq!(page.rows[0].name, "Å山^");
            assert_eq!(page.rows[0].avatar.as_deref(), Some("abcdef123456"));
            assert_eq!(page.rows[1].avatar, None);
            assert_eq!((page.rows[1].rank, page.rows[1].ms), (2, 123));
        }
    }

    #[test]
    fn public_replay_ids_are_optional_and_never_inferred_from_rank() {
        use crate::play::demoline::Recording::Ranked;
        let r = Request::new("surf_test", 2, 3, 0, 0).unwrap();
        let parse = |fields: &str| {
            r.parse(
                PAGE.replace("\"r\":1", &format!("\"r\":1,{fields}"))
                    .as_bytes(),
            )
            .unwrap()
            .rows[0]
                .recording
        };
        assert!(matches!(
            parse(r#""ticks":8,"rep":32,"run":0"#),
            Some(Ranked {
                id: 32,
                parent: false,
                ticks: 8,
                ..
            })
        ));
        assert!(matches!(
            parse(r#""ticks":8,"rep":0,"run":46"#),
            Some(Ranked {
                id: 46,
                parent: true,
                ticks: 8,
                ..
            })
        ));
        for invalid in [
            r#""rep":0,"run":0"#,
            r#""rep":-1"#,
            r#""rep":true"#,
            r#""rep":4294967296"#,
            r#""rep":"45""#,
        ] {
            assert_eq!(parse(&format!("\"ticks\":8,{invalid}")), None);
        }
    }

    #[test]
    fn viewer_placement_is_bounded_by_the_board() {
        let r = Request::new("surf_test", 2, 3, 0, 0).unwrap();
        let page = |rank, ms| {
            r.parse(
                PAGE.replace(
                    "\"leader_ms\":123",
                    &format!("\"leader_ms\":123,\"pb_rank\":{rank},\"pb_ms\":{ms}"),
                )
                .as_bytes(),
            )
        };
        assert_eq!(page(2, 123).unwrap().placement, Some((2, 123)));
        assert_eq!(page(0, 0).unwrap().placement, None);
        assert!(page(3, 123).is_err());
        assert!(page(1, 12).is_err());
        assert!(placement("surf_test", 0, "bad&viewer=xyz").is_err());
    }

    #[test]
    fn later_page_uses_absolute_ranks_and_actual_leader() {
        let data = r#"{"v":1,"map":"surf_test","track":0,"leg":0,"style":"clean","tier":"ksf",
            "offset":50,"limit":50,"n":51,"counts":{"ksf":51},"summary":{"total":51,"leader_ms":12},
            "boards":[{"track":0,"leg":0}],"rows":[{"r":51,"name":"Runner","ms":3300000000}]}"#;
        let request = Request::new("surf_test", 0, 0, 1, 50).unwrap();
        let page = request.parse(data.as_bytes()).unwrap();
        assert_eq!(page.leader, Some(12));
        assert_eq!((page.rows[0].rank, page.rows[0].ms), (51, 3300000000));
        assert!(
            request
                .parse(data.replace("\"r\":51", "\"r\":1").as_bytes())
                .is_err()
        );
    }

    #[test]
    fn one_full_page_no_more_no_less() {
        let request = Request::new("surf_test", 0, 0, 0, 0).unwrap();
        for count in [49, 50, 51] {
            let rows = (1..=count)
                .map(|r| format!(r#"{{"r":{r},"name":"Test","ms":{r}}}"#))
                .collect::<Vec<_>>()
                .join(",");
            let data = format!(
                r#"{{"v":1,"map":"surf_test","track":0,"leg":0,"style":"clean",
                "tier":"ranked","offset":0,"limit":50,"n":51,"counts":{{"ranked":51}},
                "summary":{{"total":51,"leader_ms":1}},"boards":[{{"track":0,"leg":0}}],"rows":[{rows}]}}"#
            );
            assert_eq!(request.parse(data.as_bytes()).is_ok(), count == 50);
        }
    }

    #[test]
    fn empty_is_different_from_an_error() {
        let data = br#"{"v":1,"map":"surf_test","track":0,"leg":0,"style":"clean","tier":"ranked",
            "offset":0,"limit":50,"n":0,"counts":{"ranked":0},"summary":{"total":0,"leader_ms":0},
            "boards":[],"rows":[]}"#;
        let page = Request::new("surf_test", 0, 0, 0, 0)
            .unwrap()
            .parse(data)
            .unwrap();
        assert_eq!((page.total, page.leader), (0, None));
        assert!(page.rows.is_empty());
        for status in [0, 206, 301, 404, 429, 503] {
            assert!(http_status(status, 0).is_err());
        }
        assert_eq!(
            http_status(429, 15).unwrap_err(),
            "HTTP 429 Retry-After: 15"
        );
    }

    #[test]
    fn malformed_or_mismatched_pages_fail_closed() {
        let request = Request::new("surf_test", 2, 3, 0, 0).unwrap();
        for (key, bad) in [
            (r#""v":1"#, r#""v":2"#),
            ("surf_test", "surf_other"),
            ("clean", "tas"),
            ("ranked", "ksf"),
            ("track\":2", "track\":0"),
            ("leg\":3", "leg\":1"),
            ("offset\":0", "offset\":50"),
            ("limit\":50", "limit\":100"),
            ("total\":2", "total\":3"),
            ("leader_ms\":123", "leader_ms\":124"),
            ("leg\":63", "leg\":64"),
            ("track\":63", "track\":-1"),
            ("\"ms\":123", "\"ms\":true"),
            ("\"ms\":123", "\"ms\":123.0"),
            ("\"ms\":123", "\"ms\":\"123\""),
            ("\"ms\":123", "\"ms\":-1"),
            ("av\":1", "av\":null"),
            ("av\":1", "av\":1,\"tr\":\"ksf\""),
            ("\"ms\":123", "\"ms\":4294967296"),
            ("abcdef123456", "bad/12345678"),
            ("name\":\"B\"", "name\":[]"),
            ("map\"", "map\\u0000x\""),
            ("\"r\":2", "\"r\":1"),
            ("boards", "ignored"),
            ("rows", "ignored"),
        ] {
            let data = PAGE.replacen(key, bad, 1);
            assert_ne!(PAGE, data);
            assert!(request.parse(data.as_bytes()).is_err(), "{bad}");
        }
        for data in [
            PAGE.as_bytes()[..200].to_vec(),
            format!("{PAGE}{{}}").into_bytes(),
            PAGE.replace("Å", &"a".repeat(257)).into_bytes(),
            vec![b' '; BOARD_BYTES + 1],
            vec![0xff],
        ] {
            assert!(request.parse(&data).is_err());
        }
    }

    #[test]
    fn only_public_id_grammars_reach_the_url_builders() {
        for map in [
            "",
            "../surf",
            "surf..test",
            "sur f",
            "surf/evil",
            "x&leg=2",
            "x?",
            "x%2f",
            "x\0",
            "_test",
            &"a".repeat(65),
        ] {
            assert!(Request::new(map, 0, 0, 0, 0).is_err());
        }
        assert!(
            Request::new("surf_a+.b-c", 0, 0, 0, 0)
                .unwrap()
                .url()
                .contains("surf_a%2B.b-c&")
        );
        for (t, l, s, o) in [
            (64, 0, 0, 0),
            (0, 64, 0, 0),
            (0, 0, 3, 0),
            (0, 0, 0, 200001),
        ] {
            assert!(Request::new("surf_test", t, l, s, o).is_err());
        }
        assert!(uuid("12345678-9abc-def0-1234-56789abcdef0"));
        assert!(!uuid("12345678-9abc-def0/1234-56789abcdef0"));
        assert!(!handle("123456789ABC"));
        assert!(!handle("123456789a/0"));
    }

    #[test]
    fn mapdl_accepts_bounded_text_only() {
        let bytes = b"FTESURF-MAPDL 1\r\nexample\n";
        assert_eq!(mapdl(bytes.to_vec()).unwrap(), bytes);
        for data in [
            b"FTESURF-MAPDL 2\n".to_vec(),
            b"FTESURF-MAPDL 1\n\0".to_vec(),
            b"FTESURF-MAPDL 1\n\xff".to_vec(),
            vec![b' '; CATALOGUE_BYTES + 1],
        ] {
            assert!(mapdl(data).is_err());
        }
    }

    #[test]
    fn jpeg_dimensions_pixels_portrait_and_malformed_input() {
        // Synthetic 3x2 grey JPEG, no external assets or network calls.
        let hex = "ffd8ffe000104a46494600010100000100010000ffdb0043000806060706050807\
                   07070909080a0c140d0c0b0b0c1912130f141d1a1f1e1d1a1c1c20242e272022\
                   2c231c1c2837292c30313434341f27393d38323c2e333432ffc0000b08000200\
                   0301011100ffc40014000100000000000000000000000000000000ffc4001410\
                   0100000000000000000000000000000000ffda0008010100003f003fffd9";
        let data: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        let rgba = [128, 128, 128, 255];
        assert_eq!(jpeg(&data, 3, 2).unwrap(), (3, 2, rgba.repeat(6)));
        assert_eq!(portrait(&data).unwrap(), rgba.repeat(64 * 64));
        assert!(jpeg(&data, 2, 2).is_err());
        assert!(jpeg(&data, 3, 1).is_err());
        for end in 0..data.len() {
            assert!(jpeg(&data[..end], 3, 2).is_err());
        }
        assert!(jpeg(b"not jpeg", 3, 2).is_err());
    }
}

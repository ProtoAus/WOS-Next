// SPDX-License-Identifier: GPL-2.0-or-later
//! The bytes of a recording, in pieces. A fast mouse writes 100 MB an hour: a
//! full piece is packed on the writer thread, and all saves of one run share
//! the pieces before them, in memory and on disk.
use crate::{pack::*, zstd};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, LazyLock, Mutex, OnceLock, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

/// A piece is full at this size.
const FULL: usize = 1 << 19;
/// The most a file may claim for one: a whole recording of the older formats.
pub const PIECE: usize = 65 << 20;

enum Body {
    Raw(Arc<Vec<u8>>),
    Packed(Arc<Vec<u8>>),
}
pub struct Piece {
    /// Its file name, wherever it is stored on its own.
    pub name: String,
    pub len: usize,
    body: Mutex<Body>,
    /// Where it is on the disk, if it is.
    pub home: Mutex<Option<PathBuf>>,
}

/// Pieces read from disk that are still in use, by name: many saves of one run
/// take the memory of one.
static READ: LazyLock<Mutex<HashMap<String, Weak<Piece>>>> = LazyLock::new(Mutex::default);

fn name() -> String {
    static START: OnceLock<u128> = OnceLock::new();
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let start = START.get_or_init(|| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        now.map_or(0, |t| t.as_nanos()) << 16 | u128::from(std::process::id() & 0xffff)
    });
    format!("{start:x}-{:x}", NEXT.fetch_add(1, Ordering::Relaxed))
}
/// It becomes a path. Nothing but what name() makes.
pub fn named(s: &str) -> bool {
    let part = |p: &str| {
        (1..=32).contains(&p.len()) && p.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    };
    s.split_once('-').is_some_and(|(a, b)| part(a) && part(b))
}

impl Piece {
    fn new(raw: Vec<u8>) -> Self {
        Self {
            name: name(),
            len: raw.len(),
            body: Mutex::new(Body::Raw(Arc::new(raw))),
            home: Mutex::default(),
        }
    }
    /// From a file: packed if that is shorter than the piece.
    pub fn stored(file: Option<(&str, PathBuf)>, len: usize, bytes: Vec<u8>) -> Arc<Self> {
        let bytes = Arc::new(bytes);
        let (name, home) = file.unzip();
        let piece = Arc::new(Self {
            name: name.map_or_else(self::name, str::to_owned),
            len,
            home: Mutex::new(home),
            body: Mutex::new(if bytes.len() < len {
                Body::Packed(bytes)
            } else {
                Body::Raw(bytes)
            }),
        });
        if name.is_some() {
            let mut read = READ.lock().unwrap();
            if read.len() == read.capacity() {
                read.retain(|_, p| p.strong_count() > 0);
            }
            read.insert(piece.name.clone(), Arc::downgrade(&piece));
        }
        piece
    }
    pub fn known(name: &str) -> Option<Arc<Self>> {
        READ.lock().unwrap().get(name)?.upgrade()
    }

    pub fn bytes(&self) -> Result<Arc<Vec<u8>>> {
        let body = match &*self.body.lock().unwrap() {
            Body::Raw(raw) => return Ok(raw.clone()),
            Body::Packed(packed) => packed.clone(),
        };
        let raw = zstd::unpack(&body, self.len).ok_or("damaged recording")?;
        Ok(Arc::new(raw))
    }
    /// As it goes into a file. Takes milliseconds the first time.
    pub fn pack(&self) -> Arc<Vec<u8>> {
        let raw = match &*self.body.lock().unwrap() {
            Body::Packed(packed) => return packed.clone(),
            Body::Raw(raw) => raw.clone(),
        };
        // Not under the lock: the game may be cutting this one right now.
        match zstd::pack(&raw).map(Arc::new) {
            Some(packed) => {
                *self.body.lock().unwrap() = Body::Packed(packed.clone());
                packed
            }
            None => raw,
        }
    }
}

#[derive(Clone, Default)]
pub struct Data {
    // Whole items only. Always sealed between two of them.
    sealed: Vec<Arc<Piece>>,
    before: usize,
    tail: Vec<u8>,
}

impl Data {
    pub fn len(&self) -> usize {
        self.before + self.tail.len()
    }
    /// Where the next item goes.
    pub fn tail(&mut self) -> &mut Vec<u8> {
        &mut self.tail
    }
    pub fn full(&self) -> bool {
        self.tail.len() >= FULL
    }
    /// From here on a clone costs next to nothing. The new piece is to be
    /// packed when there is time.
    pub fn seal(&mut self) -> Option<Arc<Piece>> {
        if self.tail.is_empty() {
            return None;
        }
        let piece = Arc::new(Piece::new(std::mem::take(&mut self.tail)));
        self.push(piece.clone());
        Some(piece)
    }
    /// Behind everything that is sealed already.
    pub fn push(&mut self, piece: Arc<Piece>) {
        self.before += piece.len;
        self.sealed.push(piece);
    }
    pub fn pieces(&self) -> &[Arc<Piece>] {
        &self.sealed
    }
    /// What no piece holds yet.
    pub fn rest(&self) -> &[u8] {
        &self.tail
    }
    /// Back to an earlier length, which was between two items.
    pub fn truncate(&mut self, len: usize) {
        while self.before > len {
            let last = self.sealed.pop().expect("sealed bytes");
            self.before -= last.len;
            self.tail.clear();
            if self.before < len {
                let Ok(bytes) = last.bytes() else {
                    // Never of our own making. The time is still a time.
                    *self = Self::default();
                    return;
                };
                self.tail.extend(&bytes[..len - self.before]);
            }
        }
        self.tail.truncate(len - self.before);
    }
    /// A copy of everything from one point on.
    #[cfg(test)]
    pub fn since(&self, mut from: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len().saturating_sub(from));
        let pieces = self.sealed.iter().map(|p| p.bytes().unwrap());
        for c in pieces.chain([Arc::new(self.tail.clone())]) {
            out.extend(&c[from.min(c.len())..]);
            from = from.saturating_sub(c.len());
        }
        out
    }
}
impl From<Vec<u8>> for Data {
    fn from(tail: Vec<u8>) -> Self {
        Self {
            tail,
            ..Self::default()
        }
    }
}

/// Where a reader is. Holds the piece it reads, unpacked.
#[derive(Clone, Default)]
pub struct Spot {
    piece: usize,
    /// Bytes of the pieces before that one, and of it.
    before: usize,
    at: usize,
    bytes: Option<Arc<Vec<u8>>>,
}
impl Spot {
    pub fn at(data: &Data, at: usize) -> Self {
        let (mut piece, mut before) = (0, 0);
        while let Some(p) = data.sealed.get(piece).filter(|p| before + p.len <= at) {
            before += p.len;
            piece += 1;
        }
        Self {
            piece,
            before,
            at: at - before,
            bytes: None,
        }
    }
    /// Bytes read so far.
    pub fn pos(&self) -> usize {
        self.before + self.at
    }
    /// What is left of the piece it is in. None at the end.
    pub fn rest<'a>(&'a mut self, data: &'a Data) -> Result<Option<&'a [u8]>> {
        loop {
            let len = match data.sealed.get(self.piece) {
                Some(p) => p.len,
                None if self.piece == data.sealed.len() => data.tail.len(),
                None => return Ok(None),
            };
            if self.at < len {
                break;
            }
            *self = Self {
                piece: self.piece + 1,
                before: self.before + len,
                ..Self::default()
            };
        }
        let Some(piece) = data.sealed.get(self.piece) else {
            return Ok(Some(&data.tail[self.at..]));
        };
        if self.bytes.is_none() {
            self.bytes = Some(piece.bytes()?);
        }
        Ok(self.bytes.as_ref().map(|b| &b[self.at..]))
    }
    pub fn skip(&mut self, n: usize) {
        self.at += n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_share_a_beginning_and_can_be_cut_anywhere() {
        let mut d = Data::default();
        let mut plain = vec![];
        for i in 0..100u8 {
            d.tail().extend([i / 9; 100]);
            plain.extend([i / 9; 100]);
            if i % 7 == 0 {
                let piece = d.seal().unwrap();
                assert!(d.seal().is_none());
                if i % 2 == 0 {
                    assert!(piece.pack().len() < piece.len, "{i}");
                }
            }
        }
        assert_eq!((d.len(), d.since(0)), (10_000, plain.clone()));
        for n in (0..=10_000).step_by(100) {
            let mut cut = d.clone();
            cut.truncate(n);
            assert_eq!((cut.len(), cut.since(0)), (n, plain[..n].to_vec()), "{n}");
            assert_eq!(d.since(n), plain[n..], "{n}");
            cut.tail().push(9);
            assert_eq!(cut.len(), n + 1);
        }
        // Read in steps that never cross a piece.
        let (mut spot, mut read) = (Spot::default(), Vec::<u8>::new());
        while let Some(rest) = spot.rest(&d).unwrap() {
            let n = rest.len().min(100);
            read.extend(&rest[..n]);
            spot.skip(n);
        }
        assert_eq!(read, plain);
        let copy = d.clone();
        assert!(Arc::ptr_eq(&d.pieces()[0], &copy.pieces()[0]), "shared");
    }

    #[test]
    fn a_name_is_never_a_path() {
        let (a, b) = (name(), name());
        assert!(a != b && named(&a) && named(&b), "{a} {b}");
        for bad in [
            "", "-", "a", "a-", "../a-b", "a-b/c", "a-B", "a-b-c", "a-b.x",
        ] {
            assert!(!named(bad), "{bad}");
        }
    }

    #[test]
    fn damaged_pieces_are_noticed() {
        let raw = [1, 2, 3, 4].repeat(200);
        let packed = Piece::new(raw.clone()).pack();
        let read = |len, bytes: &[u8]| Piece::stored(None, len, bytes.to_vec()).bytes();
        assert_eq!(*read(800, &packed).unwrap(), raw);
        assert!(read(799, &packed).is_err() && read(801, &packed).is_err());
        assert!(read(800, &packed[..packed.len() - 1]).is_err());
        assert!(read(800, &[7; 90]).is_err());
    }
}

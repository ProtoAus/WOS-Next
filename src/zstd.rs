// SPDX-License-Identifier: GPL-2.0-or-later
//! The two calls of the zstd library this game needs.
#[cfg_attr(not(local_replay_only), link(name = "zstd"))]
unsafe extern "C" {
    fn ZSTD_compress(dst: *mut u8, room: usize, src: *const u8, len: usize, level: i32) -> usize;
    fn ZSTD_decompress(dst: *mut u8, room: usize, src: *const u8, len: usize) -> usize;
    fn ZSTD_isError(code: usize) -> u32;
}

/// Shorter than it was, or None.
pub fn pack(raw: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![0; raw.len().checked_sub(1)?];
    // SAFETY: both ranges are ours. Without enough room it returns an error.
    let n = unsafe { ZSTD_compress(out.as_mut_ptr(), out.len(), raw.as_ptr(), raw.len(), 3) };
    if unsafe { ZSTD_isError(n) } != 0 {
        return None;
    }
    out.truncate(n);
    out.shrink_to_fit();
    Some(out)
}

/// Exactly `len` bytes, or None: damaged.
pub fn unpack(packed: &[u8], len: usize) -> Option<Vec<u8>> {
    let mut out = vec![0; len];
    // SAFETY: as above. It writes no more than `len` bytes.
    let n = unsafe { ZSTD_decompress(out.as_mut_ptr(), len, packed.as_ptr(), packed.len()) };
    (n == len).then_some(out)
}

/// Plain values, exactly as they lie in memory. For this process only.
pub struct Block(Vec<u8>, usize);

pub fn pack_values<T: Copy>(values: &[T]) -> Block {
    let size = size_of_val(values);
    // Always enough, as ZSTD_compressBound has it.
    let mut out = Vec::<u8>::with_capacity(size + (size >> 7) + 1024);
    // SAFETY: both ranges are ours, and n of the reserved bytes are written.
    // The library only copies: bytes between two fields mean nothing to it.
    unsafe {
        let n = ZSTD_compress(
            out.as_mut_ptr(),
            out.capacity(),
            values.as_ptr().cast(),
            size,
            1,
        );
        assert!(ZSTD_isError(n) == 0, "zstd failed");
        out.set_len(n);
    }
    out.shrink_to_fit();
    Block(out, values.len())
}

/// # Safety
/// The block was made from values of this very type.
pub unsafe fn unpack_values<T: Copy>(b: &Block) -> Vec<T> {
    let mut out = Vec::<T>::with_capacity(b.1);
    let size = b.1 * size_of::<T>();
    // SAFETY: the same bytes as before are the same values.
    unsafe {
        let n = ZSTD_decompress(out.as_mut_ptr().cast(), size, b.0.as_ptr(), b.0.len());
        assert!(n == size, "zstd failed");
        out.set_len(b.1);
    }
    out
}
impl Block {
    #[cfg(test)]
    pub fn size(&self) -> usize {
        self.0.len()
    }
}

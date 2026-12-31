// SPDX-License-Identifier: GPL-2.0-or-later
//! SHA-256 as published in FIPS 180-4. It only identifies files and textures;
//! nothing secret is hashed.

const START: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];
const ROUND: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut state = START;
    let (whole, rest) = bytes.as_chunks::<64>();
    blocks(&mut state, whole);
    finish(state, rest, bytes.len())
}

/// Same file checksum, without allocating a second copy of a long recording.
pub(crate) fn read_exact(
    mut input: impl std::io::Read,
    length: usize,
) -> std::io::Result<[u8; 32]> {
    let mut state = START;
    let mut buf = [0; 16384];
    let mut left = length;
    while left >= buf.len() {
        input.read_exact(&mut buf)?;
        blocks(&mut state, buf.as_chunks::<64>().0);
        left -= buf.len();
    }
    input.read_exact(&mut buf[..left])?;
    let (whole, rest) = buf[..left].as_chunks::<64>();
    blocks(&mut state, whole);
    Ok(finish(state, rest, length))
}

fn finish(mut state: [u32; 8], rest: &[u8], length: usize) -> [u8; 32] {
    // The message ends with one set bit, zeros and its length in bits. That
    // needs a second block if fewer than nine bytes are free in the first.
    let mut tail = [[0; 64]; 2];
    let used = 1 + usize::from(rest.len() + 9 > 64);
    let flat = tail.as_flattened_mut();
    flat[..rest.len()].copy_from_slice(rest);
    flat[rest.len()] = 0x80;
    let bits = (length as u64).wrapping_mul(8);
    flat[used * 64 - 8..used * 64].copy_from_slice(&bits.to_be_bytes());
    blocks(&mut state, &tail[..used]);
    let mut out = [0; 32];
    for (dst, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *dst = word.to_be_bytes();
    }
    out
}

// One round leaves six of the eight words as they are. Instead of moving them,
// the caller passes them in turned order, which repeats after eight rounds.
macro_rules! round {
    ($a:ident $b:ident $c:ident $d:ident $e:ident $f:ident $g:ident $h:ident, $wk:expr) => {
        $h = $h
            .wrapping_add($e.rotate_right(6) ^ $e.rotate_right(11) ^ $e.rotate_right(25))
            .wrapping_add($g ^ ($e & ($f ^ $g)))
            .wrapping_add($wk);
        $d = $d.wrapping_add($h);
        $h = $h
            .wrapping_add($a.rotate_right(2) ^ $a.rotate_right(13) ^ $a.rotate_right(22))
            .wrapping_add(($a & $b) | ($c & ($a | $b)));
    };
}

fn blocks(state: &mut [u32; 8], blocks: &[[u8; 64]]) {
    for block in blocks {
        let mut w = [0u32; 64];
        for (word, bytes) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        for i in 16..64 {
            let (x, y) = (w[i - 15], w[i - 2]);
            let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
            let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        for (word, k) in w.iter_mut().zip(ROUND) {
            *word = word.wrapping_add(k);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for wk in w.as_chunks::<8>().0 {
            round!(a b c d e f g h, wk[0]);
            round!(h a b c d e f g, wk[1]);
            round!(g h a b c d e f, wk[2]);
            round!(f g h a b c d e, wk[3]);
            round!(e f g h a b c d, wk[4]);
            round!(d e f g h a b c, wk[5]);
            round!(c d e f g h a b, wk[6]);
            round!(b c d e f g h a, wk[7]);
        }
        for (sum, x) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *sum = sum.wrapping_add(x);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(sum: [u8; 32]) -> String {
        sum.iter().map(|x| format!("{x:02x}")).collect()
    }

    // Examples published by NIST for FIPS 180.
    #[test]
    fn published_examples() {
        for (text, expected) in [
            (
                "",
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
            (
                "abc",
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ),
            (
                "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
                "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
            ),
        ] {
            assert_eq!(hex(sha256(text.as_bytes())), expected);
        }
        let million = vec![b'a'; 1_000_000];
        let expected = "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0";
        assert_eq!(hex(sha256(&million)), expected);
    }

    #[test]
    fn streaming_matches_slice() {
        let bytes: Vec<_> = (0..65540).map(|i| (i % 251) as u8).collect();
        for n in [0, 1, 55, 56, 64, 120, 16383, 16384, 16385, 65540] {
            let mut input = bytes.as_slice();
            assert_eq!(read_exact(&mut input, n).unwrap(), sha256(&bytes[..n]));
            assert_eq!(input, &bytes[n..]);
        }
        assert!(read_exact(&bytes[..], bytes.len() + 1).is_err());
    }

    // The end of the message moves across the block border and the last place
    // that still leaves room for the length. Sums from coreutils sha256sum.
    #[test]
    fn padding_borders() {
        for (n, expected) in [
            (
                55,
                "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318",
            ),
            (
                56,
                "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a",
            ),
            (
                63,
                "7d3e74a05d7db15bce4ad9ec0658ea98e3f06eeecf16b4c6fff2da457ddc2f34",
            ),
            (
                64,
                "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb",
            ),
            (
                65,
                "635361c48bb9eab14198e76ea8ab7f1a41685d6ad62aa9146d301d4f17eb0ae0",
            ),
            (
                119,
                "31eba51c313a5c08226adf18d4a359cfdfd8d2e816b13f4af952f7ea6584dcfb",
            ),
            (
                120,
                "2f3d335432c70b580af0e8e1b3674a7c020d683aa5f73aaaedfdc55af904c21c",
            ),
        ] {
            assert_eq!(hex(sha256(&vec![b'a'; n])), expected, "{n} bytes");
        }
    }
}

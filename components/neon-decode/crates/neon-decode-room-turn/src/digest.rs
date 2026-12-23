// SPDX-License-Identifier: Apache-2.0
//! Zero-crate reference digest primitives for the CPU fixture.
//!
//! This module provides the two digests the room-turn fixture needs for
//! session binding and host-owned snapshots:
//!
//! * SHA-256 (FIPS 180-4) via [`sha256`] and [`ids_sha256`], and
//! * BLAKE2b-256, personalized with `b"oneiron.ckpt.v1"`, streamed token by
//!   token through [`Anchor`]. [`Anchor::digest`] is exactly the seam
//!   `token_digest`: each `u32` token id is widened to `i64` and hashed as
//!   8 little-endian bytes.
//!
//! Scope: this is a clean-room, pure-`std` reference for a zero-crate CPU
//! fixture. It is not constant-time, handles no keyed operation, and is
//! **not for worker crypto**: do not use it on a worker, for secrets,
//! authentication, or as a security boundary. Workers must use their
//! platform implementations. Here the digests only bind non-secret token
//! frontiers and snapshot bytes deterministically inside the fixture.

/// Lowercase hexadecimal encoding of `bytes` (two characters per byte).
#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

/// FIPS 180-4 SHA-256 of `bytes`.
#[must_use]
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut ctx = Sha256Ctx::new();
    ctx.update(bytes);
    ctx.finalize()
}

/// SHA-256 over the little-endian `u32` encoding of each id, in order.
/// Streams the encoding, so no temporary byte buffer is allocated.
#[must_use]
pub fn ids_sha256(ids: &[u32]) -> [u8; 32] {
    let mut ctx = Sha256Ctx::new();
    for &id in ids {
        ctx.update(&id.to_le_bytes());
    }
    ctx.finalize()
}

/// Streaming BLAKE2b-256 state for the session-token anchor digest.
///
/// Each [`push`](Anchor::push) hashes one token id as `i64` little-endian,
/// matching the seam `token_digest` exactly (BLAKE2b with a 32-byte digest
/// and the 16-byte personalization block `b"oneiron.ckpt.v1"` zero-padded).
///
/// Cloning an `Anchor` at a fork is cheap: the state is a fixed-size value
/// (eight chaining words, the byte counter, and one partial 128-byte block)
/// with no heap allocation, so a fork copies that state once instead of
/// re-hashing the shared prefix. [`digest`](Anchor::digest) takes `&self`,
/// so a mid-stream digest never disturbs the state being cloned.
#[derive(Clone, Debug)]
pub struct Anchor {
    h: [u64; 8],
    /// Bytes already compressed; the buffered tail is added only at finish.
    t: u128,
    buf: [u8; 128],
    /// Invariant: `buf_len <= 128`. A full buffer is compressed lazily, on
    /// the next input or at finish, because only then is it known not to be
    /// the final block.
    buf_len: usize,
}

impl Default for Anchor {
    fn default() -> Self {
        let mut h = BLAKE2B_IV;
        // Parameter word for unkeyed sequential BLAKE2b (RFC 7693 sec. 2.5):
        // digest_length = 32, key_length = 0, fanout = 1, depth = 1.
        h[0] ^= 0x0101_0020;
        // Personalization block: the 15-byte string zero-padded to 16 bytes,
        // XORed into the last two chaining words. Salt stays zero.
        let mut person = [0u8; 16];
        person[..15].copy_from_slice(b"oneiron.ckpt.v1");
        h[6] ^= le_u64(&person[0..8]);
        h[7] ^= le_u64(&person[8..16]);
        Self {
            h,
            t: 0,
            buf: [0u8; 128],
            buf_len: 0,
        }
    }
}

impl Anchor {
    /// Hash one token id (`u32` widened to `i64`, little-endian).
    pub fn push(&mut self, id: u32) {
        self.update(&i64::from(id).to_le_bytes());
    }

    /// Digest of every id pushed so far. Non-consuming: pushing may continue
    /// afterwards, and repeated calls return the same value.
    #[must_use]
    pub fn digest(&self) -> [u8; 32] {
        // Finish on a clone so the live (possibly forked) state is untouched.
        let mut fin = self.clone();
        let mut block = [0u8; 128];
        block[..fin.buf_len].copy_from_slice(&fin.buf[..fin.buf_len]);
        let t = fin.t + fin.buf_len as u128;
        fin.compress(&block, t, true);
        let mut out = [0u8; 32];
        for (i, word) in fin.h[..4].iter().enumerate() {
            out[i * 8..i * 8 + 8].copy_from_slice(&word.to_le_bytes());
        }
        out
    }

    fn update(&mut self, mut input: &[u8]) {
        while !input.is_empty() {
            if self.buf_len == 128 {
                self.t += 128;
                let block = self.buf;
                self.compress(&block, self.t, false);
                self.buf_len = 0;
            }
            if self.buf_len == 0 && input.len() > 128 {
                // Compress whole blocks straight from the input, but keep
                // the last (possibly full) block buffered for `digest`.
                self.t += 128;
                let mut block = [0u8; 128];
                block.copy_from_slice(&input[..128]);
                self.compress(&block, self.t, false);
                input = &input[128..];
            } else {
                let take = (128 - self.buf_len).min(input.len());
                self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&input[..take]);
                self.buf_len += take;
                input = &input[take..];
            }
        }
    }

    fn compress(&mut self, block: &[u8; 128], t: u128, last: bool) {
        let mut m = [0u64; 16];
        for (i, word) in m.iter_mut().enumerate() {
            *word = le_u64(&block[i * 8..i * 8 + 8]);
        }
        let mut v = [0u64; 16];
        v[..8].copy_from_slice(&self.h);
        v[8..].copy_from_slice(&BLAKE2B_IV);
        v[12] ^= t as u64;
        v[13] ^= (t >> 64) as u64;
        if last {
            v[14] = !v[14];
        }
        for round in 0..12 {
            let s = &BLAKE2B_SIGMA[round % 10];
            g(&mut v, 0, 4, 8, 12, m[s[0] as usize], m[s[1] as usize]);
            g(&mut v, 1, 5, 9, 13, m[s[2] as usize], m[s[3] as usize]);
            g(&mut v, 2, 6, 10, 14, m[s[4] as usize], m[s[5] as usize]);
            g(&mut v, 3, 7, 11, 15, m[s[6] as usize], m[s[7] as usize]);
            g(&mut v, 0, 5, 10, 15, m[s[8] as usize], m[s[9] as usize]);
            g(&mut v, 1, 6, 11, 12, m[s[10] as usize], m[s[11] as usize]);
            g(&mut v, 2, 7, 8, 13, m[s[12] as usize], m[s[13] as usize]);
            g(&mut v, 3, 4, 9, 14, m[s[14] as usize], m[s[15] as usize]);
        }
        for i in 0..8 {
            self.h[i] ^= v[i] ^ v[i + 8];
        }
    }
}

fn g(v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, x: u64, y: u64) {
    v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
    v[d] = (v[d] ^ v[a]).rotate_right(32);
    v[c] = v[c].wrapping_add(v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(24);
    v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
    v[d] = (v[d] ^ v[a]).rotate_right(16);
    v[c] = v[c].wrapping_add(v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(63);
}

fn le_u64(bytes: &[u8]) -> u64 {
    let mut word = 0u64;
    for (i, &byte) in bytes.iter().enumerate() {
        word |= u64::from(byte) << (8 * i);
    }
    word
}

const BLAKE2B_IV: [u64; 8] = [
    0x6a09_e667_f3bc_c908,
    0xbb67_ae85_84ca_a73b,
    0x3c6e_f372_fe94_f82b,
    0xa54f_f53a_5f1d_36f1,
    0x510e_527f_ade6_82d1,
    0x9b05_688c_2b3e_6c1f,
    0x1f83_d9ab_fb41_bd6b,
    0x5be0_cd19_137e_2179,
];

const BLAKE2B_SIGMA: [[u8; 16]; 10] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
];

// ---------------------------------------------------------------------------
// SHA-256 (FIPS 180-4), streaming internally so `ids_sha256` never allocates.
// ---------------------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

struct Sha256Ctx {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total: u64,
}

impl Sha256Ctx {
    fn new() -> Self {
        Self {
            state: [
                0x6a09_e667,
                0xbb67_ae85,
                0x3c6e_f372,
                0xa54f_f53a,
                0x510e_527f,
                0x9b05_688c,
                0x1f83_d9ab,
                0x5be0_cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total: 0,
        }
    }

    fn update(&mut self, mut input: &[u8]) {
        self.total = self.total.wrapping_add(input.len() as u64);
        while !input.is_empty() {
            if self.buf_len == 0 && input.len() >= 64 {
                let mut block = [0u8; 64];
                block.copy_from_slice(&input[..64]);
                self.compress(&block);
                input = &input[64..];
            } else {
                let take = (64 - self.buf_len).min(input.len());
                self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&input[..take]);
                self.buf_len += take;
                input = &input[take..];
                if self.buf_len == 64 {
                    let block = self.buf;
                    self.compress(&block);
                    self.buf_len = 0;
                }
            }
        }
    }

    fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total.wrapping_mul(8);
        self.update(&[0x80]);
        while self.buf_len != 56 {
            self.update(&[0x00]);
        }
        self.update(&bit_len.to_be_bytes());
        debug_assert_eq!(self.buf_len, 0);
        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let sum1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(sum1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let sum0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = sum0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor_of(ids: &[u32]) -> Anchor {
        let mut anchor = Anchor::default();
        for &id in ids {
            anchor.push(id);
        }
        anchor
    }

    fn anchor_hex(ids: &[u32]) -> String {
        hex(&anchor_of(ids).digest())
    }

    #[test]
    fn hex_is_lowercase_and_empty_aware() {
        assert_eq!(hex(&[]), "");
        assert_eq!(hex(&[0x00, 0xff, 0xab, 0x10]), "00ffab10");
        assert_eq!(hex(b"abc"), "616263");
    }

    #[test]
    fn sha256_nist_and_padding_boundaries() {
        // Vectors from Python hashlib.sha256 (independent oracle).
        assert_eq!(
            hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        for (len, expected) in [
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
            (
                128,
                "6836cf13bac400e9105071cd6af47084dfacad4e5e302c94bfed24e013afb73e",
            ),
            (
                1000,
                "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3",
            ),
        ] {
            assert_eq!(hex(&sha256(&vec![b'a'; len])), expected, "len {len}");
        }
        // Multi-block: 0..=255 repeated four times (1024 bytes).
        let mut data = Vec::with_capacity(1024);
        for _ in 0..4 {
            data.extend(0u8..=255);
        }
        assert_eq!(
            hex(&sha256(&data)),
            "785b0751fc2c53dc14a4ce3d800e69ef9ce1009eb327ccf458afe09c242c26c9"
        );
    }

    #[test]
    fn ids_sha256_known_answers() {
        // First vector is the seam's `ids_sha256(&[1, 2])` pin.
        assert_eq!(
            hex(&ids_sha256(&[1, 2])),
            "34fb5c825de7ca4aea6e712f19d439c1da0c92c37b423936c5f618545ca4fa1f"
        );
        assert_eq!(
            hex(&ids_sha256(&[])),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(&ids_sha256(&[0])),
            "df3f619804a92fdb4057192dc43dd748ea778adc52bc498ce80524c014b81119"
        );
        assert_eq!(
            hex(&ids_sha256(&[u32::MAX])),
            "ad95131bc0b799c0b1af477fb14fcf26a6a9f76079e48bf090acb7e8367bfd0e"
        );
        assert_eq!(
            hex(&ids_sha256(&[0, 1, 2, 3])),
            "baed642339816affb3fe8719792d0e4ce82f12db72b7373d244eaa65445800fe"
        );
        // Multi-block: 200 ids * 4 bytes = 800 bytes of SHA-256 input.
        let ids: Vec<u32> = (0..200).collect();
        assert_eq!(
            hex(&ids_sha256(&ids)),
            "3af471c03dff127d174614d36973ceed011db852df0bcf5efa3e137c47c94ab1"
        );
    }

    #[test]
    fn anchor_matches_seam_token_digest() {
        // Exact seam pins (`token_digest` in neon-decode-seam-v2 session.rs).
        assert_eq!(
            anchor_hex(&[1, 2]),
            "c2b44383cec699edd28c386513d5bc168aa31dbeaf51a256a8d0d8134e3d7ed7"
        );
        // Independent oracle: Python
        // hashlib.blake2b(data, digest_size=32, person=b"oneiron.ckpt.v1")
        // over i64 little-endian ids.
        assert_eq!(
            anchor_hex(&[]),
            "8be2241aec25dc7ef20e86fadd36146d604ead6d64c0adf536e88f7b29fc58f5"
        );
        assert_eq!(
            anchor_hex(&[0]),
            "fbfd84edb8c36affc76843c5d1254cebd1bb581c283552cc4f127b0383c04dc7"
        );
        assert_eq!(
            anchor_hex(&[1]),
            "ad128707d95f6200f7f0952a41cb63b04c93ad53fcdb4dcfbc172fdaa17311ee"
        );
        assert_eq!(
            anchor_hex(&[2, 1]),
            "cf7b85ecd0ab1a261a8cb2231882b9c793c0c06b1e2d4691c205faf2d1e300df"
        );
        assert_eq!(
            anchor_hex(&[u32::MAX]),
            "6495f03f72584178234840bb0566de0bd02e6a61d575844fbd2b5a683c27fd14"
        );
        assert_eq!(
            anchor_hex(&[0, 1, 2, 3]),
            "ec05813f41014769e6f3de51450374070f7274c2422035ac6ad35e645814ec32"
        );
        assert_eq!(
            anchor_hex(&[49_151, 49_152, 70_000, u32::MAX, 42]),
            "425b373019a2a09cbe9fd7511a8a975292249c43c9015e4e4031217457a3f6e2"
        );
    }

    #[test]
    fn anchor_block_boundaries_and_multiblock() {
        // 16 ids * 8 bytes fills one 128-byte BLAKE2b block exactly; 17 ids
        // force that block through the non-final path. Ids start at 100.
        for (n, expected) in [
            (
                3,
                "30b1ebd2434d2e9ea51b2c2f7070f4ff61dbf673d8510d989acf4cddc025c553",
            ),
            (
                15,
                "6faced2fda2e9341405fa104f00a476aa0410a70c6196d555b74fffd96d918aa",
            ),
            (
                16,
                "79e18dc139f796c942838d242b69dc2091f6481b1abd754d51df2eef04cd5876",
            ),
            (
                17,
                "df2ec231e9be657fb3f010f7a15f7fe2196a87ab8df393c61acda63687bfdb57",
            ),
            (
                31,
                "f249c9db3197bff3f408b1f6ad9f78eb8ec96ba2b2f67a46cf7c54bf6f3f28df",
            ),
            (
                32,
                "25865a61f18c8d557288d563b3e2044294684c04c62ceae4f17604236b23a9e7",
            ),
            (
                33,
                "60f4cb6072febb0fddb618ee0150d8b4b2a086f01c9be1935e31159941ff2691",
            ),
        ] {
            let ids: Vec<u32> = (100..100 + n).collect();
            assert_eq!(anchor_hex(&ids), expected, "{n} ids");
        }
        // Multi-block: 200 ids * 8 bytes = 1600 bytes.
        let ids: Vec<u32> = (0..200).collect();
        assert_eq!(
            anchor_hex(&ids),
            "154e50419a23adb7349ccc915f180e561a01828964b4f3f9c0cda04fbd354180"
        );
    }

    #[test]
    fn anchor_clone_at_fork_and_midstream_digest() {
        // Fork after a shared prefix (31 ids: just under a block boundary),
        // then diverge. Each branch must equal a fresh anchor fed its full
        // sequence, and neither branch may disturb the other or the parent.
        let prefix: Vec<u32> = (0..31).collect();
        let parent = anchor_of(&prefix);
        let mut branch_a = parent.clone();
        let mut branch_b = parent.clone();
        for id in [1_000, 2_000] {
            branch_a.push(id);
        }
        for id in [9, 8, 7, 6] {
            branch_b.push(id);
        }
        assert_eq!(
            branch_a.digest(),
            anchor_of(&[prefix.as_slice(), &[1_000, 2_000]].concat()).digest()
        );
        assert_eq!(
            branch_b.digest(),
            anchor_of(&[prefix.as_slice(), &[9, 8, 7, 6]].concat()).digest()
        );
        assert_eq!(parent.digest(), anchor_of(&prefix).digest());
        assert_ne!(branch_a.digest(), branch_b.digest());

        // digest() is idempotent and non-consuming mid-stream.
        let mut anchor = Anchor::default();
        anchor.push(1);
        let first = anchor.digest();
        assert_eq!(first, anchor.digest());
        assert_eq!(hex(&first), anchor_hex(&[1]));
        anchor.push(2);
        assert_eq!(anchor.digest(), anchor_of(&[1, 2]).digest());
    }

    #[test]
    fn anchor_and_ids_sha256_are_distinct_domains() {
        // Same ids, different construction (personalized BLAKE2b over i64 LE
        // vs plain SHA-256 over u32 LE): the seam pins them as distinct.
        assert_ne!(ids_sha256(&[1, 2]), anchor_of(&[1, 2]).digest());
        assert_ne!(anchor_of(&[1, 2]).digest(), anchor_of(&[2, 1]).digest());
    }
}

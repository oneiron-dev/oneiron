//! Pure-Rust BLAKE3 (unkeyed hash, 32-byte output) using only `std`.
//!
//! This is a scalar, single-threaded implementation of the BLAKE3 tree
//! hash: 1024-byte chunks, 64-byte blocks, the BLAKE2-based compression
//! function G with the message-word permutation below, and parent nodes
//! combining the chaining values of complete subtrees. It implements only
//! the plain (unkeyed, non-derived-key) mode needed to name a file by the
//! digest of its exact bytes.
//!
//! # Provenance of the test vectors in this module
//!
//! - The official vectors in `official_test_vectors` are the first 32
//!   bytes (the default-length output) of the `hash` field of every case
//!   in `test_vectors/test_vectors.json` from the BLAKE3 project
//!   (`https://github.com/BLAKE3-team/BLAKE3`, file
//!   `test_vectors/test_vectors.json`). That file's `_comment` field
//!   defines its input as a repeating sequence `0, 1, ..., 250, 0, 1, ...`.
//! - The remaining vectors in this module (marked "extended") are not in
//!   that file. They were generated on 2026-12-21 with the independent
//!   Python package `blake3` 1.0.12 from PyPI
//!   (`blake3.blake3(data).hexdigest()`), using the same repeating
//!   `0..=250` pattern unless a test says otherwise, and cross-checked
//!   against a second, independent pure-Python implementation of the
//!   algorithm written for this module. Both agreed on every case,
//!   including the 3 MiB+1 and 5,000,000-byte cases.

/// Initialisation vector: the SHA-256 IV words, as in the
/// BLAKE3 specification.
const IV: [u32; 8] = [
    0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19,
];

/// Message permutation applied between compression rounds.
const MSG_PERMUTATION: [usize; 16] = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];

const FLAG_CHUNK_START: u32 = 1 << 0;
const FLAG_CHUNK_END: u32 = 1 << 1;
const FLAG_PARENT: u32 = 1 << 2;
const FLAG_ROOT: u32 = 1 << 3;

const BLOCK_LEN: usize = 64;
const CHUNK_LEN: usize = 1024;
/// More than the maximum number of subtree chaining values that can be on
/// the stack for any slice that fits in memory (one per trailing chunk).
const MAX_DEPTH: usize = 54;

/// The BLAKE3 mixing function G operating on state words `a`, `b`, `c`, `d`.
fn g(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize, mx: u32, my: u32) {
    state[a] = state[a].wrapping_add(state[b]).wrapping_add(mx);
    state[d] = (state[d] ^ state[a]).rotate_right(16);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_right(12);
    state[a] = state[a].wrapping_add(state[b]).wrapping_add(my);
    state[d] = (state[d] ^ state[a]).rotate_right(8);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_right(7);
}

/// One compression round: four column steps, then four diagonal steps.
fn round_fn(state: &mut [u32; 16], msg: &[u32; 16]) {
    g(state, 0, 4, 8, 12, msg[0], msg[1]);
    g(state, 1, 5, 9, 13, msg[2], msg[3]);
    g(state, 2, 6, 10, 14, msg[4], msg[5]);
    g(state, 3, 7, 11, 15, msg[6], msg[7]);
    g(state, 0, 5, 10, 15, msg[8], msg[9]);
    g(state, 1, 6, 11, 12, msg[10], msg[11]);
    g(state, 2, 7, 8, 13, msg[12], msg[13]);
    g(state, 3, 4, 9, 14, msg[14], msg[15]);
}

fn permute(msg: &mut [u32; 16]) {
    let mut permuted = [0u32; 16];
    for (i, &src) in MSG_PERMUTATION.iter().enumerate() {
        permuted[i] = msg[src];
    }
    *msg = permuted;
}

/// The BLAKE3 compression function. Returns 16 words: the first eight are
/// the state XOR its second half, the last eight are the second half XOR
/// the input chaining value.
fn compress(
    chaining_value: &[u32; 8],
    block: &[u8; BLOCK_LEN],
    counter: u64,
    block_len: u32,
    flags: u32,
) -> [u32; 16] {
    let mut msg = [0u32; 16];
    for i in 0..16 {
        msg[i] = u32::from_le_bytes([
            block[4 * i],
            block[4 * i + 1],
            block[4 * i + 2],
            block[4 * i + 3],
        ]);
    }
    let mut state = [
        chaining_value[0],
        chaining_value[1],
        chaining_value[2],
        chaining_value[3],
        chaining_value[4],
        chaining_value[5],
        chaining_value[6],
        chaining_value[7],
        IV[0],
        IV[1],
        IV[2],
        IV[3],
        counter as u32,
        (counter >> 32) as u32,
        block_len,
        flags,
    ];
    for i in 0..7 {
        round_fn(&mut state, &msg);
        if i < 6 {
            permute(&mut msg);
        }
    }
    let mut out = [0u32; 16];
    for i in 0..8 {
        out[i] = state[i] ^ state[i + 8];
        out[i + 8] = state[i + 8] ^ chaining_value[i];
    }
    out
}

/// A node whose output has not yet been combined with the ROOT flag: either
/// the last block of a chunk or a parent block (two child chaining values).
struct Output {
    input_chaining_value: [u32; 8],
    block: [u8; BLOCK_LEN],
    counter: u64,
    block_len: u32,
    flags: u32,
}

impl Output {
    fn chaining_value(&self) -> [u32; 8] {
        let words = compress(
            &self.input_chaining_value,
            &self.block,
            self.counter,
            self.block_len,
            self.flags,
        );
        let mut chaining_value = [0u32; 8];
        chaining_value.copy_from_slice(&words[..8]);
        chaining_value
    }

    /// The 32-byte root output: compress once more with FLAG_ROOT and take
    /// the first eight words little-endian.
    fn root_output(&self) -> [u8; 32] {
        let words = compress(
            &self.input_chaining_value,
            &self.block,
            self.counter,
            self.block_len,
            self.flags | FLAG_ROOT,
        );
        let mut out = [0u8; 32];
        for i in 0..8 {
            out[4 * i..4 * i + 4].copy_from_slice(&words[i].to_le_bytes());
        }
        out
    }
}

fn parent_output(left: &[u32; 8], right: &[u32; 8]) -> Output {
    let mut block = [0u8; BLOCK_LEN];
    for (i, word) in left.iter().chain(right.iter()).enumerate() {
        block[4 * i..4 * i + 4].copy_from_slice(&word.to_le_bytes());
    }
    Output {
        input_chaining_value: IV,
        block,
        counter: 0,
        block_len: BLOCK_LEN as u32,
        flags: FLAG_PARENT,
    }
}

/// State for the chunk currently being filled.
struct ChunkState {
    chaining_value: [u32; 8],
    chunk_counter: u64,
    buf: [u8; BLOCK_LEN],
    buf_len: usize,
    blocks_compressed: u8,
}

impl ChunkState {
    fn new(chunk_counter: u64) -> Self {
        Self {
            chaining_value: IV,
            chunk_counter,
            buf: [0u8; BLOCK_LEN],
            buf_len: 0,
            blocks_compressed: 0,
        }
    }

    fn filled_len(&self) -> usize {
        self.blocks_compressed as usize * BLOCK_LEN + self.buf_len
    }

    fn start_flag(&self) -> u32 {
        if self.blocks_compressed == 0 {
            FLAG_CHUNK_START
        } else {
            0
        }
    }

    fn update(&mut self, mut input: &[u8]) {
        while !input.is_empty() {
            if self.buf_len == BLOCK_LEN {
                let words = compress(
                    &self.chaining_value,
                    &self.buf,
                    self.chunk_counter,
                    BLOCK_LEN as u32,
                    self.start_flag(),
                );
                self.chaining_value.copy_from_slice(&words[..8]);
                self.blocks_compressed += 1;
                self.buf = [0u8; BLOCK_LEN];
                self.buf_len = 0;
            }
            let want = BLOCK_LEN - self.buf_len;
            let take = want.min(input.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&input[..take]);
            self.buf_len += take;
            input = &input[take..];
        }
    }

    fn output(&self) -> Output {
        Output {
            input_chaining_value: self.chaining_value,
            block: self.buf,
            counter: self.chunk_counter,
            block_len: self.buf_len as u32,
            flags: self.start_flag() | FLAG_CHUNK_END,
        }
    }
}

/// Incremental hasher over the standard BLAKE3 binary tree. Completed
/// subtrees are kept as chaining values on a stack (left to right) and are
/// merged into the current chunk's output at finalisation.
struct Hasher {
    chunk_state: ChunkState,
    cv_stack: [[u32; 8]; MAX_DEPTH],
    cv_stack_len: usize,
}

impl Hasher {
    fn new() -> Self {
        Self {
            chunk_state: ChunkState::new(0),
            cv_stack: [[0u32; 8]; MAX_DEPTH],
            cv_stack_len: 0,
        }
    }

    fn push_cv(&mut self, cv: [u32; 8]) {
        self.cv_stack[self.cv_stack_len] = cv;
        self.cv_stack_len += 1;
    }

    fn pop_cv(&mut self) -> [u32; 8] {
        self.cv_stack_len -= 1;
        self.cv_stack[self.cv_stack_len]
    }

    fn add_chunk_chaining_value(&mut self, mut cv: [u32; 8], mut total_chunks: u64) {
        while total_chunks & 1 == 0 {
            let left = self.pop_cv();
            cv = parent_output(&left, &cv).chaining_value();
            total_chunks >>= 1;
        }
        self.push_cv(cv);
    }

    fn update(&mut self, mut input: &[u8]) {
        while !input.is_empty() {
            if self.chunk_state.filled_len() == CHUNK_LEN {
                let chunk_cv = self.chunk_state.output().chaining_value();
                let total_chunks = self.chunk_state.chunk_counter + 1;
                self.add_chunk_chaining_value(chunk_cv, total_chunks);
                self.chunk_state = ChunkState::new(total_chunks);
            }
            let want = CHUNK_LEN - self.chunk_state.filled_len();
            let take = want.min(input.len());
            self.chunk_state.update(&input[..take]);
            input = &input[take..];
        }
    }

    fn finalize(self) -> [u8; 32] {
        let mut output = self.chunk_state.output();
        for i in (0..self.cv_stack_len).rev() {
            let right_cv = output.chaining_value();
            output = parent_output(&self.cv_stack[i], &right_cv);
        }
        output.root_output()
    }
}

/// Plain BLAKE3 hash of `data`: the 32-byte unkeyed digest.
///
/// This is the file digest used for keepsake pins (`blake3:<hex>`): the
/// digest of the exact bytes, with no key, context string, or domain
/// separation.
pub fn hash(data: &[u8]) -> [u8; 32] {
    let mut hasher = Hasher::new();
    hasher.update(data);
    hasher.finalize()
}

#[cfg(test)]
mod tests {
    use super::{hash, Hasher};

    fn to_hex(bytes: &[u8; 32]) -> String {
        let mut out = String::with_capacity(64);
        for byte in bytes {
            out.push_str(&format!("{:02x}", byte));
        }
        out
    }

    /// The official BLAKE3 test-vector input: `0, 1, ..., 250` repeating.
    fn pattern_input(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    fn flipped_pattern_input(len: usize, pos: usize) -> Vec<u8> {
        let mut data = pattern_input(len);
        data[pos] ^= 0xff;
        data
    }

    fn hash_in_pieces(data: &[u8], piece_sizes: &[usize]) -> [u8; 32] {
        let mut hasher = Hasher::new();
        let mut offset = 0;
        let mut piece = 0;
        while offset < data.len() {
            let take = piece_sizes[piece % piece_sizes.len()].min(data.len() - offset);
            hasher.update(&data[offset..offset + take]);
            offset += take;
            piece += 1;
        }
        hasher.finalize()
    }

    #[test]
    fn official_test_vectors() {
        // Every case of the official file named in the module docs. The
        // expected strings are the first 32 bytes of each case's `hash`
        // field (the default-length output).
        const CASES: &[(usize, &str)] = &[
            (0, "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"),
            (1, "2d3adedff11b61f14c886e35afa036736dcd87a74d27b5c1510225d0f592e213"),
            (2, "7b7015bb92cf0b318037702a6cdd81dee41224f734684c2c122cd6359cb1ee63"),
            (3, "e1be4d7a8ab5560aa4199eea339849ba8e293d55ca0a81006726d184519e647f"),
            (4, "f30f5ab28fe047904037f77b6da4fea1e27241c5d132638d8bedce9d40494f32"),
            (5, "b40b44dfd97e7a84a996a91af8b85188c66c126940ba7aad2e7ae6b385402aa2"),
            (6, "06c4e8ffb6872fad96f9aaca5eee1553eb62aed0ad7198cef42e87f6a616c844"),
            (7, "3f8770f387faad08faa9d8414e9f449ac68e6ff0417f673f602a646a891419fe"),
            (8, "2351207d04fc16ade43ccab08600939c7c1fa70a5c0aaca76063d04c3228eaeb"),
            (63, "e9bc37a594daad83be9470df7f7b3798297c3d834ce80ba85d6e207627b7db7b"),
            (64, "4eed7141ea4a5cd4b788606bd23f46e212af9cacebacdc7d1f4c6dc7f2511b98"),
            (65, "de1e5fa0be70df6d2be8fffd0e99ceaa8eb6e8c93a63f2d8d1c30ecb6b263dee"),
            (127, "d81293fda863f008c09e92fc382a81f5a0b4a1251cba1634016a0f86a6bd640d"),
            (128, "f17e570564b26578c33bb7f44643f539624b05df1a76c81f30acd548c44b45ef"),
            (129, "683aaae9f3c5ba37eaaf072aed0f9e30bac0865137bae68b1fde4ca2aebdcb12"),
            (1023, "10108970eeda3eb932baac1428c7a2163b0e924c9a9e25b35bba72b28f70bd11"),
            (1024, "42214739f095a406f3fc83deb889744ac00df831c10daa55189b5d121c855af7"),
            (1025, "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444"),
            (2048, "e776b6028c7cd22a4d0ba182a8bf62205d2ef576467e838ed6f2529b85fba24a"),
            (2049, "5f4d72f40d7a5f82b15ca2b2e44b1de3c2ef86c426c95c1af0b6879522563030"),
            (3072, "b98cb0ff3623be03326b373de6b9095218513e64f1ee2edd2525c7ad1e5cffd2"),
            (3073, "7124b49501012f81cc7f11ca069ec9226cecb8a2c850cfe644e327d22d3e1cd3"),
            (4096, "015094013f57a5277b59d8475c0501042c0b642e531b0a1c8f58d2163229e969"),
            (4097, "9b4052b38f1c5fc8b1f9ff7ac7b27cd242487b3d890d15c96a1c25b8aa0fb995"),
            (5120, "9cadc15fed8b5d854562b26a9536d9707cadeda9b143978f319ab34230535833"),
            (5121, "628bd2cb2004694adaab7bbd778a25df25c47b9d4155a55f8fbd79f2fe154cff"),
            (6144, "3e2e5b74e048f3add6d21faab3f83aa44d3b2278afb83b80b3c35164ebeca205"),
            (6145, "f1323a8631446cc50536a9f705ee5cb619424d46887f3c376c695b70e0f0507f"),
            (7168, "61da957ec2499a95d6b8023e2b0e604ec7f6b50e80a9678b89d2628e99ada77a"),
            (7169, "a003fc7a51754a9b3c7fae0367ab3d782dccf28855a03d435f8cfe74605e7817"),
            (8192, "aae792484c8efe4f19e2ca7d371d8c467ffb10748d8a5a1ae579948f718a2a63"),
            (8193, "bab6c09cb8ce8cf459261398d2e7aef35700bf488116ceb94a36d0f5f1b7bc3b"),
            (16384, "f875d6646de28985646f34ee13be9a576fd515f76b5b0a26bb324735041ddde4"),
            (31744, "62b6960e1a44bcc1eb1a611a8d6235b6b4b78f32e7abc4fb4c6cdcce94895c47"),
            (102400, "bc3e3d41a1146b069abffad3c0d44860cf664390afce4d9661f7902e7943e085"),
        ];
        for &(len, expected) in CASES {
            assert_eq!(
                to_hex(&hash(&pattern_input(len))),
                expected,
                "official vector, input_len={}",
                len
            );
        }
    }

    #[test]
    fn required_lengths_are_covered() {
        // Restate the lengths the stage-1 brief calls out explicitly, so a
        // dropped table row above cannot silently lose one of them. The
        // 65536-byte expectation is extended (see module docs); the rest
        // here duplicate official vectors on purpose.
        let cases: &[(usize, &str)] = &[
            (0, "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"),
            (1, "2d3adedff11b61f14c886e35afa036736dcd87a74d27b5c1510225d0f592e213"),
            (63, "e9bc37a594daad83be9470df7f7b3798297c3d834ce80ba85d6e207627b7db7b"),
            (64, "4eed7141ea4a5cd4b788606bd23f46e212af9cacebacdc7d1f4c6dc7f2511b98"),
            (65, "de1e5fa0be70df6d2be8fffd0e99ceaa8eb6e8c93a63f2d8d1c30ecb6b263dee"),
            (1024, "42214739f095a406f3fc83deb889744ac00df831c10daa55189b5d121c855af7"),
            (1025, "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444"),
            (2048, "e776b6028c7cd22a4d0ba182a8bf62205d2ef576467e838ed6f2529b85fba24a"),
            (65536, "68d647e619a930e7b1082f74f334b0c65a315725569bdc123f0ee11881717bfe"),
            (102400, "bc3e3d41a1146b069abffad3c0d44860cf664390afce4d9661f7902e7943e085"),
        ];
        for &(len, expected) in cases {
            assert_eq!(to_hex(&hash(&pattern_input(len))), expected, "input_len={}", len);
        }
    }

    #[test]
    fn extended_large_pattern_vectors() {
        // Extended vectors (module docs): same repeating pattern, generated
        // with the independent Python `blake3` 1.0.12 reference package.
        // These cross chunk-tree depths the official file does not reach at
        // a single length: 65536 bytes is 64 chunks, 1 MiB is 1024 chunks,
        // and the last two are multi-megabyte buffers.
        let cases: &[(usize, &str)] = &[
            (102401, "cd6e6909a2c0672dc92e3b29f057547558147345290589966fdd79341d76cd98"),
            (1048576, "74cb441fd087764ca9c3694da742ebe30cbeb3060a17009ca81825c7a8d10343"),
            (3145729, "fd984eaa20053d346cc7c79a175338f91556e68b871d877b23568a4587d9875b"),
            (5000000, "1ab09ef1af116159d8d394fc5a13c25842753b617048329dc8874051d1b9e171"),
        ];
        for &(len, expected) in cases {
            assert_eq!(to_hex(&hash(&pattern_input(len))), expected, "input_len={}", len);
        }
    }

    #[test]
    fn simple_inputs() {
        // Extended vectors (module docs), generated with the Python
        // reference package. The empty case also matches the official
        // 0-byte vector.
        assert_eq!(
            to_hex(&hash(b"")),
            "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
        );
        assert_eq!(
            to_hex(&hash(b"abc")),
            "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
        );
        assert_eq!(
            to_hex(&hash(b"abcd")),
            "8c9c9881805d1a847102d7a42e58b990d088dd88a84f7314d71c838107571f2b"
        );
        assert_eq!(
            to_hex(&hash(b"The quick brown fox jumps over the lazy dog")),
            "2f1514181aadccd913abd94cfa592701a5686ab23f8df1dff1b74710febc6d4a"
        );
        assert_eq!(
            to_hex(&hash(b"The quick brown fox jumps over the lazy dog.")),
            "4c9bd68d7f0baa2e167cef98295eb1ec99a3ec8f0656b33dbae943b387f31d5d"
        );
    }

    #[test]
    fn repeated_byte_inputs() {
        // Extended vectors (module docs), generated with the Python
        // reference package.
        assert_eq!(
            to_hex(&hash(&vec![0u8; 1024])),
            "d6fd9de5bccf223f523b316c9cd1cf9a9d87ea42473d68e011dad13f09bf8917"
        );
        assert_eq!(
            to_hex(&hash(&vec![0u8; 100000])),
            "b1fc3c3bf473596bc8ac1f5c86f77c2fc0e0186a872b88adf841716fe9140a50"
        );
        assert_eq!(
            to_hex(&hash(&vec![0xffu8; 65])),
            "b7eb32d99c18bedb02d8b0ffe0351c5f3994b3f5a25a2579008edb3eeacce1a1"
        );
        assert_eq!(
            to_hex(&hash(&vec![0xffu8; 2048])),
            "bd6cb226660e34f6000cfcdca66b5750a629777f4c987cee2c64807f056fdf8c"
        );
    }

    #[test]
    fn single_byte_flip_changes_digest_at_chunk_boundaries() {
        // Extended vectors (module docs): the repeating pattern with one
        // byte XORed with 0xff. Positions probe the first byte, the last
        // byte before a chunk boundary, the first byte after it, and the
        // final byte of the input.
        assert_eq!(
            to_hex(&hash(&flipped_pattern_input(2048, 0))),
            "a286e34f8a174d1909e6452603b76a6d02feaeb393594674be0759718a2783eb"
        );
        assert_eq!(
            to_hex(&hash(&flipped_pattern_input(2048, 1023))),
            "849187c3386da83c8f72949796e070cb3596d963d03c7e3eec77c08c68ec5c3e"
        );
        assert_eq!(
            to_hex(&hash(&flipped_pattern_input(2048, 1024))),
            "d23e13a800cebb979ad26bf0c660bb87418871e087b4e5d08b928b98a942fd03"
        );
        assert_eq!(
            to_hex(&hash(&flipped_pattern_input(2048, 2047))),
            "0208604b7e0c81d76b23dc5533d40388a7b4ed6bd2a5b05cd5bedc5fdec01318"
        );
        assert_eq!(
            to_hex(&hash(&flipped_pattern_input(4097, 1024))),
            "ec56463caaa125f28e33423e6740d8b105d707c4e8613378c7c4859a7c36640b"
        );
        assert_eq!(
            to_hex(&hash(&flipped_pattern_input(10000, 9999))),
            "3edf5f6ab80b978629992319e6b9eb1074c4749eaca7aeb233e9ada2fae09c2b"
        );
    }

    #[test]
    fn incremental_update_matches_one_shot() {
        // Feeding the internal hasher in pieces that straddle block (64)
        // and chunk (1024) boundaries must give the one-shot digest. The
        // one-shot digest itself is pinned by the vectors above; this
        // guards the buffering logic between two `update` calls.
        let piece_sets: &[&[usize]] = &[
            &[1],
            &[63, 64, 65],
            &[1023, 1024, 1025],
            &[64, 1024, 7, 4096],
        ];
        for len in [0usize, 1, 65, 2048, 10000, 102401] {
            let data = pattern_input(len);
            let expected = hash(&data);
            for pieces in piece_sets {
                assert_eq!(hash_in_pieces(&data, pieces), expected, "len={}", len);
            }
        }
    }
}

// SPDX-License-Identifier: Apache-2.0
//! A pure-Rust LZ4 block compressor (the raw block format, no frame) for `text_codec` 1 of Section 9.
//!
//! It follows the greedy single-pass search of liblz4's `LZ4_compress_default` (acceleration 1, a fresh
//! table every call): a 16 KiB page is hashed with 4-byte keys into a table of 8192 u16 positions, a longer
//! input (65547 bytes or more) with 5-byte keys into 4096 u32 positions and a 65535-byte window. The same
//! rules give the same sequences, so a page compressed here is the page liblz4 writes.
//!
//! The block keeps the format's end-of-block rules, which `LZ4_decompress_safe` relies on: the last 5 bytes
//! are literals, the last match starts at least 12 bytes before the end, and every offset is 1..=65535.

const MIN_MATCH: usize = 4;
/// A match may not start in the last `MATCH_FIND_LIMIT` bytes of the input.
const MATCH_FIND_LIMIT: usize = 12;
/// The last `LAST_LITERALS` bytes of the input are always literals.
const LAST_LITERALS: usize = 5;
/// Inputs shorter than this are stored as one literal run.
const MIN_INPUT: usize = MATCH_FIND_LIMIT + 1;
const RUN_MASK: usize = 15;
const ML_MASK: usize = 15;
const SKIP_TRIGGER: u32 = 6;
const MAX_DISTANCE: usize = 65_535;
/// liblz4's limit for its 16-bit position table: 64 KiB plus `MATCH_FIND_LIMIT - 1`.
const SMALL_INPUT_LIMIT: usize = 65_536 + MATCH_FIND_LIMIT - 1;
/// `LZ4_HASHLOG` at liblz4's default memory usage (14): 12 bits, one more for the 16-bit table.
const HASH_LOG: u32 = 12;

/// The largest block `compress_block` writes for `input_len` input bytes (`LZ4_compressBound`).
pub const fn compress_bound(input_len: usize) -> usize {
    input_len + input_len / 255 + 16
}

/// Compresses `input` into one raw LZ4 block, written to `out` (cleared first).
pub fn compress_block(input: &[u8], out: &mut Vec<u8>) {
    out.clear();
    out.reserve(compress_bound(input.len()));
    if input.len() < SMALL_INPUT_LIMIT {
        Compressor::<SmallTable>::new(input).run(out);
    } else {
        Compressor::<WideTable>::new(input).run(out);
    }
}

/// Compresses `input` into a new raw LZ4 block.
pub fn compress_block_to_vec(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    compress_block(input, &mut out);
    out
}

/// The position table of one call: hash of the bytes at a position -> the last position that hashed there.
trait PositionTable {
    fn new() -> Self;
    fn hash(input: &[u8], at: usize) -> usize;
    fn get(&self, hash: usize) -> usize;
    fn put(&mut self, hash: usize, position: usize);
    /// Whether a candidate at `candidate` may be used from `current` (the window of this table type).
    fn within_window(candidate: usize, current: usize) -> bool;
}

/// liblz4's `byU16` table: 2^13 entries, 4-byte keys, every position of a short input is in the window.
struct SmallTable(Box<[u16; 1 << (HASH_LOG + 1)]>);

impl PositionTable for SmallTable {
    fn new() -> Self {
        Self(Box::new([0u16; 1 << (HASH_LOG + 1)]))
    }

    fn hash(input: &[u8], at: usize) -> usize {
        (read_u32(input, at).wrapping_mul(2_654_435_761) >> (32 - (HASH_LOG + 1))) as usize
    }

    fn get(&self, hash: usize) -> usize {
        usize::from(self.0[hash])
    }

    fn put(&mut self, hash: usize, position: usize) {
        self.0[hash] = position as u16;
    }

    fn within_window(_candidate: usize, _current: usize) -> bool {
        true
    }
}

/// liblz4's `byU32` table on a 64-bit machine: 2^12 entries, 5-byte keys, a window of 65535 bytes.
struct WideTable(Box<[u32; 1 << HASH_LOG]>);

impl PositionTable for WideTable {
    fn new() -> Self {
        Self(Box::new([0u32; 1 << HASH_LOG]))
    }

    fn hash(input: &[u8], at: usize) -> usize {
        const PRIME_5_BYTES: u64 = 889_523_592_379;
        ((read_u64(input, at) << 24).wrapping_mul(PRIME_5_BYTES) >> (64 - HASH_LOG)) as usize
    }

    fn get(&self, hash: usize) -> usize {
        self.0[hash] as usize
    }

    fn put(&mut self, hash: usize, position: usize) {
        self.0[hash] = position as u32;
    }

    fn within_window(candidate: usize, current: usize) -> bool {
        candidate + MAX_DISTANCE >= current
    }
}

fn read_u32(input: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([input[at], input[at + 1], input[at + 2], input[at + 3]])
}

fn read_u64(input: &[u8], at: usize) -> u64 {
    let mut word = [0u8; 8];
    word.copy_from_slice(&input[at..at + 8]);
    u64::from_le_bytes(word)
}

/// Bytes equal at `a + i` and `b + i` for `i` from 0, counted while `a + i < limit` (`LZ4_count`).
fn common_length(input: &[u8], mut a: usize, mut b: usize, limit: usize) -> usize {
    let start = a;
    while a + 8 <= limit {
        let diff = read_u64(input, a) ^ read_u64(input, b);
        if diff != 0 {
            return a - start + (diff.trailing_zeros() / 8) as usize;
        }
        a += 8;
        b += 8;
    }
    while a < limit && input[a] == input[b] {
        a += 1;
        b += 1;
    }
    a - start
}

fn push_length_extension(out: &mut Vec<u8>, mut rest: usize) {
    while rest >= 255 {
        out.push(255);
        rest -= 255;
    }
    out.push(rest as u8);
}

/// Writes the token of a sequence with `literals` literal bytes (match nibble 0) and the literals.
fn push_literals(out: &mut Vec<u8>, literals: &[u8]) -> usize {
    let token_at = out.len();
    if literals.len() >= RUN_MASK {
        out.push((RUN_MASK << 4) as u8);
        push_length_extension(out, literals.len() - RUN_MASK);
    } else {
        out.push((literals.len() << 4) as u8);
    }
    out.extend_from_slice(literals);
    token_at
}

struct Compressor<'a, T: PositionTable> {
    input: &'a [u8],
    table: T,
}

impl<'a, T: PositionTable> Compressor<'a, T> {
    fn new(input: &'a [u8]) -> Self {
        Self { input, table: T::new() }
    }

    fn run(mut self, out: &mut Vec<u8>) {
        let input = self.input;
        let end = input.len();
        let mut anchor = 0usize;
        if end >= MIN_INPUT {
            anchor = self.sequences(out);
        }
        push_literals(out, &input[anchor..end]);
    }

    /// Emits every sequence that ends in a match and returns where the last literal run starts.
    fn sequences(&mut self, out: &mut Vec<u8>) -> usize {
        let input = self.input;
        let end = input.len();
        let find_limit = end - MATCH_FIND_LIMIT + 1; // a match starts below this position
        let match_limit = end - LAST_LITERALS; // a match ends at or below this position
        let mut anchor = 0usize;

        let first = T::hash(input, 0);
        self.table.put(first, 0);
        let mut ip = 1usize;
        let mut forward_hash = T::hash(input, ip);

        loop {
            // Find a match: probe forward with a step that grows after every 64 misses.
            let mut candidate;
            let mut forward = ip;
            let mut step = 1usize;
            let mut attempts = 1u32 << SKIP_TRIGGER;
            loop {
                let hash = forward_hash;
                let current = forward;
                candidate = self.table.get(hash);
                ip = forward;
                forward += step;
                step = (attempts >> SKIP_TRIGGER) as usize;
                attempts += 1;
                if forward > find_limit {
                    return anchor;
                }
                forward_hash = T::hash(input, forward);
                self.table.put(hash, current);
                if !T::within_window(candidate, current) {
                    continue;
                }
                if read_u32(input, candidate) == read_u32(input, ip) {
                    break;
                }
            }

            // Extend the match backwards over equal bytes, never before the literal run's start.
            while ip > anchor && candidate > 0 && input[ip - 1] == input[candidate - 1] {
                ip -= 1;
                candidate -= 1;
            }

            let mut token_at = push_literals(out, &input[anchor..ip]);

            loop {
                // The match: offset, then its length beyond MIN_MATCH.
                out.extend_from_slice(&((ip - candidate) as u16).to_le_bytes());
                let extra = common_length(input, ip + MIN_MATCH, candidate + MIN_MATCH, match_limit);
                ip += MIN_MATCH + extra;
                if extra >= ML_MASK {
                    out[token_at] += ML_MASK as u8;
                    push_length_extension(out, extra - ML_MASK);
                } else {
                    out[token_at] += extra as u8;
                }
                anchor = ip;
                if ip >= find_limit {
                    return anchor;
                }

                let fill = T::hash(input, ip - 2);
                self.table.put(fill, ip - 2);

                // A match right at the end of the previous one starts a sequence with no literals.
                let hash = T::hash(input, ip);
                candidate = self.table.get(hash);
                self.table.put(hash, ip);
                if T::within_window(candidate, ip) && read_u32(input, candidate) == read_u32(input, ip) {
                    token_at = out.len();
                    out.push(0);
                    continue;
                }
                break;
            }

            ip += 1;
            forward_hash = T::hash(input, ip);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sequences of a block as (literal length, match offset, match length); the last has no match.
    /// It checks the end-of-block rules while it walks.
    fn sequences(block: &[u8], decoded_len: usize) -> Vec<(usize, usize, usize)> {
        let mut out = Vec::new();
        let (mut at, mut produced) = (0usize, 0usize);
        loop {
            let token = block[at] as usize;
            at += 1;
            let mut literals = token >> 4;
            if literals == RUN_MASK {
                loop {
                    let b = block[at] as usize;
                    at += 1;
                    literals += b;
                    if b != 255 {
                        break;
                    }
                }
            }
            at += literals;
            produced += literals;
            if at == block.len() {
                assert_eq!(token & 15, 0, "the last sequence has no match");
                out.push((literals, 0, 0));
                break;
            }
            let offset = usize::from(u16::from_le_bytes([block[at], block[at + 1]]));
            at += 2;
            let mut length = token & 15;
            if length == ML_MASK {
                loop {
                    let b = block[at] as usize;
                    at += 1;
                    length += b;
                    if b != 255 {
                        break;
                    }
                }
            }
            length += MIN_MATCH;
            assert!(offset >= 1 && offset <= produced && offset <= MAX_DISTANCE, "offset {offset}");
            assert!(produced + MATCH_FIND_LIMIT <= decoded_len, "a match starts within 12 bytes of the end");
            produced += length;
            assert!(produced + LAST_LITERALS <= decoded_len, "a match ends within the last 5 bytes");
            out.push((literals, offset, length));
        }
        assert_eq!(produced, decoded_len);
        out
    }

    fn round_trip(input: &[u8]) -> Vec<u8> {
        let block = compress_block_to_vec(input);
        assert!(block.len() <= compress_bound(input.len()));
        let mut opened = vec![0u8; input.len()];
        crate::index::lz4::decompress_block_exact(&block, &mut opened)
            .unwrap_or_else(|why| panic!("{} input bytes: {why}", input.len()));
        assert_eq!(opened, input);
        sequences(&block, input.len());
        block
    }

    #[test]
    fn round_trips_through_the_block_reader() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let random: Vec<u8> = (0..16384).map(|_| (next() >> 56) as u8).collect();
        let repetitive: Vec<u8> = (0..16384).map(|i| b"abcdefgh-0123"[i % 13]).collect();
        let text: Vec<u8> = "The index holds pointers only; 日本語のテキスト。\n    fn main() {}\n"
            .repeat(300).into_bytes()[..16384].to_vec();
        let mut mixed = text.clone();
        for i in (0..16384).step_by(97) {
            mixed[i] = (next() >> 56) as u8;
        }
        // Incompressible: the block is a little longer than the input, so Section 9 stores such a page raw.
        assert!(round_trip(&random).len() > 16384);
        assert!(round_trip(&repetitive).len() < 200);
        assert!(round_trip(&text).len() < 2000);
        round_trip(&mixed);
        for len in [0usize, 1, 4, 5, 12, 13, 14, 15, 16, 19, 20, 31, 64, 100, 4096, 65_535, 65_546, 65_547, 70_000] {
            round_trip(&random.iter().cycle().take(len).copied().collect::<Vec<_>>());
            round_trip(&repetitive.iter().cycle().take(len).copied().collect::<Vec<_>>());
            round_trip(&vec![0u8; len]);
        }
        let long: Vec<u8> = (0..300_000usize).map(|i| if i % 70_001 < 40 { (i % 251) as u8 } else { text[i % 16384] }).collect();
        round_trip(&long);
    }

    #[test]
    fn short_inputs_are_one_literal_run() {
        for len in 0..MIN_INPUT {
            let input: Vec<u8> = (0..len as u8).collect();
            let block = compress_block_to_vec(&input);
            assert_eq!(sequences(&block, len), vec![(len, 0, 0)]);
        }
    }

    #[test]
    fn a_run_of_one_byte_becomes_one_long_match() {
        let input = vec![b'a'; 16384];
        let block = compress_block_to_vec(&input);
        assert!(block.len() < 100, "{} bytes", block.len());
        let seqs = sequences(&block, input.len());
        assert_eq!(seqs[0].1, 1);
    }

    #[test]
    fn end_of_block_rules_hold_on_mixed_inputs() {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for len in [13usize, 14, 17, 20, 64, 255, 1000, 16384, 70_000, 200_000] {
            for kind in 0..3 {
                let input: Vec<u8> = (0..len)
                    .map(|i| match kind {
                        0 => (next() >> 56) as u8,
                        1 => b"abcabdabeabf"[i % 12],
                        _ => if next() % 4 == 0 { (next() >> 56) as u8 } else { b'x' },
                    })
                    .collect();
                let block = compress_block_to_vec(&input);
                assert!(block.len() <= compress_bound(len));
                sequences(&block, len);
            }
        }
    }
}

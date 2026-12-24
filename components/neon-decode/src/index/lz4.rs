// SPDX-License-Identifier: Apache-2.0
//! Raw LZ4 block decompression (`ONIX_CODEC_LZ4`, Section 9 of the packed-text page) into an output of exact
//! size, in safe Rust: every read and write is bounds-checked.
//!
//! Block format (LZ4 block format description): a run of sequences. A sequence is a token (high nibble: the
//! literal length; low nibble: the match length minus 4; a nibble of 15 is continued by bytes up to and
//! including the first that is not 255, each added), the literals, then a 2-byte little-endian offset and the
//! match: the `length` bytes that start `offset` bytes back in the output (an overlapping match repeats the
//! bytes it writes).
//!
//! Acceptance rule. `decompress_block_exact(src, out)` accepts `src`, and fills `out`, exactly when:
//! 1. `src` parses as sequences whose literals lie inside `src` and inside `out`;
//! 2. every match has an offset of at least 1 and at most the bytes written so far, and ends inside `out`;
//! 3. the block ends exactly where the literals of a sequence end `src` (that sequence's match nibble is then
//!    ignored), and nothing else ends it: a block that ends after a match, inside a length, an offset or the
//!    literals is refused;
//! 4. the bytes written are exactly `out.len()`;
//! 5. an empty `out` takes only the one-byte block `00` (and an empty `src` is refused).
//!
//! Against `LZ4_decompress_safe` of liblz4 1.10.0 used at exact size (a return of `out.len()`, as the C reader
//! of the format uses it), this rule accepts every block liblz4 accepts, with the same bytes, except:
//! - narrower: a block with a match of offset 0. liblz4 copies output bytes the block never defined; it is
//!   refused here by name;
//! - wider: liblz4's careful path also refuses a match that ends in the last 5 bytes of the output, and a
//!   sequence that is not the last although its literals end within 12 bytes of the output's end or within 8
//!   bytes of the input's end. Its shortcut path (literal and match nibbles below 15, offset 8 or more, enough
//!   room) skips those checks, so liblz4 itself takes some such blocks. This rule never makes them, so it also
//!   takes the ones liblz4's careful path refuses.
//! A wider acceptance cannot give wrong text: the rule fixes every output byte, and the opened page is then
//! checked against its XXH64. Checked on 1,249,239 structured random blocks (outputs of 0 to 16384 bytes)
//! against the system liblz4 1.10.0, a development check outside the package whose records
//! `reference_vectors_of_liblz4` reads: no block liblz4 takes is refused but 890 with offset 0, every block both
//! take gives the same bytes, 161,831 are taken only here. The vectors that tell the cases apart are pinned in
//! `vectors_pinned_against_liblz4`.

const MIN_MATCH: usize = 4;
/// The width of one fixed copy.
const WIDE: usize = 16;

/// Decodes the raw block `src` into all of `out` under the acceptance rule above. `Err` names the first fault.
pub fn decompress_block_exact(src: &[u8], out: &mut [u8]) -> Result<(), &'static str> {
    let (iend, oend) = (src.len(), out.len());
    if iend == 0 {
        return Err("empty LZ4 block");
    }
    if oend == 0 {
        return if src == [0] { Ok(()) } else { Err("LZ4 block of an empty output is not the single byte 00") };
    }
    let (mut ip, mut op) = (0usize, 0usize);
    loop {
        let token = *src.get(ip).ok_or("LZ4 block ends after a match, without its last literals")?;
        ip += 1;
        let mut literals = usize::from(token >> 4);
        if literals == 15 {
            literals = literals.checked_add(extra_length(src, &mut ip)?).ok_or("LZ4 literal length overflows")?;
        }
        let (in_end, out_end) = (ip.checked_add(literals), op.checked_add(literals));
        let (Some(in_end), Some(out_end)) = (in_end, out_end) else { return Err("LZ4 literal length overflows") };
        if in_end > iend {
            return Err("LZ4 literals run past the input");
        }
        if out_end > oend {
            return Err("LZ4 literals run past the output");
        }
        if literals <= WIDE && ip + WIDE <= iend && op + WIDE <= oend {
            // One fixed-width copy; the bytes past `out_end` are written again by the sequences that own them.
            let chunk: [u8; WIDE] = src[ip..ip + WIDE].try_into().expect("16 bytes");
            out[op..op + WIDE].copy_from_slice(&chunk);
        } else {
            out[op..out_end].copy_from_slice(&src[ip..in_end]);
        }
        (ip, op) = (in_end, out_end);
        if ip == iend {
            break;
        }
        if iend - ip < 2 {
            return Err("LZ4 match offset runs past the input");
        }
        let offset = usize::from(u16::from_le_bytes([src[ip], src[ip + 1]]));
        ip += 2;
        if offset == 0 {
            return Err("LZ4 match offset 0");
        }
        if offset > op {
            return Err("LZ4 match starts before the output");
        }
        let mut length = usize::from(token & 15);
        if length == 15 {
            length = length.checked_add(extra_length(src, &mut ip)?).ok_or("LZ4 match length overflows")?;
        }
        let end = op.checked_add(length + MIN_MATCH).ok_or("LZ4 match length overflows")?;
        if end > oend {
            return Err("LZ4 match runs past the output");
        }
        copy_match(out, op, end, offset);
        op = end;
    }
    if op != oend {
        return Err("LZ4 block decodes to fewer bytes than its page");
    }
    Ok(())
}

/// Writes `out[op..end]` as LZ4 defines a match: byte `i` equals byte `i - offset`, which may itself be part
/// of the match (an overlapping match repeats the last `offset` bytes). `offset <= op` and `end <= out.len()`.
#[inline(always)]
fn copy_match(out: &mut [u8], op: usize, end: usize, offset: usize) {
    let source = op - offset;
    if offset >= WIDE && end + WIDE <= out.len() {
        // Fixed-width steps; each reads bytes at least 16 below the ones it writes, so all are written.
        let (mut from, mut to) = (source, op);
        while to < end {
            let chunk: [u8; WIDE] = out[from..from + WIDE].try_into().expect("16 bytes");
            out[to..to + WIDE].copy_from_slice(&chunk);
            (from, to) = (from + WIDE, to + WIDE);
        }
    } else if offset >= end - op {
        out.copy_within(source..source + (end - op), op);
    } else if offset == 1 {
        let byte = out[source];
        out[op..end].fill(byte);
    } else {
        // The period `out[source..op]` doubled at each step: the copied stretch always starts in phase.
        let mut to = op;
        while to < end {
            let n = (to - source).min(end - to);
            out.copy_within(source..source + n, to);
            to += n;
        }
    }
}

/// A length continued in bytes: their sum, up to and including the first byte that is not 255.
#[inline(always)]
fn extra_length(src: &[u8], ip: &mut usize) -> Result<usize, &'static str> {
    let mut total = 0usize;
    loop {
        let byte = *src.get(*ip).ok_or("LZ4 length runs past the input")?;
        *ip += 1;
        total = total.checked_add(usize::from(byte)).ok_or("LZ4 length overflows")?;
        if byte != 255 {
            return Ok(total);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::decompress_block_exact as decode;

    /// A length nibble and its continuation bytes.
    fn length_bytes(n: usize) -> (u8, Vec<u8>) {
        if n < 15 {
            return (n as u8, Vec::new());
        }
        let (mut rest, mut more) = (n - 15, Vec::new());
        while rest >= 255 {
            more.push(255);
            rest -= 255;
        }
        more.push(rest as u8);
        (15, more)
    }

    /// One sequence: literals, then a match of `match_len` bytes at `offset` (`None` for the last sequence).
    fn sequence(block: &mut Vec<u8>, literals: &[u8], matched: Option<(u16, usize)>) {
        let (lit_nibble, lit_more) = length_bytes(literals.len());
        let (match_nibble, match_more) = match matched {
            Some((_, len)) => length_bytes(len - 4),
            None => (0, Vec::new()),
        };
        block.push(lit_nibble << 4 | match_nibble);
        block.extend(lit_more);
        block.extend_from_slice(literals);
        if let Some((offset, _)) = matched {
            block.extend_from_slice(&offset.to_le_bytes());
            block.extend(match_more);
        }
    }

    fn decoded(block: &[u8], len: usize) -> Result<Vec<u8>, &'static str> {
        let mut out = vec![0xAA; len];
        decode(block, &mut out).map(|()| out)
    }

    #[test]
    fn literals_only() {
        let text: Vec<u8> = (0..40u8).collect();
        let mut block = Vec::new();
        sequence(&mut block, &text, None);
        assert_eq!(decoded(&block, 40).unwrap(), text);
    }

    #[test]
    fn long_literal_length_with_runs_of_255() {
        let text: Vec<u8> = (0..15 + 255 + 255 + 10).map(|i| (i * 7 % 256) as u8).collect();
        let mut block = Vec::new();
        sequence(&mut block, &text, None);
        assert_eq!(&block[..4], &[0xF0, 255, 255, 10]);
        assert_eq!(decoded(&block, text.len()).unwrap(), text);
    }

    #[test]
    fn overlapping_and_long_matches() {
        // "ab" + 10 bytes copied at offset 2 (overlapping), then a match of 600 at offset 12, then 5 literals.
        let mut block = Vec::new();
        sequence(&mut block, b"ab", Some((2, 10)));
        sequence(&mut block, b"", Some((12, 600)));
        sequence(&mut block, b"tail!", None);
        let mut expected = b"ab".repeat(6);
        let period = expected.clone();
        while expected.len() < 12 + 600 {
            expected.push(period[expected.len() % 12]);
        }
        expected.extend_from_slice(b"tail!");
        assert_eq!(decoded(&block, expected.len()).unwrap(), expected);
        // Offset 1 repeats one byte (a run).
        let mut run = Vec::new();
        sequence(&mut run, b"x", Some((1, 300)));
        sequence(&mut run, b"12345", None);
        let mut expected = vec![b'x'; 301];
        expected.extend_from_slice(b"12345");
        assert_eq!(decoded(&run, expected.len()).unwrap(), expected);
    }

    #[test]
    fn a_full_page() {
        let mut block = Vec::new();
        sequence(&mut block, b"page text ", Some((10, 16384 - 10 - 20)));
        sequence(&mut block, b"twenty bytes of tail", None);
        let out = decoded(&block, 16384).unwrap();
        let mut expected: Vec<u8> = (0..16364).map(|i| b"page text "[i % 10]).collect();
        expected.extend_from_slice(b"twenty bytes of tail");
        assert_eq!(out, expected);
    }

    /// The decoder against a byte-by-byte copy of the same sequences, for every offset 1..=40 and lengths
    /// around the fixed copy width, at the start, the middle and the end of the output.
    #[test]
    fn matches_of_every_short_offset_equal_a_byte_by_byte_copy() {
        for offset in 1..=40usize {
            for length in [4usize, 5, 15, 16, 17, 31, 32, 33, 100, 1000] {
                for lead in [0usize, 7, 300] {
                    let literals: Vec<u8> = (0..offset + lead).map(|i| (i * 37 % 251) as u8 + 1).collect();
                    let mut block = Vec::new();
                    sequence(&mut block, &literals, Some((offset as u16, length)));
                    // The last literals are at least 12 bytes: a match starts 12 or more bytes before the end.
                    sequence(&mut block, b"the last literals", None);
                    let mut expected = literals.clone();
                    for _ in 0..length {
                        expected.push(expected[expected.len() - offset]);
                    }
                    expected.extend_from_slice(b"the last literals");
                    assert_eq!(decoded(&block, expected.len()).unwrap(), expected, "offset {offset} length {length}");
                }
            }
        }
    }

    #[test]
    fn refusals() {
        let mut ok = Vec::new();
        sequence(&mut ok, b"abcdefgh", Some((8, 16)));
        sequence(&mut ok, b"12345", None);
        assert!(decoded(&ok, 29).is_ok());

        assert_eq!(decoded(&[], 29), Err("empty LZ4 block"));
        let mut zero = Vec::new();
        sequence(&mut zero, b"abcdefgh", Some((0, 16)));
        sequence(&mut zero, b"12345", None);
        assert_eq!(decoded(&zero, 29), Err("LZ4 match offset 0"));
        let mut before = Vec::new();
        sequence(&mut before, b"abcdefgh", Some((9, 16)));
        sequence(&mut before, b"12345", None);
        assert_eq!(decoded(&before, 29), Err("LZ4 match starts before the output"));
        // Output overrun by literals, and by a match.
        assert_eq!(decoded(&ok, 28), Err("LZ4 literals run past the output"));
        assert_eq!(decoded(&ok[..12], 20), Err("LZ4 match runs past the output"));
        let mut literals = Vec::new();
        sequence(&mut literals, &[1; 30], None);
        assert_eq!(decoded(&literals, 29), Err("LZ4 literals run past the output"));
        // Output underrun.
        assert_eq!(decoded(&ok, 30), Err("LZ4 block decodes to fewer bytes than its page"));
        assert_eq!(decoded(&literals, 31), Err("LZ4 block decodes to fewer bytes than its page"));
        // Input overrun: cut literals, a cut length continuation, a cut offset.
        assert_eq!(decoded(&literals[..20], 30), Err("LZ4 literals run past the input"));
        assert_eq!(decoded(&[0xF0, 255], 300), Err("LZ4 length runs past the input"));
        let mut cut = Vec::new();
        sequence(&mut cut, &[3; 20], Some((4, 40)));
        assert_eq!(decoded(&cut[..23], 100), Err("LZ4 match offset runs past the input"));
        assert_eq!(decoded(&cut, 100), Err("LZ4 block ends after a match, without its last literals"));
        let mut ends = Vec::new();
        sequence(&mut ends, &[3; 20], Some((4, 4 + 15 + 255 * 5 + 10)));
        assert_eq!(decoded(&ends, 2000), Err("LZ4 block ends after a match, without its last literals"));
        // A match into the last 5 bytes of the output is taken (rule 3); one byte after the last sequence is not.
        let mut late = Vec::new();
        sequence(&mut late, b"abcdefgh", Some((8, 4 + 15 + 255 + 1)));
        sequence(&mut late, b"123", None);
        let mut expected = b"abcdefgh".repeat(36)[..283].to_vec();
        expected.extend_from_slice(b"123");
        assert_eq!(decoded(&late, 8 + 275 + 3).unwrap(), expected);
        let mut trailing = literals.clone();
        trailing.push(0);
        assert_eq!(decoded(&trailing, 30), Err("LZ4 match offset runs past the input"));
        // An empty output takes only `00`.
        assert_eq!(decoded(&[0], 0), Ok(Vec::new()));
        assert_eq!(decoded(&[5], 0), Err("LZ4 block of an empty output is not the single byte 00"));
        assert_eq!(decoded(&[0, 0], 0), Err("LZ4 block of an empty output is not the single byte 00"));
    }

    fn unhex(h: &str) -> Vec<u8> {
        (0..h.len() / 2).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).expect("hex")).collect()
    }

    /// The acceptance rule pinned by blocks whose verdict was taken from `LZ4_decompress_safe` of liblz4 1.10.0 at
    /// exact size (hex block, output size, the output liblz4 or the rule gives).
    #[test]
    fn vectors_pinned_against_liblz4() {
        // Accepted by both, with liblz4's bytes: a standard block; two blocks of liblz4's shortcut path (a match
        // that ends the output or one byte short of it, then a last sequence of 0 or 1 literals); an empty output.
        for (block, size, bytes) in [
            ("8c61626364656667680800503132333435", 29,
                "6162636465666768616263646566676861626364656667683132333435"),
            ("ee0102030405060708090a0b0c0d0e080000", 32,
                "0102030405060708090a0b0c0d0e0708090a0b0c0d0e0708090a0b0c0d0e0708"),
            ("de0102030405060708090a0b0c0d08001064", 32,
                "0102030405060708090a0b0c0d060708090a0b0c0d060708090a0b0c0d060764"),
            ("00", 0, ""),
        ] {
            assert_eq!(decoded(&unhex(block), size).unwrap(), unhex(bytes), "{block}");
        }
        // liblz4 accepts, refused here by name: a match of offset 0 (liblz4 returns what its output buffer held).
        assert_eq!(decoded(&unhex("8c61626364656667680000503132333435"), 29), Err("LZ4 match offset 0"));
        // Accepted only here (liblz4 returns -2): a match that ends in the last 5 bytes of the output where liblz4's
        // shortcut path does not apply (too little input after the token), then the last literals.
        for (block, size, bytes) in [
            ("8e636661126666626508001175", 27, "636661126666626563666112666662656366611266666265636675"),
            ("ab639bebdb8bb5fc646435080009", 25, "639bebdb8bb5fc646435ebdb8bb5fc646435ebdb8bb5fc6464"),
            ("b666656266666161416621620a001363", 22, "66656266666161416621626562666661614166216263"),
        ] {
            assert_eq!(decoded(&unhex(block), size).unwrap(), unhex(bytes), "{block}");
        }
        // Refused by both: an empty output with any other block.
        assert!(decoded(&unhex("05"), 0).is_err());
    }

    fn fnv(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
    }

    /// Writes blocks of the package's compressor (`lz4_compress`) for the liblz4 development check: records of
    /// u32 output size, u32 block length, the block. Skipped unless `NEON_LZ4_WRITER_BLOCKS_OUT` names the file.
    #[test]
    #[ignore = "needs NEON_LZ4_WRITER_BLOCKS_OUT"]
    fn blocks_of_the_writer_for_the_reference() {
        let Ok(path) = std::env::var("NEON_LZ4_WRITER_BLOCKS_OUT") else { return };
        let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        let mut state = 0x5EED_1234_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let words: [&[u8]; 8] = [b"the ", b"memory ", b"    ", b"\n", b"index", "です。".as_bytes(), b"0", b"ab"];
        let sizes = [1usize, 5, 12, 13, 17, 31, 32, 33, 64, 100, 256, 1000, 4096, 16384];
        for _ in 0..100_000 {
            let mut n = sizes[(next() % sizes.len() as u64) as usize];
            if n == 16384 && next() % 3 != 0 {
                n = 1 + (next() % 64) as usize;
            }
            let mut text = Vec::with_capacity(n);
            let random = next() % 4 == 0;
            while text.len() < n {
                if random {
                    text.push(next() as u8);
                } else {
                    text.extend_from_slice(words[(next() % words.len() as u64) as usize]);
                }
            }
            text.truncate(n);
            let block = crate::index::lz4_compress::compress_block_to_vec(&text);
            assert_eq!(decoded(&block, n).unwrap(), text, "the package's own round trip");
            use std::io::Write;
            file.write_all(&(n as u32).to_le_bytes()).unwrap();
            file.write_all(&(block.len() as u32).to_le_bytes()).unwrap();
            file.write_all(&block).unwrap();
        }
    }

    /// The decoder against liblz4: records written by a harness around the system liblz4's
    /// `LZ4_decompress_safe` (u32 output size, u32 block length, i32 its return, u32 family, u64 FNV-1a 64 of
    /// its output, the block), named by `NEON_LZ4_REFERENCE_RECORDS`. (a) no block liblz4 decodes to exactly the
    /// output size is refused here, but for a match of offset 0; (b) every block both accept gives the same
    /// bytes; (c) the blocks only this decoder accepts are counted and three are shown.
    #[test]
    #[ignore = "needs NEON_LZ4_REFERENCE_RECORDS, a file written by a harness around liblz4"]
    fn reference_vectors_of_liblz4() {
        let Ok(path) = std::env::var("NEON_LZ4_REFERENCE_RECORDS") else { return };
        let bytes = std::fs::read(path).unwrap();
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let (mut at, mut blocks, mut both, mut neither, mut offset_zero) = (0usize, 0u64, 0u64, 0u64, 0u64);
        let (mut only_ours, mut refused, mut differ) = (Vec::new(), Vec::new(), Vec::new());
        let mut per_family = [[0u64; 4]; 5];
        let mut out = Vec::new();
        while at < bytes.len() {
            let (size, len, ret, family) = (word(at) as usize, word(at + 4) as usize, word(at + 8) as i32, word(at + 12));
            let hash = u64::from_le_bytes(bytes[at + 16..at + 24].try_into().unwrap());
            let block = &bytes[at + 24..at + 24 + len];
            at += 24 + len;
            blocks += 1;
            out.clear();
            out.resize(size, 0x5A);
            let ours = decode(block, &mut out);
            let theirs = ret >= 0 && ret as usize == size;
            let f = family as usize;
            match (theirs, ours) {
                (true, Ok(())) => {
                    both += 1;
                    per_family[f][0] += 1;
                    if fnv(&out) != hash {
                        differ.push((size, block.to_vec()));
                    }
                }
                (true, Err("LZ4 match offset 0")) => {
                    offset_zero += 1;
                    per_family[f][1] += 1;
                }
                (true, Err(why)) => refused.push((size, block.to_vec(), why)),
                (false, Ok(())) => {
                    per_family[f][2] += 1;
                    only_ours.push((size, block.to_vec()));
                }
                (false, Err(_)) => {
                    neither += 1;
                    per_family[f][3] += 1;
                }
            }
        }
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        eprintln!("{blocks} blocks: both accept {both}, liblz4 only with offset 0 {offset_zero}, only this decoder {}, \
            neither {neither}; liblz4 only otherwise {}, different bytes {}", only_ours.len(), refused.len(), differ.len());
        for (f, c) in per_family.iter().enumerate().skip(1) {
            eprintln!("family {f}: both {}, offset 0 {}, only ours {}, neither {}", c[0], c[1], c[2], c[3]);
        }
        for (size, block) in only_ours.iter().filter(|(_, b)| b.len() <= 48).take(3) {
            eprintln!("only this decoder: size {size}, block {}", hex(block));
        }
        for (size, block, why) in refused.iter().take(5) {
            eprintln!("REFUSED although liblz4 accepts: size {size}, block {}: {why}", hex(block));
        }
        assert!(blocks >= 1_000_000, "{blocks} blocks");
        assert!(refused.is_empty() && differ.is_empty(), "{} refused, {} with other bytes", refused.len(), differ.len());
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Raw LZ4 sequences checked independently of both ends of the ONIX codec.
use super::xorshift::Rng;
use neon_decode::index::{
    lz4::decompress_block_exact,
    lz4_compress::{compress_block_to_vec, compress_bound},
};

type Run<'a> = (&'a [u8], u16, usize);

fn block(runs: &[Run<'_>], tail: Option<&[u8]>) -> Vec<u8> {
    fn extra(out: &mut Vec<u8>, n: usize) {
        if let Some(rest) = n.checked_sub(15) {
            out.extend(std::iter::repeat_n(255, rest / 255));
            out.push((rest % 255) as u8);
        }
    }
    let mut out = Vec::new();
    for (literals, distance, len) in runs.iter().copied().chain(tail.map(|bytes| (bytes, 0, 0))) {
        let matched = len.saturating_sub(4);
        out.push((literals.len().min(15) << 4 | matched.min(15)) as u8);
        extra(&mut out, literals.len());
        out.extend_from_slice(literals);
        if len != 0 {
            out.extend_from_slice(&distance.to_le_bytes());
            extra(&mut out, matched);
        }
    }
    out
}

fn decoded(input: &[u8], n: usize) -> Result<Vec<u8>, &'static str> {
    let mut out = vec![0xaa; n];
    decompress_block_exact(input, &mut out).map(|()| out)
}

#[test]
fn overlapping_matches_follow_bytewise_copies() {
    let check = |runs: &[Run<'_>], tail: &[u8]| {
        let encoded = block(runs, Some(tail));
        let mut expected = Vec::new();
        for &(literals, offset, len) in runs {
            expected.extend_from_slice(literals);
            for _ in 0..len {
                expected.push(expected[expected.len() - usize::from(offset)]);
            }
        }
        expected.extend_from_slice(tail);
        assert_eq!(decoded(&encoded, expected.len()).unwrap(), expected, "{runs:?}");
    };
    check(&[], &(0..40).collect::<Vec<u8>>());
    let long: Vec<_> = (0..535).map(|i| (i * 7 % 256) as u8).collect();
    assert_eq!(&block(&[], Some(&long))[..4], &[0xf0, 255, 255, 10]);
    check(&[], &long);
    check(&[(b"ab", 2, 10), (b"", 12, 600)], b"tail!");
    check(&[(b"x", 1, 300)], b"12345");
    check(&[(b"page text ", 10, 16384 - 30)], b"twenty bytes of tail");
    check(&[(b"abcdefgh", 8, 275)], b"123");
    for offset in 1..=40 {
        for lead in [0, 7, 300] {
            let literals: Vec<u8> = (0..offset + lead).map(|i| (i * 37 % 251) as u8 + 1).collect();
            for length in [4, 5, 15, 16, 17, 31, 32, 33, 100, 1000] {
                check(&[(&literals, offset as u16, length)], b"the last literals");
            }
        }
    }
}

#[test]
fn truncated_oversized_and_invalid_blocks_are_refused_by_name() {
    let sequence = |offset| block(&[(b"abcdefgh", offset, 16)], Some(b"12345"));
    let ok = sequence(8);
    assert_eq!(decoded(&ok, 29).unwrap(), b"abcdefghabcdefghabcdefgh12345");
    let mut literals = block(&[], Some(&[1; 30]));
    let cut = block(&[(&[3; 20], 4, 40)], None);
    let no_tail = "LZ4 block ends after a match, without its last literals";
    let short = "LZ4 block decodes to fewer bytes than its page";
    let nonzero = "LZ4 block of an empty output is not the single byte 00";
    let cases: &[(&[u8], usize, &str)] = &[
        (&[], 29, "empty LZ4 block"),
        (&sequence(0), 29, "LZ4 match offset 0"),
        (&sequence(9), 29, "LZ4 match starts before the output"),
        (&ok, 28, "LZ4 literals run past the output"),
        (&ok[..12], 20, "LZ4 match runs past the output"),
        (&literals, 29, "LZ4 literals run past the output"),
        (&ok, 30, short),
        (&literals, 31, short),
        (&literals[..20], 30, "LZ4 literals run past the input"),
        (&[0xf0, 255], 300, "LZ4 length runs past the input"),
        (&cut[..23], 100, "LZ4 match offset runs past the input"),
        (&cut, 100, no_tail),
        (&block(&[(&[3; 20], 4, 4 + 15 + 255 * 5 + 10)], None), 2000, no_tail),
        (&[5], 0, nonzero),
        (&[0, 0], 0, nonzero),
    ];
    for &(bytes, len, why) in cases {
        assert_eq!(decoded(bytes, len), Err(why), "{bytes:?}");
    }
    literals.push(0);
    assert_eq!(decoded(&literals, 30), Err("LZ4 match offset runs past the input"));
    assert_eq!(decoded(&[0], 0), Ok(Vec::new()));
}

/// LZ4_decompress_safe relies on the last 5 bytes being literals and the last match starting
/// at least 12 bytes before the end. Check both independently of the more permissive reader.
fn round_trip(input: &[u8]) -> Vec<u8> {
    fn length(nibble: u8, bytes: &mut std::slice::Iter<'_, u8>) -> usize {
        let mut len = usize::from(nibble);
        if len == 15 {
            loop {
                let extra = *bytes.next().unwrap();
                len += usize::from(extra);
                if extra < 255 {
                    break;
                }
            }
        }
        len
    }
    let n = input.len();
    let compressed = compress_block_to_vec(input);
    assert!(compressed.len() <= compress_bound(n));
    assert_eq!(decoded(&compressed, n).unwrap(), input);
    let mut bytes = compressed.iter();
    let mut written = 0;
    loop {
        let token = *bytes.next().unwrap();
        let literals = length(token >> 4, &mut bytes);
        assert_eq!(bytes.by_ref().take(literals).count(), literals);
        written += literals;
        if bytes.as_slice().is_empty() {
            assert_eq!(token & 15, 0);
            assert_eq!(written, n);
            break;
        }
        let offset = u16::from_le_bytes([*bytes.next().unwrap(), *bytes.next().unwrap()]);
        assert!((1..=written).contains(&usize::from(offset)));
        assert!(written + 12 <= n);
        written += 4 + length(token & 15, &mut bytes);
        assert!(written + 5 <= n);
    }
    if n <= 12 {
        assert_eq!(compressed, block(&[], Some(input)));
    }
    if n <= 256 {
        for cut in 0..compressed.len() {
            assert!(decoded(&compressed[..cut], n).is_err(), "prefix {cut} of {n}");
        }
    }
    compressed
}

#[test]
fn writer_transitions_and_end_of_block_rules() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let random: Vec<_> = (0..16384).map(|_| (rng.next() >> 56) as u8).collect();
    let repeated: Vec<_> = b"abcdefgh-0123".iter().copied().cycle().take(16384).collect();
    let text = "The index holds pointers only; 日本語のテキスト。\n    fn main() {}\n".repeat(300);
    let text = &text.as_bytes()[..16384];
    let mut mixed = text.to_vec();
    for x in mixed.iter_mut().step_by(97) {
        *x = (rng.next() >> 56) as u8;
    }
    assert!(round_trip(&random).len() > 16384);
    assert!(round_trip(&repeated).len() < 200);
    assert!(round_trip(text).len() < 2000);
    round_trip(&mixed);
    let single = round_trip(&[b'a'; 16384]);
    assert!(single.len() < 100);
    assert_eq!(&single[..4], &[0x1f, b'a', 1, 0]);
    for len in 0..13 {
        round_trip(&(0..len).collect::<Vec<u8>>());
    }
    for len in [0, 1, 4, 5, 12, 13, 14, 15, 16, 19, 20, 31, 64, 100, 4096, 65_535, 65_546, 65_547, 70_000] {
        for bytes in [&random, &repeated] {
            round_trip(&bytes.iter().copied().cycle().take(len).collect::<Vec<_>>());
        }
        round_trip(&vec![0; len]);
    }
    let long: Vec<_> =
        (0..300_000).map(|i| if i % 70_001 < 40 { (i % 251) as u8 } else { text[i % 16384] }).collect();
    round_trip(&long);
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for len in [13, 14, 17, 20, 64, 255, 1000, 16384, 70_000, 200_000] {
        for kind in 0..3 {
            let input: Vec<_> = (0..len)
                .map(|i| match kind {
                    0 => (rng.next() >> 56) as u8,
                    1 => b"abcabdabeabf"[i % 12],
                    _ if rng.below(4) == 0 => (rng.next() >> 56) as u8,
                    _ => b'x',
                })
                .collect();
            round_trip(&input);
        }
    }
}

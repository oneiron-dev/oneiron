// SPDX-License-Identifier: Apache-2.0
//! The shared base of the index (`format`, `xxh64`, `anchor`) against the Wonder company's layout vectors.
use super::xorshift::Rng;
use neon_decode::index::format::{RULE_HYBRID, RULE_STRIDE_K, RULE_WORD_CJK};
use neon_decode::index::{anchor, format, xxh64::xxh64};
use super::{dense_turns, vector, Laid, TAIL, VECTORS};

/// The dense pair of a vector: header, section offsets, page hashes, and anchors == the anchor rule over the text.
fn check_dense_pair(segment_name: &str, text_name: &str) {
    let (segment, text) = (vector(segment_name), vector(text_name));
    let header = format::SegmentHeader::parse(&segment).unwrap();
    assert!(!header.is_packed());
    assert_eq!(header.encode()[..], segment[..format::SEGMENT_HEADER_BYTES]);
    let layout = header.layout();
    assert_eq!(layout.v21_file_bytes, segment.len() as u64);
    assert_eq!(text.len(), header.n_pages as usize * format::PAGE_SIZE);

    for k in 0..header.n_pages as usize {
        let entry = layout.page_tab as usize + 16 * k;
        let page = &text[k * format::PAGE_SIZE..(k + 1) * format::PAGE_SIZE];
        let (page_id, hash) = (format::u64_at(&segment, entry), format::u64_at(&segment, entry + 8));
        if page.iter().all(|&b| b == format::SENTINEL) {
            assert_eq!((page_id, hash), (format::PAGE_HOLE, 0), "hole page {k}");
        } else {
            assert_eq!((page_id, hash), (k as u64, xxh64(page)), "live page {k}");
        }
    }

    let mut expected = Vec::new();
    let mut of_turn = Vec::new();
    for Laid { global, bytes: turn, .. } in dense_turns(&header, &segment, &text) {
        let start = (global - header.base) as usize;
        let len = turn.len();
        assert!(!turn.contains(&format::SENTINEL));
        assert_eq!(text.get(start + len).copied().unwrap_or(format::SENTINEL), format::SENTINEL);
        anchor::scan_anchors(header.anchor_rule, header.stride, &turn, &mut of_turn);
        expected.extend(of_turn.iter().map(|&p| start as u32 + p));
    }
    let stored: Vec<u32> = (0..header.n_anchors as usize)
        .map(|i| format::u32_at(&segment, layout.anchors as usize + 4 * i)).collect();
    let mut sorted = stored.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, expected, "anchors[] is the anchor rule over the text");

    if let Some(tags) = layout.tag8 {
        for (i, &a) in stored.iter().enumerate() {
            let rest = &text[a as usize..];
            let key_len = rest.iter().position(|&b| b == format::SENTINEL).unwrap_or(rest.len());
            assert_eq!(segment[tags as usize + i], format::tag8(&rest[..key_len]), "tag8 of anchor {i}");
        }
    }
}

pub(super) fn dense_vectors_agree_with_the_shared_base() {
    for v in VECTORS {
        check_dense_pair(v.segment, v.text);
    }
}

pub(super) fn packed_vectors_have_the_file_length_of_section_9() {
    for name in VECTORS.iter().flat_map(|v| [v.packed("lz4"), v.packed("zstd1")]) {
        let file = vector(&name);
        let header = format::SegmentHeader::parse(&file).unwrap();
        assert!(header.is_packed(), "{name}");
        let layout = header.layout();
        let at = layout.v21_file_bytes as usize;
        assert_eq!(format::u32_at(&file, at), header.text_codec, "{name}: codec_id");
        assert_eq!(format::u32_at(&file, at + 4) as usize, format::PAGE_SIZE, "{name}: page_size");
        let payload_bytes = format::u64_at(&file, at + 8);
        assert_eq!(layout.packed_file_bytes(header.n_pages, payload_bytes), Some(file.len() as u64), "{name}");
    }
}

pub(super) fn tail_vector_has_the_header_of_section_4() {
    let file = vector(TAIL);
    let header = format::TailHeader::parse(&file).unwrap();
    assert_eq!(header.encode()[..], file[..format::TAIL_HEADER_BYTES]);
    assert_eq!((header.scope, header.n_turns, header.stream_bytes), (7, 4, 32703));
    assert_eq!(header.file_bytes(), file.len() as u64);
}

fn anchors(rule: u32, stride: u32, turn: &[u8]) -> Vec<u32> {
    let mut out = Vec::new();
    anchor::scan_anchors(rule, stride, turn, &mut out);
    out
}

#[test]
fn words_and_cjk_boundaries_survive_thinning() {
    let turn = "The quick brown fox, 日本語のテキスト and aaaaaaaaaaaaaaaaaaaaaaaa 🙂 end".as_bytes();
    for stride in 1..=16 {
        let mut found = anchors(RULE_HYBRID, stride, turn);
        assert_eq!(found[0], 0);
        found.push(turn.len() as u32);
        for pair in found.windows(2) {
            assert!(pair[1] > pair[0] && pair[1] - pair[0] <= stride, "stride {stride}: {pair:?}");
        }
    }
    let cjk = "日本語アンカー検証".as_bytes();
    for rule in [RULE_HYBRID, RULE_WORD_CJK] {
        assert_eq!(anchors(rule, 3, cjk), (0..cjk.len() as u32).step_by(3).collect::<Vec<_>>());
    }
    assert_eq!(anchors(RULE_WORD_CJK, 3, b"ab cd  e"), [0, 3, 7]);
    assert_eq!(anchors(RULE_HYBRID, 3, b"abcdefgh ij"), [0, 3, 6, 9]);
    assert_eq!(anchors(RULE_STRIDE_K, 4, b"abcdefghi"), [0, 4, 8]);
    assert!(anchors(RULE_HYBRID, 3, b"").is_empty());
    for (bytes, at) in [
        (b"abc def".as_slice(), Some(4)), (b"abcdef", None), (b" x", Some(1)),
        ("検証".as_bytes(), Some(0)), (&"検証".as_bytes()[1..], Some(2)),
        ("語x".as_bytes(), Some(0)), (&"語x".as_bytes()[1..], None),
    ] {
        assert_eq!(anchor::guaranteed_anchor(bytes), at, "{bytes:?}");
    }
}

/// The guaranteed anchor of a pattern is an anchor in every text that holds it.
#[test]
fn guaranteed_anchor_is_sound_on_random_contexts() {
    let alphabet: [&[u8]; 12] = [b"a", b"Z", b"7", b" ", b"_", b"-", "日".as_bytes(), "ア".as_bytes(),
        "é".as_bytes(), "\u{3000}".as_bytes(), "\u{1F642}".as_bytes(), b"\x80"];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..4000 {
        let mut text = Vec::new();
        for _ in 0..1 + rng.below(12) {
            text.extend_from_slice(alphabet[rng.below(alphabet.len())]);
        }
        let start = rng.below(text.len());
        let end = start + 1 + rng.below(text.len() - start);
        let pattern = &text[start..end];
        let Some(b) = anchor::guaranteed_anchor(pattern) else { continue };
        for stride in 1..=16 {
            for rule in [RULE_HYBRID, RULE_WORD_CJK] {
                let found = anchors(rule, stride, &text);
                assert!(found.contains(&((start + b) as u32)),
                    "rule {rule} stride {stride} text {text:?} pattern {pattern:?} b {b}");
            }
        }
    }
}

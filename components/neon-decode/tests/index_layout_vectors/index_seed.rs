// SPDX-License-Identifier: Apache-2.0
//! The shared base of the index (`format`, `xxh64`, `anchor`) against the Wonder company's layout vectors.
use neon_decode::index::{anchor, format, xxh64::xxh64};
use std::path::PathBuf;

fn vector(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/onix/layout_20261224").join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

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
    for j in 0..header.n_turns as usize {
        let entry = layout.turn_tab as usize + 16 * j;
        let (start, len) = (format::u32_at(&segment, entry) as usize, format::u32_at(&segment, entry + 4) as usize);
        let turn = &text[start..start + len];
        assert!(!turn.contains(&format::SENTINEL));
        assert_eq!(text.get(start + len).copied().unwrap_or(format::SENTINEL), format::SENTINEL);
        anchor::scan_anchors(header.anchor_rule, header.stride, turn, &mut of_turn);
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
    check_dense_pair("vec_a_clean.derived.onx", "vec_a_clean.derived.text");
    check_dense_pair("vec_b_hole_canonical.derived.onx", "vec_b_hole_canonical.derived.text");
}

pub(super) fn packed_vectors_have_the_file_length_of_section_9() {
    for name in ["vec_a_clean_lz4.packed.onx", "vec_a_clean_zstd1.packed.onx",
                 "vec_b_hole_canonical_lz4.packed.onx", "vec_b_hole_canonical_zstd1.packed.onx"] {
        let file = vector(name);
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
    let file = vector("vec_c_tail.onixtail");
    let header = format::TailHeader::parse(&file).unwrap();
    assert_eq!(header.encode()[..], file[..format::TAIL_HEADER_BYTES]);
    assert_eq!((header.scope, header.n_turns, header.stream_bytes), (7, 4, 32703));
    assert_eq!(header.file_bytes(), file.len() as u64);
}

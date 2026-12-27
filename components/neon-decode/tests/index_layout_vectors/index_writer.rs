// SPDX-License-Identifier: Apache-2.0
//! The writer of the exact index against the Wonder company's layout vectors (answer 27): the dense pairs and
//! the tail are written again byte for byte from the turns they hold; the packed vectors derive to the dense
//! pairs; the parts this writer packs pass every check of Section 9 and derive back to what it wrote dense.
use neon_decode::index::format::{
    self, SegmentHeader, CODEC_LZ4, CODEC_PLAIN, CODEC_ZSTD, PAGE_SIZE, SEG_BLKMAX, SEG_FENCE, SEG_HEAD4,
    SEG_HEAD8, SEG_PACKED_TEXT, SEG_TAG8,
};
use neon_decode::index::writer::{
    check_packed_part, derive_dense_pair, verify_dense_pair, write_tail, SegmentFiles, SegmentIndex,
    SegmentOptions, SegmentWriter,
};
use neon_decode::index::IndexError;
use std::path::PathBuf;

fn vector(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/onix/layout_20261224").join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The SHA-256 the vectors' manifest gives for `file`.
fn manifest_sha256(file: &str) -> String {
    let manifest: serde_json::Value = serde_json::from_slice(&vector("manifest.json")).unwrap();
    let mut found = None;
    fn walk(value: &serde_json::Value, file: &str, found: &mut Option<String>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, child) in map {
                    if let (Some(name), Some(sha)) = (child.as_str(), key.strip_suffix("_file")) {
                        if name == file {
                            let sha_key = format!("{sha}_sha256");
                            if let Some(s) = map.get(&sha_key).and_then(|v| v.as_str()) {
                                *found = Some(s.to_string());
                            }
                        }
                    }
                    walk(child, file, found);
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|v| walk(v, file, found)),
            _ => {}
        }
    }
    walk(&manifest, file, &mut found);
    found.unwrap_or_else(|| panic!("manifest names no SHA-256 for {file}"))
}

/// The SHA-256 values answer 27 gives for the nine files (the manifest repeats the packed ones).
fn letter_sha256(file: &str) -> &'static str {
    match file {
        "vec_a_clean_lz4.packed.onx" => "fa302fc4a1e35aa0c1ae326df4266e003502414f28121f5b07f61bc0aa501825",
        "vec_a_clean_zstd1.packed.onx" => "240e2c84774cbaeb8610db07a88435cf8f5213582600fb85782e11020d32da37",
        "vec_a_clean.derived.onx" => "9a837afaad07f9a15640f7541696eda6425b38eec1faa7ea333f2f821ab8b09a",
        "vec_a_clean.derived.text" => "e028bc32c7fb0cbeadecd1f1edf91160e59abad21c0e4f9846f56274bc28ad1a",
        "vec_b_hole_canonical_lz4.packed.onx" => "899c0a5ad8e1e458e54bd592b6ff789843fd862c9f5af13b6962c4598bc3ba32",
        "vec_b_hole_canonical_zstd1.packed.onx" => "dfc04a89ba0cac84e110bed63540e2d26546e76fc75e7748b82b14ba2577dde1",
        "vec_b_hole_canonical.derived.onx" => "9160700892228f9b0713ab4f871f924338a01ecb03201740af9d01b2a64d0206",
        "vec_b_hole_canonical.derived.text" => "7785cdf1e7a9563a35439a8e12bb155cc18b49ed8bf82186965fe1ecd767eb1e",
        "vec_c_tail.onixtail" => "468ff36ae4229bdcbeac36d2c688038e09cf05c0236b82858d45c4242aa4a622",
        other => panic!("no vector {other}"),
    }
}

/// The scope, base, span, options and turns `(rel_start, turn_id, bytes)` of a dense vector.
struct DenseVector {
    header: SegmentHeader,
    options: SegmentOptions,
    turns: Vec<(u32, u64, Vec<u8>)>,
}

fn read_dense_vector(segment: &[u8], text: &[u8]) -> DenseVector {
    let header = SegmentHeader::parse(segment).unwrap();
    let layout = header.layout();
    let turns = (0..header.n_turns as usize)
        .map(|j| {
            let at = layout.turn_tab as usize + 16 * j;
            let (rel, len) = (format::u32_at(segment, at), format::u32_at(segment, at + 4));
            (rel, format::u64_at(segment, at + 8), text[rel as usize..(rel + len) as usize].to_vec())
        })
        .collect();
    let options = SegmentOptions {
        anchor_rule: header.anchor_rule,
        stride: header.stride,
        key_depth: header.key_depth,
        block: header.block,
        flags: header.flags,
        text_codec: header.text_codec,
        generation: header.generation,
        file_id: header.file_id,
    };
    DenseVector { header, options, turns }
}

/// Writes the vector's turns again: at their explicit offsets, or as records in sequence with gap pages.
fn rewrite(vector: &DenseVector, options: &SegmentOptions, sequential: bool) -> SegmentIndex {
    let h = &vector.header;
    let mut writer = SegmentWriter::new(h.scope, h.base, h.span, options.clone()).unwrap();
    for (rel, turn_id, bytes) in &vector.turns {
        if !sequential {
            writer.push_turn_at(*rel, *turn_id, bytes).unwrap();
            continue;
        }
        if *rel != writer.used() {
            let page_end = writer.used().div_ceil(PAGE_SIZE as u32) * PAGE_SIZE as u32;
            assert_eq!((rel - page_end) % PAGE_SIZE as u32, 0, "a gap of whole pages");
            writer.skip_pages((rel - page_end) / PAGE_SIZE as u32).unwrap();
        }
        assert_eq!(writer.push_turn(*turn_id, bytes).unwrap(), *rel);
    }
    writer.build().unwrap()
}

const DENSE_VECTORS: [(&str, &str); 2] = [
    ("vec_a_clean.derived.onx", "vec_a_clean.derived.text"),
    ("vec_b_hole_canonical.derived.onx", "vec_b_hole_canonical.derived.text"),
];

pub(super) fn the_dense_vectors_are_written_again_byte_for_byte() {
    for (segment_name, text_name) in DENSE_VECTORS {
        let (segment, text) = (vector(segment_name), vector(text_name));
        assert_eq!(neon_decode::sha256(&segment), letter_sha256(segment_name));
        assert_eq!(neon_decode::sha256(&text), letter_sha256(text_name));
        let dense = read_dense_vector(&segment, &text);
        for sequential in [false, true] {
            let built = rewrite(&dense, &dense.options, sequential);
            assert_eq!(neon_decode::sha256(built.dense_segment()), letter_sha256(segment_name), "{segment_name}");
            assert_eq!(neon_decode::sha256(built.dense_text()), letter_sha256(text_name), "{text_name}");
            assert!(built.dense_segment() == segment.as_slice() && built.dense_text() == text.as_slice());
            match built.write().unwrap() {
                SegmentFiles::Dense { segment: s, text: t } => assert!(s == segment && t == text),
                SegmentFiles::Packed(_) => panic!("options without SEG_PACKED_TEXT give form B"),
            }
        }
        let summary = verify_dense_pair(&segment, &text).unwrap();
        assert_eq!(summary.n_turns, 4);
    }
}

pub(super) fn the_tail_vector_is_written_again_byte_for_byte() {
    let (segment, text) = (vector(DENSE_VECTORS[0].0), vector(DENSE_VECTORS[0].1));
    let dense = read_dense_vector(&segment, &text);
    let turns: Vec<(u64, &[u8])> = dense.turns.iter().map(|(_, id, bytes)| (*id, bytes.as_slice())).collect();
    let tail = write_tail(7, 0, &turns).unwrap();
    assert_eq!(neon_decode::sha256(&tail), letter_sha256("vec_c_tail.onixtail"));
    assert_eq!(tail, vector("vec_c_tail.onixtail"));
    assert_eq!(neon_decode::sha256(&tail), manifest_sha256("vec_c_tail.onixtail"));
}

pub(super) fn the_tail_writer_refuses_what_section_4_forbids() {
    assert!(matches!(write_tail(1, 0, &[]), Err(IndexError::Invalid(_))));
    assert!(matches!(write_tail(1, 100, &[(1, b"a".as_slice())]), Err(IndexError::Invalid(_))));
    assert!(matches!(write_tail(1, 0, &[(2, b"a".as_slice()), (2, b"b")]), Err(IndexError::Invalid(_))));
    assert!(matches!(write_tail(1, 0, &[(1, b"a\xFFb".as_slice())]), Err(IndexError::Invalid(_))));
    let one = write_tail(9, 16384, &[(5, b"".as_slice())]).unwrap();
    let header = format::TailHeader::parse(&one).unwrap();
    assert_eq!((header.n_turns, header.stream_bytes, header.base), (1, 1, 16384));
    assert_eq!(one.len() as u64, header.file_bytes());
    assert_eq!(one[one.len() - 1], 0xFF);
}

/// The packed vectors of one dense vector: their file names and codec.
fn packed_vectors(segment_name: &str) -> [(String, u32); 2] {
    let stem = segment_name.trim_end_matches(".derived.onx");
    [(format!("{stem}_lz4.packed.onx"), CODEC_LZ4), (format!("{stem}_zstd1.packed.onx"), CODEC_ZSTD)]
}

pub(super) fn the_lz4_vectors_are_packed_again_byte_for_byte() {
    for (segment_name, text_name) in DENSE_VECTORS {
        let dense = read_dense_vector(&vector(segment_name), &vector(text_name));
        let built = rewrite(&dense, &dense.options, false);
        let (name, codec) = &packed_vectors(segment_name)[0];
        let expected = vector(name);
        assert_eq!(neon_decode::sha256(&expected), letter_sha256(name));
        assert_eq!(neon_decode::sha256(&expected), manifest_sha256(name));
        let part = built.packed_part(*codec).unwrap();
        assert_eq!(part.file.len(), expected.len(), "{name}");
        assert_eq!(neon_decode::sha256(&part.file), letter_sha256(name), "{name}: this writer's LZ4 differs");
        assert_eq!(part.summary.raw_pages, 1, "{name}");
    }
}

pub(super) fn the_packed_vectors_derive_to_the_dense_pairs() {
    for (segment_name, text_name) in DENSE_VECTORS {
        for (name, codec) in packed_vectors(segment_name) {
            if codec == CODEC_ZSTD && !cfg!(all(feature = "index-zstd", target_os = "linux")) {
                assert!(matches!(derive_dense_pair(&vector(&name)), Err(IndexError::UnsupportedCodec(2))));
                continue;
            }
            let (segment, text) = derive_dense_pair(&vector(&name)).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(neon_decode::sha256(&segment), letter_sha256(segment_name), "{name}");
            assert_eq!(neon_decode::sha256(&text), letter_sha256(text_name), "{name}");
            let (summary, dense) = check_packed_part(&vector(&name)).unwrap();
            assert_eq!((summary.text_codec, summary.raw_pages), (codec, 1), "{name}");
            assert_eq!(dense.n_turns, 4);
        }
    }
}

#[cfg(all(feature = "index-zstd", target_os = "linux"))]
pub(super) fn the_zstd_vectors_against_the_system_libzstd_at_level_1() {
    // Reported, not required: the system libzstd may be another version than the one that wrote the vectors.
    for (segment_name, text_name) in DENSE_VECTORS {
        let dense = read_dense_vector(&vector(segment_name), &vector(text_name));
        let built = rewrite(&dense, &dense.options, false);
        let (name, codec) = &packed_vectors(segment_name)[1];
        let part = built.packed_part(*codec).unwrap();
        let expected = vector(name);
        let same = part.file == expected;
        eprintln!("{name}: system libzstd level 1 gives {} bytes, the vector {} bytes, identical: {same}",
                  part.file.len(), expected.len());
        let (segment, text) = derive_dense_pair(&part.file).unwrap();
        assert!(segment == built.dense_segment() && text == built.dense_text());
    }
}

/// A part of every codec this build writes passes Section 9's checks and derives to the dense pair.
fn check_every_codec(built: &SegmentIndex, what: &str) {
    let mut codecs = vec![CODEC_PLAIN, CODEC_LZ4];
    if cfg!(all(feature = "index-zstd", target_os = "linux")) {
        codecs.push(CODEC_ZSTD);
    } else {
        assert!(matches!(built.packed_part(CODEC_ZSTD), Err(IndexError::UnsupportedCodec(2))));
    }
    let dense = verify_dense_pair(built.dense_segment(), built.dense_text()).unwrap_or_else(|e| panic!("{what}: {e}"));
    for codec in codecs {
        let part = built.packed_part(codec).unwrap();
        let header = SegmentHeader::parse(&part.file).unwrap();
        assert!(header.is_packed() && header.text_codec == codec, "{what}");
        assert_eq!(header.layout().packed_file_bytes(header.n_pages, part.summary.payload_bytes),
                   Some(part.file.len() as u64), "{what}");
        let (summary, derived) = check_packed_part(&part.file).unwrap_or_else(|e| panic!("{what} codec {codec}: {e}"));
        assert_eq!(summary, part.summary, "{what} codec {codec}");
        assert_eq!(derived, dense, "{what} codec {codec}");
        let (segment, text) = derive_dense_pair(&part.file).unwrap();
        assert!(segment == built.dense_segment(), "{what} codec {codec}: derived segment");
        assert!(text == built.dense_text(), "{what} codec {codec}: derived text");
    }
}

/// A deterministic mix of English, Japanese, code and incompressible bytes, with no 0xFF.
fn sample_turns(seed: u64, count: usize) -> Vec<Vec<u8>> {
    let mut state = seed | 1;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let pieces: [&[u8]; 6] = [b"the quick brown fox ", "\u{65e5}\u{672c}\u{8a9e}\u{306e}\u{6587}".as_bytes(),
                              b"                if x == 1:\n", b"----------------\n", b"<tool_call>{}", b"\x00ab"];
    (0..count)
        .map(|i| {
            let len = match i % 5 { 0 => 0, 1 => 7, 2 => 300, 3 => 2500, _ => 9000 };
            let mut turn = Vec::with_capacity(len + 32);
            while turn.len() < len {
                if next() % 7 == 0 {
                    turn.extend((0..40).map(|_| (next() % 255) as u8));
                } else {
                    turn.extend_from_slice(pieces[(next() % pieces.len() as u64) as usize]);
                }
            }
            turn
        })
        .collect()
}

pub(super) fn written_parts_pass_section_9_and_derive_back() {
    let flag_sets = [SEG_FENCE | SEG_BLKMAX | SEG_TAG8, SEG_FENCE | SEG_BLKMAX | SEG_HEAD4 | SEG_HEAD8 | SEG_TAG8, 0];
    for (case, (stride, flags)) in [(3u32, flag_sets[0]), (12, flag_sets[0]), (1, flag_sets[1]), (16, flag_sets[2])]
        .into_iter().enumerate() {
        let options = SegmentOptions { stride, flags, generation: 9, file_id: 40 + case as u64,
                                       ..SegmentOptions::default() };
        let mut writer = SegmentWriter::new(3, 5 * 16384, 8 * 16384, options).unwrap();
        for (j, turn) in sample_turns(case as u64 + 1, 30).iter().enumerate() {
            if j == 12 {
                writer.skip_pages(1).unwrap();
            }
            if !writer.fits(turn.len()) {
                break;
            }
            writer.push_turn(100 + j as u64, turn).unwrap();
        }
        let built = writer.build().unwrap();
        assert_eq!(built.header().stride, stride);
        check_every_codec(&built, &format!("case {case}"));
    }
}

pub(super) fn a_part_closed_at_its_used_bytes_and_one_with_no_turn() {
    let mut writer = SegmentWriter::new(1, 0, format::MAX_SPAN, SegmentOptions::default()).unwrap();
    for (j, turn) in sample_turns(77, 9).iter().enumerate() {
        writer.push_turn(j as u64 + 1, turn).unwrap();
    }
    let used = writer.used();
    writer.close_span_at_used();
    assert_eq!(writer.span(), used.div_ceil(16384) * 16384);
    let built = writer.build().unwrap();
    check_every_codec(&built, "closed at used");

    let empty = SegmentWriter::new(1, 0, 16384, SegmentOptions::default()).unwrap().build().unwrap();
    assert_eq!((empty.header().n_pages, empty.header().n_turns, empty.header().n_anchors), (0, 0, 0));
    assert!(empty.dense_text().is_empty());
    check_every_codec(&empty, "no turn");
}

pub(super) fn the_options_choose_the_form() {
    let options = SegmentOptions { flags: SEG_FENCE | SEG_BLKMAX | SEG_TAG8 | SEG_PACKED_TEXT, text_codec: CODEC_LZ4,
                                   ..SegmentOptions::default() };
    let mut writer = SegmentWriter::new(2, 0, 32768, options).unwrap();
    writer.push_turn(1, b"packed by the options").unwrap();
    match writer.build().unwrap().write().unwrap() {
        SegmentFiles::Packed(part) => {
            assert_eq!(SegmentHeader::parse(&part.file).unwrap().flags & SEG_PACKED_TEXT, SEG_PACKED_TEXT);
            check_packed_part(&part.file).unwrap();
        }
        SegmentFiles::Dense { .. } => panic!("SEG_PACKED_TEXT gives form A"),
    }
}

pub(super) fn the_writer_refuses_what_the_layout_page_forbids() {
    let bad = |options: SegmentOptions| SegmentWriter::new(1, 0, 16384, options).is_err();
    assert!(bad(SegmentOptions { stride: 0, ..SegmentOptions::default() }));
    assert!(bad(SegmentOptions { stride: 17, ..SegmentOptions::default() }));
    assert!(bad(SegmentOptions { key_depth: 11, ..SegmentOptions::default() }));
    assert!(bad(SegmentOptions { block: 48, ..SegmentOptions::default() }));
    assert!(bad(SegmentOptions { text_codec: CODEC_LZ4, ..SegmentOptions::default() }));
    assert!(bad(SegmentOptions { flags: 0x40, ..SegmentOptions::default() }));
    assert!(SegmentWriter::new(1, 100, 16384, SegmentOptions::default()).is_err());
    assert!(SegmentWriter::new(1, 0, 16385, SegmentOptions::default()).is_err());
    assert!(SegmentWriter::new(1, 0, format::MAX_SPAN + 16384, SegmentOptions::default()).is_err());

    let mut writer = SegmentWriter::new(1, 0, 16384, SegmentOptions::default()).unwrap();
    assert!(writer.push_turn(5, b"a\xFFb").is_err());
    writer.push_turn(5, b"first").unwrap();
    assert!(writer.push_turn(5, b"same id").is_err());
    assert!(writer.push_turn_at(3, 6, b"overlaps").is_err());
    assert!(writer.push_turn(6, &vec![b'x'; 16384 - 6]).is_err(), "the sentinel must lie inside the span");
    writer.push_turn(6, &vec![b'x'; 16384 - 7]).unwrap();
    assert!(!writer.fits(0));
    assert!(writer.skip_pages(1).is_err());
}

pub(super) fn a_corrupted_part_is_refused() {
    let mut writer = SegmentWriter::new(4, 0, 4 * 16384, SegmentOptions::default()).unwrap();
    for (j, turn) in sample_turns(5, 12).iter().enumerate() {
        writer.push_turn(j as u64 + 1, turn).unwrap();
    }
    let part = writer.build().unwrap().packed_part(CODEC_PLAIN).unwrap();
    let layout = SegmentHeader::parse(&part.file).unwrap().layout();
    let payload_at = layout.packed_payload(part.summary.n_pages) as usize;
    for at in [12usize, 76, 130, layout.v21_file_bytes as usize, payload_at + 100, part.file.len() - 1] {
        let mut broken = part.file.clone();
        broken[at] ^= 0x01;
        assert!(derive_dense_pair(&broken).is_err(), "a flipped bit at {at} passes");
    }
    let mut short = part.file.clone();
    short.truncate(short.len() - 64);
    assert!(derive_dense_pair(&short).is_err());
}

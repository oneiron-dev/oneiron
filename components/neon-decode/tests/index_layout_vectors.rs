// SPDX-License-Identifier: Apache-2.0
//! The index reader against the Wonder company's layout vectors (`tests/fixtures/onix/layout_20261224`): their
//! SHA-256, attach-time validation and the deep check of every file, the manifest's hits in every form, and,
//! for each validation rule, one mutated copy that is refused for that rule.
use neon_decode::index::{
    format::{self, SegmentHeader},
    xxh64::Xxh64,
    AnchorHit, DenseText, ExactText, FileKind, Generation, GenerationEntry, IndexError, Mapping, OpenedFile,
    PageCache, Reader, ReaderTuning, Segment, Tail, TailIndexMode,
};
use sha2::{Digest, Sha256};
use std::{path::PathBuf, sync::Arc};

const DIR: &str = "tests/fixtures/onix/layout_20261224";

fn vector(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(DIR).join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn manifest() -> serde_json::Value {
    serde_json::from_slice(&vector("manifest.json")).unwrap()
}

fn map(bytes: Vec<u8>) -> Arc<Mapping> {
    Arc::new(Mapping::from_vec(bytes))
}

fn segment(bytes: Vec<u8>) -> Result<Segment, IndexError> {
    Segment::open(map(bytes))
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn le64(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn put64(b: &mut [u8], at: usize, v: u64) {
    b[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

fn a64(x: usize) -> usize {
    (x + 63) & !63
}

/// The hashed byte ranges of a segment, computed here from the layout page's section 4 and the packed-text
/// page's section 2 (independently of the reader).
fn hashed_ranges(b: &[u8]) -> Vec<(usize, usize)> {
    let flags = le32(b, 12);
    let (pages, turns, anchors, blocks) =
        (le32(b, 44) as usize, le32(b, 48) as usize, le32(b, 52) as usize, le32(b, 72) as usize);
    let mut at = 128;
    let mut out = Vec::new();
    let mut section = |present: bool, len: usize, out: &mut Vec<(usize, usize)>| {
        if present {
            out.push((at, len));
            at = a64(at + len);
        }
    };
    section(true, 16 * pages, &mut out);
    section(true, 16 * turns, &mut out);
    section(true, 4 * anchors, &mut out);
    section(flags & 0x02 != 0, 4 * blocks, &mut out);
    section(flags & 0x01 != 0, 12 * blocks, &mut out);
    section(flags & 0x04 != 0, 4 * anchors, &mut out);
    section(flags & 0x08 != 0, 8 * anchors, &mut out);
    section(flags & 0x10 != 0, anchors, &mut out);
    if flags & 0x20 != 0 {
        let payload_bytes = le64(b, at + 8) as usize;
        out.push((at, 16 + 16 * pages));
        out.push((a64(at + 16 + 16 * pages), payload_bytes));
    }
    out
}

/// Writes the digest of items 1 to 13 (and 14a to 14c with bit 5) over the bytes as they stand.
fn reseal(b: &mut [u8]) {
    let mut x = Xxh64::new();
    for (start, end) in [(16, 24), (24, 32), (12, 16), (8, 12), (32, 112)] {
        x.update(&b[start..end]);
    }
    for (start, len) in hashed_ranges(b) {
        x.update(&b[start..start + len]);
    }
    let digest = x.finish();
    put64(b, 112, digest);
}

/// File offsets of a segment's tables, from its (valid) header.
struct Offsets {
    page_tab: usize,
    turn_tab: usize,
    anchors: usize,
    blkmax: usize,
    v21: usize,
    packed_tab: usize,
    payload: usize,
}

fn offsets(b: &[u8]) -> Offsets {
    let h = SegmentHeader::parse(b).unwrap();
    let l = h.layout();
    Offsets {
        page_tab: l.page_tab as usize,
        turn_tab: l.turn_tab as usize,
        anchors: l.anchors as usize,
        blkmax: l.blkmax.unwrap_or(0) as usize,
        v21: l.v21_file_bytes as usize,
        packed_tab: l.packed_page_tab() as usize,
        payload: l.packed_payload(h.n_pages) as usize,
    }
}

#[track_caller]
fn refused(bytes: Vec<u8>, fragment: &str) {
    match segment(bytes) {
        Err(IndexError::Invalid(why)) => assert!(why.contains(fragment), "refused for `{why}`, not `{fragment}`"),
        other => panic!("expected a refusal naming `{fragment}`, got {other:?}"),
    }
}

#[track_caller]
fn tail_refused(bytes: Vec<u8>, fragment: &str) {
    match Tail::open(map(bytes)) {
        Err(IndexError::Invalid(why)) => assert!(why.contains(fragment), "refused for `{why}`, not `{fragment}`"),
        other => panic!("expected a tail refusal naming `{fragment}`, got {other:?}"),
    }
}

fn hex_sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[test]
fn every_vector_has_the_sha256_of_the_manifest() {
    let m = manifest();
    let mut checked = 0;
    for (form, derived_seg, derived_text) in [
        ("vec_a_clean_no_interior_holes", "vec_a_clean.derived.onx", "vec_a_clean.derived.text"),
        ("vec_b_interior_hole_canonical_k", "vec_b_hole_canonical.derived.onx", "vec_b_hole_canonical.derived.text"),
    ] {
        for codec in ["lz4", "zstd1"] {
            let entry = &m[form][codec];
            let file = vector(entry["packed_file"].as_str().unwrap());
            assert_eq!(file.len() as u64, entry["packed_bytes"].as_u64().unwrap());
            assert_eq!(hex_sha256(&file), entry["packed_sha256"].as_str().unwrap());
            assert_eq!(hex_sha256(&vector(derived_seg)), entry["derived_seg_sha256"].as_str().unwrap());
            assert_eq!(hex_sha256(&vector(derived_text)), entry["derived_text_sha256"].as_str().unwrap());
            checked += 1;
        }
    }
    let tail = &m["vec_c_onixtail"];
    assert_eq!(hex_sha256(&vector(tail["tail_file"].as_str().unwrap())), tail["tail_sha256"].as_str().unwrap());
    assert_eq!(checked, 4);
}

#[test]
fn every_vector_opens_and_passes_the_deep_check() {
    for (seg, text) in [("vec_a_clean.derived.onx", "vec_a_clean.derived.text"),
                        ("vec_b_hole_canonical.derived.onx", "vec_b_hole_canonical.derived.text")] {
        let s = segment(vector(seg)).unwrap();
        assert!(!s.is_packed());
        let t = DenseText::open(map(vector(text))).unwrap();
        s.verify_deep(Some(&t)).unwrap();
        assert!(s.verify_deep(None).is_err(), "a dense segment needs its text");
    }
    for name in ["vec_a_clean_lz4.packed.onx", "vec_b_hole_canonical_lz4.packed.onx"] {
        let s = segment(vector(name)).unwrap();
        assert!(s.is_packed() && s.header().text_codec == 1, "{name}");
        s.verify_deep(None).unwrap();
    }
    for name in ["vec_a_clean_zstd1.packed.onx", "vec_b_hole_canonical_zstd1.packed.onx"] {
        let opened = segment(vector(name));
        #[cfg(all(feature = "index-zstd", target_os = "linux"))]
        opened.unwrap().verify_deep(None).unwrap();
        #[cfg(not(all(feature = "index-zstd", target_os = "linux")))]
        assert_eq!(opened.unwrap_err(), IndexError::UnsupportedCodec(2), "{name}");
    }
    let tail = Tail::open(map(vector("vec_c_tail.onixtail"))).unwrap();
    assert_eq!((tail.header().scope, tail.header().n_turns, tail.header().stream_bytes), (7, 4, 32703));
}

/// The occurrences of `cue` in the turns of a dense pair, newest first, by a plain scan.
fn brute_force(segment_bytes: &[u8], text: &[u8], cue: &[u8]) -> Vec<(u64, u64, u32, u64)> {
    let h = SegmentHeader::parse(segment_bytes).unwrap();
    let tt = h.layout().turn_tab as usize;
    let mut out = Vec::new();
    for j in 0..h.n_turns as usize {
        let (start, len, id) = (le32(segment_bytes, tt + 16 * j) as usize, le32(segment_bytes, tt + 16 * j + 4) as usize,
            le64(segment_bytes, tt + 16 * j + 8));
        let turn = &text[start..start + len];
        for off in (0..len.saturating_sub(cue.len() - 1)).filter(|&o| &turn[o..o + cue.len()] == cue) {
            out.push((h.scope, id, off as u32, h.base + (start + off) as u64));
        }
    }
    out.sort_by(|a, b| (b.1, b.2).cmp(&(a.1, a.2)));
    out
}

fn entry(scope: u64, base: u64, kind: FileKind, bytes: Vec<u8>) -> GenerationEntry {
    GenerationEntry { scope, base, file: OpenedFile::open(kind, map(bytes)).unwrap() }
}

fn tuples(hits: &[AnchorHit]) -> Vec<(u64, u64, u32, u64)> {
    hits.iter().map(|h| (h.scope, h.turn_id, h.off, h.global_off)).collect()
}

/// The forms of one vector this build reads: (label, generation entries).
fn forms(dense: (&str, &str), packed: &[&str]) -> Vec<(String, Vec<GenerationEntry>)> {
    let mut out = vec![(dense.0.to_string(), vec![
        entry(7, 0, FileKind::Segment, vector(dense.0)),
        entry(7, 0, FileKind::Text, vector(dense.1)),
    ])];
    for name in packed {
        if name.contains("zstd") && !cfg!(all(feature = "index-zstd", target_os = "linux")) {
            continue;
        }
        out.push((name.to_string(), vec![entry(7, 0, FileKind::Segment, vector(name))]));
    }
    out
}

#[test]
fn manifest_hits_in_every_form() {
    let m = manifest();
    for (key, dense, packed) in [
        ("vec_a_clean_no_interior_holes", ("vec_a_clean.derived.onx", "vec_a_clean.derived.text"),
            ["vec_a_clean_lz4.packed.onx", "vec_a_clean_zstd1.packed.onx"]),
        ("vec_b_interior_hole_canonical_k", ("vec_b_hole_canonical.derived.onx", "vec_b_hole_canonical.derived.text"),
            ["vec_b_hole_canonical_lz4.packed.onx", "vec_b_hole_canonical_zstd1.packed.onx"]),
    ] {
        let (seg_bytes, text) = (vector(dense.0), vector(dense.1));
        let mut checked_forms = 0;
        for (form, entries) in forms(dense, &packed) {
          for tuning in [ReaderTuning::PLANS_AS_WRITTEN, ReaderTuning::default()] {
            let label = format!("{form} {tuning:?}");
            let cache = PageCache::new(PageCache::DEFAULT_PAGES);
            let mut reader = Reader::new(Arc::new(Generation::build(entries.clone(), cache).unwrap()));
            reader.set_tuning(tuning);
            for codec in ["lz4", "zstd1"] {
                let cues = m[key][codec]["cues_verified"].as_object().unwrap();
                assert_eq!(cues.len(), 3);
                for (cue, expected) in cues {
                    let expected: Vec<(u64, u64, u32, u64)> = expected.as_array().unwrap().iter().map(|h| (
                        h["scope"].as_u64().unwrap(), h["turn_id"].as_u64().unwrap(),
                        h["off"].as_u64().unwrap() as u32, h["global_off"].as_u64().unwrap())).collect();
                    let mut out = Vec::new();
                    let stats = reader.anchor_hits(&[7], cue.as_bytes(), expected.len(), &mut out).unwrap();
                    assert_eq!(tuples(&out), expected, "{label}: cue {cue}");
                    assert_eq!(stats.hits_examined as usize, expected.len());
                    // Every occurrence, against a plain scan of the dense text.
                    reader.anchor_hits(&[7], cue.as_bytes(), usize::MAX, &mut out).unwrap();
                    let all = brute_force(&seg_bytes, &text, cue.as_bytes());
                    assert_eq!(tuples(&out), all, "{label}: every occurrence of {cue}");
                    assert_eq!(&all[..expected.len()], &expected[..]);
                    for hit in &out {
                        let mut bytes = Vec::new();
                        reader.turn_bytes(hit, hit.off, cue.len() as u32, &mut bytes).unwrap();
                        assert_eq!(bytes, cue.as_bytes(), "{label}: turn_bytes of a hit");
                    }
                }
            }
          }
            checked_forms += 1;
        }
        assert_eq!(checked_forms, if cfg!(all(feature = "index-zstd", target_os = "linux")) { 3 } else { 2 });
    }
}

#[test]
fn the_tail_gives_the_hits_of_vector_a() {
    let m = manifest();
    let tail_bytes = vector("vec_c_tail.onixtail");
    let base = le64(&tail_bytes, 24);
    // Opened as attach opens it, the vector's small tail gets no derived index (it is below the size where the
    // index pays); opened with an index from size 0, it gets one. Both readers run in both modes.
    let plain = Generation::build(vec![entry(7, base, FileKind::Tail, tail_bytes.clone())], PageCache::new(16)).unwrap();
    assert_eq!(plain.derived_bytes(), 0);
    let indexed = GenerationEntry { scope: 7, base,
        file: OpenedFile::open_with(FileKind::Tail, map(tail_bytes), Some(0)).unwrap() };
    let indexed = Generation::build(vec![indexed], PageCache::new(16)).unwrap();
    assert!(indexed.derived_bytes() > 0);
    let (seg_bytes, text) = (vector("vec_a_clean.derived.onx"), vector("vec_a_clean.derived.text"));
    for (generation, has_index) in [(plain, false), (indexed, true)] {
        let mut reader = Reader::new(Arc::new(generation));
        for mode in [TailIndexMode::Attach, TailIndexMode::Off] {
            reader.set_tail_index(mode);
            let by_index = has_index && mode == TailIndexMode::Attach;
            for (cue, expected) in m["vec_a_clean_no_interior_holes"]["lz4"]["cues_verified"].as_object().unwrap() {
                let label = format!("index {has_index} {mode:?} cue {cue}");
                let mut out = Vec::new();
                let n = expected.as_array().unwrap().len();
                let stats = reader.anchor_hits(&[7], cue.as_bytes(), n, &mut out).unwrap();
                assert_eq!(stats.page_opens, 0, "{label}");
                if by_index && cue.len() >= 3 {
                    assert_eq!((stats.tails_by_index, stats.tail_bytes_scanned), (1, 0), "{label}: {stats:?}");
                } else {
                    assert!(stats.tails_by_index == 0 && stats.tail_bytes_scanned > 0, "{label}: {stats:?}");
                }
                for (hit, want) in out.iter().zip(expected.as_array().unwrap()) {
                    assert_eq!((hit.scope, hit.turn_id, u64::from(hit.off)),
                        (want["scope"].as_u64().unwrap(), want["turn_id"].as_u64().unwrap(), want["off"].as_u64().unwrap()));
                    assert_eq!(hit.global_off, base + u64::from(hit.turn_rel_start) + u64::from(hit.off));
                }
                assert_eq!(out.len(), n, "{label}");
                reader.anchor_hits(&[7], cue.as_bytes(), usize::MAX, &mut out).unwrap();
                let all: Vec<_> = brute_force(&seg_bytes, &text, cue.as_bytes()).iter().map(|t| (t.0, t.1, t.2)).collect();
                assert_eq!(out.iter().map(|h| (h.scope, h.turn_id, h.off)).collect::<Vec<_>>(), all, "{label}");
            }
            // A cue of one byte is answered by a scan of the tail (it is shorter than the derived stride).
            let mut out = Vec::new();
            let stats = reader.anchor_hits(&[7], b"x", 3, &mut out).unwrap();
            assert_eq!(out.len(), 3);
            assert!(stats.tails_by_index == 0 && stats.tail_bytes_scanned > 0, "{stats:?}");
        }
    }
}

#[test]
fn vector_b_has_an_interior_hole_a_raw_page_and_a_trailing_hole() {
    let packed = vector("vec_b_hole_canonical_lz4.packed.onx");
    let s = segment(packed.clone()).unwrap();
    let h = s.header().clone();
    assert_eq!((h.n_pages, h.span / 16384), (3, 4), "page 3 is a trailing hole");
    let o = offsets(&packed);
    assert_eq!(le64(&packed, o.page_tab + 16), format::PAGE_HOLE);
    assert_eq!(le32(&packed, o.packed_tab + 16 + 8), 0, "page 1 stores no byte");
    assert_eq!(le32(&packed, o.packed_tab + 32 + 12), format::PACKED_PAGE_RAW, "page 2 is raw");
    let s = Arc::new(s);
    let text = vector("vec_b_hole_canonical.derived.text");
    for tuning in [ReaderTuning::PLANS_AS_WRITTEN, ReaderTuning::default()] {
        let cache = PageCache::new(1024);
        let generation = Generation::build(vec![GenerationEntry { scope: 7, base: 0, file: OpenedFile::Segment(s.clone()) }],
            cache.clone()).unwrap();
        let mut reader = Reader::new(Arc::new(generation));
        reader.set_tuning(tuning);
        let mut out = Vec::new();
        let marker = reader.anchor_hits(&[7], b"RAW_ANCHOR_MARKER:", 8, &mut out).unwrap();
        assert_eq!(tuples(&out), vec![(7, 13, 0, 32768)]);
        // The last turn ends inside page 2; everything of the range past it reads as 0xFF.
        let mut rest = Vec::new();
        let read = reader.turn_bytes(&out[0], 0, u32::MAX, &mut rest).unwrap();
        assert_eq!(rest, &text[32768..32768 + out[0].turn_len as usize]);
        assert!(text[32768 + rest.len()..].iter().all(|&b| b == 0xFF));
        for cue in [&b"xylophone_key_42"[..], "日本語アンカー検証".as_bytes(), b"RAW_ANCHOR_MARKER:"] {
            reader.anchor_hits(&[7], cue, usize::MAX, &mut out).unwrap();
        }
        let stats = cache.stats();
        if tuning.pages_in_place {
            assert!(stats.opens <= 1, "the RAW page 2 is read in place, never opened: {stats:?}");
            assert!(marker.pages_read_in_place > 0 && read.pages_read_in_place > 0 && read.page_opens == 0,
                "{marker:?} {read:?}");
        } else {
            assert!(stats.opens <= 2, "only the two live pages are ever opened: {stats:?}");
            assert_eq!(marker.pages_read_in_place + read.pages_read_in_place, 0);
        }
    }
    // Through the dense text of form B the same pages read the same.
    let dense = DenseText::open(map(text.clone())).unwrap();
    assert_eq!((dense.n_pages(), dense.page(3)[0], dense.page(1).iter().all(|&b| b == 0xFF)), (3, 0xFF, true));
}

#[test]
fn segment_header_rules_are_refused_by_name() {
    let a = vector("vec_a_clean_lz4.packed.onx");
    let dense = vector("vec_a_clean.derived.onx");
    let with = |base: &[u8], f: &dyn Fn(&mut Vec<u8>)| {
        let mut b = base.to_vec();
        f(&mut b);
        b
    };
    refused(a[..100].to_vec(), "shorter than its header");
    refused(with(&a, &|b| b[0] = b'X'), "magic");
    refused(with(&a, &|b| put32(b, 8, 3)), "version");
    refused(with(&a, &|b| put64(b, 120, 1)), "reserved1");
    refused(with(&a, &|b| put32(b, 12, 0x73)), "unknown bits");
    refused(with(&a, &|b| put32(b, 56, 4)), "anchor_rule");
    refused(with(&a, &|b| put32(b, 60, 17)), "stride");
    refused(with(&a, &|b| put32(b, 64, 11)), "key_depth");
    refused(with(&a, &|b| put32(b, 68, 48)), "block");
    refused(with(&a, &|b| put32(b, 40, 16385)), "span");
    refused(with(&a, &|b| put64(b, 32, 1)), "base");
    refused(with(&a, &|b| put32(b, 44, 4)), "exceeds its span");
    refused(with(&a, &|b| put32(b, 72, 186)), "n_blocks");
    refused(with(&dense, &|b| put32(b, 76, 1)), "without packed text");
    refused(with(&a, &|b| put32(b, 76, 3)), "is not a codec");
    refused(with(&a, &|b| put64(b, 80, 14)), "min_turn_id exceeds");
}

#[test]
fn segment_file_rules_are_refused_by_name() {
    let dense_a = vector("vec_a_clean.derived.onx");
    let dense_b = vector("vec_b_hole_canonical.derived.onx");
    let packed_a = vector("vec_a_clean_lz4.packed.onx");
    let packed_b = vector("vec_b_hole_canonical_lz4.packed.onx");
    let sealed = |base: &[u8], f: &dyn Fn(&mut Vec<u8>, &Offsets)| {
        let mut b = base.to_vec();
        let o = offsets(&b);
        f(&mut b, &o);
        reseal(&mut b);
        b
    };
    // The unmutated files open, and a reseal of them changes nothing.
    for base in [&dense_a, &dense_b, &packed_a, &packed_b] {
        assert_eq!(sealed(base, &|_, _| {}), *base);
        segment(base.clone()).unwrap();
    }
    // Exact length (section 4; Section 9's formula).
    let mut longer = dense_a.clone();
    longer.extend([0u8; 64]);
    refused(longer, "its sections give");
    refused(dense_a[..dense_a.len() - 64].to_vec(), "its sections give");
    let mut longer = packed_a.clone();
    longer.extend([0u8; 64]);
    refused(longer, "its sections give");
    refused(packed_a[..offsets(&packed_a).v21 + 8].to_vec(), "Section 9 sub-header");
    // Padding: between sections, after the last v2.1 section, inside Section 9, after the payload.
    refused(sealed(&dense_a, &|b, o| b[o.page_tab + 32 + 5] = 1), "padding");
    refused(sealed(&dense_a, &|b, _| *b.last_mut().unwrap() = 1), "padding");
    refused(sealed(&packed_a, &|b, o| b[o.v21 + 16 + 32 + 3] = 1), "padding");
    refused(sealed(&packed_a, &|b, _| *b.last_mut().unwrap() = 1), "padding");
    // page_tab: a hole has hash 0.
    refused(sealed(&dense_b, &|b, o| put64(b, o.page_tab + 16 + 8, 5)), "hole page 1 has page_xxh64");
    // turn_tab (section 4.2), text_bytes, min/max_turn_id, a turn byte on a hole.
    refused(sealed(&dense_a, &|b, o| put32(b, o.turn_tab + 32, 5821)), "before the end of the previous record");
    refused(sealed(&dense_a, &|b, o| put32(b, o.turn_tab + 48 + 4, 32768)), "leaves no room for its sentinel");
    refused(sealed(&dense_a, &|b, o| put64(b, o.turn_tab + 32 + 8, 11)), "not above the previous one");
    refused(sealed(&dense_a, &|b, _| put64(b, 96, 32700)), "text_bytes");
    refused(sealed(&dense_a, &|b, _| put64(b, 88, 14)), "min/max_turn_id");
    refused(sealed(&dense_b, &|b, o| { put64(b, o.page_tab + 32, format::PAGE_HOLE); put64(b, o.page_tab + 40, 0) }),
        "which is a hole");
    refused(sealed(&dense_a, &|b, o| {
        for (j, len) in [10u32, 0, 10, 10].into_iter().enumerate() {
            put32(b, o.turn_tab + 16 * j + 4, len);
        }
        put64(b, 96, 30);
    }), "exceeds its text_bytes");
    // Digest (section 7): a byte of a hashed section changed without a new digest.
    let mut unsealed = dense_a.clone();
    unsealed[offsets(&dense_a).anchors] ^= 1;
    refused(unsealed, "digest");
    let mut unsealed = packed_a.clone();
    let payload = offsets(&packed_a).payload;
    unsealed[payload + 100] ^= 1;
    refused(unsealed, "digest");
    // anchors below the span, blkmax the largest anchor of its block.
    refused(sealed(&dense_a, &|b, o| put32(b, o.anchors, 49152)), "not below the span");
    refused(sealed(&dense_a, &|b, o| { let v = le32(b, o.blkmax); put32(b, o.blkmax, v + 1) }), "blkmax[0]");
    // Section 9: sub-header, packed_page_tab, the five-way hole contract, page ids of a packed part.
    refused(sealed(&packed_a, &|b, o| put32(b, o.v21, 0)), "codec_id");
    refused(sealed(&packed_a, &|b, o| put32(b, o.v21 + 4, 4096)), "page_size");
    refused(sealed(&packed_a, &|b, o| put32(b, o.packed_tab + 8, 16385)), "above 16384");
    refused(sealed(&packed_a, &|b, o| put64(b, o.packed_tab, 16649)), "runs past payload_bytes");
    refused(sealed(&packed_a, &|b, o| put32(b, o.packed_tab + 16 + 8, 16000)), "raw or plain packed page 1");
    refused(sealed(&packed_a, &|b, o| put32(b, o.packed_tab + 12, 2)), "reserved page_flags");
    refused(sealed(&packed_b, &|b, o| put64(b, o.packed_tab + 16, 5)), "hole contract");
    refused(sealed(&packed_b, &|b, o| put32(b, o.packed_tab + 16 + 12, 1)), "hole contract");
    refused(sealed(&packed_b, &|b, o| { put32(b, o.packed_tab + 8, 0); put64(b, o.packed_tab, 0) }), "hole contract");
    refused(sealed(&packed_b, &|b, o| put32(b, o.packed_tab + 16 + 8, 10)), "is a hole in page_tab but stores");
    refused(sealed(&packed_b, &|b, o| put64(b, o.page_tab + 32, 1)), "has page_id 1, not 2");
    // A plain packed part (codec 0) stores every live page as 16384 bytes.
    refused(sealed(&packed_a, &|b, o| { put32(b, 76, 0); put32(b, o.v21, 0) }), "raw or plain packed page 0");
}

#[test]
fn a_codec_this_build_does_not_read_is_refused_by_name() {
    let zstd = vector("vec_a_clean_zstd1.packed.onx");
    let opened = segment(zstd);
    if cfg!(all(feature = "index-zstd", target_os = "linux")) {
        assert!(opened.is_ok());
    } else {
        assert_eq!(opened.unwrap_err(), IndexError::UnsupportedCodec(2));
    }
    assert_eq!(neon_decode::index::supported_codecs().contains(&2), cfg!(all(feature = "index-zstd", target_os = "linux")));
}

#[test]
fn tail_rules_are_refused_by_name() {
    let c = vector("vec_c_tail.onixtail");
    let with = |f: &dyn Fn(&mut Vec<u8>)| {
        let mut b = c.clone();
        f(&mut b);
        b
    };
    let stream = 128usize;
    tail_refused(c[..40].to_vec(), "shorter than its header");
    tail_refused(with(&|b| b[0] = b'X'), "magic");
    tail_refused(with(&|b| put32(b, 8, 2)), "version");
    tail_refused(with(&|b| put32(b, 12, 1)), "flags");
    tail_refused(with(&|b| put64(b, 56, 1)), "reserved");
    tail_refused(with(&|b| put64(b, 24, 100)), "multiple of 16384");
    tail_refused(with(&|b| put32(b, 32, 0)), "no turn");
    tail_refused(with(&|b| put32(b, 36, 0x0400_0001)), "stream_bytes");
    tail_refused(with(&|b| put64(b, 40, 14)), "min_turn_id exceeds");
    tail_refused(with(&|b| b.push(0xFF)), "its header gives");
    tail_refused(c[..c.len() - 1].to_vec(), "its header gives");
    tail_refused(with(&|b| put32(b, 64, 1)), "the dense table gives 0");
    tail_refused(with(&|b| put32(b, 64 + 32, 5823)), "the dense table gives 5822");
    tail_refused(with(&|b| put64(b, 64 + 32 + 8, 11)), "not above the previous one");
    tail_refused(with(&|b| put32(b, 64 + 48 + 4, 16319)), "leaves no room for its sentinel");
    tail_refused(with(&|b| b[stream + 5] = 0xFF), "holds the byte 0xFF");
    tail_refused(with(&|b| b[stream + 5820] = b'a'), "not followed by 0xFF");
    tail_refused(with(&|b| { put32(b, 36, 32704); b.push(0xFF) }), "records end at 32703");
    tail_refused(with(&|b| put64(b, 40, 9)), "min/max_turn_id");
    // Padding between the table and the stream, on a tail of 3 turns (64 + 48 bytes of header and table).
    let three = neon_decode::index::writer::write_tail(7, 0, &[(1, b"one"), (2, b""), (3, b"three")]).unwrap();
    Tail::open(map(three.clone())).unwrap();
    let mut padded = three;
    padded[64 + 48 + 2] = 1;
    tail_refused(padded, "padding");
}

/// A copy of a segment or tail at another place with its turn ids moved by `delta` (and a new digest).
fn moved_segment(bytes: &[u8], base: u64, delta: u64) -> Vec<u8> {
    let mut b = bytes.to_vec();
    let o = offsets(&b);
    put64(&mut b, 32, base);
    let turns = le32(&b, 48) as usize;
    for j in 0..turns {
        let at = o.turn_tab + 16 * j + 8;
        let id = le64(&b, at);
        put64(&mut b, at, id + delta);
    }
    if turns > 0 {
        let (min, max) = (le64(&b, 80), le64(&b, 88));
        put64(&mut b, 80, min + delta);
        put64(&mut b, 88, max + delta);
    }
    reseal(&mut b);
    b
}

fn moved_tail(bytes: &[u8], base: u64, delta: u64) -> Vec<u8> {
    let mut b = bytes.to_vec();
    put64(&mut b, 24, base);
    for j in 0..le32(&b, 32) as usize {
        let id = le64(&b, 64 + 16 * j + 8);
        put64(&mut b, 64 + 16 * j + 8, id + delta);
    }
    let (min, max) = (le64(&b, 40), le64(&b, 48));
    put64(&mut b, 40, min + delta);
    put64(&mut b, 48, max + delta);
    b
}

#[track_caller]
fn generation_refused(entries: Vec<GenerationEntry>, fragment: &str) {
    match Generation::build(entries, PageCache::new(8)) {
        Err(IndexError::Invalid(why)) => assert!(why.contains(fragment), "refused for `{why}`, not `{fragment}`"),
        Ok(_) => panic!("expected a refusal naming `{fragment}`"),
        Err(other) => panic!("expected Invalid naming `{fragment}`, got {other:?}"),
    }
}

fn gap_only_segment(base: u64) -> Vec<u8> {
    let writer = neon_decode::index::writer::SegmentWriter::new(7, base, 16384, Default::default()).unwrap();
    let built = writer.build().unwrap();
    assert_eq!((built.header().n_pages, built.header().n_turns), (0, 0));
    built.dense_segment().to_vec()
}

#[test]
fn generation_rules_are_refused_by_name() {
    let packed_a = vector("vec_a_clean_lz4.packed.onx");
    let (dense_a, text_a) = (vector("vec_a_clean.derived.onx"), vector("vec_a_clean.derived.text"));
    let text_b = vector("vec_b_hole_canonical.derived.text");
    let tail = vector("vec_c_tail.onixtail");
    let seg = |scope, base, bytes: &Vec<u8>| entry(scope, base, FileKind::Segment, bytes.clone());
    let txt = |scope, base, bytes: &Vec<u8>| entry(scope, base, FileKind::Text, bytes.clone());
    let tl = |scope, base, bytes: &Vec<u8>| entry(scope, base, FileKind::Tail, bytes.clone());

    Generation::build(Vec::new(), PageCache::new(8)).unwrap();
    for kind in [FileKind::Segment, FileKind::Text, FileKind::Tail] {
        let opened = OpenedFile::open(kind, map(Vec::new()));
        assert!(matches!(opened, Err(IndexError::Invalid(ref why)) if why.contains("0 bytes")), "{kind:?}");
    }
    generation_refused(vec![seg(8, 0, &packed_a)], "its header names scope 0000000000000007");
    generation_refused(vec![seg(7, 16384, &packed_a)], "its header names");
    generation_refused(vec![tl(7, 16384, &tail)], "its header names");
    generation_refused(vec![seg(7, 0, &packed_a), seg(7, 0, &packed_a)], "named twice");
    generation_refused(vec![seg(7, 0, &packed_a), txt(7, 0, &text_a)], "a packed segment has no text entry");
    generation_refused(vec![seg(7, 0, &dense_a)], "requires its text entry");
    generation_refused(vec![seg(7, 0, &dense_a), txt(7, 0, &text_b)], "its segment has 2 pages");
    generation_refused(vec![seg(7, 0, &gap_only_segment(0)), txt(7, 0, &text_a)], "n_pages 0 has no text entry");
    generation_refused(vec![txt(7, 0, &text_a)], "a text entry without its segment");
    let b_at_32k = moved_segment(&vector("vec_b_hole_canonical_lz4.packed.onx"), 32768, 100);
    generation_refused(vec![seg(7, 0, &packed_a), seg(7, 32768, &b_at_32k)], "overlaps");
    let tail_later = moved_tail(&tail, 49152, 100);
    generation_refused(vec![tl(7, 0, &tail), tl(7, 49152, &tail_later)], "a second tail");
    let tail_inside = moved_tail(&tail, 32768, 100);
    generation_refused(vec![seg(7, 0, &packed_a), tl(7, 32768, &tail_inside)], "reaches past the tail's base");
    let tail_old_ids = moved_tail(&tail, 49152, 0);
    generation_refused(vec![seg(7, 0, &packed_a), tl(7, 49152, &tail_old_ids)], "is not above the max_turn_id 13");

    // Taken: segments that do not tile, a tail after them, the dense pair beside a packed part of another
    // scope, and a gap-only part (max_turn_id 0) before a tail whose first turn id is 0 (wire v3.4, 3.1).
    let b_far = moved_segment(&vector("vec_b_hole_canonical_lz4.packed.onx"), 16 * 16384, 100);
    let tail_after = moved_tail(&tail, 32 * 16384, 200);
    let mut dense_a_scope_9 = dense_a.clone();
    put64(&mut dense_a_scope_9, 16, 9);
    reseal(&mut dense_a_scope_9);
    let generation = Generation::build(vec![
        seg(7, 0, &packed_a), seg(7, 16 * 16384, &b_far), tl(7, 32 * 16384, &tail_after),
        seg(9, 0, &dense_a_scope_9), txt(9, 0, &text_a),
    ], PageCache::new(64)).unwrap();
    assert_eq!(generation.scopes(), vec![7, 9]);
    assert_eq!(generation.max_stride(&[7, 9]), 3);
    assert_eq!(generation.max_stride(&[1]), 1);
    let zero_tail = neon_decode::index::writer::write_tail(7, 16384, &[(0, b"turn zero")]).unwrap();
    Generation::build(vec![seg(7, 0, &gap_only_segment(0)), tl(7, 16384, &zero_tail)], PageCache::new(8)).unwrap();
}

#[test]
fn a_generation_merges_its_files_newest_first() {
    let packed_a = vector("vec_a_clean_lz4.packed.onx");
    let b_far = moved_segment(&vector("vec_b_hole_canonical_lz4.packed.onx"), 16 * 16384, 100);
    let tail_after = moved_tail(&vector("vec_c_tail.onixtail"), 32 * 16384, 200);
    let generation = Generation::build(vec![
        entry(7, 0, FileKind::Segment, packed_a),
        entry(7, 16 * 16384, FileKind::Segment, b_far),
        entry(7, 32 * 16384, FileKind::Tail, tail_after),
    ], PageCache::new(64)).unwrap();
    let mut reader = Reader::new(Arc::new(generation));
    let mut out = Vec::new();
    reader.anchor_hits(&[7], b"RAW_ANCHOR_MARKER:", 10, &mut out).unwrap();
    assert_eq!(tuples(&out), vec![(7, 213, 0, 32 * 16384 + 16384), (7, 113, 0, 16 * 16384 + 32768), (7, 13, 0, 16384)]);
    let stats = reader.anchor_hits(&[7], b"xylophone_key_42", 3, &mut out).unwrap();
    assert!(out.iter().all(|h| h.turn_id == 212), "the tail's turn 212 holds the three newest");
    assert_eq!((stats.segments_probed, stats.hits_examined), (0, 3), "no segment is probed for hits the tail holds");
    assert_eq!(reader.anchor_hits(&[8], b"xylophone_key_42", 3, &mut out).unwrap(), Default::default());
    assert!(out.is_empty(), "a scope with no attached file gives no hit");
}

include!("support/cases.rs");

cases!(
    index_seed, "index_layout_vectors/index_seed.rs",
    dense_vectors_agree_with_the_shared_base,
    packed_vectors_have_the_file_length_of_section_9,
    tail_vector_has_the_header_of_section_4,
);

cases!(
    index_lookup, "index_layout_vectors/index_lookup.rs",
    a_turn_ending_on_the_last_byte_of_the_last_stored_page,
    lookup_equals_a_plain_scan_on_random_corpora,
    an_older_segment_waits_until_its_bound_leads,
    the_back_window_answers_a_rare_cue_with_a_common_suffix,
    order_across_scopes_segments_and_tails,
    a_thinned_stride_raises_the_minimum_cue,
    a_tail_answers_alike_through_its_index_and_by_the_scan,
    fifty_thousand_turn_ending_footers_stop_at_the_bound,
    fifty_thousand_turn_ending_footers_in_a_tail_stop_at_the_bound,
    opened_pages_are_cached_evicted_and_wiped,
    a_dropped_segment_purges_its_opened_pages,
    inconsistent_files_give_corrupt_or_some_answer_never_a_panic,
    turn_bytes_stays_inside_the_hit_s_own_turn,
    #[ignore = "needs NEON_ONIX_GUARANTEED_ANCHOR_VECTORS, a file written by the C engine"]
    guaranteed_anchor_equals_the_c_engine,
    #[ignore = "needs NEON_INDEX_PARTS_DIR, a directory of packed parts"]
    attach_time_validation_cost,
);

cases!(
    index_wire, "index_layout_vectors/index_wire.rs",
    hello_and_observe_advertise_the_index_capability,
    sixty_four_descriptors_ride_one_frame_sixty_five_are_refused_and_the_worker_stays_usable,
    stage_then_attach_by_digest_the_empty_attach_and_the_file_list_refusals,
    the_pairing_rule_refuses_its_three_cases_and_takes_form_a_and_form_b,
    generations_move_forward_retries_answer_the_same_handle_and_detach_clears_what_it_names,
    a_refused_stage_or_attach_leaves_nothing_mapped_and_no_vault,
);

cases!(
    index_writer, "index_layout_vectors/index_writer.rs",
    the_dense_vectors_are_written_again_byte_for_byte,
    the_tail_vector_is_written_again_byte_for_byte,
    the_tail_writer_refuses_what_section_4_forbids,
    the_lz4_vectors_are_packed_again_byte_for_byte,
    the_packed_vectors_derive_to_the_dense_pairs,
    #[cfg(all(feature = "index-zstd", target_os = "linux"))]
    the_zstd_vectors_against_the_system_libzstd_at_level_1,
    written_parts_pass_section_9_and_derive_back,
    a_part_closed_at_its_used_bytes_and_one_with_no_turn,
    the_options_choose_the_form,
    the_writer_refuses_what_the_layout_page_forbids,
    a_corrupted_part_is_refused,
);

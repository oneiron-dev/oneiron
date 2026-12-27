// SPDX-License-Identifier: Apache-2.0
//! The four rule fixtures of the Wonder company (`tests/fixtures/onix/rust-reference-fixtures/`) through the
//! real index: each case's turns are written into index files with the index's own writer, in four layouts,
//! opened as one generation, and every query's checks of `tests/support/exact_memory_rule_fixtures.rs` run
//! through a `Reader` over it. The layouts: every scope as one packed part (form A, LZ4); as one dense pair
//! (form B); as one tail; and split, oldest turns first, into a packed part, a dense pair and a tail. With
//! `index-zstd`, form A with zstd as well.
#[path = "../support/exact_memory_rule_fixtures.rs"]
mod fixtures;

use fixtures::Case;
use neon_decode::index::{
    format::{CODEC_LZ4, SEG_PACKED_TEXT},
    writer::{write_tail, SegmentFiles, SegmentOptions, SegmentWriter},
    ExactText, FileKind, Generation, GenerationEntry, Mapping, OpenedFile, PageCache, Reader,
};
use std::sync::Arc;

const PAGE: u64 = 16384;

/// How one scope's turns are laid out.
#[derive(Clone, Copy, Debug)]
enum Layout {
    /// One packed part with this codec (form A).
    Packed(u32),
    /// One dense pair (form B).
    Dense,
    /// One tail.
    Tail,
    /// The oldest third in a packed LZ4 part, the next third in a dense pair, the newest third in a tail.
    Split,
}

fn open(kind: FileKind, scope: u64, base: u64, bytes: Vec<u8>) -> GenerationEntry {
    let file = OpenedFile::open(kind, Arc::new(Mapping::from_vec(bytes))).unwrap();
    GenerationEntry { scope, base, file }
}

/// One segment at `base` holding `turns` (ascending ids), form A with `codec` or form B with `None`; the next
/// free base after it.
fn segment(scope: u64, base: u64, turns: &[(u64, &[u8])], codec: Option<u32>, out: &mut Vec<GenerationEntry>)
           -> u64 {
    let mut options = SegmentOptions::default();
    if let Some(codec) = codec {
        options.flags |= SEG_PACKED_TEXT;
        options.text_codec = codec;
    }
    let used: u64 = turns.iter().map(|(_, bytes)| bytes.len() as u64 + 1).sum();
    let span = used.div_ceil(PAGE).max(1) * PAGE;
    let mut writer = SegmentWriter::new(scope, base, span as u32, options).unwrap();
    for &(id, bytes) in turns {
        writer.push_turn(id, bytes).unwrap();
    }
    match writer.build().unwrap().write().unwrap() {
        SegmentFiles::Packed(part) => out.push(open(FileKind::Segment, scope, base, part.file)),
        SegmentFiles::Dense { segment, text } => {
            out.push(open(FileKind::Segment, scope, base, segment));
            if !text.is_empty() {
                out.push(open(FileKind::Text, scope, base, text));
            }
        }
    }
    base + span
}

fn tail(scope: u64, base: u64, turns: &[(u64, &[u8])], out: &mut Vec<GenerationEntry>) {
    out.push(open(FileKind::Tail, scope, base, write_tail(scope, base, turns).unwrap()));
}

/// The case's turns as one generation of the real index in `layout`.
fn generation(case: &Case, layout: Layout) -> Generation {
    let mut entries = Vec::new();
    for scope in case.all_scopes() {
        let mut turns: Vec<(u64, &[u8])> = case.turns.iter().filter(|t| t.scope == scope)
            .map(|t| (t.turn_id, t.bytes.as_slice())).collect();
        turns.sort_by_key(|t| t.0);
        match layout {
            Layout::Packed(codec) => {
                segment(scope, 0, &turns, Some(codec), &mut entries);
            }
            Layout::Dense => {
                segment(scope, 0, &turns, None, &mut entries);
            }
            Layout::Tail => tail(scope, 0, &turns, &mut entries),
            Layout::Split => {
                let third = turns.len().div_ceil(3);
                let (packed, rest) = turns.split_at(third.min(turns.len()));
                let (dense, newest) = rest.split_at(third.min(rest.len()));
                let mut base = 0;
                if !packed.is_empty() {
                    base = segment(scope, base, packed, Some(CODEC_LZ4), &mut entries);
                }
                if !dense.is_empty() {
                    base = segment(scope, base, dense, None, &mut entries);
                }
                if !newest.is_empty() {
                    tail(scope, base, newest, &mut entries);
                }
            }
        }
    }
    Generation::build(entries, PageCache::new(64)).unwrap()
}

fn check(layout: Layout) {
    let checked = fixtures::check_all(&mut |case: &Case| {
        Box::new(Reader::new(Arc::new(generation(case, layout)))) as Box<dyn ExactText>
    });
    assert_eq!(checked, 18, "{layout:?}");
}

pub(super) fn every_scope_as_one_packed_lz4_part() {
    check(Layout::Packed(CODEC_LZ4));
}

#[cfg(all(feature = "index-zstd", target_os = "linux"))]
pub(super) fn every_scope_as_one_packed_zstd_part() {
    check(Layout::Packed(neon_decode::index::format::CODEC_ZSTD));
}

pub(super) fn every_scope_as_one_dense_pair() {
    check(Layout::Dense);
}

pub(super) fn every_scope_as_one_tail() {
    check(Layout::Tail);
}

pub(super) fn every_scope_split_into_a_packed_part_a_dense_pair_and_a_tail() {
    // The split puts files of more than one kind into some scope of every case.
    for name in fixtures::CASES {
        let case = fixtures::load(name);
        let generation = generation(&case, Layout::Split);
        let kinds = |scope: u64| {
            let mut kinds: Vec<FileKind> = generation.entries().iter().filter(|e| e.scope == scope)
                .map(|e| e.file.kind()).collect();
            kinds.dedup();
            kinds.len()
        };
        assert!(case.all_scopes().into_iter().any(|scope| kinds(scope) > 1), "{name}");
    }
    check(Layout::Split);
}

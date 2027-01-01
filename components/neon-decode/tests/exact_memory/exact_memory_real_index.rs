// SPDX-License-Identifier: Apache-2.0
#[path = "../support/memory_files.rs"]
mod memory_files;

use super::{fixtures, index_files::open};
use memory_files::{part, span, tail};
use neon_decode::index::{
    Generation, PageCache, Reader, format::CODEC_LZ4, writer::SegmentOptions,
};
use std::sync::Arc;

#[derive(Debug)]
enum Layout {
    Packed(u32),
    Dense,
    Tail,
}
use Layout::{Dense, Packed, Tail};

fn check(parts: &[Layout]) {
    let stride = SegmentOptions::default().stride;
    let checked = fixtures::check_all(|case| {
        let mut entries = Vec::new();
        for scope in case.all_scopes() {
            let mut turns: Vec<_> = case
                .turns
                .iter()
                .filter(|t| t.scope == scope)
                .map(|t| (t.turn_id, t.text_utf8.as_bytes()))
                .collect();
            turns.sort_by_key(|t| t.0);
            let mut base = 0;
            for (chunk, layout) in turns.chunks(turns.len().div_ceil(parts.len())).zip(parts) {
                let files = match layout {
                    Packed(codec) => part(scope, base, chunk, stride, Some(*codec)),
                    Dense => part(scope, base, chunk, stride, None),
                    Tail => vec![tail(scope, base, chunk)],
                };
                entries.extend(
                    files
                        .into_iter()
                        .map(|f| open(f.kind, f.scope, f.base, f.bytes)),
                );
                base += span(chunk);
            }
        }
        let generation = Generation::build(entries, PageCache::new(64)).unwrap();
        if parts.len() > 1 {
            assert!(
                generation
                    .entries()
                    .windows(2)
                    .any(|files| files[0].scope == files[1].scope
                        && files[0].file.kind() != files[1].file.kind()),
                "expected a scope with mixed file kinds in {}",
                case.name
            );
        }
        Reader::new(Arc::new(generation))
    });
    assert_eq!(checked, 18, "{parts:?}");
}

pub(super) fn every_index_layout_matches_the_published_queries() {
    for layout in [Packed(CODEC_LZ4), Dense, Tail] {
        check(&[layout]);
    }
    check(&[Packed(CODEC_LZ4), Dense, Tail]);
}

#[cfg(all(feature = "index-zstd", target_os = "linux"))]
pub(super) fn every_scope_as_one_packed_zstd_part() {
    check(&[Packed(neon_decode::index::format::CODEC_ZSTD)]);
}

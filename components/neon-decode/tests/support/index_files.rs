// SPDX-License-Identifier: Apache-2.0
//! Forms of the same ONIX segment. Use the supplied placement independently of the writer's header.
use neon_decode::index::{
    format::{CODEC_LZ4, CODEC_PLAIN},
    writer::SegmentWriter,
    FileKind, GenerationEntry, LookupStats, Mapping, OpenedFile,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    Dense,
    PackedLz4,
    PackedPlain,
    #[cfg(all(feature = "index-zstd", target_os = "linux"))]
    PackedZstd,
}

pub const FORMS: &[Form] = &[
    Form::Dense,
    Form::PackedLz4,
    Form::PackedPlain,
    #[cfg(all(feature = "index-zstd", target_os = "linux"))]
    Form::PackedZstd,
];

pub fn open(kind: FileKind, scope: u64, base: u64, bytes: Vec<u8>) -> GenerationEntry {
    GenerationEntry { scope, base, file: OpenedFile::open(kind, Arc::new(Mapping::from_vec(bytes))).unwrap() }
}

pub fn finish(writer: SegmentWriter, scope: u64, base: u64, form: Form) -> Vec<GenerationEntry> {
    let built = writer.build().unwrap();
    let packed = |codec| (built.packed_part(codec).unwrap().file, Vec::new());
    let (segment, text) = match form {
        Form::Dense => built.dense_pair(),
        Form::PackedLz4 => packed(CODEC_LZ4),
        Form::PackedPlain => packed(CODEC_PLAIN),
        #[cfg(all(feature = "index-zstd", target_os = "linux"))]
        Form::PackedZstd => packed(neon_decode::index::format::CODEC_ZSTD),
    };
    let mut files = vec![open(FileKind::Segment, scope, base, segment)];
    if !text.is_empty() {
        files.push(open(FileKind::Text, scope, base, text));
    }
    files
}

pub fn check_stats_sums(s: &LookupStats, label: &str) {
    let purposes = [
        s.range_opens_miss,
        s.range_opens_found,
        s.verify_opens_before_anchor,
        s.verify_opens_past_depth,
        s.bytes_opens,
    ];
    let plans = [s.plans_one_probe, s.plans_shifts, s.plans_none, s.plans_back_window];
    assert_eq!(purposes.map(u64::from).iter().sum::<u64>(), u64::from(s.page_opens), "{label}: {s:?}");
    let total = u64::from(s.segments_probed) + u64::from(s.tails_by_index);
    assert_eq!(plans.map(u64::from).iter().sum::<u64>(), total, "{label}: {s:?}");
    assert!(
        (u64::from(s.plans_none)..=total).contains(&u64::from(s.segments_empty_without_pages)),
        "{label}: {s:?}"
    );
}

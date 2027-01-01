// SPDX-License-Identifier: Apache-2.0
use neon_decode::index::{
    FileKind,
    format::SEG_PACKED_TEXT,
    writer::{SegmentFiles, SegmentOptions, SegmentWriter, write_tail},
};

pub const PAGE: usize = 16384;

pub struct VaultFile {
    pub scope: u64,
    pub base: u64,
    pub kind: FileKind,
    pub bytes: Vec<u8>,
}

pub fn span(turns: &[(u64, &[u8])]) -> u64 {
    let used: usize = turns.iter().map(|(_, bytes)| bytes.len() + 1).sum();
    used.div_ceil(PAGE).max(1) as u64 * PAGE as u64
}

pub fn part(
    scope: u64,
    base: u64,
    turns: &[(u64, &[u8])],
    stride: u32,
    codec: Option<u32>,
) -> Vec<VaultFile> {
    let mut options = SegmentOptions {
        stride,
        ..SegmentOptions::default()
    };
    if let Some(codec) = codec {
        options.flags |= SEG_PACKED_TEXT;
        options.text_codec = codec;
    }
    let mut writer = SegmentWriter::new(scope, base, span(turns) as u32, options).unwrap();
    for &(id, bytes) in turns {
        writer.push_turn(id, bytes).unwrap();
    }
    let file = |kind, bytes| VaultFile {
        scope,
        base,
        kind,
        bytes,
    };
    match writer.build().unwrap().write().unwrap() {
        SegmentFiles::Packed(packed) => vec![file(FileKind::Segment, packed.file)],
        SegmentFiles::Dense { segment, text } => {
            let mut files = vec![file(FileKind::Segment, segment)];
            if !text.is_empty() {
                files.push(file(FileKind::Text, text));
            }
            files
        }
    }
}

pub fn tail(scope: u64, base: u64, turns: &[(u64, &[u8])]) -> VaultFile {
    VaultFile {
        scope,
        base,
        kind: FileKind::Tail,
        bytes: write_tail(scope, base, turns).unwrap(),
    }
}

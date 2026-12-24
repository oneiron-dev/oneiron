// SPDX-License-Identifier: Apache-2.0
//! The vault's exact index as a decode worker reads it: ONIX0001 version 2 segments (v2.1, with the packed
//! text of Section 9 or beside a dense text file) and one ONIXTAIL per scope.
//!
//! `format`, `xxh64`, `anchor` and `api` are the shared base of the reader and the writer.
pub mod anchor;
pub mod api;
pub mod codec;
pub mod dense_text;
pub mod format;
pub mod generation;
pub mod lz4;
pub mod lz4_compress;
pub mod map;
pub mod page_cache;
pub mod search;
pub mod segment;
pub mod tail;
pub mod writer;
pub mod xxh64;
#[cfg(all(feature = "index-zstd", target_os = "linux"))]
pub mod zstd;

pub use api::{AnchorHit, ExactText, IndexError, LookupStats};
pub use codec::supported_codecs;
pub use dense_text::DenseText;
pub use generation::{FileKind, Generation, GenerationEntry, OpenedFile};
pub use map::Mapping;
pub use page_cache::{CacheStats, PageCache};
pub use search::{BackWindowRule, Reader, ReaderTuning};
pub use segment::Segment;
pub use tail::{Tail, TailIndexMode, TAIL_INDEX_MIN_STREAM_BYTES};

// PORTED FROM crates/oneiron/src/ingest/types.rs @ fc850abbb26
//! Source normalisation: raw records of a source become text-bearing records, and stop there. Parsing never
//! admits a claim; what is learnt from the records is the review's (the pack's spine).
//!
//! The forms of the old `types.rs` and the one-text source of the old registry (`registry.rs:118-131`), with the
//! source readers that name them through `super::`: provider conversations, JSONL, meeting and dropped transcripts, the
//! native export layouts, the AG-UI event dump and Antigravity CLI's step log.

mod ag_ui;
mod antigravity;
mod docs_export;
mod exports;
mod file_drop_transcript;
pub mod lean_corpus;
mod parsed;
mod provider;
mod sha256;
mod transcripts;
#[cfg(test)]
mod tests;

pub use ag_ui::{AG_UI_SOURCE_ID, AgUiDecodedEvent, AgUiEventLinks, AgUiSource};
pub use antigravity::{ANTIGRAVITY_SOURCE_ID, AntigravitySource};
pub use docs_export::{
    ASSET_ENTITY_TYPE, ASSET_TEXT_ENTITY_TYPE, DOCS_EXPORT_SOURCE_ID, DOCS_SEGMENT_MAX_BYTES, DocsExport, DocsExportSource,
    DocsPage, DocsSegment, docs_extraction_id, docs_semantic_segments,
};
pub(crate) use docs_export::bounded_pieces;
pub use exports::{ExportLayout, ExportSource};
pub use file_drop_transcript::{
    FILE_DROP_TRANSCRIPT_SOURCE_ID, FileDropTranscriptSource, ParsedTranscript, ParsedTranscriptTurn, TranscriptParse,
    parse_file_drop_transcript,
};
pub use lean_corpus::{
    LeanCorpusBatch, LeanCorpusZipBatch, LeanDeclPart, NormalizedDocument, SourceSegment,
    cut_lean_module, extract_git_archive_commit, normalize_lean_corpus_tree,
    normalize_lean_corpus_zip,
};
pub use parsed::{ParsedImport, ParsedMessage};
pub use provider::{ProviderSource, ProviderWire};
pub use sha256::sha256;
pub use transcripts::{JsonlTranscriptSource, MeetingTranscriptSource};

use serde_json::Value;

pub use crate::ingest_error::{IngestError, IngestResult};

/// The most bytes read from one archive, summed over all entries after inflation.
pub(crate) const DECODED_BYTES_CEILING: u64 = 1 << 32;

pub const JSONL_TRANSCRIPT_SOURCE_ID: &str = "jsonl-transcript";
pub const MEETING_TRANSCRIPT_SOURCE_ID: &str = "meeting-transcript";
pub const MEETING_TRANSCRIPT_SCHEMA_V1: &str = "oneiron.meeting_transcript.v1";

/// The plain BLAKE3 of bytes as 64 lowercase hex characters, through the core's one hash of a file's content.
pub(crate) fn content_hash_hex(bytes: &[u8]) -> String {
    core_pack_api::base::hex::encode(&core_pack_api::base::fingerprint::file_hash(bytes))
}

/// A source that reads one text into one batch (the old registry's entry; the list of sources is the spine's).
pub trait IngestSource: Send + Sync {
    /// # Errors
    ///
    /// [`IngestError`] when the text is not the source's layout.
    fn normalize(&self, input: &str) -> IngestResult<NormalizedIngestBatch>;

    /// The batch with the messages and resources a conversation source keeps; `recorded_at` is the caller's moment.
    ///
    /// # Errors
    ///
    /// As [`Self::normalize`].
    fn parse_import(&self, input: &str, recorded_at: u64) -> IngestResult<ParsedImport> {
        Ok(ParsedImport::from_batch(self.normalize(input)?, recorded_at))
    }

    /// # Errors
    ///
    /// [`IngestError::UnsupportedInput`] for a source that reads text only.
    fn normalize_binary(&self, _bytes: &[u8]) -> IngestResult<NormalizedIngestBatch> {
        Err(IngestError::UnsupportedInput)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedIngestBatch {
    pub source_id: &'static str,
    pub records: Vec<NormalizedIngestRecord>,
    pub claims: Vec<NormalizedIngestClaim>,
    /// Text-bearing assets normalised by binary sources.
    pub entities: Vec<NormalizedIngestEntity>,
    /// A whole-batch note the producer supplied for consumers that cannot land `records` one by one. Choosing it
    /// over the records is the consumer's decision, not this layer's.
    pub note_fallback: Option<NormalizedIngestNote>,
}

/// A text-bearing asset of a binary source (the old `image.rs` form, without the recogniser's locality: the
/// picture reader is the spine's, through `model-routing`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedIngestEntity {
    pub entity_type: u8,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedIngestNote {
    pub source_record_id: String,
    pub occurred_at: Option<u64>,
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedIngestRecord {
    pub source_record_id: String,
    pub thread_id: Option<String>,
    pub speaker: Option<String>,
    pub occurred_at: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedIngestClaim {
    pub source_record_id: String,
    pub predicate: String,
    pub value: Value,
}

// PORTED FROM crates/oneiron/src/ingest/types.rs @ fc850abbb26
//! Why a source's material did not decode: the variants the ported decoders raise.

use std::fmt;

pub type IngestResult<T> = std::result::Result<T, IngestError>;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum IngestError {
    /// The document is not JSON, or one part of it did not decode.
    InvalidDocument { source_id: &'static str, message: String },
    /// The document is not the layout the source writes.
    UnsupportedSchema { source_id: &'static str, expected: &'static str, found: String },
    /// A field the layout needs is missing or malformed.
    InvalidDocumentField { source_id: &'static str, path: String },
    /// Two parts of one document share an id the source keeps unique.
    DuplicateId { source_id: &'static str, kind: &'static str, id: String },
}

impl fmt::Display for IngestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDocument { source_id, message } => {
                write!(f, "ingest source `{source_id}` document has invalid JSON: {message}")
            }
            Self::UnsupportedSchema { source_id, expected, found } => {
                write!(f, "ingest source `{source_id}` expects schema `{expected}`, got `{found}`")
            }
            Self::InvalidDocumentField { source_id, path } => {
                write!(f, "ingest source `{source_id}` document field `{path}` is missing or malformed")
            }
            Self::DuplicateId { source_id, kind, id } => {
                write!(f, "ingest source `{source_id}` document has a duplicate `{kind}` id `{id}`")
            }
        }
    }
}

impl std::error::Error for IngestError {}

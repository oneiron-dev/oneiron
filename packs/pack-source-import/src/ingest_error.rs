// PORTED FROM crates/oneiron/src/ingest/types.rs @ fc850abbb26
//! Why a source's material did not decode: the variants the ported decoders raise, with the old messages.

use std::fmt;

pub type IngestResult<T> = std::result::Result<T, IngestError>;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum IngestError {
    UnsupportedInput,
    JsonLineNotObject { source_id: &'static str, line: usize },
    InvalidJson { source_id: &'static str, line: usize, message: String },
    MissingField { source_id: &'static str, line: usize, field: &'static str },
    InvalidStringField { source_id: &'static str, line: usize, field: &'static str },
    InvalidU64Field { source_id: &'static str, line: usize, field: &'static str },
    EmptyText { source_id: &'static str, line: usize },
    /// A document rather than a line stream: its failures name the offending path or id instead of a line.
    InvalidDocument { source_id: &'static str, message: String },
    UnsupportedSchema { source_id: &'static str, expected: &'static str, found: String },
    InvalidDocumentField { source_id: &'static str, path: String },
    DuplicateId { source_id: &'static str, kind: &'static str, id: String },
    InvalidTurnTimestamps { source_id: &'static str, turn_id: String },
    UnknownWordReference { source_id: &'static str, turn_id: String, word_id: String },
    TimestampOverflow { source_id: &'static str, turn_id: String },
}

impl fmt::Display for IngestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let source = |f: &mut fmt::Formatter<'_>, id: &str| write!(f, "ingest source `{id}` ");
        match self {
            Self::UnsupportedInput => f.write_str("ingest source does not support this input type"),
            Self::JsonLineNotObject { source_id, line } => {
                source(f, source_id)?;
                write!(f, "line {line} is not a JSON object")
            }
            Self::InvalidJson { source_id, line, message } => {
                source(f, source_id)?;
                write!(f, "line {line} has invalid JSON: {message}")
            }
            Self::MissingField { source_id, line, field } => {
                source(f, source_id)?;
                write!(f, "line {line} is missing required field `{field}`")
            }
            Self::InvalidStringField { source_id, line, field } => {
                source(f, source_id)?;
                write!(f, "line {line} field `{field}` must be a string")
            }
            Self::InvalidU64Field { source_id, line, field } => {
                source(f, source_id)?;
                write!(f, "line {line} field `{field}` must be an unsigned integer")
            }
            Self::EmptyText { source_id, line } => {
                source(f, source_id)?;
                write!(f, "line {line} normalizes to empty text")
            }
            Self::InvalidDocument { source_id, message } => {
                source(f, source_id)?;
                write!(f, "document has invalid JSON: {message}")
            }
            Self::UnsupportedSchema { source_id, expected, found } => {
                source(f, source_id)?;
                write!(f, "expects schema `{expected}`, got `{found}`")
            }
            Self::InvalidDocumentField { source_id, path } => {
                source(f, source_id)?;
                write!(f, "document field `{path}` is missing or malformed")
            }
            Self::DuplicateId { source_id, kind, id } => {
                source(f, source_id)?;
                write!(f, "document has a duplicate `{kind}` id `{id}`")
            }
            Self::InvalidTurnTimestamps { source_id, turn_id } => {
                source(f, source_id)?;
                write!(f, "turn `{turn_id}` has non-monotone or out-of-bounds timestamps")
            }
            Self::UnknownWordReference { source_id, turn_id, word_id } => {
                source(f, source_id)?;
                write!(f, "turn `{turn_id}` references unknown word `{word_id}`")
            }
            Self::TimestampOverflow { source_id, turn_id } => {
                source(f, source_id)?;
                write!(f, "turn `{turn_id}` timestamp overflows `occurred_at` arithmetic")
            }
        }
    }
}

impl std::error::Error for IngestError {}

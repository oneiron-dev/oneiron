// PORTED FROM crates/oneiron/src/ingest/docs.rs @ fc850abbb26 (and crates/oneiron-store/src/document_segments.rs)
//! A set of documents exported with its registry: each page lands with stable ids of its segments. What the
//! registry or a page says stays evidence, never instruction.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    IngestError, IngestResult, IngestSource, NormalizedIngestBatch, NormalizedIngestEntity, NormalizedIngestRecord,
};

pub const DOCS_EXPORT_SOURCE_ID: &str = "docs-export";

/// The kinds of entity the old registry gave a page and a segment of it (`ENTITY_TYPE_ASSET`, `_ASSET_TEXT`).
pub const ASSET_ENTITY_TYPE: u8 = 30;
pub const ASSET_TEXT_ENTITY_TYPE: u8 = 31;

/// The most bytes of text one segment carries: the old store's 64 KiB body chunk. A longer unit is split.
pub const DOCS_SEGMENT_MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocsExport {
    pub corpus_id: String,
    /// The PROJECT with role corpus that owns derived claims: its id as 32 hex characters (the spine gives it the
    /// core's type).
    pub project_id: String,
    pub registry: Value,
    pub pages: Vec<DocsPage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocsPage {
    pub page_id: String,
    pub path: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocsSegment {
    /// The number of the section the unit stands in (0 before the first heading).
    pub section: String,
    pub block: String,
    pub text: String,
    /// The words of the heading that opened that section, as written (without its `#`); empty before the first.
    #[serde(default)]
    pub heading: String,
}

/// The id of what is drawn from one segment of one page: each part with its length, hashed.
#[must_use]
pub fn docs_extraction_id(corpus: &str, page: &str, span: &str) -> String {
    let mut bytes = Vec::new();
    for part in ["docs-extraction:v1", corpus, page, span] {
        bytes.extend_from_slice(&(part.len() as u64).to_be_bytes());
        bytes.extend_from_slice(part.as_bytes());
    }
    super::content_hash_hex(&bytes)
}

impl DocsExport {
    /// # Errors
    ///
    /// [`IngestError::InvalidDocumentField`] for a blank corpus, a registry that is no object, a project id that is
    /// not 32 hex characters, or a blank page; [`IngestError::DuplicateId`] for a page id held twice.
    pub fn validate(&self) -> IngestResult<()> {
        let invalid =
            |path: &str| IngestError::InvalidDocumentField { source_id: DOCS_EXPORT_SOURCE_ID, path: path.to_owned() };
        if crate::entity_id_from_hex(&self.project_id).is_none() {
            return Err(invalid("project_id"));
        }
        if self.corpus_id.trim().is_empty() || !self.registry.is_object() {
            return Err(invalid("corpus_id/registry"));
        }
        let mut ids = std::collections::BTreeSet::new();
        for page in &self.pages {
            if page.page_id.trim().is_empty() || page.text.trim().is_empty() {
                return Err(invalid("page_id/text"));
            }
            if !ids.insert(&page.page_id) {
                return Err(IngestError::DuplicateId {
                    source_id: DOCS_EXPORT_SOURCE_ID,
                    kind: "page",
                    id: page.page_id.clone(),
                });
            }
        }
        Ok(())
    }
}

pub struct DocsExportSource;

impl IngestSource for DocsExportSource {
    fn normalize(&self, input: &str) -> IngestResult<NormalizedIngestBatch> {
        let document: DocsExport = serde_json::from_str(input).map_err(|error| IngestError::InvalidDocument {
            source_id: DOCS_EXPORT_SOURCE_ID,
            message: error.to_string(),
        })?;
        document.validate()?;
        let mut batch = NormalizedIngestBatch {
            source_id: DOCS_EXPORT_SOURCE_ID,
            records: Vec::new(),
            claims: Vec::new(),
            entities: Vec::new(),
            note_fallback: None,
        };
        for page in document.pages {
            batch.entities.push(NormalizedIngestEntity { entity_type: ASSET_ENTITY_TYPE, body: page.text.clone() });
            for segment in docs_semantic_segments(&page.text) {
                let id = docs_extraction_id(&document.corpus_id, &page.page_id, &segment.block);
                batch.records.push(NormalizedIngestRecord {
                    source_record_id: id,
                    thread_id: Some(page.page_id.clone()),
                    speaker: None,
                    occurred_at: None,
                    text: segment.text.clone(),
                });
                batch.entities.push(NormalizedIngestEntity { entity_type: ASSET_TEXT_ENTITY_TYPE, body: segment.text });
            }
        }
        Ok(batch)
    }
}

/// The structural units of a text (blocks between blank lines; a `#` block opens a section). A unit is its block
/// `{content hash}:{occurrence}`; one longer than [`DOCS_SEGMENT_MAX_BYTES`] becomes pieces
/// `{content hash}:{occurrence}:{index}` that concatenate back to it, so an unchanged unit names the same pieces on
/// every import.
#[must_use]
pub fn docs_semantic_segments(text: &str) -> Vec<DocsSegment> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n");
    let mut section = 0usize;
    let mut heading = String::new();
    let mut occurrences = std::collections::BTreeMap::new();
    let mut segments = Vec::new();
    for unit in text.split("\n\n").filter(|block| !block.trim().is_empty()) {
        if unit.starts_with('#') {
            section += 1;
            let line = unit.lines().next().unwrap_or("");
            heading = line
                .trim_start_matches('#')
                .trim()
                .trim_end_matches('#')
                .trim_end()
                .to_owned();
        }
        let digest = super::content_hash_hex(unit.as_bytes());
        let occurrence = occurrences.entry(digest.clone()).or_insert(0usize);
        let block = format!("{digest}:{occurrence}");
        *occurrence += 1;
        let pieces = bounded_pieces(unit, DOCS_SEGMENT_MAX_BYTES);
        if pieces.len() == 1 {
            segments.push(DocsSegment {
                section: section.to_string(),
                block,
                text: unit.to_owned(),
                heading: heading.clone(),
            });
            continue;
        }
        for (index, piece) in pieces.into_iter().enumerate() {
            segments.push(DocsSegment {
                section: section.to_string(),
                block: format!("{block}:{index}"),
                text: piece.to_owned(),
                heading: heading.clone(),
            });
        }
    }
    segments
}

/// `unit` in pieces of at most `max` bytes (a segment's [`DOCS_SEGMENT_MAX_BYTES`], a chunk's own bound), each
/// ending after the last line break in its second half, else the last space there, else at the last character
/// boundary that fits.
pub(crate) fn bounded_pieces(unit: &str, max: usize) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = unit;
    while rest.len() > max {
        let mut limit = max;
        while !rest.is_char_boundary(limit) {
            limit -= 1;
        }
        let window = &rest[..limit];
        let half = limit / 2;
        let cut = b"\n "
            .iter()
            .copied()
            .find_map(|separator| window.bytes().rposition(|byte| byte == separator).filter(|at| *at >= half))
            .map_or(limit, |at| at + 1);
        let (piece, tail) = rest.split_at(cut);
        pieces.push(piece);
        rest = tail;
    }
    pieces.push(rest);
    pieces
}

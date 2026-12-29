// PORTED FROM crates/oneiron/src/ingest/summary_ladder.rs @ fc850abbb26
// lines 1 to 38 (the rungs), 104 to 150 (the fusion of the document lanes and their order) and 274 to 375
// (the references of the ladder and the rung each opens).
//! A document read back, summary first: a search over documents fuses four lanes (summaries and text spans,
//! by words and by vector) and shows summaries, never expanded text; each rung offers only the next one, as
//! a reference the caller must open: summary, span, section, full text, raw asset.

use std::collections::HashMap;
use std::hash::Hash;

/// The level a document's row stands at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocumentLevel {
    /// A summary derived from an imported document.
    Summary,
    /// A span of an imported document's text.
    Span,
}

/// The rungs of the ladder, in the order each opens the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rung {
    Summary,
    Span,
    Section,
    FullText,
    RawAsset,
}

/// The weights of the fusion of the lanes, and its rank constant (`// CHOICE[R1-KEYS]`: one NORMAL key
/// beside `recall.effort.profiles`, today's values its default).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaneWeights {
    pub summary_by_vector: f32,
    pub summary_by_words: f32,
    pub span: f32,
    pub rank_constant: f32,
}

impl Default for LaneWeights {
    fn default() -> Self {
        Self { summary_by_vector: 1.4, summary_by_words: 1.1, span: 1.0, rank_constant: 60.0 }
    }
}

/// One lane's hits, best first.
#[derive(Debug, Clone, Copy)]
pub struct DocumentLane<'a, I> {
    pub level: DocumentLevel,
    pub by_vector: bool,
    pub hits: &'a [I],
}

/// One fused document hit: its level is that of the first lane that found it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DocumentHit<I> {
    pub row: I,
    pub level: DocumentLevel,
    pub score: f32,
}

/// Fuses the lanes (in the order summaries by words, by vector, then spans by words, by vector): each hit
/// adds `weight / (rank_constant + rank + 1)`, so ranks of the words and the vector lanes add up on one row.
/// Best first; between equal scores a summary first, then the row's own order.
pub fn fuse_document_lanes<I: Copy + Eq + Hash + Ord>(lanes: &[DocumentLane<'_, I>], weights: LaneWeights) -> Vec<DocumentHit<I>> {
    let mut fused: HashMap<I, (DocumentLevel, f32)> = HashMap::new();
    for lane in lanes {
        let weight = match (lane.level, lane.by_vector) {
            (DocumentLevel::Summary, true) => weights.summary_by_vector,
            (DocumentLevel::Summary, false) => weights.summary_by_words,
            (DocumentLevel::Span, _) => weights.span,
        };
        for (rank, row) in lane.hits.iter().enumerate() {
            fused.entry(*row).or_insert((lane.level, 0.0)).1 += weight / (weights.rank_constant + rank as f32 + 1.0);
        }
    }
    let mut hits: Vec<DocumentHit<I>> =
        fused.into_iter().map(|(row, (level, score))| DocumentHit { row, level, score }).collect();
    hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| (b.level == DocumentLevel::Summary).cmp(&(a.level == DocumentLevel::Summary)))
            .then_with(|| a.row.cmp(&b.row))
    });
    hits
}

/// A reference of the ladder: a row's own key, a section of a document, or a document's full text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LadderRef<'a> {
    Row(&'a str),
    Section { document: &'a str, section: &'a str },
    FullText { document: &'a str },
}

/// A reference the ladder cannot open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidLadderRef;

const SECTION_PREFIX: &str = "doc-section:";
const FULL_TEXT_PREFIX: &str = "doc-text:";

/// Reads a reference: `doc-section:<document>:<section digits>`, `doc-text:<document>`, or a row's key.
/// The key itself is read by the spine as Memory's key.
pub fn parse_ladder_ref(reference: &str) -> Result<LadderRef<'_>, InvalidLadderRef> {
    if let Some(rest) = reference.strip_prefix(SECTION_PREFIX) {
        let (document, section) = rest.split_once(':').ok_or(InvalidLadderRef)?;
        if section.is_empty() || !section.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(InvalidLadderRef);
        }
        return Ok(LadderRef::Section { document, section });
    }
    if let Some(document) = reference.strip_prefix(FULL_TEXT_PREFIX) {
        return Ok(LadderRef::FullText { document });
    }
    Ok(LadderRef::Row(reference))
}

/// What the row a reference reaches is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LadderRow {
    /// A summary derived from an imported document.
    DerivedSummary,
    /// A summary row of another making (a session's, a scope's): not a rung.
    OtherSummary,
    Span,
    Document,
    Other,
}

/// The rung a reference opens on the row it reaches; any other pair is no rung.
pub fn rung_for(row: LadderRow, reference: LadderRef<'_>) -> Result<Rung, InvalidLadderRef> {
    match (row, reference) {
        (LadderRow::DerivedSummary, LadderRef::Row(_)) => Ok(Rung::Summary),
        (LadderRow::Span, LadderRef::Row(_)) => Ok(Rung::Span),
        (LadderRow::Document, LadderRef::Section { .. }) => Ok(Rung::Section),
        (LadderRow::Document, LadderRef::FullText { .. }) => Ok(Rung::FullText),
        (LadderRow::Document, LadderRef::Row(_)) => Ok(Rung::RawAsset),
        _ => Err(InvalidLadderRef),
    }
}

/// The reference a rung offers for the next: a summary its source, a span its section, a section its
/// document's full text, the full text the document itself; the raw asset none.
pub fn next_ladder_ref(rung: Rung, source: &str, section: &str) -> Option<String> {
    match rung {
        Rung::Summary => Some(source.to_owned()),
        Rung::Span => Some(format!("{SECTION_PREFIX}{source}:{section}")),
        Rung::Section => Some(format!("{FULL_TEXT_PREFIX}{source}")),
        Rung::FullText => Some(source.to_owned()),
        Rung::RawAsset => None,
    }
}

/// The text of one section: its spans' texts joined by a blank line; a section with no span is no rung.
pub fn section_text<'a, S: PartialEq>(
    spans: impl IntoIterator<Item = (S, &'a str)>,
    section: S,
) -> Result<String, InvalidLadderRef> {
    let texts: Vec<_> = spans
        .into_iter()
        .filter_map(|(of, text)| (of == section).then_some(text))
        .collect();
    if texts.is_empty() {
        return Err(InvalidLadderRef);
    }
    Ok(texts.join("\n\n"))
}

/// Open only the text the reader was given. Number the blocks as source import does
/// (`docs_semantic_segments`): the preamble is section zero and each heading opens a section.
/// Keep the original document untouched for the full-text rung.
pub(crate) fn document_text(
    reference: LadderRef<'_>,
    text: String,
) -> Result<(String, Option<String>), InvalidLadderRef> {
    let rung = rung_for(LadderRow::Document, reference)?;
    let LadderRef::Section { document, section } = reference else {
        return Ok((text, None));
    };
    let wanted: usize = section.parse().map_err(|_| InvalidLadderRef)?;
    let text = text
        .strip_prefix('\u{feff}')
        .unwrap_or(&text)
        .replace("\r\n", "\n");
    let blocks = text.split("\n\n").filter(|block| !block.trim().is_empty());
    let mut number = 0;
    let spans = blocks.map(|block| {
        number += usize::from(block.starts_with('#'));
        (number, block)
    });
    let spans = spans.take_while(|(number, _)| *number <= wanted);
    let words = section_text(spans, wanted)?;
    Ok((words, next_ladder_ref(rung, document, section)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_add_up_on_one_row_and_a_summary_wins_a_tie() {
        let lanes = [
            DocumentLane { level: DocumentLevel::Summary, by_vector: false, hits: &[1_u32, 2][..] },
            DocumentLane { level: DocumentLevel::Summary, by_vector: true, hits: &[2_u32][..] },
            DocumentLane { level: DocumentLevel::Span, by_vector: false, hits: &[3_u32][..] },
            DocumentLane { level: DocumentLevel::Span, by_vector: true, hits: &[4_u32][..] },
        ];
        let hits = fuse_document_lanes(&lanes, LaneWeights::default());
        assert_eq!(hits.iter().map(|hit| hit.row).collect::<Vec<_>>(), vec![2, 1, 3, 4]);
        assert!((hits[0].score - (1.1 / 62.0 + 1.4 / 61.0)).abs() < 1e-7);
        let equal = [
            DocumentLane { level: DocumentLevel::Span, by_vector: false, hits: &[7_u32][..] },
            DocumentLane { level: DocumentLevel::Summary, by_vector: false, hits: &[9_u32][..] },
        ];
        let weights = LaneWeights { summary_by_words: 1.0, ..LaneWeights::default() };
        assert_eq!(fuse_document_lanes(&equal, weights).iter().map(|hit| hit.row).collect::<Vec<_>>(), vec![9, 7]);
    }

    #[test]
    fn each_rung_opens_only_the_next() {
        let summary = rung_for(LadderRow::DerivedSummary, LadderRef::Row("s1")).expect("a rung");
        assert_eq!(summary, Rung::Summary);
        let source = next_ladder_ref(summary, "a1", "").expect("next");
        assert_eq!(source, "a1");
        assert_eq!(next_ladder_ref(Rung::Span, "doc1", "3").as_deref(), Some("doc-section:doc1:3"));
        let section = parse_ladder_ref("doc-section:doc1:3").expect("a reference");
        assert_eq!(section, LadderRef::Section { document: "doc1", section: "3" });
        assert_eq!(rung_for(LadderRow::Document, section), Ok(Rung::Section));
        assert_eq!(next_ladder_ref(Rung::Section, "doc1", "3").as_deref(), Some("doc-text:doc1"));
        assert_eq!(rung_for(LadderRow::Document, parse_ladder_ref("doc-text:doc1").expect("a reference")), Ok(Rung::FullText));
        assert_eq!(rung_for(LadderRow::Document, LadderRef::Row("doc1")), Ok(Rung::RawAsset));
        assert_eq!(next_ladder_ref(Rung::RawAsset, "doc1", ""), None);
    }

    #[test]
    fn a_reference_the_ladder_cannot_open_is_refused() {
        assert_eq!(parse_ladder_ref("doc-section:doc1:"), Err(InvalidLadderRef));
        assert_eq!(parse_ladder_ref("doc-section:doc1:3a"), Err(InvalidLadderRef));
        assert_eq!(parse_ladder_ref("doc-section:doc1"), Err(InvalidLadderRef));
        assert_eq!(rung_for(LadderRow::OtherSummary, LadderRef::Row("s")), Err(InvalidLadderRef));
        assert_eq!(rung_for(LadderRow::Span, LadderRef::FullText { document: "d" }), Err(InvalidLadderRef));
        assert_eq!(section_text([("1", "a"), ("2", "b")], "3"), Err(InvalidLadderRef));
        assert_eq!(section_text([("1", "a"), ("2", "b"), ("1", "c")], "1").as_deref(), Ok("a\n\nc"));
    }
}

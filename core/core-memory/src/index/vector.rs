//! The vector index: the text a vector is made from, the vector, its fill from a marker after the
//! write, and an exact scan by cosine similarity.
//!
//! The fill keeps ST-3 by two guards: the Gate clears the marker with the token it took (a newer
//! write of the row owes the work again and so changes the token), and the fill's batch expects
//! the text entry to be exactly the version it read (a newer write, a removal or a kind that no
//! longer has a vector changes or deletes it). Either one alone refuses a vector made from text
//! the row no longer holds.
//!
//! The search is an exact scan of every vector of the queried tables (TRIAL[memory-index-3]).

use crate::stored::Body;
use super::{IndexedRow, Narrowing, TABLE_TEXT, TABLE_VECTOR, decode_row_key, encode_row_key, words::scan_by_table};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::store::{Batch, Expected, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

use super::Embedder;

/// The purpose of a text's fingerprint: which text a vector was made from.
pub const PURPOSE_TEXT: Purpose = Purpose::new("memory.index.text");

/// The fingerprint of the text a vector is made from.
pub fn text_fingerprint(text: &str) -> Id {
    Id::of(PURPOSE_TEXT, &[text.as_bytes()])
}

// TRIAL[memory-index-4]: the index keeps a copy of the row's text for the fill after the write; an erase reaches it by the row key.
/// The text a vector is made from. The core cannot read a pack's row body, so the text the row
/// was indexed with is kept here until the fill (TRIAL[memory-index-4]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEntry {
    pub of: IndexedRow,
    pub text: String,
    pub fingerprint: Id,
}

/// The vector of one row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VectorEntry {
    pub of: IndexedRow,
    pub vector: Vec<f32>,
    /// The fingerprint of the text it was made from.
    pub text: Id,
    /// The embedding space it was made in ([`Embedder::space`]).
    pub space: Id,
}

/// The purpose of an embedding space's id.
pub const PURPOSE_SPACE: Purpose = Purpose::new("memory.index.space");

/// The space of an embedder that names none.
pub fn unnamed_space() -> Id {
    Id::of(PURPOSE_SPACE, &[])
}

// PORTED FROM crates/oneiron/src/store/pending_embedding.rs @ fc850abbb26
/// The explicit move of a change of embedding space: the vector work is owed again for every row
/// that has a text entry. Each fill then replaces a vector made in another space
/// ([`vector_fill`]); a vector already in the embedder's space owes nothing and its marker is
/// cleared. The old engine's marker token held the space's epoch for the same end: a marker or a
/// vector of an older space is never taken as current.
pub fn owe_vectors_again(view: &dyn View) -> Batch {
    view.scan(&TABLE_TEXT, b"").into_iter().fold(Batch::new(), |batch, (key, _)| batch.owe(super::WORK_VECTOR, key))
}

/// How many rows with a text entry have no vector of `space` yet: what is left of the backfill
/// after a change of embedding space ([`owe_vectors_again`]). The host serves a new space, by
/// naming it in its queries, only when this is 0: until then a search in the new space would miss
/// the rows not yet filled, and a search in the old space still finds the vectors not yet replaced.
pub fn vectors_owed_in(view: &dyn View, space: Id) -> usize {
    view.scan(&TABLE_TEXT, b"")
        .into_iter()
        .filter(|(key, _)| view.get(&vector_key(key)).and_then(|row| row.body::<VectorEntry>()).is_none_or(|have| have.space != space))
        .count()
}

/// The key of a row's text entry.
pub fn text_key(row: &[u8]) -> RowKey {
    RowKey::new(TABLE_TEXT, row)
}

/// The key of a row's vector entry.
pub fn vector_key(row: &[u8]) -> RowKey {
    RowKey::new(TABLE_VECTOR, row)
}

/// What a vector fill came to.
// TRIAL[memory-index-6]: the fixed fill_vector's None means both "clear the marker" and "keep it"; this says which.
#[derive(Clone, Debug, PartialEq)]
pub enum VectorFill {
    /// The batch that writes the vector entry. The Gate joins its clear of the marker.
    Filled(Batch),
    /// Nothing is owed: the row is gone, its kind no longer has a vector, the marker's key is not
    /// a row's, or the vector of this text is already there. The Gate clears the marker.
    NothingOwed,
    /// The embedder gave no usable vector (empty, or not all finite). The Gate keeps the marker
    /// for a later `tick`; the word index and the graph walk answer meanwhile.
    NoAnswer,
}

/// Fills the vector of one row from its marker's key. Reads the row's text entry, asks the
/// embedder, and gives the batch that writes the vector entry with the text entry's place,
/// written moment and level.
pub fn vector_fill(view: &dyn View, marker_key: &[u8], embedder: &dyn Embedder) -> VectorFill {
    let Some(row) = decode_row_key(marker_key) else { return VectorFill::NothingOwed };
    let encoded = encode_row_key(&row);
    let key = text_key(&encoded);
    let Some(text_row) = view.get(&key) else { return VectorFill::NothingOwed };
    let Some(text) = text_row.body::<TextEntry>() else { return VectorFill::NothingOwed };
    let space = embedder.space();
    if let Some(have) = view.get(&vector_key(&encoded)).and_then(|r| r.body::<VectorEntry>())
        && have.text == text.fingerprint
        && have.of == text.of
        && have.space == space
    {
        return VectorFill::NothingOwed;
    }
    let Some(vector) = embedder.embed(&text.text) else { return VectorFill::NoAnswer };
    if vector.is_empty() || !vector.iter().all(|x| x.is_finite()) {
        return VectorFill::NoAnswer;
    }
    let entry = VectorEntry { of: text.of.clone(), vector, text: text.fingerprint, space };
    let batch = Batch::new()
        .expect(key, Expected::Version(text_row.version()))
        .put(crate::stored::draft(vector_key(&encoded), TABLE_VECTOR, text.of.place, &entry));
    VectorFill::Filled(batch)
}

// TRIAL[memory-index-3]: an exact scan by cosine, not the old graph kernel (`crates/oneiron/src/hnsw/`), which is one graph for every reader and so cannot give the hits as if a hidden row did not exist.
/// Adds the cosine similarity to `wanted` of every admitted vector of `tables` that was made in
/// `space`, where it is above zero, to `scores`. Each row's similarity depends on its own vector
/// alone; a vector of another embedding space is never compared (two models' numbers share no
/// meaning, whatever their length).
pub(super) fn score(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    wanted: &[f32],
    space: Id,
    scores: &mut BTreeMap<RowKey, f64>,
) {
    // The one cosine of the workspace, prepared once for the query (`leaf_analyzer::distance`); a
    // vector of another length is as far as can be, and a similarity that is no number is above nothing.
    let prepared = leaf_analyzer::distance::PreparedCosine::new(wanted);
    for row in scan_by_table(view, &TABLE_VECTOR, &[], tables) {
        let Some(entry) = row.body::<VectorEntry>() else { continue };
        if entry.space != space || !narrowing.admits(view, &entry.of) {
            continue;
        }
        let similarity = f64::from(1.0 - prepared.distance(&entry.vector));
        if similarity > 0.0 {
            *scores.entry(entry.of.row).or_default() += similarity;
        }
    }
}

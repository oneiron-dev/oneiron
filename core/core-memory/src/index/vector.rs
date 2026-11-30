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

use super::{IndexedRow, Narrowing, TABLE_TEXT, TABLE_VECTOR, decode_row_key, encode_row_key, words::scan_by_table};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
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
    let Some(text) = text_row.read::<TextEntry>() else { return VectorFill::NothingOwed };
    if let Some(have) = view.get(&vector_key(&encoded)).and_then(|r| r.read::<VectorEntry>())
        && have.text == text.fingerprint
        && have.of == text.of
    {
        return VectorFill::NothingOwed;
    }
    let Some(vector) = embedder.embed(&text.text) else { return VectorFill::NoAnswer };
    if vector.is_empty() || !vector.iter().all(|x| x.is_finite()) {
        return VectorFill::NoAnswer;
    }
    let entry = VectorEntry { of: text.of.clone(), vector, text: text.fingerprint };
    let batch = Batch::new()
        .expect(key, Expected::Version(text_row.version()))
        .put(Draft::of(vector_key(&encoded), TABLE_VECTOR, text.of.place, &entry));
    VectorFill::Filled(batch)
}

/// The cosine similarity of two vectors. `None` when their lengths differ or one has no length.
pub fn cosine(a: &[f32], b: &[f32]) -> Option<f64> {
    if a.len() != b.len() || a.is_empty() {
        return None;
    }
    let (mut dot, mut aa, mut bb) = (0f64, 0f64, 0f64);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (f64::from(*x), f64::from(*y));
        dot += x * y;
        aa += x * x;
        bb += y * y;
    }
    if aa == 0.0 || bb == 0.0 {
        return None;
    }
    let c = dot / (aa.sqrt() * bb.sqrt());
    c.is_finite().then_some(c)
}

// TRIAL[memory-index-3]: an exact scan by cosine, not today's graph kernel (src/hnsw/), which cannot give the hits as if a hidden row did not exist.
/// Adds the cosine similarity to `wanted` of every admitted vector of `tables`, where it is above
/// zero, to `scores`. Each row's similarity depends on its own vector alone.
pub(super) fn score(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    wanted: &[f32],
    scores: &mut BTreeMap<RowKey, f64>,
) {
    for row in scan_by_table(view, &TABLE_VECTOR, &[], tables) {
        let Some(entry) = row.read::<VectorEntry>() else { continue };
        if !narrowing.admits(&entry.of) {
            continue;
        }
        if let Some(similarity) = cosine(wanted, &entry.vector)
            && similarity > 0.0
        {
            *scores.entry(entry.of.row).or_default() += similarity;
        }
    }
}

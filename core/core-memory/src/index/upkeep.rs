//! The upkeep of the indexes: the one builder of index changes. It reads the old entries through
//! the view and gives one batch.
//!
//! Every index row it reads is expected unchanged when the batch is applied (an `Expectation`
//! per row, `Absent` when it was not there), so a batch built on a moment that a newer commit has
//! passed is refused as stale (GA-6) and never leaves an entry behind.
//!
//! Fourth pass (gate-j7c-1): it reads only rows of the rows it is given (their lists and
//! vectors), never a row every writer of a place shares. The count of a partition is no longer a
//! shared row: each word document IS the count of its one row, and a search sums the documents
//! its reader may see (`words::corpus`). So two writers who see different windows of one place
//! never expect the same row, and no refusal tells a writer that a row it may not see exists.

use crate::stored::Body;
use super::{DocumentHeadSummary, TABLE_DOC_HEAD, doc_head_key};
use super::graph::{EdgeEntry, edge_key, edges_of};
use super::vector::{
    self, TextEntry, VECTOR_PARTITION_TAG, text_fingerprint, text_key, vector_key,
    vector_partition_key,
};
use super::vector_index::partition_legacy_into;
use super::vector_codec::VectorRow;
use super::vector_rows::node_gone;
use super::words::{channel_terms, document_key, posting_key, term_id};
use core_rows::words::Counted;
use super::order::{OrderEntries, TABLE_ORDER, TABLE_ORDER_ROW, order_keys};
use super::{INDEX_PREFIX, IndexDoc, IndexedRow, TABLE_EDGE, TABLE_ROW, TABLE_TEXT, WORK_VECTOR, encode_row_key};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::store::{Batch, Expectation, Expected, Indexed, RowKey, View, Want};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The per-row list: what was indexed for one row, so that every entry of it is reached from the
/// row key alone, and every count it added is taken back, on a machine that knows nothing else of
/// the row (ME-8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowEntries {
    pub of: IndexedRow,
    /// The fingerprints of the terms it has a posting under, in the order of the terms. Not the
    /// terms themselves: the list is not one more copy of the row's words.
    pub terms: Vec<Id>,
    /// Its length in the word index, when it is a word document (and so counted in its partition).
    pub length: Option<u32>,
    /// Its edges `(from, to)`, each kept under both nodes.
    pub edges: Vec<(Id, Id)>,
    /// True when it has a text entry (and so may have a vector).
    pub text: bool,
    /// The row's words: the length of its text and how often each of `terms` stands in it, by channel. The postings
    /// and the word document follow from this list and are written nowhere: the Store gives them to every reader as
    /// rows. `None`: the row has no words here, or its list was written before a list held them, when each posting was
    /// a row of its own.
    // Written LAST, and read as absent where the body ends before it: a list of before reads as it did.
    #[serde(deserialize_with = "core_rows::words::counted_or_none")]
    pub counted: Option<Counted>,
}

/// The index changes of one batch, for any number of rows.
// TRIAL[memory-index-1]: built beside the fixed per-row entries_for/remove_entries, which cannot share a count across rows of one batch.
pub struct Upkeep<'v> {
    view: &'v dyn View,
    batch: Batch,
    expected: BTreeSet<RowKey>,
    /// Per encoded row key: whether the view has a list, and the list as it stands now.
    lists: BTreeMap<Vec<u8>, (bool, Option<RowEntries>)>,
    vectors: BTreeMap<Vec<u8>, Option<VectorRow>>,
    /// All graph nodes to take out, read from the primary, never from the graph.
    gone_nodes: BTreeMap<Vec<u8>, Vec<Id>>,
    /// Row hole-list-index: per encoded row key, whether the view has its order list, and the list as it stands now.
    orders: BTreeMap<Vec<u8>, (bool, Option<OrderEntries>)>,
}

impl<'v> Upkeep<'v> {
    pub fn new(view: &'v dyn View) -> Upkeep<'v> {
        Upkeep {
            view,
            batch: Batch::new(),
            expected: BTreeSet::new(),
            lists: BTreeMap::new(),
            vectors: BTreeMap::new(),
            gone_nodes: BTreeMap::new(),
            orders: BTreeMap::new(),
        }
    }

    /// Reads an index row through the view, and expects it unchanged at the apply.
    fn read_row(&mut self, key: &RowKey) -> Option<core_rows::store::Row> {
        let row = self.view.get(key);
        if self.expected.insert(key.clone()) {
            let is = match &row {
                Some(r) => Expected::Version(r.version()),
                None => Expected::Absent,
            };
            self.batch.expects.push(Expectation { key: key.clone(), is });
        }
        row
    }

    fn read<T: Serialize + DeserializeOwned>(&mut self, key: &RowKey) -> Option<T> {
        self.read_row(key)?.body()
    }

    fn list_now(&mut self, row: &[u8]) -> Option<RowEntries> {
        if let Some((_, now)) = self.lists.get(row) {
            return now.clone();
        }
        let found: Option<RowEntries> = self.read(&RowKey::new(TABLE_ROW, row));
        self.lists.insert(row.to_vec(), (found.is_some(), found.clone()));
        found
    }

    fn order_now(&mut self, row: &[u8]) -> Option<OrderEntries> {
        if let Some((_, now)) = self.orders.get(row) {
            return now.clone();
        }
        let found: Option<OrderEntries> = self.read(&RowKey::new(TABLE_ORDER_ROW, row));
        self.orders.insert(row.to_vec(), (found.is_some(), found.clone()));
        found
    }

    /// Takes the order entries of a row out (row hole-list-index).
    fn remove_order(&mut self, encoded: &[u8]) {
        if let Some(old) = self.order_now(encoded) {
            for key in old.keys {
                self.delete(RowKey::new(TABLE_ORDER, key));
            }
            if let Some(entry) = self.orders.get_mut(encoded) {
                entry.1 = None;
            }
        }
    }

    /// Files a row in the order of its place by time (row hole-list-index), in place of its earlier entries: for a
    /// row whose kind enters no shared index (an entity's other entries are made by [`Upkeep::index`]).
    pub fn order(&mut self, doc: &IndexDoc) -> &mut Self {
        let encoded = encode_row_key(&doc.row);
        self.remove_order(&encoded);
        self.put_order(doc, &encoded);
        self
    }

    fn put_order(&mut self, doc: &IndexDoc, encoded: &[u8]) {
        let keys = order_keys(doc);
        if keys.is_empty() {
            return;
        }
        let of = IndexedRow::of(doc);
        for key in &keys {
            self.put(RowKey::new(TABLE_ORDER, key.clone()), &TABLE_ORDER, &of, &of);
        }
        let present = self.orders.get(encoded).is_some_and(|(present, _)| *present);
        self.orders.insert(encoded.to_vec(), (present, Some(OrderEntries { of, keys })));
    }

    /// File the head beside the order. Both are serialized by the expectation on
    /// TABLE_ORDER_ROW; a pack never needs to read the private head to replace it.
    pub(crate) fn refresh_head(&mut self, after: &dyn View, row: &RowKey) {
        if !super::order_kept() || row.table != crate::TABLE_ENTITY {
            return;
        }
        let Some(id) = Id::from_stored(&row.key).map(crate::EntityId) else {
            return;
        };
        let key = doc_head_key(id);
        if let Some(head) = DocumentHeadSummary::from_view(after, id) {
            self.order_now(&key.key);
            self.put(key, &TABLE_DOC_HEAD, &head.of, &head);
        } else if self.view.get(&key).is_some()
            || self
                .batch
                .wants
                .iter()
                .any(|w| matches!(w, Want::Put(d) if d.key == key))
        {
            self.order_now(&key.key);
            self.delete(key);
        }
    }

    pub(crate) fn remove_head(&mut self, row: &RowKey) {
        if let Some(id) = super::document_head_owner(row) {
            let key = doc_head_key(id);
            if self.order_now(&key.key).is_some() || self.view.get(&key).is_some() {
                self.delete(key);
            }
        }
    }

    fn vector_now(&mut self, row: &[u8]) -> Option<VectorRow> {
        if let Some(now) = self.vectors.get(row) {
            return now.clone();
        }
        let found = self.read_row(&vector_key(row)).as_ref().and_then(VectorRow::read);
        self.vectors.insert(row.to_vec(), found.clone());
        found
    }

    fn put<T: Serialize>(&mut self, key: RowKey, kind: &Name, of: &IndexedRow, body: &T) {
        self.batch.wants.push(Want::Put(crate::stored::draft(key, kind.clone(), of.place, body)));
    }

    fn delete(&mut self, key: RowKey) {
        self.batch.wants.push(Want::Delete(key));
    }

    /// Takes every index entry of `row` out, its word document (its count) included (ME-8). A row
    /// with no entries gives no change (ME-10).
    pub fn remove(&mut self, row: &RowKey) -> &mut Self {
        let encoded = encode_row_key(row);
        self.remove_head(row);
        self.remove_order(&encoded);
        let list = self.list_now(&encoded);
        let had_text = list.as_ref().is_some_and(|l| l.text);
        if let Some(list) = list {
            // A list that holds the words takes its postings and its word document with it; one of before names them.
            if list.counted.is_none() {
                for term in &list.terms {
                    self.delete(posting_key(term, &encoded));
                }
                if list.length.is_some() {
                    self.delete(document_key(&list.of, &encoded));
                }
            }
            for (from, to) in &list.edges {
                self.delete(edge_key(from, to, true, &encoded));
                self.delete(edge_key(to, from, false, &encoded));
            }
            if let Some(entry) = self.lists.get_mut(&encoded) {
                entry.1 = None;
            }
        }
        if had_text {
            self.delete(text_key(&encoded));
        }
        // A vector may have arrived from another machine without a list here: delete it too. The
        // vector is expected as read (absent or at its version), so a fill that lands after this
        // view, writing a vector and a node of a space this batch does not know, refuses the
        // batch as stale; built again, it takes both out (the notes, cw5-3).
        let vector = self.vector_now(&encoded);
        if had_text || vector.is_some() {
            self.delete(vector_key(&encoded));
        }
        // The node goes by its key, whatever the view shows of the graph: a pack's body sees its
        // vector and never a node (cw4-1).
        if let Some(vector) = vector {
            let mut spaces = Vec::new();
            for (space, place) in vector.partitions() {
                self.delete(vector_partition_key(&space, &place, &encoded));
                spaces.push(space);
            }
            self.gone_nodes.insert(encoded.clone(), spaces);
        }
        self.vectors.insert(encoded, None);
        self
    }

    /// Indexes one written row as its kind declares, in place of the entries of its earlier version.
    pub fn index(&mut self, doc: &IndexDoc, indexed: &Indexed) -> &mut Self {
        self.index_with_words(doc, indexed, doc.text.as_deref())
    }

    /// Use `words` for postings, keeping the document's own text for the vector.
    pub(crate) fn index_with_words(
        &mut self,
        doc: &IndexDoc,
        indexed: &Indexed,
        words: Option<&str>,
    ) -> &mut Self {
        if doc.row.table.is_under(&INDEX_PREFIX) {
            return self;
        }
        let encoded = encode_row_key(&doc.row);
        let text = doc.text.as_deref();
        let fingerprint = if indexed.vector { text.map(text_fingerprint) } else { None };
        // A vector of the same text is kept (rewritten with this version's place, moment and
        // level), so a write that does not change the text owes no new fill.
        let kept = match fingerprint {
            Some(fp) => self.vector_now(&encoded).filter(|v| v.text == fp),
            None => None,
        };
        self.remove(&doc.row);

        let of = IndexedRow::of(doc);
        let mut list = RowEntries { of: of.clone(), terms: Vec::new(), length: None, edges: Vec::new(), text: false, counted: None };
        if indexed.words
            && let Some(text) = words
        {
            let (terms, length) = channel_terms(text);
            // TRIAL[memory-25]: the list is the count of its one row; no shared count row is written or read (gate-j7c-1).
            list.terms.extend(terms.keys().map(|term| term_id(term)));
            list.counted = Some(Counted { length, frequency: terms.into_values().collect() });
            list.length = Some(length.iter().fold(0u32, |a, b| a.saturating_add(*b)));
        }
        if let (Some(fingerprint), Some(text)) = (fingerprint, text) {
            let entry = TextEntry { of: of.clone(), text: text.to_string(), fingerprint };
            self.put(text_key(&encoded), &TABLE_TEXT, &of, &entry);
            list.text = true;
            match kept {
                Some(mut entry) => {
                    // Resolve the old extra keys once, at finish, even if this
                    // row changes place several times within the batch.
                    entry.of = of.clone();
                    self.gone_nodes.remove(&encoded);
                    self.vectors.insert(encoded.clone(), Some(entry));
                }
                None => self.batch.wants.push(Want::Owe { work: WORK_VECTOR, key: encoded.clone() }),
            }
        }
        if indexed.graph {
            for ((from, to), weight) in edges_of(&doc.edges) {
                let out = EdgeEntry { of: of.clone(), node: from, other: to, weight, outward: true };
                self.put(edge_key(&from, &to, true, &encoded), &TABLE_EDGE, &of, &out);
                let inward = EdgeEntry { of: of.clone(), node: to, other: from, weight, outward: false };
                self.put(edge_key(&to, &from, false, &encoded), &TABLE_EDGE, &of, &inward);
                list.edges.push((from, to));
            }
        }
        self.put_order(doc, &encoded);
        let any = list.length.is_some() || list.text || !list.edges.is_empty();
        let present = self.lists.get(&encoded).is_some_and(|(present, _)| *present);
        self.lists.insert(encoded, (present, any.then_some(list)));
        self
    }

    /// Owes the entries of a stored row whose kind is not at hand: the marker [`super::WORK_INDEX_OWED`], which the
    /// tick drains with the kinds in force (`crate::index_arrived`).
    pub(crate) fn owe(&mut self, row: &RowKey) {
        self.batch.wants.push(Want::Owe { work: super::WORK_INDEX_OWED, key: encode_row_key(row) });
    }

    /// Refile all surviving vectors with the new admission metadata. Keep the
    /// encoding and every component bit, even on a legacy row.
    fn keep_vectors(&mut self) {
        let vectors = std::mem::take(&mut self.vectors);
        if vectors.values().all(Option::is_none) {
            return;
        }
        // Decide once for the whole batch. An edit must not switch legacy
        // searches to the partition range unless we can file every vector.
        let partitioned = vector::has_partition(self.view, &[VECTOR_PARTITION_TAG]);
        let migrate = !partitioned && vectors.values().flatten().any(|v| !v.extras.is_empty());
        for (encoded, primary) in vectors {
            let Some(primary) = primary else { continue };
            if partitioned || migrate {
                self.keep_partitioned(&encoded, primary);
            } else {
                // A first fill can create the partitions scheduled for deletion
                // without changing the primary. Guard their pre-move keys.
                if let Some(held) = self
                    .view
                    .get(&vector_key(&encoded))
                    .and_then(|r| VectorRow::read(&r))
                {
                    for (space, place) in held.partitions() {
                        self.read_row(&vector_partition_key(&space, &place, &encoded));
                    }
                }
                self.batch.wants.push(Want::Put(primary.primary(&encoded)));
            }
        }
        if migrate {
            partition_legacy_into(self.view, &mut self.batch, None, true);
        }
    }

    fn keep_partitioned(&mut self, encoded: &[u8], mut primary: VectorRow) {
        for (space, place) in std::mem::take(&mut primary.extras) {
            let key = vector_partition_key(&space, &place, encoded);
            let stored = self.read_row(&key);
            if let Some(mut extra) = stored.as_ref().and_then(VectorRow::read)
                && extra.space == space && extra.of.row == primary.of.row && extra.text == primary.text
            {
                extra.of = primary.of.clone();
                primary.extras.insert(space, extra.of.place);
                self.batch.wants.push(Want::Put(extra.partition(encoded)));
            } else {
                self.batch.wants.push(node_gone(&space, encoded));
            }
        }
        primary.write_primary(encoded, &mut self.batch);
    }

    /// The batch: the entries' deletes and puts in the order they were made, then the per-row
    /// lists as they stand at the end.
    pub fn finish(mut self) -> Batch {
        for (row, (present, now)) in std::mem::take(&mut self.lists) {
            let key = RowKey::new(TABLE_ROW, row);
            match now {
                Some(list) => {
                    let of = list.of.clone();
                    self.put(key, &TABLE_ROW, &of, &list);
                }
                None if present => self.delete(key),
                None => {}
            }
        }
        for (row, (present, now)) in std::mem::take(&mut self.orders) {
            let key = RowKey::new(TABLE_ORDER_ROW, row);
            match now {
                Some(list) => {
                    let of = list.of.clone();
                    self.put(key, &TABLE_ORDER_ROW, &of, &list);
                }
                None if present => self.delete(key),
                None => {}
            }
        }
        // The vector graph: the node of every vector this batch takes out goes by its key. No list
        // is read or expected; the fill mends the lists that name it.
        for (row, spaces) in std::mem::take(&mut self.gone_nodes) {
            for space in spaces {
                self.batch.wants.push(node_gone(&space, &row));
            }
        }
        self.keep_vectors();
        // Need CASE-INDEX-STRIKE: ONE step at each key, the last. A row indexed again takes its entries out and puts
        // them back at the same keys (its postings, its word document); the Store keeps the later step, so the
        // earlier one changes nothing, and the Gate takes no move whose own steps differ at one key.
        let key_of = |want: &Want| match want {
            Want::Put(draft) => Some(draft.key.clone()),
            Want::Delete(key) => Some(key.clone()),
            Want::Owe { .. } => None,
        };
        let last: BTreeMap<RowKey, usize> = self.batch.wants.iter().enumerate().filter_map(|(at, want)| key_of(want).map(|key| (key, at))).collect();
        let wants = std::mem::take(&mut self.batch.wants);
        self.batch.wants = wants.into_iter().enumerate().filter(|(at, want)| key_of(want).is_none_or(|key| last.get(&key) == Some(at))).map(|(_, want)| want).collect();
        self.batch
    }
}

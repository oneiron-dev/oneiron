//! The join of Memory's rows and its index kernels (second pass): what the index is told of each
//! of Memory's shapes, in one place, for a row being written and for a row already stored (one
//! that arrived from another machine, came back from an archive, or was restored from Memory's
//! own archive mark).
//!
//! One rule holds every entry to the scoped read: an entry admits a reader only where
//! `crate::read::read_row` would show the row. So the index holds only rows that are shown (no
//! archived, deleted, erasing or sealed row), each entry carries the moment of the row's stamp,
//! and the marks of every source of the words indexed. Then `index::search` narrows exactly, and
//! `crate::plain_search` may hand it the cut.

use crate::stored::Body;
use crate::index::{IndexDoc, RowEntries, TABLE_ORDER_ROW, TABLE_ROW, Upkeep, encode_row_key};
use crate::life::{ApprovalState, PresenceState};
use crate::lineage::{Lineage, SourceMark, canonical_marks, lineage_carried};
use crate::marks::presence;
use crate::moves::splice;
use crate::shapes::{
    ClaimBody, DocumentEdit, EdgeBody, RecordBody, TABLE_CLAIM, TABLE_DOCUMENT, TABLE_EDGE,
    TABLE_RECORD, WriteContext, entity_key,
};
use crate::{EntityBody, EntityId, TABLE_ENTITY};
use core_base::fingerprint::Id;
use core_base::register::{Name, Register};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Indexed, KindDecl, Row, RowKey, View};
use std::collections::BTreeSet;

/// True when a row of this kind enters the shared index: its kind declares something indexed and is not held. A
/// held row (`ReaderRule::Holders`) enters none: an entry is judged by the marks it carries, which name no holder,
/// and its words would move every other reader's counts and scores. The ONE test of it, for a row being written
/// ([`index_into`]), a row already stored ([`index_arrived`]: arrived, back from an archive, restored) and a way in
/// that owes entries (Replica's `owes_index`).
// CHOICE[cw-c-personband-1]: a held row enters no shared index; its own reader finds it by a read, never by a search.
pub fn enters_shared_index(kind: &KindDecl) -> bool {
    (kind.indexed.words || kind.indexed.vector || kind.indexed.graph) && !matches!(kind.readers, core_rows::store::ReaderRule::Holders)
}

/// Joins one row onto the batch's upkeep when it enters the shared index ([`enters_shared_index`]).
pub(crate) fn index_into(
    ix: &mut Upkeep<'_>,
    kind: &KindDecl,
    doc: &IndexDoc,
    words: Option<&str>,
) {
    if enters_shared_index(kind) {
        index_doc(ix, doc, &kind.indexed, words);
    } else {
        // Row hole-list-index: every entity is filed in the order by time; no view gives a body an entry of a held
        // row, and Memory reads each row an entry names back through the reader's view.
        ix.order(doc);
    }
}

/// The Gate verifies a record's or claim's vector text against its live body text
/// (`RecordBody::text` / `ClaimBody::value`). Extra word-index text (allowlisted record fields,
/// claim predicates) belongs to the word index, not to the text sent to the embedder.
fn index_doc(ix: &mut Upkeep<'_>, doc: &IndexDoc, indexed: &Indexed, words: Option<&str>) {
    if let Some(words) = words {
        ix.index_with_words(doc, indexed, Some(words));
    } else {
        ix.index(doc, indexed);
    }
}

/// What a row of a kind was indexed with, read from its per-row list: the words when it has a
/// word document, the vector when it has a text entry, the graph when it has edges. `None` when
/// nothing of it is indexed.
fn indexed_before(view: &dyn View, key: &RowKey) -> Option<Indexed> {
    let list: RowEntries = view.get(&RowKey::new(TABLE_ROW, encode_row_key(key)))?.body()?;
    Some(Indexed { words: list.length.is_some(), vector: list.text, graph: !list.edges.is_empty() })
}

/// Rewrites the entries of a row that is rewritten in place (a claim's close): the same text and
/// the same parts of the index as before, under the new moment its stamp will carry. Without it
/// the entries would keep the old moment, and a reader whose window ends between the two would be
/// counted a row the read does not show.
pub(crate) fn reindex_in_place(
    view: &dyn View,
    ix: &mut Upkeep<'_>,
    doc: &IndexDoc,
    predicate: &Name,
) {
    if let Some(indexed) = indexed_before(view, &doc.row) {
        let words = doc
            .text
            .as_deref()
            .map(|value| claim_text(predicate.as_str(), value));
        index_doc(ix, doc, &indexed, words.as_deref());
    }
}

/// The vault as it reads once a batch has taken some rows out: the view without them, each under a mark that keeps
/// it out, as the batch writes one for every row it takes out (a delete's or an erase's). So a document folds as it
/// will read after the commit: an old-door edit that goes stays a link of the head's line, and the operations made on
/// it keep their words in the entry this batch writes (the fourth reading of the text layer, MED).
struct Without<'a> {
    view: &'a dyn View,
    gone: &'a BTreeSet<RowKey>,
}

impl Without<'_> {
    /// The mark a row the batch takes out reads under until the batch's own mark lands.
    fn kept_out(&self, row: &RowKey) -> Option<Row> {
        let was = self.view.get(row)?;
        let mark = crate::marks::Mark::Deleted { at: Moment(0), by_retention: false, parts: Vec::new(), kind: None };
        Some(Row::new(crate::shapes::KIND_DELETE_MARK, was.place, was.stamp, crate::stored::bytes(&mark)))
    }
}

impl View for Without<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        if self.gone.contains(key) {
            return None;
        }
        let marked = crate::keys::row_of_mark_key(key).filter(|row| self.gone.contains(row));
        marked.and_then(|row| self.kept_out(&row)).or_else(|| self.view.get(key))
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut rows: std::collections::BTreeMap<Vec<u8>, Row> = self.view.scan(table, prefix).into_iter().filter(|(key, _)| !self.gone.contains(&RowKey::new(table.clone(), key.clone()))).collect();
        for row in self.gone {
            let mark = crate::marks::mark_key_of(row);
            if mark.table == *table && mark.key.starts_with(prefix) && let Some(kept) = self.kept_out(row) {
                rows.insert(mark.key, kept);
            }
        }
        rows.into_iter().collect()
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
}

/// Builds again, under the batch's upkeep, the index entry of every entity that LOSES an edit of its document and
/// stays (`gone`: the rows the batch takes out or empties; a delete, an erase, or either as it arrives). An edit has
/// no entry of its own: its words are in its entity's entry (the postings, and the whole text beside the vector),
/// so without this the words of an erased edit would be found, and kept, until the entity is written again (ME-8).
/// The entry is made from the document as it reads without those edits, with the parts of the index it had. An
/// entity with NO entry (it went when an edit was sealed) is owed one once no edit that stays is sealed, so that
/// a sealed edit that goes does not leave its entity out of the index for good. An entity that is itself going is
/// left alone, and so is an edit that no longer reads (a second commit of the same erase, a mark heard twice:
/// nothing changes).
pub(crate) fn reindex_entities_losing_edits(view: &dyn View, ix: &mut Upkeep<'_>, gone: &[RowKey]) {
    let gone: BTreeSet<RowKey> = gone.iter().cloned().collect();
    let entities: BTreeSet<EntityId> = gone.iter().filter_map(|key| document_row_entity(view, key)).filter(|entity| !gone.contains(&entity_key(*entity))).collect();
    let left = Without { view, gone: &gone };
    for id in entities {
        let entity = entity_key(id);
        // No entry: an edit of the document was sealed, which took the entry out, or the kind indexes nothing. The
        // kind is not at hand here, so the entry is owed, and the tick builds it as the kind declares. While
        // another edit that stays is sealed, the entity stays out as that seal left it: nothing is owed.
        let Some(indexed) = indexed_before(view, &entity) else {
            if !crate::moves::document_rows(&left, id).iter().any(|(edit, _)| lineage_carried(view, edit).sealed.is_some()) {
                ix.owe(&entity);
            }
            ix.remove_head(&entity);
            continue;
        };
        match stored_doc(&left, &entity) {
            Some((_, doc, _)) => {
                ix.index(&doc, &indexed);
                ix.refresh_head(&left, &entity);
            }
            None => {
                ix.remove(&entity);
            }
        };
    }
}

/// What the word index is told of an entity: its label, its fields and its document, with an
/// edit not yet stored spliced in, and of a `laid_out` document the text of every block of its head.
pub(crate) fn entity_text(view: &dyn View, entity: EntityId, body: &EntityBody, pending: Option<&DocumentEdit>, laid_out: bool) -> String {
    let mut doc = crate::moves::document_text(view, entity);
    if let Some(e) = pending {
        doc = splice(&doc, e.offset, e.remove, &e.insert);
    }
    let blocks = laid_out.then(|| crate::layout_ops::head_words(view, entity)).unwrap_or_default();
    entity_words(body, std::iter::once(doc).chain(blocks))
}

/// The words of an entity's index entry, both when indexing and when checking a live entry.
/// A Project's symbol is display only, never a way to find the Project.
pub fn entity_words(body: &EntityBody, texts: impl IntoIterator<Item = String>) -> String {
    use core_rows::memory::{FIELD_SYMBOL, KIND_PROJECT};
    let mut parts = vec![body.label.clone()];
    for (key, value) in &body.fields {
        if key != FIELD_SYMBOL || body.kind != KIND_PROJECT {
            parts.push(value.clone());
        }
    }
    parts.extend(texts.into_iter().filter(|text| !text.is_empty()));
    parts.join(" ")
}

/// Human-visible identity fields of [`RecordBody::fields`] indexed into `TABLE_POSTING`.
/// Non-allowlisted keys (such as `metadata`, `turn`, or compressed blobs) are never indexed.
pub const RECORD_INDEXED_FIELDS: &[&str] = &[
    "title",
    "label",
    "name",
    "doc_id",
    "qualified_id",
    "doc_kind",
    "project",
    "world",
    "status",
];

/// The words of a record's word-index entry, shared by write-time indexing and arrival/restore
/// reindexing: `body.text` plus non-empty values for keys in [`RECORD_INDEXED_FIELDS`] only,
/// in deterministic order, whitespace-separated.
pub fn record_words(body: &RecordBody) -> String {
    let mut parts: Vec<&str> = Vec::with_capacity(1 + RECORD_INDEXED_FIELDS.len());
    if !body.text.trim().is_empty() {
        parts.push(body.text.as_str());
    }
    for &field in RECORD_INDEXED_FIELDS {
        if let Some(value) = body.fields.get(field) {
            let value = value.trim();
            if !value.is_empty() {
                parts.push(value);
            }
        }
    }
    parts.join(" ")
}

/// What the word index is told of a claim: its predicate (plus its dotted, underscored or
/// colon-separated parts where a predicate joins words without spaces, since UAX #29 keeps
/// `a.b`, `a_b` and `a:b` as one token) and its value.
pub(crate) fn claim_text(predicate: &str, value: &str) -> String {
    let mut parts = Vec::new();
    if !predicate.is_empty() {
        parts.push(predicate);
        let pieces = predicate
            .split(|c: char| !c.is_alphanumeric() && !matches!(c, '.' | '_' | ':'));
        for piece in pieces {
            let segments: Vec<&str> = piece
                .split(['.', '_', ':'])
                .filter(|s| !s.is_empty())
                .collect();
            if segments.len() > 1 {
                parts.extend(segments);
            }
        }
    }
    if !value.is_empty() {
        parts.push(value);
    }
    parts.join(" ")
}

/// The marks of one lineage as an index entry carries them: a sealed lineage admits no one.
fn lineage_marks(lineage: &Lineage) -> Vec<SourceMark> {
    let mut marks = lineage.marks();
    if lineage.sealed.is_some() {
        marks.push(SourceMark::Unknown);
    }
    marks
}

/// An edit about to be stored with an entity's new index entry: where it sits, the moment its
/// stamp will carry, and its lineage.
pub(crate) struct PendingEdit<'a> {
    pub place: Place,
    pub at: Moment,
    pub lineage: &'a Lineage,
}

/// The marks an entity's index entry carries. Its indexed text holds its document, and the read
/// of the document admits a reader only where every edit and every edit's source does
/// (`crate::read_document`); so besides the entity's own lineage, each edit counts as a source,
/// at its own place, moment and the entity's level, with its lineage's marks.
// TRIAL[memory-17]: a reader who may see an entity but not one edit of its document finds the entity by no word, its label included.
pub(crate) fn entity_sources(view: &dyn View, entity: EntityId, level: u8, own: &Lineage, pending: Option<PendingEdit<'_>>) -> Vec<SourceMark> {
    let rows = crate::moves::document_rows(view, entity);
    sources_of_rows(view, &rows, level, own, pending)
}

fn sources_of_rows(
    view: &dyn View,
    rows: &[(RowKey, Row)],
    level: u8,
    own: &Lineage,
    pending: Option<PendingEdit<'_>>,
) -> Vec<SourceMark> {
    let mut marks = lineage_marks(own);
    for (key, row) in rows {
        marks.push(SourceMark::Seen { place: row.place, written: row.stamp.when, level });
        marks.extend(lineage_marks(&lineage_carried(view, key)));
    }
    if let Some(p) = pending {
        marks.push(SourceMark::Seen { place: p.place, written: p.at, level });
        marks.extend(lineage_marks(p.lineage));
    }
    canonical_marks(marks)
}

/// The order and reader marks of a stored entity. Reuse the document rows for the edit time,
/// the source marks and, when indexing words, the decision to include layout blocks.
fn stored_entity_order(
    view: &dyn View,
    doc: &mut IndexDoc,
    row: &Row,
    id: EntityId,
    body: &EntityBody,
    lineage: &Lineage,
) -> bool {
    let rows = crate::moves::document_rows(view, id);
    doc.level = body.level;
    doc.edited = rows.iter().map(|(_, row)| row.stamp.when).max();
    doc.sources = sources_of_rows(view, &rows, body.level, lineage, None);
    doc.facets = crate::index::facets_of(body);
    let held = crate::holders::is_held(view, &doc.row);
    crate::index::file_held_by_writer(doc, &row.kind, held, &row.stamp.who);
    rows.iter().any(|(key, _)| crate::layout_ops::layout_op_of_key(key).is_some())
}

/// The archive mark is still present in this view, so `stored_doc` cannot be used. Only
/// entities have time entries. No text or kind declaration is needed to rebuild them.
pub(crate) fn order_doc_for_restore(view: &dyn View, key: &RowKey) -> Option<IndexDoc> {
    if key.table != TABLE_ENTITY
        || !crate::index::order_kept()
        || crate::marks::mark_of(view, key).is_some_and(|mark| mark.keeps_out())
    {
        return None;
    }
    let row = view.get(key)?;
    let body = row.body::<EntityBody>()?;
    let id = EntityId(Id::from_stored(&key.key)?);
    let mut doc = IndexDoc::new(key.clone(), row.place, row.stamp.when, body.level);
    stored_entity_order(view, &mut doc, &row, id, &body, &lineage_carried(view, key));
    Some(doc)
}

/// What the index is told of a row of Memory that is stored here and shown, with the name of its
/// kind and, when its word-index text differs from its vector text (records with allowlisted
/// fields, claims with predicates), the word-index text. `None` for a row that is not shown
/// (archived, deleted, erasing, sealed), an unapproved claim, or a row of a pack's own table
/// whose body Memory cannot read.
pub(crate) fn stored_doc(view: &dyn View, key: &RowKey) -> Option<(Name, IndexDoc, Option<String>)> {
    let row = view.get(key)?;
    if presence(view, key) != Some(PresenceState::Shown) {
        return None;
    }
    let lineage = lineage_carried(view, key);
    let mut doc = IndexDoc::new(key.clone(), row.place, row.stamp.when, 0);
    doc.sources = lineage_marks(&lineage);
    let mut words = None;
    let t = &key.table;
    if *t == TABLE_RECORD {
        let b = row.body::<RecordBody>()?;
        words = Some(record_words(&b));
        (doc.level, doc.text) = (b.level, Some(b.text));
    } else if *t == TABLE_CLAIM {
        let b = row.body::<ClaimBody>()?;
        if b.approval != ApprovalState::Approved {
            return None;
        }
        words = Some(claim_text(b.predicate.as_str(), &b.value));
        (doc.level, doc.text) = (b.level, Some(b.value));
    } else if *t == TABLE_ENTITY {
        let b = row.body::<EntityBody>()?;
        let id = EntityId(Id::from_stored(&key.key)?);
        let laid_out = stored_entity_order(view, &mut doc, &row, id, &b, &lineage);
        doc.text = Some(entity_text(view, id, &b, None, laid_out));
    } else if *t == TABLE_EDGE {
        let b = row.body::<EdgeBody>()?;
        doc.level = b.level;
        doc.edges = vec![(b.from.0, b.to.0, b.weight)];
    } else {
        return None;
    }
    Some((row.kind, doc, words))
}

/// Makes the index entries of a row that is already stored, from its key alone: a row that
/// arrived from another machine (Replica's `replica.index_arrival`), one that came back from an
/// archive (`replica.index_owed`), one restored from Memory's own archive mark
/// ([`crate::index::WORK_INDEX_OWED`]). The Gate drains each of those markers with this, at `tick`,
/// with the table of kinds in force; every marker's key is `index::encode_row_key` of the row.
///
/// The row is indexed as its kind declares when it is shown here; otherwise its entries, if any,
/// are taken out (a row that arrived sealed, an archived one, a claim still proposed, a row whose
/// kind this machine does not know). An edit of an entity's document indexes the entity. The
/// batch expects every index row it read, so one built on an old moment is refused stale.
/// Re-indexes every stored row whose lineage was waiting on any key in `landed` (walked
/// transitively via `LINEAGE_BY_SOURCE`'s waiting edges so chains `S -> B -> D` all refresh).
/// `after` must already expose the newly landed rows (for write batches, via `BatchView`).
pub(crate) fn reindex_waiting_dependents(
    after: &dyn View,
    ix: &mut Upkeep<'_>,
    landed: &[RowKey],
    kinds: Option<&Register<KindDecl>>,
    already_indexed: &BTreeSet<RowKey>,
) {
    if landed.is_empty() {
        return;
    }
    let waiting = if landed.iter().any(|key| key.table == TABLE_ENTITY) {
        let mut sources: Vec<RowKey> = Vec::with_capacity(landed.len());
        let mut expanded: BTreeSet<RowKey> = BTreeSet::new();
        for key in landed {
            if expanded.insert(key.clone()) {
                sources.push(key.clone());
            }
            if key.table == TABLE_ENTITY
                && let Some(id) = Id::from_stored(&key.key)
            {
                let entity = EntityId(id);
                for (k, _) in after.scan(&TABLE_DOCUMENT, &entity.0.to_stored()) {
                    let doc_key = RowKey::new(TABLE_DOCUMENT, k);
                    if expanded.insert(doc_key.clone()) {
                        sources.push(doc_key);
                    }
                }
            }
        }
        crate::lineage::waiting_dependents(after, &sources)
    } else {
        crate::lineage::waiting_dependents(after, landed)
    };
    if waiting.is_empty() {
        return;
    }
    let mut seen: BTreeSet<RowKey> = already_indexed.clone();
    for waiting_key in waiting {
        let Some(target) = indexed_key_of(&waiting_key) else {
            continue;
        };
        if !seen.insert(target.clone()) {
            continue;
        }
        if let Some(kinds) = kinds {
            index_stored(after, ix, &target, kinds);
            continue;
        }
        let Some((_, doc, words)) = stored_doc(after, &target) else {
            continue;
        };
        if let Some(indexed) = indexed_before(after, &target) {
            index_doc(ix, &doc, &indexed, words.as_deref());
        } else if after
            .get(&RowKey::new(TABLE_ORDER_ROW, encode_row_key(&target)))
            .is_some()
        {
            ix.order(&doc);
        }
        ix.refresh_head(after, &target);
    }
}

/// Every content-table row put by `batch`.
pub(crate) fn landed_content_keys(batch: &Batch) -> Vec<RowKey> {
    batch
        .wants
        .iter()
        .filter_map(|want| match want {
            core_rows::store::Want::Put(d) if crate::shapes::is_content_table(&d.key.table) => {
                Some(d.key.clone())
            }
            _ => None,
        })
        .collect()
}

/// Refreshes index entries of rows waiting on `landed`, reading the newly written rows through a
/// `BatchView` stamped at `cx`.
pub(crate) fn reindex_waiting_for_batch(
    view: &dyn View,
    batch: &Batch,
    cx: &WriteContext,
    ix: &mut Upkeep<'_>,
    landed: &[RowKey],
) {
    if landed.is_empty() {
        return;
    }
    let stamp = core_rows::store::Stamp {
        who: cx.writer.id,
        when: cx.at,
        basis: *crate::lineage::UNNAMED,
        machine: *crate::lineage::UNNAMED,
    };
    let after = crate::word_band::BatchView {
        view,
        batch,
        stamp: &stamp,
        use_draft_wb_stamp: false,
    };
    let entities: BTreeSet<_> = landed
        .iter()
        .filter_map(|row| {
            // At birth the document rows below file the head. A new entity
            // without a document (e.g. the root project) has no head to file.
            if row.table == TABLE_ENTITY {
                view.get(row).map(|_| row.clone())
            } else {
                crate::keys::entity_of_document_key(row).map(entity_key)
            }
        })
        .collect();
    for key in &entities {
        ix.refresh_head(&after, key);
    }
    let already_indexed: BTreeSet<RowKey> = landed.iter().cloned().collect();
    reindex_waiting_dependents(&after, ix, landed, None, &already_indexed);
}

pub fn index_arrived(view: &dyn View, row: &RowKey, kinds: &Register<KindDecl>) -> Batch {
    let Some(key) = indexed_key_of(row) else { return Batch::new() };
    let mut ix = Upkeep::new(view);
    index_stored(view, &mut ix, &key, kinds);
    if view.get(row).is_some() && presence(view, row) == Some(PresenceState::Shown) {
        let already = BTreeSet::from([key]);
        reindex_waiting_dependents(view, &mut ix, std::slice::from_ref(row), Some(kinds), &already);
    }
    ix.finish()
}

/// [`index_arrived`] for many rows that arrived in one commit, under ONE upkeep (third pass,
/// gate-g7r-3), so the counts a partition shares are read once and carried through every row:
/// the batch counts each row once, as the same rows indexed one commit at a time would. A row
/// named twice, or two edits of one entity's document, index the row or the entity once. The view
/// must hold the rows (the Gate's view of the run, with the rows laid over the store).
pub fn index_arrived_many(view: &dyn View, rows: &[RowKey], kinds: &Register<KindDecl>) -> Batch {
    let mut ix = Upkeep::new(view);
    let mut seen: BTreeSet<RowKey> = BTreeSet::new();
    let mut landed: Vec<RowKey> = Vec::new();
    for row in rows {
        if let Some(key) = indexed_key_of(row)
            && seen.insert(key.clone())
        {
            index_stored(view, &mut ix, &key, kinds);
        }
        if view.get(row).is_some() && presence(view, row) == Some(PresenceState::Shown) {
            landed.push(row.clone());
        }
    }
    reindex_waiting_dependents(view, &mut ix, &landed, Some(kinds), &seen);
    ix.finish()
}

/// An arrived edit, or a change to its visibility, changes the entity's entries.
fn indexed_key_of(row: &RowKey) -> Option<RowKey> {
    if let Some(id) = crate::index::document_head_owner(row) {
        return Some(entity_key(id));
    }
    (row.table != TABLE_DOCUMENT).then(|| row.clone())
}

/// The entity of the stored row at `key` where it reads as a row of a document (`crate::keys::entity_of_document_row`).
fn document_row_entity(view: &dyn View, key: &RowKey) -> Option<EntityId> {
    view.get(key).and_then(|row| crate::keys::entity_of_document_row(key, &row))
}

/// Indexes one stored row as its kind declares when it is shown here and enters the shared index
/// ([`enters_shared_index`]: a held row never does), else takes its entries out.
fn index_stored(view: &dyn View, ix: &mut Upkeep<'_>, key: &RowKey, kinds: &Register<KindDecl>) {
    let Some((kind, doc, words)) = stored_doc(view, key) else {
        ix.remove(key);
        return;
    };
    match kinds.get(&kind) {
        Some(kind) if enters_shared_index(kind) => {
            index_doc(ix, &doc, &kind.indexed, words.as_deref());
        }
        Some(_) => {
            ix.remove(key).order(&doc);
        }
        None => {
            ix.remove(key);
            return;
        }
    }
    ix.refresh_head(view, key);
}

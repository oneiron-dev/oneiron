//! The moves of a row's life (step 3, 1.5). Each is a function of a view and values that answers
//! with a [`Batch`]; only the Gate applies it (step 2, 4.1 rule 1). Each passes its table's `go`
//! or `only` before it builds the batch.
//!
//! Since the second pass every move builds ONE `index::Upkeep` for its whole batch and joins its
//! `finish()` last, so a batch that indexes or removes several rows of one count partition counts
//! each of them (TRIAL[memory-index-1]). The index holds only rows that are shown (see
//! `crate::indexing`): an archive and the first commit of an erase take a row's entries out; a
//! restore owes them again.

use crate::belief::{
    approval_at_birth_with, may_replace, source_fits_writer, states_beliefs,
    waits_beside_a_persons_word, writes_content,
};
use crate::index::{IndexDoc, Upkeep, WORK_INDEX_OWED, encode_row_key};
use crate::indexing::{
    PendingEdit, claim_text, entity_sources, entity_text, index_into, landed_content_keys,
    record_words, reindex_entities_losing_edits, reindex_in_place, reindex_waiting_for_batch,
};
use crate::life::{
    APPROVAL_LIFE, ApprovalMove, ApprovalState, BELIEF_LIFE, BeliefMove, BeliefState,
    PRESENCE_LIFE, PresenceMove, PresenceState,
};
use crate::lineage::{
    DERIVED_ON_ERASE, DerivedOnErase, EraseStatement, Lineage, SealCause, Walk, derived_from,
    erase_statement_met, lineage_carried, lineage_draft, lineage_for, lineage_key, lineage_of,
    lineage_read,
};
use crate::marks::{
    EraseCase, Mark, archive_draft, archive_key, erase_case, erase_marks_by_key_once, is_archived,
    mark_batch, mark_draft, mark_key, mark_of, mark_row, presence, world_of,
};
use crate::shapes::{
    ClaimBody, ClaimId, DocumentEdit, EdgeBody, KIND_DOCUMENT_EDIT, RecordBody, RecordId, Source,
    Stake, TABLE_CLAIM, TABLE_DOCUMENT, TABLE_EDGE, TABLE_RECORD, WriteContext, WriterClass,
    check_entity_id, check_origin, claim_id, claim_key, document_key, edge_key, entity_key,
    is_content_table, key_bytes, record_id, record_key,
};
use crate::stored::Body;
use crate::text_ops::{KIND_DOCUMENT_OP, OpRow};
use crate::words;
use crate::{EntityBody, EntityId, TABLE_ENTITY, entity_draft, read_entity};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal, Register};
use core_rows::document::{DocumentId, OpId, TextChange, Version};
use core_rows::layout::{DocumentCut, DocumentEdits};
use core_rows::scope::{Moment, Place, Window};
use core_rows::store::{Batch, DocumentForm, Draft, Expected, KindDecl, Row, RowKey, Shape, View};
use std::collections::BTreeSet;

pub use core_rows::memory::{NewClaim, NewEdge, NewEntity, NewRecord};

use PresenceMove as PM;
use PresenceState as PS;

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

// TRIAL[memory-2]: rows of Memory's shapes live in Memory's tables, whatever pack declared the kind; a pack's kind of record names `memory.record`.
fn check_shape(kind: &KindDecl, table: &Name, fits: bool) -> Result<(), Refusal> {
    if fits && &kind.table == table {
        Ok(())
    } else {
        Err(Refusal::new(
            words::WRONG_SHAPE,
            format!(
                "the kind {} is not one this move writes into {table}",
                kind.name
            ),
        ))
    }
}

pub(crate) fn no_such_row() -> Refusal {
    Refusal::new(words::NO_SUCH_ROW, "no such row")
}

fn not_shown() -> Refusal {
    Refusal::new(words::NOT_SHOWN, "the row is not shown")
}

pub(crate) fn gone(mark: &Mark) -> Refusal {
    match mark {
        Mark::Erased { .. } => Refusal::new(
            words::ROW_ERASED,
            "the row was erased; it is never made again",
        ),
        _ => Refusal::new(
            words::ROW_DELETED,
            "the row was deleted; it is not made again by a later write",
        ),
    }
}

/// Refuses a birth over a row that is there, or over a mark that keeps the row out (ME-4).
fn refuse_if_there(view: &dyn View, key: &RowKey) -> Result<(), Refusal> {
    if let Some(m) = mark_of(view, key).filter(Mark::keeps_out) {
        return Err(gone(&m));
    }
    if view.get(key).is_some() {
        return Err(Refusal::new(
            words::ROW_EXISTS,
            format!("a row with this id is already in {}", key.table),
        ));
    }
    Ok(())
}

/// The state a row is born in: sealed when its lineage is (ME-7, ME-13), else shown.
fn birth(lineage: &Lineage) -> Result<PresenceState, Refusal> {
    if lineage.sealed.is_some() {
        PRESENCE_LIFE.go(PS::Born, PM::Seal, PS::Sealed)
    } else {
        PRESENCE_LIFE.go(PS::Born, PM::Write, PS::Shown)
    }
}

/// Refuses a delete or an erase ASKED for a key that is no row of content. Asked for is a row of Memory's content
/// tables, or a row of a pack's plain table that a kind in force declares (`kinds`; a caller with no register in hand
/// has none to ask, and every table of a pack passes). A side row of Memory's (a lineage row, a mark, an archive
/// mark, an index entry) goes with its row and is not asked for by its own key: a lineage row taken out alone leaves
/// a derived row without its sources, and an erase mark taken out alone lets the erased row be made again. A row of
/// another notion of the core (a Grant, a Setting, a head of the vault) is taken out by that notion's own moves,
/// never by Memory's, whichever kinds are in force: the register the Gate hands in holds every notion's kinds.
fn asked_for_content(kinds: Option<&Register<KindDecl>>, key: &RowKey) -> Result<(), Refusal> {
    let declared =
        || kinds.is_none_or(|kinds| kinds.iter().any(|kind| kind.what.table == key.table));
    if crate::shapes::is_taken_by_key(&key.table) && (is_content_table(&key.table) || declared()) {
        return Ok(());
    }
    Err(Refusal::new(
        words::NO_SUCH_ROW,
        format!(
            "a delete or an erase was asked for a key in {}: no table of Memory's content and no plain table of a pack's kind in force",
            key.table
        ),
    ))
}

fn shown_or_archived(view: &dyn View, key: &RowKey) -> bool {
    matches!(presence(view, key), Some(PS::Shown | PS::Archived))
}

pub(crate) fn with_lineage(batch: Batch, key: &RowKey, place: Place, lineage: &Lineage) -> Batch {
    if lineage.written_from.is_empty() {
        batch
    } else {
        batch.put(lineage_draft(key, place, lineage))
    }
}

/// What the index is told of one row written now: the moment is the one its stamp will carry.
fn written_doc(
    key: &RowKey,
    place: Place,
    at: Moment,
    level: u8,
    text: Option<String>,
    lineage: &Lineage,
) -> IndexDoc {
    let mut doc = IndexDoc::new(key.clone(), place, at, level);
    doc.text = text;
    doc.sources = lineage.marks();
    doc
}

/// Takes one row out of the live vault: its mark, its bytes, its lineage, its archive mark, and
/// (in the batch's upkeep) every index entry.
fn remove_row(view: &dyn View, ix: &mut Upkeep<'_>, key: &RowKey, mark: &Mark) -> Batch {
    let mut b = Batch::new();
    if let Some(marks) = world_of(view, key).and_then(|w| mark_batch(view, key, w, mark)) {
        b = b.and(marks);
    }
    b.and(take_out(view, ix, key))
}

/// The bytes of one row, its lineage, its holders row, the Owner's access records of it and its archive mark as
/// deletes, and (in the batch's upkeep) every index entry; no mark.
pub(crate) fn take_out(view: &dyn View, ix: &mut Upkeep<'_>, key: &RowKey) -> Batch {
    let mut b = Batch::new();
    if view.get(key).is_some() {
        b = b.delete(key.clone());
    }
    if view.get(&lineage_key(key)).is_some() {
        b = b.delete(lineage_key(key));
    }
    if view.get(&crate::holders::holders_key(key)).is_some() {
        b = b.delete(crate::holders::holders_key(key));
    }
    // The Owner's access records of a held row go with it, as its holders row does (PERSONBAND-OWNER-READ).
    b = b.and(crate::holders::owner_access_taken_out(view, key));
    if is_archived(view, key) {
        b = b.delete(archive_key(key));
    }
    ix.remove(key);
    b
}

/// Seals every row derived from `sources`, in the same batch (R5; ME-13); their index entries go
/// in the batch's upkeep.
fn seal_derived(
    view: &dyn View,
    ix: &mut Upkeep<'_>,
    sources: &BTreeSet<RowKey>,
    cause: SealCause,
) -> Result<Batch, Refusal> {
    seal_derived_keys(view, ix, sources, cause).map(|(batch, _)| batch)
}

/// [`seal_derived`], with the rows it sealed.
pub(crate) fn seal_derived_keys(
    view: &dyn View,
    ix: &mut Upkeep<'_>,
    sources: &BTreeSet<RowKey>,
    cause: SealCause,
) -> Result<(Batch, Vec<RowKey>), Refusal> {
    let mut batch = Batch::new();
    let mut sealed = Vec::new();
    for d in derived_from(view, sources) {
        if sources.contains(&d) {
            continue;
        }
        let Some(from @ (PS::Shown | PS::Archived)) = presence(view, &d) else {
            continue;
        };
        PRESENCE_LIFE.go(from, PM::Seal, PS::Sealed)?;
        let Some(lrow) = view.get(&lineage_key(&d)) else {
            continue;
        };
        let Some((mut l, band)) = crate::word_band::decode_lineage(&lrow.body) else {
            continue;
        };
        l.seal(cause);
        let mut draft = lineage_draft(&d, lrow.place, &l);
        if let Some(band) = band {
            draft.body = crate::word_band::encode_lineage_with_word_band(&l, &band);
        }
        batch = batch
            .expect(lineage_key(&d), Expected::Version(lrow.version()))
            .put(draft);
        ix.remove(&d);
        // An edit has no entry of its own: its words are in its entity's entry, which admits no one while an edit of
        // the document is sealed (`crate::indexing::entity_sources`), so the entry goes with the seal.
        if let Some(entity) = crate::keys::entity_of_document_key(&d) {
            ix.remove(&entity_key(entity));
        }
        sealed.push(d);
    }
    Ok((batch, sealed))
}

// ---------------------------------------------------------------------------------------------
// Records
// ---------------------------------------------------------------------------------------------

/// Puts a record of a kind whose shape is `Record`.
pub fn put_record(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewRecord,
) -> Result<(RecordId, Batch), Refusal> {
    put_record_read(view, kind, cx, new, &|written_from| {
        lineage_for(view, written_from)
    })
}

/// [`put_record`] with the reading of the sources handed in (`read`): the vault's as `view` gives it, or the reading
/// of `crate::source_in_batch`, which takes a source the same batch puts.
pub(crate) fn put_record_read(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewRecord,
    read: &dyn Fn(&[RowKey]) -> Result<Lineage, Refusal>,
) -> Result<(RecordId, Batch), Refusal> {
    check_shape(kind, &TABLE_RECORD, kind.shape == Shape::Record)?;
    source_fits_writer(cx.writer.class, new.source)?;
    let content: Vec<&str> = std::iter::once(new.text.as_str())
        .chain(new.fields.values().map(String::as_str))
        .collect();
    check_origin(kind, &new.origin, &content)?;
    let id = record_id(&kind.name, &new.origin);
    let key = record_key(id);
    refuse_if_there(view, &key)?;
    let lineage = read(&new.written_from)?;
    let state = birth(&lineage)?;
    let body = RecordBody {
        text: new.text,
        fields: new.fields,
        writer: cx.writer,
        source: new.source,
        level: new.level,
        occurred: new.occurred,
    };
    let mut batch = Batch::new()
        .expect(key.clone(), Expected::Absent)
        .put(crate::stored::draft(
            key.clone(),
            kind.name.clone(),
            new.place,
            &body,
        ));
    batch = crate::holders::with_holders_at_birth(
        with_lineage(batch, &key, new.place, &lineage),
        kind,
        cx.writer.id,
        &key,
        new.place,
    );
    let mut ix = Upkeep::new(view);
    if state == PS::Shown {
        let words = record_words(&body);
        index_into(
            &mut ix,
            kind,
            &written_doc(
                &key,
                new.place,
                cx.at,
                body.level,
                Some(body.text.clone()),
                &lineage,
            ),
            Some(&words),
        );
        reindex_waiting_for_batch(view, &batch, cx, &mut ix, std::slice::from_ref(&key));
    }
    Ok((id, batch.and(ix.finish())))
}

// ---------------------------------------------------------------------------------------------
// Entities and their documents
// ---------------------------------------------------------------------------------------------

/// Puts an entity, or rewrites its own small facts in place. Its lineage only grows. Unlike
/// [`entity_draft`] alone, this joins the lineage and the index entries the kind declares.
pub fn put_entity(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    id: EntityId,
    place: Place,
    body: &EntityBody,
    written_from: &[RowKey],
) -> Result<Batch, Refusal> {
    let mut ix = Upkeep::new(view);
    let batch = put_entity_in(view, &mut ix, kind, cx, id, place, body, written_from, None)?;
    Ok(batch.and(ix.finish()))
}

/// [`put_entity`] with the batch's upkeep handed in (a contact and its first address), and with
/// one edit of the entity's document written in the same batch (`crate::body_moves`): the edit's
/// row and lineage, and the entity's index entry made from the document as it will read.
#[allow(clippy::too_many_arguments)]
pub(crate) fn put_entity_in(
    view: &dyn View,
    ix: &mut Upkeep<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    id: EntityId,
    place: Place,
    body: &EntityBody,
    written_from: &[RowKey],
    edit: Option<&DocumentEdit>,
) -> Result<Batch, Refusal> {
    put_entity_read(
        view,
        ix,
        kind,
        cx,
        id,
        place,
        body,
        written_from,
        edit,
        &|from| lineage_for(view, from),
    )
}

/// [`put_entity_in`] with the lineage of the sources made by `read` (`crate::source_in_batch` reads a row of the
/// calling pack's own plain table there).
#[allow(clippy::too_many_arguments)]
pub(crate) fn put_entity_read(
    view: &dyn View,
    ix: &mut Upkeep<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    id: EntityId,
    place: Place,
    body: &EntityBody,
    written_from: &[RowKey],
    edit: Option<&DocumentEdit>,
    read: &dyn Fn(&[RowKey]) -> Result<Lineage, Refusal>,
) -> Result<Batch, Refusal> {
    check_shape(
        kind,
        &TABLE_ENTITY,
        matches!(kind.shape, Shape::Entity { .. }) && body.kind == kind.name,
    )?;
    writes_content(cx.writer.class)?;
    check_entity_id(kind, id, body)?;
    let key = entity_key(id);
    if let Some(m) = mark_of(view, &key).filter(Mark::keeps_out) {
        return Err(gone(&m));
    }
    let mut lineage = read(written_from)?;
    let edit_lineage = lineage.clone();
    let mut batch = Batch::new();
    let indexed = match view.get(&key) {
        None => {
            batch = crate::holders::with_holders_at_birth(
                batch.expect(key.clone(), Expected::Absent),
                kind,
                cx.writer.id,
                &key,
                place,
            );
            birth(&lineage)? == PS::Shown
        }
        Some(old) => {
            let now = presence(view, &key).ok_or_else(no_such_row)?;
            if now != PS::Shown && now != PS::Archived {
                return Err(not_shown());
            }
            if let Some(old_lineage) = lineage_of(view, &key) {
                lineage.join(old_lineage);
            }
            if lineage.sealed.is_some() {
                PRESENCE_LIFE.go(now, PM::Seal, PS::Sealed)?;
            }
            // The lineage row is expected as it was read: a seal written after this view (a source redacted or
            // dropped meanwhile) refuses the rewrite as stale, and is never written over by the lineage put below.
            let lineage_as_read = view
                .get(&lineage_key(&key))
                .map_or(Expected::Absent, |l| Expected::Version(l.version()));
            batch = batch
                .expect(key.clone(), Expected::Version(old.version()))
                .expect(lineage_key(&key), lineage_as_read);
            lineage.sealed.is_none()
        }
    };
    // The row names the text it is put with, whatever the body handed says: the text this put writes, else the one the
    // row before it names.
    let mut body = body.clone();
    let old = view.get(&key).and_then(|old| old.body::<EntityBody>());
    body.text_version = old.and_then(|old| old.text_version);
    let mut text = Batch::new();
    if let Some(edit) = edit {
        let (named, rows) = with_edit(text, view, cx, place, edit, &edit_lineage, true)?;
        (body.text_version, text) = (Some(named), rows);
    }
    let body = &body;
    batch = with_lineage(
        batch.put(entity_draft(id, place, body)),
        &key,
        place,
        &lineage,
    )
    .and(text);
    if indexed {
        let mut doc = IndexDoc::new(key.clone(), place, cx.at, body.level);
        doc.facets = crate::index::facets_of(body);
        crate::index::file_held_by_writer(&mut doc, &kind.name, matches!(kind.readers, core_rows::store::ReaderRule::Holders), &cx.writer.id);
        doc.text = Some(entity_text(view, id, body, edit, kind.document_layout.is_some()));
        doc.sources = entity_sources(view, id, body.level, &lineage, edit.map(|_| PendingEdit { place, at: cx.at, lineage: &edit_lineage }));
        index_into(ix, kind, &doc, None);
        let landed = landed_content_keys(&batch);
        reindex_waiting_for_batch(view, &batch, cx, ix, &landed);
    } else {
        // A rewrite that seals the entity takes out what an earlier version had in the index.
        ix.remove(&key);
    }
    Ok(batch)
}

/// The key of the next edit of an entity's document by `writer`. Its number is one above the highest number a row
/// of the document STANDS under (an edit an erase emptied counts: it holds its key), then past every number whose
/// key for this writer carries a delete or an erase mark: a key that was deleted or erased is not used again (ME-4;
/// "an erase mark absorbs every other state"), so the next edit neither meets a key that stands nor is written
/// under a mark, where the erase of its entity would not reach it. A document no edit ever left numbers as a count
/// of its edits would: the layout of the key and every stored key are as they were.
fn next_edit_key(view: &dyn View, entity: EntityId, writer: Id) -> RowKey {
    let standing = view
        .scan(&TABLE_DOCUMENT, &entity.0.to_stored())
        .into_iter();
    let numbers = standing
        .filter_map(|(key, _)| crate::keys::document_key_parts(&RowKey::new(TABLE_DOCUMENT, key)))
        .map(|(_, number, _)| number.saturating_add(1));
    let mut number = numbers.max().unwrap_or(0);
    loop {
        let key = document_key(entity, number, writer);
        if number == u64::MAX || !mark_of(view, &key).is_some_and(|mark| mark.keeps_out()) {
            return key;
        }
        number += 1;
    }
}

/// One more edit of an entity's document in a batch, with its lineage, and the version it makes, by its last
/// operation. `whole`: it puts the text whole ([`crate::text_ops::OperationRow::whole`]).
///
/// ONE writable head (need G37) and one form (row a-text-rewritten-on-two-machines-is-kept): over an entity that
/// stands, or whose operations came before it, the splice is written as operations at the head
/// ([`crate::text_ops::Loaded::ops_for_splice`]), whose keys no second machine makes. The text an entity is BORN with is
/// an edit of the old form, under the next key of that entity for its writer ([`next_edit_key`]), expected absent.
fn with_edit(
    batch: Batch,
    view: &dyn View,
    cx: &WriteContext,
    place: Place,
    edit: &DocumentEdit,
    lineage: &Lineage,
    whole: bool,
) -> Result<(Version, Batch), Refusal> {
    use crate::text_ops::Loaded;
    let stands = view.get(&entity_key(edit.entity)).is_some();
    let doc = if stands {
        Some(Loaded::of(view, edit.entity))
    } else {
        Loaded::of_if_ops(view, edit.entity)
    };
    if let Some(doc) = doc {
        let made = doc.ops_for_splice(view, edit, cx, whole)?;
        let version = Version::of(made.last().map(|(id, _)| *id));
        return Ok((version, with_ops(batch, edit.entity, place, &made, lineage)));
    }
    let key = next_edit_key(view, edit.entity, cx.writer.id);
    // The writer's last edit below this key's number (a purged key of the writer's may stand above it).
    let own = crate::keys::document_key_parts(&key).map_or(0, |(_, number, _)| number);
    let follows = crate::text_ops::edit_keys(view, edit.entity)
        .iter()
        .filter_map(|k| crate::keys::document_key_parts(&RowKey::new(TABLE_DOCUMENT, k.clone())))
        .filter(|(_, number, writer)| *writer == cx.writer.id && *number < own)
        .map(|(_, number, _)| number)
        .max();
    let edit = &DocumentEdit {
        follows,
        ..edit.clone()
    };
    let batch = batch
        .expect(key.clone(), Expected::Absent)
        .put(crate::stored::draft(
            key.clone(),
            KIND_DOCUMENT_EDIT,
            place,
            edit,
        ));
    let version = Version::of([crate::text_ops::link_id(&key.key)]);
    Ok((version, with_lineage(batch, &key, place, lineage)))
}

/// Text operations in a batch, each under its own key, expected absent, with its lineage.
pub(crate) fn with_ops(batch: Batch, entity: EntityId, place: Place, made: &[(OpId, OpRow)], lineage: &Lineage) -> Batch {
    with_op_rows(batch, &KIND_DOCUMENT_OP, place, made.iter().map(|(id, row)| (crate::text_ops::op_key(entity, *id), row)), lineage)
}

/// Rows of a document's operations of `kind` (text operations, layout operations) in a batch, each under its key,
/// expected absent, with its lineage: the one way an operation's row is written.
pub(crate) fn with_op_rows<'a, T: serde::Serialize + 'a>(
    mut batch: Batch,
    kind: &Name,
    place: Place,
    rows: impl IntoIterator<Item = (RowKey, &'a T)>,
    lineage: &Lineage,
) -> Batch {
    for (key, row) in rows {
        batch = batch
            .expect(key.clone(), Expected::Absent)
            .put(crate::stored::draft(key.clone(), kind.clone(), place, row));
        batch = with_lineage(batch, &key, place, lineage);
    }
    batch
}

/// The entity of a document a write reaches: of `kind`, which declares a text document, and shown.
pub(crate) fn document_entity(
    view: &dyn View,
    kind: &KindDecl,
    entity: EntityId,
) -> Result<(Row, EntityBody), Refusal> {
    check_shape(
        kind,
        &TABLE_ENTITY,
        kind.shape
            == Shape::Entity {
                document: Some(DocumentForm::Text),
            },
    )?;
    let (row, body) = read_entity(view, &entity).ok_or_else(no_such_row)?;
    if body.kind != kind.name {
        return Err(Refusal::new(
            words::WRONG_SHAPE,
            "the entity is not of this kind",
        ));
    }
    if presence(view, &entity_key(entity)) != Some(PS::Shown) {
        return Err(not_shown());
    }
    Ok((row, body))
}

/// Text operations written, with the entity's index entry made from the head as it will read.
#[allow(clippy::too_many_arguments)]
fn write_ops(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    document: DocumentId,
    (row, body, loaded): (&Row, &EntityBody, &crate::text_ops::Loaded),
    made: &[(OpId, OpRow)],
    lineage: &Lineage,
) -> Result<(Version, Batch), Refusal> {
    let entity = document.entity;
    let version = loaded
        .version_after(view, document, made)
        .ok_or_else(no_such_row)?;
    let batch = with_ops(Batch::new(), entity, row.place, made, lineage);
    // The words of a laid-out document are its text's and its blocks': a write of the text alone leaves the blocks' as they are.
    let blocks = match kind.document_layout {
        Some(_) => crate::layout_ops::head_words(view, entity),
        None => Vec::new(),
    };
    let text = std::iter::once(loaded.head_text_with(view, entity, made));
    let words = crate::indexing::entity_words(body, text.chain(blocks));
    let index =
        entry_with_document_rows(view, kind, cx, entity, (row, body), words, lineage, &batch);
    Ok((version, batch.and(index)))
}

/// Need G37: one edit of `document` made at the version `at` (see `MemoryCalls::edit`), through the view as given:
/// whether the reader is given the document whole is the door's to judge first.
#[allow(clippy::too_many_arguments)]
pub fn edit_text(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    document: DocumentId,
    at: &Version,
    changes: Vec<TextChange>,
    source: Source,
    written_from: &[RowKey],
) -> Result<(Version, Batch), Refusal> {
    source_fits_writer(cx.writer.class, source)?;
    let (row, body) = document_entity(view, kind, document.entity)?;
    let doc = crate::text_ops::Loaded::of(view, document.entity);
    doc.line_now(view, document).ok_or_else(no_such_row)?;
    let folded = doc.folded_for(view, document, at, &changes)?;
    let made = crate::text_ops::ops_for(document, at, &folded, &changes, cx, source)?;
    let lineage = lineage_for(view, written_from)?;
    write_ops(
        view,
        kind,
        cx,
        document,
        (&row, &body, &doc),
        &made,
        &lineage,
    )
}

/// The fork of `document` at the text version `at` where its kind declares a layout: opened with the layout as the line
/// stands now, and `changes` of the text made on it (row document-fork-keeps-the-tree). `None` for a kind that declares
/// none: its document is the text alone.
#[allow(clippy::too_many_arguments)]
fn fork_with_layout(view: &dyn View, kind: &KindDecl, cx: &WriteContext, document: DocumentId, at: &Version, changes: &[TextChange], source: Source, written_from: &[RowKey]) -> Option<Result<(DocumentId, Version, Batch), Refusal>> {
    kind.document_layout?;
    let at = DocumentCut { text: at.clone(), layout: None };
    let edits = DocumentEdits { text: changes.to_vec(), layout: Vec::new() };
    let whole = crate::layout_ops::fork_cut;
    let forked = whole(view, kind, cx, document, &at, edits, source, written_from);
    Some(forked.map(|(fork, cut, batch)| (fork, cut.after.text, batch)))
}

/// Need G37: opens a fork of `document`'s entity at `at` (see `MemoryCalls::fork_at`), with its layout where the kind
/// declares one ([`fork_with_layout`]).
pub fn fork_document(view: &dyn View, kind: &KindDecl, cx: &WriteContext, document: DocumentId, at: &Version) -> Result<(DocumentId, Batch), Refusal> {
    if let Some(forked) = fork_with_layout(view, kind, cx, document, at, &[], Source::UserStated, &[]) {
        return forked.map(|(fork, _, batch)| (fork, batch));
    }
    let (row, body) = document_entity(view, kind, document.entity)?;
    let doc = crate::text_ops::Loaded::of(view, document.entity);
    doc.line_now(view, document).ok_or_else(no_such_row)?;
    doc.folded_at(view, document, at)?;
    let (fork, id, op) = crate::text_ops::fork_op(document, at, cx);
    let (_, batch) = write_ops(
        view,
        kind,
        cx,
        fork,
        (&row, &body, &doc),
        &[(id, op)],
        &Lineage::default(),
    )?;
    Ok((fork, batch))
}

/// Need G37 (the lead's line DOCED-FORK-TEXT): opens a fork of `document` at `at` and makes `changes` on it in ONE
/// batch (see `MemoryCalls::fork_at_and_edit`): the fork's operation, then one operation per change caused by it, made
/// on the text at `at` (the fork's own text before its first change). Refused as [`fork_document`] and [`edit_text`] are.
#[allow(clippy::too_many_arguments)]
pub fn fork_and_edit(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    document: DocumentId,
    at: &Version,
    changes: Vec<TextChange>,
    source: Source,
    written_from: &[RowKey],
) -> Result<(DocumentId, Version, Batch), Refusal> {
    source_fits_writer(cx.writer.class, source)?;
    if let Some(forked) = fork_with_layout(view, kind, cx, document, at, &changes, source, written_from) {
        return forked;
    }
    let (row, body) = document_entity(view, kind, document.entity)?;
    let doc = crate::text_ops::Loaded::of(view, document.entity);
    doc.line_now(view, document).ok_or_else(no_such_row)?;
    let folded = doc.folded_for(view, document, at, &changes)?;
    let (fork, id, op) = crate::text_ops::fork_op(document, at, cx);
    let mut made = vec![(id, op)];
    made.extend(crate::text_ops::ops_for(
        fork,
        &Version::of([id]),
        &folded,
        &changes,
        cx,
        source,
    )?);
    let lineage = lineage_for(view, written_from)?;
    let (version, batch) = write_ops(view, kind, cx, fork, (&row, &body, &doc), &made, &lineage)?;
    Ok((fork, version, batch))
}

/// Need G37: brings `at` of the line `from` into the line `into` of the same entity (see `MemoryCalls::import`): the
/// text alone (`crate::layout_ops::import_cut` brings both bodies).
pub fn import_document(view: &dyn View, kind: &KindDecl, cx: &WriteContext, into: DocumentId, from: DocumentId, at: &Version) -> Result<(Version, Batch), Refusal> {
    let (row, body) = document_entity(view, kind, into.entity)?;
    let doc = crate::text_ops::Loaded::of(view, into.entity);
    doc.folded_at(view, from, at)?;
    let made = [doc.import_op(view, into, from, at, cx)?];
    write_ops(
        view,
        kind,
        cx,
        into,
        (&row, &body, &doc),
        &made,
        &Lineage::default(),
    )
}

/// One edit of an entity's text document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentChange {
    /// Where the edit starts, in characters.
    pub offset: usize,
    /// How many characters it takes out.
    pub remove: usize,
    pub insert: String,
    pub source: Source,
    pub written_from: Vec<RowKey>,
}

/// Edits the text document of an entity whose kind declares a text document: the splice as text
/// operations, and the entity's index entry rewritten with the document as it now reads.
pub fn edit_document(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    entity: EntityId,
    change: DocumentChange,
) -> Result<Batch, Refusal> {
    check_shape(
        kind,
        &TABLE_ENTITY,
        kind.shape
            == Shape::Entity {
                document: Some(DocumentForm::Text),
            },
    )?;
    source_fits_writer(cx.writer.class, change.source)?;
    let ekey = entity_key(entity);
    let (row, body) = read_entity(view, &entity).ok_or_else(no_such_row)?;
    if body.kind != kind.name {
        return Err(Refusal::new(
            words::WRONG_SHAPE,
            "the entity is not of this kind",
        ));
    }
    if presence(view, &ekey) != Some(PS::Shown) {
        return Err(not_shown());
    }
    let edit = DocumentEdit {
        entity,
        offset: change.offset,
        remove: change.remove,
        insert: change.insert,
        writer: cx.writer,
        source: change.source,
        follows: None,
    };
    let lineage = lineage_for(view, &change.written_from)?;
    let (_, batch) = with_edit(Batch::new(), view, cx, row.place, &edit, &lineage, false)?;
    let words = entity_text(view, entity, &body, Some(&edit), kind.document_layout.is_some());
    let index = entry_with_document_rows(
        view,
        kind,
        cx,
        entity,
        (&row, &body),
        words,
        &lineage,
        &batch,
    );
    Ok(batch.and(index))
}

/// The entity's index entry made again for rows of its document written in the same batch (an edit, text operations,
/// layout operations): `words` as the entry will hold them, and the new rows as one more source of them, at the
/// entity's place, the write's moment and their `lineage` (a sealed one admits no one). The entity's row is not
/// rewritten, so its entry keeps the entity's own moment.
#[allow(clippy::too_many_arguments)]
pub(crate) fn entry_with_document_rows(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    entity: EntityId,
    (row, body): (&Row, &EntityBody),
    words: String,
    lineage: &Lineage,
    written: &Batch,
) -> Batch {
    let ekey = entity_key(entity);
    let mut ix = Upkeep::new(view);
    let own = lineage_carried(view, &ekey);
    let mut doc = IndexDoc::new(ekey, row.place, row.stamp.when, body.level);
    doc.edited = Some(cx.at);
    doc.facets = crate::index::facets_of(body);
    let held = crate::holders::is_held(view, &doc.row);
    crate::index::file_held_by_writer(&mut doc, &row.kind, held, &row.stamp.who);
    doc.text = Some(words);
    doc.sources = entity_sources(
        view,
        entity,
        body.level,
        &own,
        Some(PendingEdit {
            place: row.place,
            at: cx.at,
            lineage,
        }),
    );
    index_into(&mut ix, kind, &doc, None);
    let landed = landed_content_keys(written);
    reindex_waiting_for_batch(view, written, cx, &mut ix, &landed);
    ix.finish()
}

/// The edits of the old door of an entity's document, in order (a text operation's row is not one).
pub(crate) fn document_edits(
    view: &dyn View,
    entity: EntityId,
) -> Vec<(RowKey, Row, DocumentEdit)> {
    view.scan(&TABLE_DOCUMENT, &entity.0.to_stored())
        .into_iter()
        .filter_map(|(k, row)| {
            let key = RowKey::new(TABLE_DOCUMENT, k);
            crate::keys::document_key_parts(&key)?;
            let edit = row.body::<DocumentEdit>()?;
            Some((key, row, edit))
        })
        .collect()
}

/// Every row of an entity's document, the edits of the old door, the text operations (need G37) and the layout
/// operations (need G48), with its key: what a rule of the document judges one by one (one row not shown withholds the
/// document).
pub fn document_rows(view: &dyn View, entity: EntityId) -> Vec<(RowKey, Row)> {
    let operation = |key: &RowKey| {
        crate::text_ops::op_of_key(key).is_some()
            || crate::layout_ops::layout_op_of_key(key).is_some()
    };
    view.scan(&TABLE_DOCUMENT, &entity.0.to_stored())
        .into_iter()
        .map(|(k, row)| (RowKey::new(TABLE_DOCUMENT, k), row))
        .filter(|(key, row)| {
            crate::keys::document_key_parts(key)
                .is_some_and(|_| row.body::<DocumentEdit>().is_some())
                || operation(key)
        })
        .collect()
}

/// Row hole-list-by-edit: the moment the newest row of `entity`'s document was stamped (an edit of the old door, a
/// text or a layout operation), and (row turn-names-plan) who stamped it, through the view as given: whether the
/// reader is given the document whole is the caller's to judge first. `None` for a document with no row.
pub fn document_edited(view: &dyn View, entity: EntityId) -> Option<(Moment, Id)> {
    document_rows(view, entity)
        .into_iter()
        .map(|(_, row)| (row.stamp.when, row.stamp.who))
        .max_by_key(|(when, _)| *when)
}

/// A splice on characters; an offset or a length past the end is cut at the end.
pub(crate) fn splice(text: &str, offset: usize, remove: usize, insert: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let start = offset.min(chars.len());
    let end = start.saturating_add(remove).min(chars.len());
    chars[..start]
        .iter()
        .copied()
        .chain(insert.chars())
        .chain(chars[end..].iter().copied())
        .collect()
}

/// The document of an entity: its edits folded in order, then its text operations by the ONE fold (need G37).
pub fn document_text(view: &dyn View, entity: EntityId) -> String {
    crate::text_ops::head_text(view, entity)
}

// ---------------------------------------------------------------------------------------------
// Claims
// ---------------------------------------------------------------------------------------------

pub(crate) fn claim_row(view: &dyn View, key: &RowKey) -> Option<(Row, ClaimBody)> {
    let row = view.get(key)?;
    let body = row.body::<ClaimBody>()?;
    Some((row, body))
}

/// The value a person stated, believed now, about this subject and predicate.
fn persons_word(view: &dyn View, subject: EntityId, predicate: &Name) -> Option<String> {
    view.scan(&TABLE_CLAIM, &subject.0.to_stored())
        .into_iter()
        .find_map(|(k, row)| {
            let c = row.body::<ClaimBody>()?;
            let key = RowKey::new(TABLE_CLAIM, k);
            let stands = &c.predicate == predicate
                && c.writer.class == WriterClass::Human
                && c.source == Source::UserStated
                && c.belief == BeliefState::Believed
                && c.approval == ApprovalState::Approved
                && presence(view, &key) == Some(PS::Shown);
            stands.then_some(c.value)
        })
}

enum ClaimIntent {
    State,
    Propose,
    // A person's content claim with a matching predicate cannot put a verdict on hold.
    Settlement,
}

#[allow(clippy::too_many_arguments)]
fn claim_batch(
    view: &dyn View,
    ix: &mut Upkeep<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewClaim,
    supersedes: Option<ClaimId>,
    intent: ClaimIntent,
    subject_must_exist: bool,
    admits: AdmitsImport<'_>,
    hold_outside: bool,
    read: &dyn Fn(&[RowKey]) -> Result<Lineage, Refusal>,
) -> Result<(ClaimId, ClaimBody, Batch), Refusal> {
    check_shape(kind, &TABLE_CLAIM, kind.shape == Shape::Claim)?;
    states_beliefs(cx.writer.class)?;
    source_fits_writer(cx.writer.class, new.source)?;
    check_origin(kind, &new.origin, &[new.value.as_str()])?;
    if subject_must_exist && !shown_or_archived(view, &entity_key(new.subject)) {
        return Err(no_such_row());
    }
    let id = claim_id(new.subject, &new.predicate, &new.origin);
    let key = claim_key(new.subject, id);
    refuse_if_there(view, &key)?;
    let lineage = read(&new.written_from)?;
    let state = birth(&lineage)?;
    // Settled only when what the claim is drawn from IS the admitted account: every source it names is admitted.
    let admitted = supersedes.is_none()
        && !new.written_from.is_empty()
        && new.written_from.iter().all(|source| admits(source));
    let mut how = approval_at_birth_with(
        cx.writer.class,
        new.source,
        new.stake,
        admitted,
        hold_outside,
    );
    if matches!(intent, ClaimIntent::Propose)
        || (matches!(intent, ClaimIntent::State)
            && supersedes.is_none()
            && waits_beside_a_persons_word(
                persons_word(view, new.subject, &new.predicate).as_deref(),
                &new.value,
                cx.writer.class,
            ))
    {
        how = ApprovalMove::HoldForApproval;
    }
    let approval = APPROVAL_LIFE.only(ApprovalState::Written, how)?;
    let body = ClaimBody {
        subject: new.subject,
        predicate: new.predicate,
        value: new.value,
        holds: new.holds,
        believed: Window {
            from: Some(cx.at),
            until: None,
        },
        writer: cx.writer,
        source: new.source,
        level: new.level,
        belief: BeliefState::Believed,
        approval,
        supersedes,
        replaced_by: None,
    };
    let mut batch = Batch::new()
        .expect(key.clone(), Expected::Absent)
        .put(crate::stored::draft(
            key.clone(),
            kind.name.clone(),
            new.place,
            &body,
        ));
    batch = with_lineage(batch, &key, new.place, &lineage);
    // A proposed claim is read for review and not built on: it is indexed when it is accepted.
    if state == PS::Shown && approval == ApprovalState::Approved {
        let words = claim_text(body.predicate.as_str(), &body.value);
        index_into(
            ix,
            kind,
            &written_doc(
                &key,
                new.place,
                cx.at,
                body.level,
                Some(body.value.clone()),
                &lineage,
            ),
            Some(&words),
        );
        reindex_waiting_for_batch(view, &batch, cx, ix, std::slice::from_ref(&key));
    }
    Ok((id, body, batch))
}

/// A claim whose subject is written in the same batch (a contact and its first address). `accounts`: the sources
/// that are account rows of the pack's plain table (`crate::source_in_batch::claim_sources`), read from `view`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn claim_batch_for_new_subject(
    view: &dyn View,
    ix: &mut Upkeep<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewClaim,
    admits: AdmitsImport<'_>,
    hold_outside: bool,
    accounts: &BTreeSet<RowKey>,
) -> Result<(ClaimId, ClaimBody, Batch), Refusal> {
    claim_batch(
        view,
        ix,
        kind,
        cx,
        new,
        None,
        ClaimIntent::State,
        false,
        admits,
        hold_outside,
        &|from| lineage_read(view, from, accounts),
    )
}

/// True when the import Setting in force at a source row (a connected account) is the Owner's standing admission of
/// its imported claims (`core_decls::setting::import_settles_key`). The Gate reads the Setting; Memory only asks,
/// for EVERY source a claim names: a claim drawn from an admitted account beside any other source is held.
pub type AdmitsImport<'a> = &'a dyn Fn(&RowKey) -> bool;

/// Admits no import source. For Outside writers, `memory.hold_outside_claims` holds ordinary
/// claims when enabled; critical claims are always held (see [`approval_at_birth_with`]).
pub(crate) fn admits_none(_: &RowKey) -> bool {
    false
}

/// States a claim about an entity. Approved at birth or held for approval by
/// [`approval_at_birth`]; held as well when it disagrees with a person's word (ARCH-0040).
pub fn state_claim(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewClaim,
) -> Result<(ClaimId, Batch), Refusal> {
    state_claim_holding_outside(view, kind, cx, new, false)
}

/// [`state_claim`] with the vault Setting [`crate::KEY_HOLD_OUTSIDE_CLAIMS`] (`hold_outside`).
pub fn state_claim_holding_outside(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewClaim,
    hold_outside: bool,
) -> Result<(ClaimId, Batch), Refusal> {
    state_claim_admitted(
        view,
        kind,
        cx,
        new,
        &admits_none,
        hold_outside,
        &BTreeSet::new(),
        true,
    )
}

/// [`state_claim`] under the import Setting: an ordinary claim labelled imported whose every source is admitted
/// (`admits`) is approved at birth ([`crate::belief::approval_at_birth_with`]). `accounts` as for
/// [`claim_batch_for_new_subject`].
/// `about_entity`: false for a claim about a record (need CHAN-R3), whose subject is no entity that stands.
#[allow(clippy::too_many_arguments)]
pub(crate) fn state_claim_admitted(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewClaim,
    admits: AdmitsImport<'_>,
    hold_outside: bool,
    accounts: &BTreeSet<RowKey>,
    about_entity: bool,
) -> Result<(ClaimId, Batch), Refusal> {
    let mut ix = Upkeep::new(view);
    let (id, _, batch) = claim_batch(
        view,
        &mut ix,
        kind,
        cx,
        new,
        None,
        ClaimIntent::State,
        about_entity,
        admits,
        hold_outside,
        &|from| lineage_read(view, from, accounts),
    )?;
    Ok((id, batch.and(ix.finish())))
}

/// Record an authorized consolidation decision, not a new belief about the subject.
/// Only the open marker can name proposals; the answer must cite the approved marker.
pub fn state_settlement_bookkeeping(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewClaim,
) -> Result<(ClaimId, Batch), Refusal> {
    use core_rows::store::SettlementBookkeeping::{ConflictOpen, ConflictResolved};

    states_beliefs(cx.writer.class)?;
    let source = match cx.writer.class {
        WriterClass::Outside => Source::ToolOutput,
        _ => Source::Inferred,
    };
    if new.predicate != kind.name
        || new.stake != Stake::Ordinary
        || new.source != source
        || new.written_from.iter().any(|k| k.table != TABLE_CLAIM)
    {
        return Err(not_shown());
    }
    let marker = match (&kind.settlement_bookkeeping, new.written_from.as_slice()) {
        (Some(ConflictOpen), members) if new.value.is_empty() && members.len() >= 2 => true,
        (Some(ConflictResolved { open_kind }), [from])
            if !new.value.is_empty() && view.get(from).is_some_and(|r| &r.kind == open_kind) =>
        {
            false
        }
        _ => return Err(not_shown()),
    };
    let mut ix = Upkeep::new(view);
    let (id, _, batch) = claim_batch(
        view,
        &mut ix,
        kind,
        cx,
        new,
        None,
        ClaimIntent::Settlement,
        true,
        &admits_none,
        false,
        &|from| {
            if marker {
                crate::lineage::conflict_members(view, from)
            } else {
                lineage_read(view, from, &BTreeSet::new())
            }
        },
    )?;
    Ok((id, batch.and(ix.finish())))
}

/// Writes the close of a claim in place: the only change ME-1 allows on an old claim. The claim
/// is stamped again, so its index entries are written again with the new moment.
#[allow(clippy::too_many_arguments)]
fn close_claim(
    view: &dyn View,
    ix: &mut Upkeep<'_>,
    key: RowKey,
    row: Row,
    mut body: ClaimBody,
    to: BeliefState,
    by: Option<ClaimId>,
    at: Moment,
) -> Batch {
    body.belief = to;
    body.replaced_by = by;
    body.believed.until = (to != BeliefState::Believed).then_some(at);
    let lineage = lineage_carried(view, &key);
    reindex_in_place(
        view,
        ix,
        &written_doc(
            &key,
            row.place,
            at,
            body.level,
            Some(body.value.clone()),
            &lineage,
        ),
        &body.predicate,
    );
    Batch::new()
        .expect(key.clone(), Expected::Version(row.version()))
        .put(crate::stored::draft(key, row.kind, row.place, &body))
}

/// Replaces a believed claim with a newer one beside it. The old claim keeps its content and
/// stays readable as history; it is closed in place, with a link from new to old (ME-1). A model
/// never replaces what a person stated (ME-2). When the newer claim is held for approval, the old
/// one is closed only when it is accepted (ARCH-0040 `mcp:5`).
pub fn supersede_claim(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    old: ClaimId,
    new: NewClaim,
) -> Result<(ClaimId, Batch), Refusal> {
    supersede_claim_holding_outside(view, kind, cx, old, new, false)
}

/// [`supersede_claim`] with the vault Setting [`crate::KEY_HOLD_OUTSIDE_CLAIMS`] (`hold_outside`).
pub fn supersede_claim_holding_outside(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    old: ClaimId,
    new: NewClaim,
    hold_outside: bool,
) -> Result<(ClaimId, Batch), Refusal> {
    supersede_with_approval(view, kind, cx, old, new, hold_outside)
        .map(|(id, _, batch)| (id, batch))
}

/// Return the actual birth decision alongside the batch, so the journal records
/// a replacement only when the old head was closed.
pub fn supersede_with_approval(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    old: ClaimId,
    new: NewClaim,
    hold_outside: bool,
) -> Result<(ClaimId, ApprovalState, Batch), Refusal> {
    let old_key = claim_key(new.subject, old);
    let (old_row, old_body) = claim_row(view, &old_key).ok_or_else(no_such_row)?;
    if presence(view, &old_key) != Some(PS::Shown) {
        return Err(not_shown());
    }
    if old_body.predicate != new.predicate {
        return Err(Refusal::new(
            words::NOT_THE_SAME_BELIEF,
            "a claim replaces only a claim of its subject and predicate",
        ));
    }
    BELIEF_LIFE.go(old_body.belief, BeliefMove::Replace, BeliefState::Replaced)?;
    may_replace(old_body.writer.class, old_body.source, cx.writer.class)?;
    let mut ix = Upkeep::new(view);
    let (id, body, mut batch) = claim_batch(
        view,
        &mut ix,
        kind,
        cx,
        new,
        Some(old),
        ClaimIntent::State,
        true,
        &admits_none,
        hold_outside,
        &|from| lineage_for(view, from),
    )?;
    if body.approval == ApprovalState::Approved {
        batch = batch.and(close_claim(
            view,
            &mut ix,
            old_key,
            old_row,
            old_body,
            BeliefState::Replaced,
            Some(id),
            cx.at,
        ));
    }
    Ok((id, body.approval, batch.and(ix.finish())))
}

/// A suggestion, not a replacement. In particular even a human caller cannot approve
/// it through this move. Acceptance still has to pass `may_replace`.
pub fn propose_claim(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    old: ClaimId,
    new: NewClaim,
) -> Result<(ClaimId, Batch), Refusal> {
    let key = claim_key(new.subject, old);
    let (row, head) = claim_row(view, &key).ok_or_else(no_such_row)?;
    if presence(view, &key) != Some(PS::Shown)
        || head.belief != BeliefState::Believed
        || head.approval != ApprovalState::Approved
        || head.predicate != new.predicate
        || row.kind != kind.name
        || row.place != new.place
    {
        return Err(not_shown());
    }
    let mut ix = Upkeep::new(view);
    let (id, _, batch) = claim_batch(
        view,
        &mut ix,
        kind,
        cx,
        new,
        Some(old),
        ClaimIntent::Propose,
        true,
        &admits_none,
        true,
        &|from| lineage_for(view, from),
    )?;
    Ok((
        id,
        batch
            .expect(key, Expected::Version(row.version()))
            .and(ix.finish()),
    ))
}

/// Add evidence, never changing the statement or claiming its authorship. Reindex
/// with the new floor and stamp; do not lose a source (or a seal) on a later write.
pub fn support_claim(
    view: &dyn View,
    cx: &WriteContext,
    key: &RowKey,
    from: &[RowKey],
) -> Result<Batch, Refusal> {
    states_beliefs(cx.writer.class)?;
    let (row, head) = claim_row(view, key).ok_or_else(no_such_row)?;
    if presence(view, key) != Some(PS::Shown)
        || head.belief != BeliefState::Believed
        || head.approval != ApprovalState::Approved
        || from.is_empty()
    {
        return Err(not_shown());
    }
    let mut lineage = lineage_for(view, from)?;
    if lineage.sources.contains_key(key) {
        return Err(not_shown());
    }
    lineage.join(lineage_carried(view, key));
    if lineage.sealed.is_some()
        || lineage
            .sources
            .values()
            .any(|s| *s == crate::SourceMark::Unknown)
    {
        return Err(not_shown());
    }
    let side = lineage_key(key);
    let expected = view
        .get(&side)
        .map_or(Expected::Absent, |r| Expected::Version(r.version()));
    let mut ix = Upkeep::new(view);
    reindex_in_place(
        view,
        &mut ix,
        &written_doc(
            key,
            row.place,
            cx.at,
            head.level,
            Some(head.value.clone()),
            &lineage,
        ),
        &head.predicate,
    );
    let batch = Batch::new()
        .expect(key.clone(), Expected::Version(row.version()))
        .expect(side, expected)
        .put(crate::stored::draft(
            key.clone(),
            row.kind,
            row.place,
            &head,
        ));
    Ok(with_lineage(batch, key, row.place, &lineage).and(ix.finish()))
}

/// Undo precisely the close of the reciprocal pair. Both rows keep their words,
/// author and lineage; the new stamps record who took the replacement back.
pub fn revert_claim(
    view: &dyn View,
    cx: &WriteContext,
    subject: EntityId,
    prior: ClaimId,
    replacement: ClaimId,
    owner: bool,
) -> Result<Batch, Refusal> {
    let old = claim_key(subject, prior);
    let new = claim_key(subject, replacement);
    let (a, first) = claim_row(view, &old).ok_or_else(no_such_row)?;
    let (b, last) = claim_row(view, &new).ok_or_else(no_such_row)?;
    if (!owner && cx.writer.id != last.writer.id)
        || a.place != b.place
        || a.kind != b.kind
        || first.predicate != last.predicate
        || first.replaced_by != Some(replacement)
        || last.supersedes != Some(prior)
        || first.approval != ApprovalState::Approved
        || last.approval != ApprovalState::Approved
        || presence(view, &old) != Some(PS::Shown)
        || presence(view, &new) != Some(PS::Shown)
    {
        return Err(not_shown());
    }
    may_replace(last.writer.class, last.source, cx.writer.class)?;
    let back = BELIEF_LIFE.go(first.belief, BeliefMove::Revert, BeliefState::Believed)?;
    let gone = BELIEF_LIFE.go(last.belief, BeliefMove::Withdraw, BeliefState::Withdrawn)?;
    let mut ix = Upkeep::new(view);
    let restore = close_claim(view, &mut ix, old, a, first, back, None, cx.at);
    let withdraw = close_claim(view, &mut ix, new, b, last, gone, None, cx.at);
    Ok(restore.and(withdraw).and(ix.finish()))
}

/// Read earlier items of a multi-claim write with the stamp of the same act.
/// Their lineage is visible too, so a marker inherits all of its members' sources.
pub fn claims_in_batch<'a>(
    view: &'a dyn View,
    batch: &'a Batch,
    stamp: &'a core_rows::store::Stamp,
) -> impl View + 'a {
    crate::word_band::BatchView {
        view,
        batch,
        stamp,
        use_draft_wb_stamp: false,
    }
}

/// Undo a withdrawal, not a replacement or an approval decision. Only the
/// withdrawing actor or the Owner can reopen the original belief window.
pub fn restore_withdrawn_claim(
    view: &dyn View,
    cx: &WriteContext,
    subject: EntityId,
    id: ClaimId,
    owner: bool,
) -> Result<Batch, Refusal> {
    let key = claim_key(subject, id);
    let (row, body) = claim_row(view, &key).ok_or_else(no_such_row)?;
    if presence(view, &key) != Some(PS::Shown)
        || body.subject != subject
        || body.belief != BeliefState::Withdrawn
        || body.approval != ApprovalState::Approved
        || (!owner && cx.writer.id != row.stamp.who)
    {
        return Err(not_shown());
    }
    may_replace(body.writer.class, body.source, cx.writer.class)?;
    let back = BELIEF_LIFE.go(body.belief, BeliefMove::Revert, BeliefState::Believed)?;
    let mut ix = Upkeep::new(view);
    let batch = close_claim(view, &mut ix, key, row, body, back, None, cx.at);
    Ok(batch.and(ix.finish()))
}

/// Withdraws a believed claim: it is closed; nothing is deleted.
pub fn withdraw_claim(
    view: &dyn View,
    cx: &WriteContext,
    subject: EntityId,
    id: ClaimId,
) -> Result<Batch, Refusal> {
    let key = claim_key(subject, id);
    let (row, body) = claim_row(view, &key).ok_or_else(no_such_row)?;
    if presence(view, &key) != Some(PS::Shown) {
        return Err(not_shown());
    }
    BELIEF_LIFE.go(body.belief, BeliefMove::Withdraw, BeliefState::Withdrawn)?;
    let mut ix = Upkeep::new(view);
    let batch = close_claim(
        view,
        &mut ix,
        key,
        row,
        body,
        BeliefState::Withdrawn,
        None,
        cx.at,
    );
    Ok(batch.and(ix.finish()))
}

/// Accepts a claim held for approval: it is believed from now, indexed, and the claim it
/// replaces is closed. Who may accept is the Gate's and Check-in's to judge.
pub fn accept_claim(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    subject: EntityId,
    id: ClaimId,
) -> Result<Batch, Refusal> {
    let key = claim_key(subject, id);
    let (row, mut body) = claim_row(view, &key).ok_or_else(no_such_row)?;
    if row.kind != kind.name {
        return Err(Refusal::new(
            words::WRONG_SHAPE,
            "the claim is not of this kind",
        ));
    }
    if presence(view, &key) != Some(PS::Shown) {
        return Err(not_shown());
    }
    body.approval =
        APPROVAL_LIFE.go(body.approval, ApprovalMove::Accept, ApprovalState::Approved)?;
    body.believed = Window {
        from: Some(cx.at),
        until: None,
    };
    let mut batch = Batch::new()
        .expect(key.clone(), Expected::Version(row.version()))
        .put(crate::stored::draft(
            key.clone(),
            row.kind.clone(),
            row.place,
            &body,
        ));
    let mut ix = Upkeep::new(view);
    if let Some(old) = body.supersedes {
        let old_key = claim_key(subject, old);
        if let Some((orow, obody)) = claim_row(view, &old_key)
            && obody.belief == BeliefState::Believed
            && presence(view, &old_key) == Some(PS::Shown)
        {
            BELIEF_LIFE.go(obody.belief, BeliefMove::Replace, BeliefState::Replaced)?;
            may_replace(obody.writer.class, obody.source, body.writer.class)?;
            batch = batch.and(close_claim(
                view,
                &mut ix,
                old_key,
                orow,
                obody,
                BeliefState::Replaced,
                Some(id),
                cx.at,
            ));
        }
    }
    let lineage = lineage_carried(view, &key);
    let words = claim_text(body.predicate.as_str(), &body.value);
    index_into(
        &mut ix,
        kind,
        &written_doc(
            &key,
            row.place,
            cx.at,
            body.level,
            Some(body.value.clone()),
            &lineage,
        ),
        Some(&words),
    );
    reindex_waiting_for_batch(view, &batch, cx, &mut ix, std::slice::from_ref(&key));
    Ok(batch.and(ix.finish()))
}

/// Rejects a claim held for approval. It stays as history, never believed.
pub fn reject_claim(view: &dyn View, subject: EntityId, id: ClaimId) -> Result<Batch, Refusal> {
    let key = claim_key(subject, id);
    let (row, mut body) = claim_row(view, &key).ok_or_else(no_such_row)?;
    body.approval =
        APPROVAL_LIFE.go(body.approval, ApprovalMove::Reject, ApprovalState::Rejected)?;
    Ok(Batch::new()
        .expect(key.clone(), Expected::Version(row.version()))
        .put(crate::stored::draft(key, row.kind, row.place, &body)))
}

// ---------------------------------------------------------------------------------------------
// Edges
// ---------------------------------------------------------------------------------------------

/// Puts an edge between two entities that are there.
pub fn put_edge(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewEdge,
) -> Result<Batch, Refusal> {
    put_edge_read(view, kind, cx, new, &|from| lineage_for(view, from))
}

/// [`put_edge`] with the lineage of the sources made by `read` (`crate::put_edge_in_batch`).
pub(crate) fn put_edge_read(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewEdge,
    read: &dyn Fn(&[RowKey]) -> Result<Lineage, Refusal>,
) -> Result<Batch, Refusal> {
    check_shape(kind, &TABLE_EDGE, kind.shape == Shape::Table)?;
    writes_content(cx.writer.class)?;
    if !new.weight.is_finite() {
        return Err(Refusal::new(
            words::WEIGHT_NOT_FINITE,
            "an edge's weight is a finite number",
        ));
    }
    if !shown_or_archived(view, &entity_key(new.from))
        || !shown_or_archived(view, &entity_key(new.to))
    {
        return Err(no_such_row());
    }
    let key = edge_key(new.from, new.to, &new.relation);
    refuse_if_there(view, &key)?;
    let lineage = read(&new.written_from)?;
    let state = birth(&lineage)?;
    let body = EdgeBody {
        from: new.from,
        to: new.to,
        relation: new.relation,
        weight: new.weight,
        level: new.level,
        writer: cx.writer,
    };
    let mut batch = Batch::new()
        .expect(key.clone(), Expected::Absent)
        .put(crate::stored::draft(
            key.clone(),
            kind.name.clone(),
            new.place,
            &body,
        ));
    batch = with_lineage(batch, &key, new.place, &lineage);
    let mut ix = Upkeep::new(view);
    if state == PS::Shown {
        let mut doc = written_doc(&key, new.place, cx.at, body.level, None, &lineage);
        doc.edges = vec![(body.from.0, body.to.0, body.weight)];
        index_into(&mut ix, kind, &doc, None);
        reindex_waiting_for_batch(view, &batch, cx, &mut ix, std::slice::from_ref(&key));
    }
    Ok(batch.and(ix.finish()))
}

/// Writes an edge's weight in place (ME-1 lets it change in place).
pub fn set_edge_weight(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    key: &RowKey,
    weight: f32,
) -> Result<Batch, Refusal> {
    writes_content(cx.writer.class)?;
    if !weight.is_finite() {
        return Err(Refusal::new(
            words::WEIGHT_NOT_FINITE,
            "an edge's weight is a finite number",
        ));
    }
    if key.table != TABLE_EDGE {
        return Err(no_such_row());
    }
    let row = view.get(key).ok_or_else(no_such_row)?;
    let mut body = row.body::<EdgeBody>().ok_or_else(no_such_row)?;
    if presence(view, key) != Some(PS::Shown) {
        return Err(not_shown());
    }
    body.weight = weight;
    let batch = Batch::new()
        .expect(key.clone(), Expected::Version(row.version()))
        .put(crate::stored::draft(
            key.clone(),
            row.kind.clone(),
            row.place,
            &body,
        ));
    let mut ix = Upkeep::new(view);
    let mut doc = written_doc(
        key,
        row.place,
        cx.at,
        body.level,
        None,
        &lineage_carried(view, key),
    );
    doc.edges = vec![(body.from.0, body.to.0, weight)];
    index_into(&mut ix, kind, &doc, None);
    Ok(batch.and(ix.finish()))
}

// ---------------------------------------------------------------------------------------------
// Archive, delete, redaction
// ---------------------------------------------------------------------------------------------

/// Archives a row: a local mark; the body stays (ME-9: archive is never erase). Its index entries
/// go in the same batch: the index holds only rows that are shown, so a search counts no
/// archived row; the trash is read from the rows themselves.
// TRIAL[memory-14]: an archive takes the row's index entries out and a restore owes them again; table 1.5 says only "a local mark".
pub fn archive(view: &dyn View, cx: &WriteContext, key: &RowKey) -> Result<Batch, Refusal> {
    if !is_content_table(&key.table) {
        return Err(no_such_row());
    }
    let from = presence(view, key).ok_or_else(no_such_row)?;
    // The inverse of the restore of a row that was archived and then sealed: the mark goes back
    // and the seal stands (the table has no row Archive from Sealed).
    if !(from == PS::Sealed && !crate::marks::is_archived(view, key)) {
        PRESENCE_LIFE.go(from, PM::Archive, PS::Archived)?;
    }
    let row = view.get(key).ok_or_else(no_such_row)?;
    let mut ix = Upkeep::new(view);
    ix.remove(key);
    let batch = Batch::new()
        .expect(archive_key(key), Expected::Absent)
        .put(archive_draft(key, row.place, cx.at));
    Ok(batch.and(ix.finish()))
}

/// Lift the archive mark and restore the time order in the same commit. Search entries
/// still need the kind declaration, so the next tick drains [`WORK_INDEX_OWED`] for them.
pub fn restore(view: &dyn View, key: &RowKey) -> Result<Batch, Refusal> {
    let from = presence(view, key).ok_or_else(no_such_row)?;
    // A restore lifts the local archive mark and nothing else. A row that was archived and then
    // sealed reads as sealed (the seal stands above the mark), and the table of "whether a row is
    // still there" has no row for it: its restore leaves it sealed, for the Owner to open.
    if !(from == PS::Sealed && crate::marks::is_archived(view, key)) {
        PRESENCE_LIFE.go(from, PM::Restore, PS::Shown)?;
    }
    let batch = Batch::new()
        .expect(archive_key(key), Expected::Present)
        .delete(archive_key(key))
        .owe(WORK_INDEX_OWED, encode_row_key(key));
    let Some(doc) = crate::indexing::order_doc_for_restore(view, key) else {
        return Ok(batch);
    };
    let mut ix = Upkeep::new(view);
    ix.order(&doc);
    ix.refresh_head(view, key);
    Ok(batch.and(ix.finish()))
}

/// Why a row is deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteCause {
    /// Someone with the power asked.
    Asked,
    /// A retention rule dropped it: what was derived from it is sealed in the same commit (ME-13).
    Retention,
}

/// Deletes a row and its parts: the delete mark, then the live rows and the index entries go, in
/// one batch. A delete already applied changes nothing (ME-10). A deleted row can come back from a
/// backup while the backup is kept; an arrival cannot bring it back (ME-4, ME-9).
// TRIAL[memory-12]: a delete asked by a person does not follow lineage; what was derived stays readable by the sources it carries.
pub fn delete(
    view: &dyn View,
    cx: &WriteContext,
    key: &RowKey,
    cause: DeleteCause,
) -> Result<Batch, Refusal> {
    delete_by(view, None, cx, key, cause).map(|(_, batch)| batch)
}

/// [`delete`] with the declared kinds in force: the rows of the kinds the row's kind declares as
/// erased with it go in the same batch (`crate::erased_with`, need G85), each under its own mark.
///
/// It answers, beside the batch, the STATEMENT of what the batch takes, as [`erase_taken_with`] does: the asked
/// row first, then every row that goes with it, each with its kind, its writer and its place. Those rows may be
/// another writer's, in another place: the caller judges every row of the statement before it commits the
/// batch. A delete already applied takes no row and its statement's reach is empty.
pub fn delete_with(
    view: &dyn View,
    kinds: &Register<KindDecl>,
    cx: &WriteContext,
    key: &RowKey,
    cause: DeleteCause,
) -> Result<(EraseStatement, Batch), Refusal> {
    delete_by(view, Some(kinds), cx, key, cause)
}

fn delete_by(
    view: &dyn View,
    kinds: Option<&Register<KindDecl>>,
    cx: &WriteContext,
    key: &RowKey,
    cause: DeleteCause,
) -> Result<(EraseStatement, Batch), Refusal> {
    delete_tree(view, kinds, cx, key, cause, &[], |_, _| Ok(Batch::new()))
}

/// [`delete_by`] that also takes the rows `also` (children the caller's pick takes with it, need TASK-DEL), each
/// with what goes with it, and joins `more`, made with the same index upkeep on the statement taken.
pub(crate) fn delete_tree<'v>(
    view: &'v dyn View,
    kinds: Option<&Register<KindDecl>>,
    cx: &WriteContext,
    key: &RowKey,
    cause: DeleteCause,
    also: &[RowKey],
    more: impl FnOnce(&mut Upkeep<'v>, &EraseStatement) -> Result<Batch, Refusal>,
) -> Result<(EraseStatement, Batch), Refusal> {
    asked_for_content(kinds, key)?;
    let from = presence(view, key).ok_or_else(no_such_row)?;
    if from == PS::Deleted || from.is_erase() {
        return Ok((
            EraseStatement {
                asked: key.clone(),
                reach: Vec::new(),
            },
            Batch::new(),
        ));
    }
    PRESENCE_LIFE.go(from, PM::Delete, PS::Deleted)?;
    let by_retention = cause == DeleteCause::Retention;
    // What goes with it: its parts and what its kind declares, and theirs; a delete follows no other lineage.
    let mut statement = erase_statement_met(view, kinds, key, Walk::Delete).0;
    for row in also {
        PRESENCE_LIFE.go(
            presence(view, row).ok_or_else(no_such_row)?,
            PM::Delete,
            PS::Deleted,
        )?;
        join_reach(
            &mut statement,
            erase_statement_met(view, kinds, row, Walk::Delete).0,
        );
    }
    statement
        .reach
        .retain(|r| r.key == *key || mark_of(view, &r.key).is_none_or(|m| !m.keeps_out()));
    let parts: Vec<RowKey> = statement.keys().into_iter().skip(1).collect();
    let mut ix = Upkeep::new(view);
    // Each mark keeps the name of its row's kind (`mark_draft` reads it from the row): a later erase reads it there.
    let mut batch = remove_row(
        view,
        &mut ix,
        key,
        &Mark::Deleted {
            at: cx.at,
            by_retention,
            parts: parts.clone(),
            kind: None,
        },
    );
    for p in &parts {
        batch = batch.and(remove_row(
            view,
            &mut ix,
            p,
            &Mark::Deleted {
                at: cx.at,
                by_retention,
                parts: Vec::new(),
                kind: None,
            },
        ));
    }
    reindex_entities_losing_edits(view, &mut ix, &statement.keys());
    if by_retention {
        let gone: BTreeSet<RowKey> = std::iter::once(key.clone()).chain(parts).collect();
        batch = batch.and(seal_derived(
            view,
            &mut ix,
            &gone,
            SealCause::SourceDropped,
        )?);
    }
    let more = more(&mut ix, &statement)?;
    Ok((statement, batch.and(more).and(ix.finish())))
}

/// Adds to `statement` every row `other` reaches that it does not name yet.
fn join_reach(statement: &mut EraseStatement, other: EraseStatement) {
    for reached in other.reach {
        if !statement.reach.iter().any(|r| r.key == reached.key) {
            statement.reach.push(reached);
        }
    }
}

/// A retention rule drops a row: a delete, and what was derived from it is sealed in the same commit.
pub fn drop_by_retention(
    view: &dyn View,
    cx: &WriteContext,
    key: &RowKey,
) -> Result<Batch, Refusal> {
    delete(view, cx, key, DeleteCause::Retention)
}

/// An edit has no postings of its own. Its kind tells us nothing about the
/// entity's indexing policy, so retain the parts the entity already had.
fn reindex_document(view: &dyn View, ix: &mut Upkeep<'_>, entity: EntityId) {
    let key = entity_key(entity);
    let Some((_, doc, _)) = crate::indexing::stored_doc(view, &key) else {
        ix.remove(&key);
        return;
    };
    let list = RowKey::new(crate::index::TABLE_ROW, encode_row_key(&key));
    if let Some(entries) = view
        .get(&list)
        .and_then(|r| r.body::<crate::index::RowEntries>())
    {
        let indexed = core_rows::store::Indexed {
            words: entries.length.is_some(),
            vector: entries.text,
            graph: !entries.edges.is_empty(),
        };
        ix.index(&doc, &indexed);
    } else {
        ix.order(&doc);
    }
    ix.refresh_head(view, &key);
}

/// Replace a row's words, rebuild the entries that contained them and seal its
/// dependants in the same commit (R5; ME-13).
pub fn redact(
    view: &dyn View,
    kind: &KindDecl,
    cx: &WriteContext,
    key: &RowKey,
    redacted: String,
) -> Result<Batch, Refusal> {
    let from = presence(view, key).ok_or_else(no_such_row)?;
    PRESENCE_LIFE.go(from, PM::Redact, from)?;
    let row = view.get(key).ok_or_else(no_such_row)?;
    if row.kind != kind.name {
        return Err(Refusal::new(
            words::WRONG_SHAPE,
            "the row is not of this kind",
        ));
    }
    let not_redactable = || {
        Refusal::new(
            words::NOT_REDACTABLE,
            "expected a record, claim, entity or document edit",
        )
    };
    let body = if key.table == TABLE_RECORD {
        let mut b = row.body::<RecordBody>().ok_or_else(not_redactable)?;
        b.text = redacted;
        crate::stored::bytes(&b)
    } else if key.table == TABLE_CLAIM {
        let mut b = row.body::<ClaimBody>().ok_or_else(not_redactable)?;
        b.value = redacted;
        crate::stored::bytes(&b)
    } else if key.table == TABLE_ENTITY {
        let mut b = row.body::<EntityBody>().ok_or_else(not_redactable)?;
        for value in b.fields.values_mut() {
            value.clone_from(&redacted);
        }
        b.label = redacted;
        crate::stored::bytes(&b)
    } else if key.table == TABLE_DOCUMENT && row.kind == KIND_DOCUMENT_EDIT {
        let mut b = row.body::<DocumentEdit>().ok_or_else(not_redactable)?;
        if crate::document_key_parts(key).map(|p| p.0) != Some(b.entity) {
            return Err(not_redactable());
        }
        b.insert = redacted;
        crate::stored::bytes(&b)
    } else if key.table == TABLE_DOCUMENT && row.kind == KIND_DOCUMENT_OP {
        let mut b = row.body::<OpRow>().ok_or_else(not_redactable)?;
        let Some((entity, id)) = crate::text_ops::op_of_key(key) else {
            return Err(not_redactable());
        };
        let already_redacted = matches!(mark_of(view, key), Some(Mark::Redacted { .. }));
        if b.op.document.entity != entity
            || (!already_redacted
                && (b.op.emptied > 0
                    || !b.redaction_splits.is_empty()
                    || crate::text_ops::op_id(&b) != id))
        {
            return Err(not_redactable());
        }
        let prev_insert = u32::try_from(b.op.insert.chars().count()).unwrap_or(u32::MAX);
        let next_insert = u32::try_from(redacted.chars().count()).unwrap_or(u32::MAX);
        let max_emptied = (crate::text_ops::MAX_REDACTIONS_PER_OP as u32 + 1)
            * crate::text_ops::MOST_CHARS_OF_ONE_OP;
        let Some(next_emptied) = b.op.emptied.checked_add(prev_insert) else {
            return Err(not_redactable());
        };
        if prev_insert > crate::text_ops::MOST_CHARS_OF_ONE_OP
            || next_insert > crate::text_ops::MOST_CHARS_OF_ONE_OP
            || next_emptied > max_emptied
            || !crate::text_ops::valid_redaction_generations(
                b.op.emptied,
                prev_insert,
                &b.redaction_splits,
            )
        {
            return Err(not_redactable());
        }
        if b.op.emptied > 0 && prev_insert > 0 {
            if b.redaction_splits.len() >= crate::text_ops::MAX_REDACTIONS_PER_OP {
                return Err(not_redactable());
            }
            b.redaction_splits.push(b.op.emptied);
        }
        b.op.emptied = next_emptied;
        b.op.insert = redacted;
        crate::stored::bytes(&b)
    } else {
        return Err(not_redactable());
    };
    let draft = Draft::new(key.clone(), row.kind.clone(), row.place, body)
        .with_readers(row.readers.clone());
    let mut batch = Batch::new()
        .expect(key.clone(), Expected::Version(row.version()))
        .put(draft);
    if let Some(d) = mark_draft(view, key, row.place.world, &Mark::Redacted { at: cx.at }) {
        batch = batch.put(d);
    }
    let mut ix = Upkeep::new(view);
    // Fold the replacement at the original edit's position, not as one more
    // splice at the head. The edited entity keeps its own stamp.
    let after = crate::word_band::BatchView {
        view,
        batch: &batch,
        stamp: &core_rows::store::Stamp {
            when: cx.at,
            who: cx.writer.id,
            ..row.stamp
        },
        use_draft_wb_stamp: false,
    };
    if let Some(entity) = crate::entity_of_document_key(key) {
        reindex_document(&after, &mut ix, entity);
    } else if let Some((_, doc, words)) = crate::indexing::stored_doc(&after, key) {
        index_into(&mut ix, kind, &doc, words.as_deref());
        ix.refresh_head(&after, key);
    } else {
        ix.remove(key);
    }
    batch = batch.and(seal_derived(
        view,
        &mut ix,
        &BTreeSet::from([key.clone()]),
        SealCause::SourceRedacted,
    )?);
    Ok(batch.and(ix.finish()))
}

// ---------------------------------------------------------------------------------------------
// Erase
// ---------------------------------------------------------------------------------------------

/// The first commit of an erase. For every row the statement reaches: the soft mark and the
/// emptied body; on the asked row's mark, the case with the list of rows still to purge; and the
/// marker of the purge owed (ME-3, ME-12). Nothing is purged yet, and no sweep job is written
/// (ME-5). The Gate's receipt that the erase was begun joins it.
pub fn erase_begin(
    view: &dyn View,
    cx: &WriteContext,
    key: &RowKey,
) -> Result<(EraseStatement, Batch), Refusal> {
    erase_begin_by(view, cx, key, DERIVED_ON_ERASE)
}

/// [`erase_begin`] under one reading of what an erase does to a derived row (TRIAL[memory-9]).
pub(crate) fn erase_begin_by(
    view: &dyn View,
    cx: &WriteContext,
    key: &RowKey,
    reading: DerivedOnErase,
) -> Result<(EraseStatement, Batch), Refusal> {
    asked_for_content(None, key)?;
    let from = presence(view, key).ok_or_else(no_such_row)?;
    if from.is_erase() {
        return Err(Refusal::new(
            words::ERASE_BEGUN,
            "the erase of this row has already begun",
        ));
    }
    PRESENCE_LIFE.go(from, PM::EraseBegin, PS::EraseBegun)?;
    let statement = erase_statement_met(view, None, key, Walk::Erase(reading)).0;
    let reach = statement.keys();
    let mut batch = Batch::new();
    // The emptied body leaves the index with it: an erasing row is not shown, and the copy of its
    // text the index keeps (TRIAL[memory-index-4]) must not outlive the body. The purge removes
    // whatever is left (ME-8).
    // TRIAL[memory-14]: the first commit takes the reached rows' index entries out; ME-8 says only "in the same transaction as the purge".
    let mut ix = Upkeep::new(view);
    for k in &reach {
        ix.remove(k);
        let Some(world) = world_of(view, k) else {
            continue;
        };
        if let Some(row) = view.get(k).filter(|r| !r.body.is_empty()) {
            batch = batch
                .expect(k.clone(), Expected::Version(row.version()))
                .put(Draft::new(
                    k.clone(),
                    row.kind.clone(),
                    row.place,
                    Vec::new(),
                ));
        }
        let detail = (k == key).then(|| EraseCase {
            reach: reach.clone(),
            ..EraseCase::default()
        });
        let mark = Mark::Erased {
            at: cx.at,
            case: key.clone(),
            stage: PS::EraseBegun,
            detail,
            kind: None,
        };
        if let Some(marks) = mark_batch(view, k, world, &mark) {
            batch = batch.and(marks);
        }
    }
    reindex_entities_losing_edits(view, &mut ix, &reach);
    let all_by_key =
        world_of(view, key).map_or_else(Batch::new, |world| erase_marks_by_key_once(view, world));
    Ok((
        statement,
        batch
            .and(all_by_key)
            .and(ix.finish())
            .owe(words::WORK_ERASE_PURGE, key_bytes(key)),
    ))
}

/// The erase TAKEN, in one commit (card T11's first state): for every row the statement reaches
/// the permanent mark is written and the live row, its lineage, its archive mark and every index
/// entry are gone; the sweep of this machine's old carriers and the carry to the other holders
/// are owed by markers of the same commit. After it no read on this machine gives a reached row.
/// What the commit leaves here: the marks (row keys, the case's reach, the moment; no content) and
/// the two markers. The Gate joins the carrier's record and the sweep's due row to this batch.
// CHOICE[T11]: an erase asked here is taken in its first commit (mark, purge and the owed sweep and carry in one batch); "erase begun" is then a stage only of the two-commit path kept below.
pub fn erase_taken(
    view: &dyn View,
    cx: &WriteContext,
    key: &RowKey,
) -> Result<(EraseStatement, Batch), Refusal> {
    erase_taken_by(view, None, cx, key)
}

/// [`erase_taken`] with the declared kinds in force: the erase also reaches the rows of the kinds
/// each reached row's kind declares as erased with it (`crate::erased_with`, need G85).
pub fn erase_taken_with(
    view: &dyn View,
    kinds: &Register<KindDecl>,
    cx: &WriteContext,
    key: &RowKey,
) -> Result<(EraseStatement, Batch), Refusal> {
    erase_taken_by(view, Some(kinds), cx, key)
}

fn erase_taken_by(
    view: &dyn View,
    kinds: Option<&Register<KindDecl>>,
    cx: &WriteContext,
    key: &RowKey,
) -> Result<(EraseStatement, Batch), Refusal> {
    erase_tree(view, kinds, cx, key, &[], |_, _| Ok(Batch::new()))
}

/// [`erase_taken_by`] that also takes the rows `also` (children the caller's pick takes with it, need TASK-DEL)
/// into the one case, each with what its erase reaches, and joins `more`, made with the same index upkeep on the
/// statement taken.
pub(crate) fn erase_tree<'v>(
    view: &'v dyn View,
    kinds: Option<&Register<KindDecl>>,
    cx: &WriteContext,
    key: &RowKey,
    also: &[RowKey],
    more: impl FnOnce(&mut Upkeep<'v>, &EraseStatement) -> Result<Batch, Refusal>,
) -> Result<(EraseStatement, Batch), Refusal> {
    asked_for_content(kinds, key)?;
    let begun = |row: &RowKey| -> Result<(), Refusal> {
        let from = presence(view, row).ok_or_else(no_such_row)?;
        if from.is_erase() {
            return Err(Refusal::new(
                words::ERASE_BEGUN,
                "the erase of this row has already begun",
            ));
        }
        PRESENCE_LIFE
            .go(from, PM::EraseBegin, PS::EraseBegun)
            .map(|_| ())
    };
    begun(key)?;
    PRESENCE_LIFE.go(PS::EraseBegun, PM::Purge, PS::ErasedSweepOwed)?;
    let mut statement = erase_statement_met(view, kinds, key, Walk::Erase(DERIVED_ON_ERASE)).0;
    for row in also {
        begun(row)?;
        join_reach(
            &mut statement,
            erase_statement_met(view, kinds, row, Walk::Erase(DERIVED_ON_ERASE)).0,
        );
    }
    let case = EraseCase {
        reach: statement.keys(),
        ..EraseCase::default()
    };
    // Two erases of one row built on one moment: the second is refused as stale, never applied over the first.
    let mark_as_read =
        mark_row(view, key).map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let mut ix = Upkeep::new(view);
    let more = more(&mut ix, &statement)?;
    Ok((
        statement,
        Batch::new()
            .expect(mark_key(key), mark_as_read)
            .and(purge_batch_in(view, cx, key, &case, ix))
            .and(more),
    ))
}

/// The purge of an erase begun by [`erase_begin`], tried again at `open` and `tick` until it
/// lands (ME-12): [`erase_taken`]'s batch for a case already written. A purge that already landed
/// changes nothing.
// CHOICE[C36]: an owed purge is tried again at open and at tick until it lands; the Gate drains the marker.
// TRIAL[join-T11]: `erase_begin` and this second commit stay until the Gate's erase verb answers with `erase_taken`; then both and the marker `memory.erase.purge` go.
pub fn purge(view: &dyn View, cx: &WriteContext, asked: &RowKey) -> Result<Batch, Refusal> {
    let (stage, case) = erase_case(view, asked)
        .ok_or_else(|| Refusal::new(words::NO_SUCH_ERASE, "no erase was begun for this row"))?;
    if stage != PS::EraseBegun {
        return Ok(Batch::new());
    }
    PRESENCE_LIFE.go(stage, PM::Purge, PS::ErasedSweepOwed)?;
    Ok(purge_batch(view, cx, asked, &case))
}

/// One batch: the live rows of the case's reach, their lineage and every index entry gone (the entry of an entity
/// that loses an edit and stays is built again without it), the
/// permanent mark, the sweep job owed, and the marker that lets Replica carry the erase on
/// (ME-3, ME-5, ME-8).
fn purge_batch(view: &dyn View, cx: &WriteContext, asked: &RowKey, case: &EraseCase) -> Batch {
    purge_batch_in(view, cx, asked, case, Upkeep::new(view))
}

/// [`purge_batch`] whose index upkeep `ix` may already hold the changes of rows written in the same commit.
fn purge_batch_in(
    view: &dyn View,
    cx: &WriteContext,
    asked: &RowKey,
    case: &EraseCase,
    mut ix: Upkeep<'_>,
) -> Batch {
    let mut batch =
        world_of(view, asked).map_or_else(Batch::new, |world| erase_marks_by_key_once(view, world));
    for k in &case.reach {
        let detail = (k == asked).then(|| case.clone());
        let mark = Mark::Erased {
            at: cx.at,
            case: asked.clone(),
            stage: PS::ErasedSweepOwed,
            detail,
            kind: None,
        };
        batch = batch.and(remove_row(view, &mut ix, k, &mark));
        // The erase-only binds to this row go with it (need TASK-ABOUT-READ).
        for (bind, _) in view.scan(&crate::TABLE_GOES_WITH, &key_bytes(k)) {
            batch = batch.delete(RowKey::new(crate::TABLE_GOES_WITH, bind));
        }
    }
    reindex_entities_losing_edits(view, &mut ix, &case.reach);
    // TRIAL[memory-7]: the sweep job is a marker; Memory sits below Schedule and cannot write its due row or a Run.
    batch
        .and(ix.finish())
        .owe(words::WORK_ERASE_SWEEP, key_bytes(asked))
        .owe(words::WORK_ERASE_CARRY, key_bytes(asked))
}

/// Rewrites the case on the asked row's mark, expecting the mark as it was read: two rewrites
/// built on one moment never write over each other; the second is refused stale and built again.
fn rewrite_case(
    view: &dyn View,
    cx: &WriteContext,
    asked: &RowKey,
    stage: PresenceState,
    case: EraseCase,
) -> Result<Batch, Refusal> {
    let world = world_of(view, asked)
        .ok_or_else(|| Refusal::new(words::NO_SUCH_ERASE, "the erase's mark is gone"))?;
    let mark = Mark::Erased {
        at: cx.at,
        case: asked.clone(),
        stage,
        detail: Some(case),
        kind: None,
    };
    let Some(draft) = mark_draft(view, asked, world, &mark) else {
        return Ok(Batch::new());
    };
    let mut batch = Batch::new();
    if let Some(row) = mark_row(view, asked) {
        batch = batch.expect(mark_key(asked), Expected::Version(row.version()));
    }
    Ok(batch.put(draft))
}

/// The old carriers of this machine were swept: the erase is complete on this machine. The second
/// receipt, linked to the first, is the Gate's.
pub fn sweep_done(view: &dyn View, cx: &WriteContext, asked: &RowKey) -> Result<Batch, Refusal> {
    let (stage, case) = erase_case(view, asked)
        .ok_or_else(|| Refusal::new(words::NO_SUCH_ERASE, "no erase was begun for this row"))?;
    PRESENCE_LIFE.go(stage, PM::Sweep, PS::ErasedCompleteOnMachine)?;
    rewrite_case(view, cx, asked, PS::ErasedCompleteOnMachine, case)
}

/// A machine that held the bytes confirms their erase. `held_by` is Replica's record of the
/// machines that held them, handed in. Complete in the vault only when every one has confirmed (ME-6).
///
/// The record of who confirmed is Replica's: one row per machine (`replica.erase_confirmation`,
/// replica-12), so two machines confirming at once write two rows. This case is a copy folded
/// from those rows one machine per commit (`core_replica::next_memory_confirmation`), after this
/// machine's sweep; each fold expects the mark as it read it, so two folds built on one moment
/// cannot lose a confirmation.
// CHOICE[C18]: the erase is reported complete only after every machine that held the bytes confirmed.
// TRIAL[memory-10]: Replica's rows are the record of confirmations; Memory's case folds them in one commit each, expecting the mark it read.
pub fn confirm_erase(
    view: &dyn View,
    cx: &WriteContext,
    asked: &RowKey,
    machine: Id,
    held_by: &BTreeSet<Id>,
) -> Result<Batch, Refusal> {
    let (stage, mut case) = erase_case(view, asked)
        .ok_or_else(|| Refusal::new(words::NO_SUCH_ERASE, "no erase was begun for this row"))?;
    if matches!(
        stage,
        PS::ErasedCompleteInVault | PS::ErasedClosedWithRemovedMachine
    ) {
        return Ok(Batch::new());
    }
    case.confirmed.insert(machine);
    let to = if held_by.iter().all(|m| case.confirmed.contains(m)) {
        PS::ErasedCompleteInVault
    } else {
        PS::ErasedCompleteOnMachine
    };
    PRESENCE_LIFE.go(stage, PM::Confirm, to)?;
    rewrite_case(view, cx, asked, to, case)
}

/// Closes an erase that waits on machines that never came back, once each was removed (1.9).
/// The report then names them.
pub fn close_erase_case(
    view: &dyn View,
    cx: &WriteContext,
    asked: &RowKey,
    held_by: &BTreeSet<Id>,
    removed: &BTreeSet<Id>,
) -> Result<Batch, Refusal> {
    let (stage, mut case) = erase_case(view, asked)
        .ok_or_else(|| Refusal::new(words::NO_SUCH_ERASE, "no erase was begun for this row"))?;
    let missing: BTreeSet<Id> = held_by.difference(&case.confirmed).copied().collect();
    if missing.is_empty() || !missing.is_subset(removed) {
        return Err(Refusal::new(
            words::HOLDERS_UNCONFIRMED,
            "every machine that has not confirmed must have been removed",
        ));
    }
    PRESENCE_LIFE.go(stage, PM::CloseCase, PS::ErasedClosedWithRemovedMachine)?;
    case.never_confirmed = missing;
    rewrite_case(view, cx, asked, PS::ErasedClosedWithRemovedMachine, case)
}

// ---------------------------------------------------------------------------------------------
// The ways back in
// ---------------------------------------------------------------------------------------------

/// How a row would come back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WayIn {
    /// It arrives from another machine (`receive`).
    Arrival,
    /// It is restored from a backup that is still kept.
    RestoreFromBackup,
}

/// Whether a row may come back by this way: never after an erase; after a delete only from a
/// backup (ME-4, ME-9; RP-3: "A hard delete outranks any later change that arrives").
///
/// A vector entry is the one index row that travels; it is judged by the mark of the row it was
/// made from (its key is that row's encoded key), so a late vector of an erased row is refused
/// like the row (ME-8 on the machine it arrives at).
///
/// A part of an entity (an edit of its document, a claim about it, an edge from or to it) is
/// judged by the marks of the entities it hangs from as well (third pass): it went with them, and
/// a part written on another machine that never stood here carries no mark of its own here, so
/// without this a late edit or claim would bring an erased entity's words back.
///
/// A row of a PLAIN table (a pack's) is judged by the erase marks of the keys its key hangs on as well, by any way
/// in: the question [`crate::kept_out_by_a_mark`] answers for a put made here, so a row keyed under an erased row
/// that arrives after the erase is not kept. `view` is the whole view of the vault, never a body's.
// TRIAL[memory-18]: a part written on another machine carries no mark here, so a part is judged by its entities' marks too; this refuses more than the second pass did.
pub fn admit_way_in(view: &dyn View, key: &RowKey, way: WayIn) -> Result<(), Refusal> {
    let made_from = (key.table == crate::index::TABLE_VECTOR)
        .then(|| crate::index::decode_row_key(&key.key))
        .flatten();
    let row = made_from.unwrap_or_else(|| key.clone());
    let owners = crate::keys::entities_of_part(&row)
        .into_iter()
        .map(entity_key);
    for judged in std::iter::once(row.clone()).chain(owners) {
        match mark_of(view, &judged) {
            Some(m @ Mark::Erased { .. }) => return Err(gone(&m)),
            Some(m @ Mark::Deleted { .. }) if way == WayIn::Arrival => return Err(gone(&m)),
            _ => {}
        }
    }
    // A row of a plain table hangs on a row by its KEY: one keyed at or under the key of an erased row, in whatever
    // table that row was, went with it, and a copy written elsewhere carries no mark of its own here.
    if !row.table.is_under(&crate::shapes::MEMORY)
        && crate::body_moves::hangs_on_an_erased_row(crate::SideRows(view), &row)
    {
        return Err(Refusal::new(
            words::ROW_ERASED,
            "the row hangs on the key of a row that was erased; it is never made again",
        ));
    }
    Ok(())
}

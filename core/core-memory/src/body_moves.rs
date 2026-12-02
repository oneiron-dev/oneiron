//! The moves a PACK's body may ask beyond a record (the pack briefs' shared need: an Entity with a
//! document, a Claim with sources, a row of a plain table that names its sources). Each is a pure
//! function of a view and values that answers ONE batch, as `put_record` does: Memory's own code
//! makes the lineage rows and the index entries, never the pack's.
//!
//! What every move here holds: a row named as a source, and a claim's subject, must be a row the
//! body's reader is SHOWN (`shown`, the scoped read of the door the body is handed). One that is
//! not there, withheld or not shown refuses the whole move with one word, and nothing of it is
//! copied in. The moves of `crate::moves` record such a source as unknown; a body's move refuses it.
//! Whether the kind is the pack's own, and the Grant, are the Gate's to judge.

use crate::belief::{source_fits_writer, writes_content};
use crate::index::Upkeep;
use crate::lineage::{Held, Lineage, hangs_on, lineage_draft, lineage_for, lineage_held, lineage_key};
use crate::marks::{Mark, erase_marks_all_by_key, erase_marks_at, mark_of};
use crate::moves::{claim_batch_for_new_subject, document_edits, document_text, put_entity_in};
use crate::life::PresenceState;
use crate::shapes::{ClaimId, DocumentEdit, MEMORY, TABLE_DOCUMENT, TABLE_MARK, WriteContext, WriterClass, check_origin, claim_key, entity_id, entity_key, key_from_bytes};
use crate::stored::Body;
use crate::words;
use crate::{EntityBody, EntityId};
use core_base::register::{Name, Refusal, Register};
use core_rows::memory::{NewClaim, NewEntity, SourcesOf, SourcesSeen, claim_of_key};
use core_rows::scope::level;
use core_scope::{ScopeValue, ScopeValueRules};
use core_rows::store::{Batch, DocumentForm, Draft, Expected, KindDecl, ReaderRule, Row, RowKey, Shape, View, key_in_parts, subject_of_key};

/// True when the body's reader is shown the row at a key; for the key of one edit of a document, true when
/// the reader is shown that edit (its entity, and the edit's own sources).
pub type IsShown<'a> = &'a dyn Fn(&RowKey) -> bool;

/// Memory's side rows (the mark and the lineage row) of ANY row, as the vault holds them: the Gate's whole view,
/// NEVER the view a body is handed, which gives no side row of a row outside Memory's tables. A move that must
/// know whether a plain row was erased, deleted or sealed takes this beside the body's view. Only marks, a
/// lineage row and the row that stands at the key (whether one stands, and whether the door's reader is shown
/// it) are read through it, and of what is read the body is answered
/// ONE word ([`cannot_be_made`]) and no byte: it cannot reach a row's content, nor tell an erased row from a
/// deleted one or from one it is not shown.
#[derive(Clone, Copy)]
pub struct SideRows<'a>(pub &'a dyn View);

/// The ONE answer for a plain row that cannot be made at its key, whatever Memory's side rows say of it: it was
/// erased, or deleted, or its key hangs on the key of an erased row, or a row stands there that the body's view
/// does not give as it stands, or its lineage is sealed or names a row this reader is not shown. A body must not learn which,
/// so the sentence is one too.
fn cannot_be_made() -> Refusal {
    Refusal::new(words::NOT_SHOWN, "no row can be made at this key by this reader")
}

pub(crate) fn not_shown() -> Refusal {
    Refusal::new(words::SOURCE_NOT_SHOWN, "a row named as a source or a subject is not a row this reader is shown")
}

/// Refuses the move when any source named is not shown to the reader. An edit of a document is no source of a
/// body's move: the entity is.
fn sources_shown(written_from: &[RowKey], shown: IsShown<'_>) -> Result<(), Refusal> {
    if written_from.iter().all(|key| key.table != TABLE_DOCUMENT && shown(key)) { Ok(()) } else { Err(not_shown()) }
}

/// Refuses a source that an erase or a delete took and that was not made again: its mark, read through the whole
/// view, keeps it out. A row made again at a key closed this way would name it (the lead's ruling of 2 Dec 2026:
/// nothing of the erased source is named by the new row), whoever reads; `memory.source_not_shown`, as for a
/// source the reader is not shown.
fn sources_not_taken_out(side: SideRows<'_>, written_from: &[RowKey]) -> Result<(), Refusal> {
    let taken_out = |source: &RowKey| mark_of(side.0, source).is_some_and(|mark| mark.keeps_out()) && !crate::marks::made_again(side.0, source);
    if written_from.iter().any(taken_out) { Err(not_shown()) } else { Ok(()) }
}

/// Puts an entity of a kind whose shape is `Entity`, or rewrites its small facts in place, and
/// with `new.document` writes its text document as it reads after this write: the entity, one
/// edit, their lineage and the index entries in ONE batch. The id is made from the kind and the
/// origin. It rewrites no entity the reader is not shown, and takes no source the reader is not shown.
/// THE DOCUMENT IS REPLACED WHOLE: the edit takes out every character the document holds, so a
/// document with an edit the reader is not shown is not rewritten (`memory.not_shown`).
pub fn put_entity_with_document(view: &dyn View, shown: IsShown<'_>, kind: &KindDecl, cx: &WriteContext, new: NewEntity) -> Result<(EntityId, Batch), Refusal> {
    put_entity_with_claims(view, shown, kind, cx, new, Vec::new()).map(|(id, _, batch)| (id, batch))
}

/// [`put_entity_with_document`], and claims ABOUT THAT ENTITY stated in the same batch under one index upkeep:
/// each claim's `subject` is set to the entity put, whatever it held. Each claim keeps `crate::state_claim`'s own
/// rules and names only sources the reader is shown; two claims of one id in one batch are refused.
pub fn put_entity_with_claims(
    view: &dyn View,
    shown: IsShown<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewEntity,
    claims: Vec<(&KindDecl, NewClaim)>,
) -> Result<(EntityId, Vec<ClaimId>, Batch), Refusal> {
    put_entity_with_claims_over(view, SideRows(view), shown, kind, cx, new, claims)
}

/// [`put_entity_with_claims`] with the side rows handed in (`side`, the Gate's whole view): the mark at the entity's
/// key is read there, since the body's `view` gives no mark of a row that does not stand (ENTRES-N6). An entity that
/// was ITSELF erased is refused `memory.row_erased`; one that only went with an erased source is made anew at the id
/// its origin gives ([`Mark::keeps_out_at`]). It reads nothing else through `side` and answers nothing of it.
#[allow(clippy::too_many_arguments)]
pub fn put_entity_with_claims_over(view: &dyn View, side: SideRows<'_>, shown: IsShown<'_>, kind: &KindDecl, cx: &WriteContext, new: NewEntity, claims: Vec<(&KindDecl, NewClaim)>) -> Result<(EntityId, Vec<ClaimId>, Batch), Refusal> {
    let mut ix = Upkeep::new(view);
    let (id, mut batch) = entity_in(view, side, &mut ix, shown, kind, cx, new)?;
    let mut stated = Vec::new();
    for (claim_kind, mut claim) in claims {
        sources_shown(&claim.written_from, shown)?;
        claim.subject = id;
        let (claim_id, _, claim_batch) = claim_batch_for_new_subject(view, &mut ix, claim_kind, cx, claim)?;
        if stated.contains(&claim_id) {
            return Err(Refusal::new(words::ROW_EXISTS, "two claims of one batch have one id: give each its own origin"));
        }
        stated.push(claim_id);
        batch = batch.and(claim_batch);
    }
    Ok((id, stated, batch.and(ix.finish())))
}

/// The entity's part of a body's batch, with the batch's upkeep handed in.
fn entity_in(view: &dyn View, side: SideRows<'_>, ix: &mut Upkeep<'_>, shown: IsShown<'_>, kind: &KindDecl, cx: &WriteContext, new: NewEntity) -> Result<(EntityId, Batch), Refusal> {
    sources_shown(&new.written_from, shown)?;
    sources_not_taken_out(side, &new.written_from)?;
    let content: Vec<&str> = std::iter::once(new.label.as_str()).chain(new.fields.values().map(String::as_str)).chain(new.document.as_deref()).collect();
    check_origin(kind, &new.origin, &content)?;
    let id = entity_id(&kind.name, &new.origin);
    let key = entity_key(id);
    if let Some(mark) = mark_of(side.0, &key).filter(|mark| mark.keeps_out_at(&key, None)) {
        return Err(crate::moves::gone(&mark));
    }
    if view.get(&key).is_some() && !shown(&key) {
        return Err(Refusal::new(words::ROW_EXISTS, format!("a row with this id is already in {}", key.table)));
    }
    let edit = match new.document {
        None => None,
        Some(text) => {
            if kind.shape != (Shape::Entity { document: Some(DocumentForm::Text) }) {
                return Err(Refusal::new(words::WRONG_SHAPE, format!("the kind {} declares no text document", kind.name)));
            }
            source_fits_writer(cx.writer.class, new.source)?;
            if !document_edits(view, id).iter().all(|(edit, _, _)| shown(edit)) {
                return Err(Refusal::new(words::NOT_SHOWN, "the document has an edit this reader is not shown, and a body replaces a document whole"));
            }
            let now = document_text(view, id);
            (now != text).then(|| DocumentEdit { entity: id, offset: 0, remove: now.chars().count(), insert: text, writer: cx.writer, source: new.source })
        }
    };
    let mut body = EntityBody::new(kind.name.clone(), new.label);
    (body.fields, body.level) = (new.fields, new.level);
    let batch = put_entity_in(view, ix, kind, cx, id, new.place, &body, &new.written_from, edit.as_ref())?;
    Ok((id, batch))
}

/// States a claim (`crate::state_claim`) about a subject the reader is shown, from sources the
/// reader is shown. A subject or a source that is not shown refuses the move; the claim's own
/// rules (who states, what waits for approval, an origin outside its content) are `state_claim`'s.
pub fn state_claim_from_shown(view: &dyn View, shown: IsShown<'_>, kind: &KindDecl, cx: &WriteContext, new: NewClaim) -> Result<(ClaimId, Batch), Refusal> {
    sources_shown(&new.written_from, shown)?;
    if !shown(&entity_key(new.subject)) {
        return Err(not_shown());
    }
    crate::moves::state_claim(view, kind, cx, new)
}

/// The ONE answer for a claim a body's move may not change: none stands at the key, the key is no claim's, or the
/// act's view does not give it. A body must not learn which.
fn claim_not_shown() -> Refusal {
    Refusal::new(words::NOT_SHOWN, "no claim this reader is shown stands at this key")
}

/// Accepts a claim held for approval (`crate::accept_claim`), for a body: the claim must be one the reader is
/// SHOWN, and the writer a person. A claim is held so that a person looks at it (ARCH-0040, "the human gate"); a
/// writer of another class is refused with the word of a model set over a person. The class is the one the Gate
/// proved; Memory reads it as handed.
pub fn accept_claim_shown(view: &dyn View, shown: IsShown<'_>, kind: &KindDecl, cx: &WriteContext, subject: EntityId, id: ClaimId) -> Result<Batch, Refusal> {
    if !shown(&claim_key(subject, id)) {
        return Err(claim_not_shown());
    }
    if cx.writer.class != WriterClass::Human {
        return Err(Refusal::new(words::MODEL_OVER_PERSON, "a claim held for approval is accepted by a person"));
    }
    crate::moves::accept_claim(view, kind, cx, subject, id)
}

/// Withdraws the believed claim at `key` (`crate::withdraw_claim`), for a body: the claim must be one the reader
/// is SHOWN.
pub fn withdraw_claim_shown(view: &dyn View, shown: IsShown<'_>, cx: &WriteContext, key: &RowKey) -> Result<Batch, Refusal> {
    let (subject, id) = claim_of_key(key).filter(|_| shown(key)).ok_or_else(claim_not_shown)?;
    crate::moves::withdraw_claim(view, cx, subject, id)
}

/// How the readers stand to the rows that the row at `row` names as its sources (`Lineage::written_from`, the keys
/// its writer handed in): shown, standing and withheld, or gone. `side` is the Gate's whole view; of what is read
/// through it (the row, its lineage, and whether each source stands) the body is answered three counts and no
/// byte. Answered only for a row whose OWN place, moment and band admit every reader, so that its sources are all
/// that can withhold it: a row that sits where a reader does not reach answers `None`, as a key where nothing
/// stands, and so does a row that names no source. Whose row it is, is the caller's to judge first.
pub fn sources_seen<'a>(side: SideRows<'_>, shown: IsShown<'_>, readers: impl IntoIterator<Item = &'a ScopeValue>, row: &RowKey) -> Option<SourcesSeen> {
    let own = side.0.get(row)?;
    let band = crate::shapes::level_of(side.0, row, &own).unwrap_or(level::UNSTAMPED);
    let mut readers = readers.into_iter().peekable();
    if readers.peek().is_none() || !readers.all(|reader| reader.admits(&own.place, own.stamp.when, band)) {
        return None;
    }
    let lineage = crate::lineage::lineage_of(side.0, row)?;
    let stands = |source: &RowKey| side.0.get(source).is_some() && matches!(crate::presence(side.0, source), Some(PresenceState::Shown | PresenceState::Archived | PresenceState::Sealed));
    let mut seen = SourcesSeen::default();
    for source in &lineage.written_from {
        match (shown(source), stands(source)) {
            (true, _) => seen.shown += 1,
            (false, true) => seen.withheld += 1,
            (false, false) => seen.gone += 1,
        }
    }
    Some(seen)
}

/// The rows that the row at `row` names as its sources (`Lineage::written_from`, the keys its writer handed in), as
/// far as `shown` gives each: the key of every source that is shown, in key order, and how many are not. For a row
/// that `shown` gives, of any kind; `None` for a row that is not shown (as a key where nothing stands) and for one
/// that names no source. `side` is the Gate's whole view, read for the row's lineage alone: of a source that is not
/// shown nothing is read and nothing answered but that it is one more.
pub fn sources_of(side: SideRows<'_>, shown: IsShown<'_>, row: &RowKey) -> Option<SourcesOf> {
    let named = shown(row).then(|| crate::lineage::lineage_of(side.0, row)).flatten()?.written_from;
    let (given, not_given): (Vec<RowKey>, Vec<RowKey>) = named.into_iter().partition(|source| shown(source));
    (!given.is_empty() || !not_given.is_empty()).then_some(SourcesOf { shown: given, not_shown: not_given.len() })
}

/// The rows written from `source` (`crate::lineage::written_from`: named by it directly), for a body: the key of
/// every such row whose kind `own_kind` takes and that `shown` gives, in key order. Empty where `source` itself is
/// not shown, so a body learns of no link to a row its reader may not read. `side` is the Gate's whole view: every
/// lineage row is read through it, and of a row that is not shown, or of another's kind, nothing is answered, not
/// a count.
pub fn rows_written_from(side: SideRows<'_>, shown: IsShown<'_>, own_kind: &dyn Fn(&Name) -> bool, source: &RowKey) -> Vec<RowKey> {
    if !shown(source) {
        return Vec::new();
    }
    let of_own_kind = |row: &RowKey| side.0.get(row).is_some_and(|stands| own_kind(&stands.kind));
    let mut rows: Vec<RowKey> = crate::lineage::written_from(side.0, source).into_iter().filter(|row| of_own_kind(row) && shown(row)).collect();
    rows.sort();
    rows
}

/// True when a key that `key` hangs on carries an erase mark, in whatever table that row was. The erase took
/// every declared row under that key (`crate::erased_with`), and no later erase of it is taken
/// (`memory.erase_begun`): a row put there afterwards would outlive the row it is about.
/// Found by the rows beside the erase marks ([`erase_marks_at`]): one prefix read at each key `key` hangs on, so
/// the rows read for a put do not grow with the marks the vault keeps. Where this machine has not written that
/// those rows are all there, by [`hangs_on_by_scan`]: the answer is the same, and no mark is missed.
pub(crate) fn hangs_on_an_erased_row(side: SideRows<'_>, key: &RowKey) -> bool {
    hangs_on_a_mark(side, key, &|_, _| true)
}

/// [`hangs_on_an_erased_row`] where only the erase marks `counts` takes count (the row marked, its mark).
fn hangs_on_a_mark(side: SideRows<'_>, key: &RowKey, counts: &dyn Fn(&RowKey, &Mark) -> bool) -> bool {
    if subject_of_key(&key.key).is_none() || !erase_marks_all_by_key(side.0) {
        return hangs_on_by_scan(side, key, counts);
    }
    let mut above = (33..=key.key.len()).map(|ends| &key.key[..ends]).filter(|above| hangs_on(above, &key.key));
    above.any(|above| erase_marks_at(side.0, above).iter().any(|(marked, mark)| marked != key && counts(marked, mark)))
}

/// [`hangs_on_a_mark`] by a scan of every mark: the cost of one put grows with the marks the vault keeps.
/// The way of a vault whose rows beside the erase marks are not all written (`crate::marks::erase_marks_by_key`).
pub(crate) fn hangs_on_by_scan(side: SideRows<'_>, key: &RowKey, counts: &dyn Fn(&RowKey, &Mark) -> bool) -> bool {
    subject_of_key(&key.key).is_some()
        && side.0.scan(&TABLE_MARK, b"").into_iter().any(|(marked, mark)| {
            let Some(marked) = key_from_bytes(&marked).filter(|marked| marked != key && subject_of_key(&marked.key).is_some() && hangs_on(&marked.key, &key.key)) else { return false };
            mark.body::<Mark>().is_some_and(|mark| matches!(mark, Mark::Erased { .. }) && counts(&marked, &mark))
        })
}

/// The one word of a key closed by an erase: the row there, or a row its key hangs on, was ITSELF erased. A body
/// can tell it from every other refusal and pass that one row over (a hearing entry's stretch goes on).
fn key_erased() -> Refusal {
    Refusal::new(words::ROW_ERASED, "the key was closed by an erase: no row is made at it again")
}

/// Why Memory's marks keep a plain row put NOW out at `key`, if they do: an erase closed the key, the row's own or
/// one its key hangs on (`memory.row_erased`, [`key_erased`]); or the row there was deleted (`memory.not_shown`,
/// as before). The erase's mark of a row that only went with another row's erase keeps out no row put now
/// ([`Mark::keeps_out_at`]). It reads marks only, through the whole view (`side`).
pub fn closed_by_a_mark(side: SideRows<'_>, key: &RowKey) -> Option<Refusal> {
    let now = |marked: &RowKey, mark: &Mark| mark.keeps_out_at(marked, None);
    match mark_of(side.0, key).filter(|mark| now(key, mark)) {
        _ if hangs_on_a_mark(side, key, &now) => Some(key_erased()),
        Some(Mark::Erased { .. }) => Some(key_erased()),
        Some(_) => Some(cannot_be_made()),
        None => None,
    }
}

/// True when Memory's marks keep a plain row from being made at `key`: the row there was erased or deleted, or
/// the key hangs on the key of an erased row. [`put_table_row`] asks it; and the Gate's commit check asks it for a
/// BARE draft of a plain row in a body's batch, which passes no move of Memory's. It reads marks only, through
/// the whole view, and its answer is for the core's judgement: to a body it is one word and no more.
pub fn kept_out_by_a_mark(side: SideRows<'_>, key: &RowKey) -> bool {
    closed_by_a_mark(side, key).is_some()
}

/// True when Memory's marks keep `row`, as it was WRITTEN (its stamp), out at `key`: its own mark or the erase mark
/// of a row its key hangs on, by [`Mark::keeps_out_at`]. So a copy written before an erase that the row only went
/// with stays out (from a peer, an image, an archive) and the row made again after it is taken, on every machine
/// alike: the erase's moment travels in its mark. Memory's half for a way in; `view` is the whole view.
pub fn kept_out_by_its_mark(view: &dyn View, key: &RowKey, row: &Row) -> bool {
    let written = |marked: &RowKey, mark: &Mark| mark.keeps_out_at(marked, Some(row.stamp.when));
    mark_of(view, key).is_some_and(|mark| written(key, &mark)) || hangs_on_a_mark(SideRows(view), key, &written)
}

/// Judges a BARE delete of a row of a plain table in a body's batch (it passes no move of Memory's), beside the
/// judgement of a bare put there: a row that stands at `key`, of a kind that declares a reader rule, is deleted only
/// where the act's own view gave it (`given`). Else the one answer of a put at that key ([`cannot_be_made`],
/// `memory.not_shown`), so a caller the rule shuts out cannot make a pack remove a row it was never shown, nor
/// learn that one stands. `side` is the Gate's whole view; only the row at `key` is read, and none of it answered.
/// A key where nothing stands, a row of a kind without a rule, and a row of Memory's own tables pass.
pub fn delete_of_table_row(side: SideRows<'_>, given: IsShown<'_>, kinds: &Register<KindDecl>, key: &RowKey) -> Result<(), Refusal> {
    let ruled = |kind: &KindDecl| kind.shape == Shape::Table && !kind.table.is_under(&MEMORY) && !kind.readers.is_undeclared();
    let unseen = side.0.get(key).is_some_and(|stands| kinds.get(&stands.kind).is_some_and(ruled) && !given(key));
    if unseen { Err(cannot_be_made()) } else { Ok(()) }
}

/// Puts one row of a pack's plain table that names its sources, or rewrites it in place: the row
/// as the body drafted it and its lineage (which only grows), so that the reader rule of its kind
/// and an erase, a redaction or a retention drop of a source reach it. The row's own mark and lineage
/// are read through `side`, since the body's `view` does not give them, and what is read there is
/// answered with one word ([`cannot_be_made`], `memory.not_shown`): a row over a delete or an erase
/// mark is not made again, nor one whose key hangs on a key that carries an erase mark
/// ([`kept_out_by_a_mark`]); a row that stands in `side` and that `view` does not give as it stands there (the
/// view is the body's to hand in: a row of its own making at the key is not that row) is not written over; and
/// a row whose lineage is sealed, does not read, or names a row the reader is not shown is not
/// rewritten, so the batch answered holds no byte of a lineage its reader was not shown. A source
/// that is ARCHIVED is not shown either: the row is not rewritten while one of the sources it ever
/// named is archived, and is again when that source comes back.
/// It writes into no table of Memory's, takes no source the reader is not shown, and refuses a key
/// that is not in parts (`core_rows::store::key_in_parts`), so that what hangs on a row by its key is
/// exact. Whether the kind is the calling pack's own is the door's to refuse (`ScopedMemory`).
pub fn put_table_row(view: &dyn View, side: SideRows<'_>, shown: IsShown<'_>, kind: &KindDecl, cx: &WriteContext, row: Draft, written_from: &[RowKey]) -> Result<Batch, Refusal> {
    put_table_row_over(view, side, shown, &|_| true, kind, cx, row, written_from)
}

/// [`put_table_row`] for a door with ONE reader: `stands_shown` says whether that reader is shown the row that
/// STANDS at the key, judged over the whole view (`side`). A row that stands and is not shown is answered the one
/// word, whatever the body's view gives: a body that hands the very bytes of a row its reader is no longer shown
/// (kept from an earlier act) cannot tell that row from an erased or a deleted one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn put_table_row_over(view: &dyn View, side: SideRows<'_>, shown: IsShown<'_>, stands_shown: &dyn Fn(&Row) -> bool, kind: &KindDecl, cx: &WriteContext, row: Draft, written_from: &[RowKey]) -> Result<Batch, Refusal> {
    put_table_row_read(view, side, shown, stands_shown, kind, cx, row, written_from, &|| lineage_for(view, written_from))
}

/// [`put_table_row_over`] with the reading of the sources handed in (`read`): the vault's as `view` gives it, or
/// the reading of `crate::source_in_batch`, which takes a source the same batch puts. `shown` answers for every
/// source named, whoever reads it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn put_table_row_read(view: &dyn View, side: SideRows<'_>, shown: IsShown<'_>, stands_shown: &dyn Fn(&Row) -> bool, kind: &KindDecl, cx: &WriteContext, row: Draft, written_from: &[RowKey], read: &dyn Fn() -> Result<Lineage, Refusal>) -> Result<Batch, Refusal> {
    let fits = kind.shape == Shape::Table && row.kind == kind.name && row.key.table == kind.table && !kind.table.is_under(&MEMORY);
    if !fits {
        return Err(Refusal::new(words::WRONG_SHAPE, format!("the kind {} is not a plain table's, or the row is not of it", kind.name)));
    }
    if !key_in_parts(&row.key.key) {
        return Err(Refusal::new(words::WRONG_SHAPE, "a key that starts with a stored id is whole stored ids, then parts that each begin with '/'"));
    }
    writes_content(cx.writer.class)?;
    sources_shown(written_from, shown)?;
    if kind.readers == ReaderRule::ReadersOfSources && written_from.is_empty() {
        return Err(Refusal::new(words::NO_SOURCE_NAMED, format!("a row of {} is read by the readers of its sources and names none", kind.name)));
    }
    sources_not_taken_out(side, written_from)?;
    let key = row.key.clone();
    if let Some(closed) = closed_by_a_mark(side, &key) {
        return Err(closed);
    }
    // Whether a row stands is the side rows' to say; the body's view counts only where it gives that very row.
    let stands_unseen = side.0.get(&key).is_some_and(|stands| !stands_shown(&stands) || view.get(&key) != Some(stands));
    let old = match lineage_held(side.0, &key) {
        Held::Ground => None,
        Held::Lineage(old) if old.sealed.is_none() && old.sources.keys().chain(&old.written_from).all(|source| shown(source)) => Some(old),
        Held::Lineage(_) | Held::Unreadable => return Err(cannot_be_made()),
    };
    if stands_unseen {
        return Err(cannot_be_made());
    }
    let mut lineage = read()?;
    let as_read = |view: &dyn View, key: &RowKey| view.get(key).map_or(Expected::Absent, |old| Expected::Version(old.version()));
    if let Some(old) = old {
        lineage.join(old);
    }
    let place = row.place;
    // The lineage row is expected as it was read: a seal written after this view (a source redacted or dropped
    // meanwhile) refuses this batch as stale, and is never written over.
    let batch = Batch::new().expect(key.clone(), as_read(view, &key)).expect(lineage_key(&key), as_read(side.0, &lineage_key(&key))).put(row);
    Ok(if lineage.written_from.is_empty() { batch } else { batch.put(lineage_draft(&key, place, &lineage)) })
}

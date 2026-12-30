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
use crate::life::PresenceState;
use crate::lineage::{
    Held, Lineage, hangs_on, lineage_draft, lineage_for, lineage_held, lineage_key,
};
use crate::marks::{Mark, erase_marks_all_by_key, erase_marks_at, mark_of};
use crate::moves::{
    AdmitsImport, admits_none, claim_batch_for_new_subject, document_text, put_entity_read,
};
use crate::shapes::{
    ClaimId, DocumentEdit, MEMORY, TABLE_DOCUMENT, TABLE_MARK, WriteContext, WriterClass,
    check_origin, claim_id, claim_key, entity_id, entity_key, key_from_bytes,
};
use crate::source_in_batch::claim_sources;
use crate::stored::Body;
use crate::words;
use crate::{EntityBody, EntityId};
use core_base::register::{Name, Refusal, Register};
use core_rows::memory::{NewClaim, NewEntity, SourcesOf, SourcesSeen, claim_of_key};
use core_rows::scope::{Place, level};
use core_rows::store::{
    Batch, DocumentForm, Draft, Expected, KindDecl, ReaderRule, Row, RowKey, Shape, View,
    key_in_parts, subject_of_key,
};
use core_scope::{ScopeValue, ScopeValueRules};

/// True when the body's reader is shown the row at a key; for the key of one edit of a document, true when
/// the reader is shown that edit (its entity, and the edit's own sources).
pub type IsShown<'a> = &'a dyn Fn(&RowKey) -> bool;

/// Memory's side rows (the mark and the lineage row) of ANY row, as the vault holds them: the Gate's whole view,
/// NEVER the view a body is handed, which gives no side row of a row outside Memory's tables. A move that must
/// know whether a plain row was erased, deleted or sealed takes this beside the body's view. Only marks, a
/// lineage row and the row that stands at the key (whether one stands, and whether the door's reader is shown
/// it) are read through it, and of what is read the body is answered
/// ONE word and no byte: [`cannot_be_made`], or `memory.row_erased` at a key of its own table that an erase
/// closed ([`closed_by_a_mark`]). It cannot reach a row's content, nor tell a deleted row from one it is not shown.
#[derive(Clone, Copy)]
pub struct SideRows<'a>(pub &'a dyn View);

/// The ONE answer for a plain row that cannot be made at its key, whatever Memory's side rows say of it: it was
/// deleted, or its key hangs on the key of an erased row, or a row stands there that the body's view
/// does not give as it stands, or its lineage is sealed or names a row this reader is not shown. A body must not learn which,
/// so the sentence is one too.
fn cannot_be_made() -> Refusal {
    Refusal::new(
        words::NOT_SHOWN,
        "no row can be made at this key by this reader",
    )
}

pub(crate) fn not_shown() -> Refusal {
    Refusal::new(
        words::SOURCE_NOT_SHOWN,
        "a row named as a source or a subject is not a row this reader is shown",
    )
}

/// Refuses the move when any source named is not shown to the reader. An edit of the old door is no source of a
/// body's move: the entity is. A text operation is (need G45: a row cites the revision it was written from), where
/// `shown` gives it: one that stands and the reader is shown, or one the same batch puts (`source_in_batch`).
fn sources_shown(written_from: &[RowKey], shown: IsShown<'_>) -> Result<(), Refusal> {
    let citable =
        |key: &RowKey| key.table != TABLE_DOCUMENT || crate::text_ops::op_of_key(key).is_some();
    if written_from.iter().all(|key| citable(key) && shown(key)) {
        Ok(())
    } else {
        Err(not_shown())
    }
}

/// Refuses a body's move at `key` when a row stands there (in the body's `view` or in `side`) that the act is not
/// given: the view does not give it, or gives it and the reader is not shown it. So the body hears it before
/// anything is drafted and may choose another id or none, where a batch that expected the key absent would be
/// refused at the commit as stale (needs TAKEN-ID-NOT-GIVEN, P2-ENTITY-WITHHELD). The word is judged as the erase's
/// word is ([`closed_by_a_mark_for`]): `memory.id_taken` where `could_see` holds for the row's kind and place, else
/// the one word of a row that cannot be made ([`cannot_be_made`]), so a reader who could not see the row cannot tell
/// it from an erased one. Neither word tells the row's kind, value, writer or moment.
fn taken_unless_given(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    key: &RowKey,
) -> Result<(), Refusal> {
    let given = view.get(key).is_some();
    match side.0.get(key).or_else(|| view.get(key)) {
        Some(row) if !(given && shown(key)) && could_see(Some(&row.kind), &row.place) => {
            Err(Refusal::new(
                words::ID_TAKEN,
                "a row this act is not given stands at this id: choose another id",
            ))
        }
        Some(_) if !(given && shown(key)) => Err(cannot_be_made()),
        _ => Ok(()),
    }
}

/// Puts an entity of a kind whose shape is `Entity`, or rewrites its small facts in place, and
/// with `new.document` writes its text document as it reads after this write: the entity, one
/// edit, their lineage and the index entries in ONE batch. The id is made from the kind and the
/// origin. It rewrites no entity the reader is not shown, and takes no source the reader is not shown.
/// THE DOCUMENT IS REPLACED WHOLE: the edit takes out every character the document holds, so a
/// document with an edit the reader is not shown is not rewritten (`memory.not_shown`).
pub fn put_entity_with_document(
    view: &dyn View,
    shown: IsShown<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewEntity,
) -> Result<(EntityId, Batch), Refusal> {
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
/// key is read there, since the body's `view` gives no mark of a row that does not stand (ENTRES-N6). An entity of
/// the calling pack's kind that was erased, itself or with a row it went with, is refused `memory.row_erased`: its
/// key stays closed for good, and no id of a row that is not there is answered. One that was deleted is refused
/// `memory.row_deleted`. It reads nothing else through `side` and answers nothing of the mark but its word.
#[allow(clippy::too_many_arguments)]
pub fn put_entity_with_claims_over(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewEntity,
    claims: Vec<(&KindDecl, NewClaim)>,
) -> Result<(EntityId, Vec<ClaimId>, Batch), Refusal> {
    entity_with_claims(
        view,
        side,
        None,
        shown,
        &|_, _| true,
        &admits_none,
        false,
        kind,
        cx,
        new,
        claims,
        &|from| lineage_for(view, from),
    )
}

/// [`put_entity_with_claims_over`] under the import Setting (`core_decls::setting::import_settles_key`): each claim
/// labelled imported that names among its sources a row `admits` holds (a connected account whose Owner gave the
/// standing admission), and on which nothing critical hangs, is approved at birth. It can NOT settle a claim whose
/// admitted source the reader is not shown (the move refuses it), a critical claim, or a claim of another label.
/// At an entity's key an erase closed, `could_see` decides between the erase's word and the one word, as
/// [`closed_by_a_mark_for`] says: it can NOT tell a reader who could not have seen the erased entity that it was.
///
/// A claim may name as its source an account the pack keeps as a row of its own plain table, read in `side`
/// (`crate::source_in_batch::claim_sources` says which rows it takes).
#[allow(clippy::too_many_arguments)]
pub fn put_entity_with_claims_admitted(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    admits: AdmitsImport<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewEntity,
    claims: Vec<(&KindDecl, NewClaim)>,
) -> Result<(EntityId, Vec<ClaimId>, Batch), Refusal> {
    entity_with_claims(
        view,
        side,
        Some(side),
        shown,
        could_see,
        admits,
        false,
        kind,
        cx,
        new,
        claims,
        &|from| lineage_for(view, from),
    )
}

/// The entity doors above and `crate::put_entity_with_claims_from_own_rows`; `accounts` holds the side rows an account
/// row of the pack is read in (`None` for the door without the import Setting, which takes no source outside Memory's
/// tables, as before); `read` makes the entity's lineage from its sources.
#[allow(clippy::too_many_arguments)]
pub(crate) fn entity_with_claims(
    view: &dyn View,
    side: SideRows<'_>,
    accounts: Option<SideRows<'_>>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    admits: AdmitsImport<'_>,
    hold_outside: bool,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewEntity,
    claims: Vec<(&KindDecl, NewClaim)>,
    read: &dyn Fn(&[RowKey]) -> Result<Lineage, Refusal>,
) -> Result<(EntityId, Vec<ClaimId>, Batch), Refusal> {
    let mut ix = Upkeep::new(view);
    let (id, mut batch) = entity_in(view, side, &mut ix, shown, could_see, kind, cx, new, read)?;
    let mut stated = Vec::new();
    for (claim_kind, mut claim) in claims {
        sources_shown(&claim.written_from, shown)?;
        claim.subject = id;
        taken_unless_given(
            view,
            side,
            shown,
            could_see,
            &claim_key(id, claim_id(id, &claim.predicate, &claim.origin)),
        )?;
        let (reading, plain) =
            claim_sources(view, accounts, &claim_kind.name, &claim.written_from)?;
        let (claim_id, _, claim_batch) = claim_batch_for_new_subject(
            &reading,
            &mut ix,
            claim_kind,
            cx,
            claim,
            admits,
            hold_outside,
            &plain,
        )?;
        if stated.contains(&claim_id) {
            return Err(Refusal::new(
                words::ROW_EXISTS,
                "two claims of one batch have one id: give each its own origin",
            ));
        }
        stated.push(claim_id);
        batch = batch.and(claim_batch);
    }
    if !stated.is_empty() {
        let landed = crate::indexing::landed_content_keys(&batch);
        crate::indexing::reindex_waiting_for_batch(view, &batch, cx, &mut ix, &landed);
    }
    Ok((id, stated, batch.and(ix.finish())))
}

/// The entity's part of a body's batch, with the batch's upkeep handed in. An erase mark at the key is answered as
/// [`closed_by_a_mark_for`] answers it to `could_see`; a delete mark, `memory.row_deleted` where `could_see` holds for
/// the kind and place the mark keeps, else the one word (a reader who could not see the row learns nothing of it).
#[allow(clippy::too_many_arguments)]
pub(crate) fn entity_in(
    view: &dyn View,
    side: SideRows<'_>,
    ix: &mut Upkeep<'_>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewEntity,
    read: &dyn Fn(&[RowKey]) -> Result<Lineage, Refusal>,
) -> Result<(EntityId, Batch), Refusal> {
    sources_shown(&new.written_from, shown)?;
    let content: Vec<&str> = std::iter::once(new.label.as_str())
        .chain(new.fields.values().map(String::as_str))
        .chain(new.document.as_deref())
        .collect();
    check_origin(kind, &new.origin, &content)?;
    let id = entity_id(&kind.name, &new.origin);
    let key = entity_key(id);
    match mark_of(side.0, &key).filter(Mark::keeps_out) {
        Some(Mark::Erased { .. }) => {
            return Err(closed_by_a_mark_for(side, &key, could_see).unwrap_or_else(cannot_be_made));
        }
        Some(mark) => {
            return Err(if mark_seen(side, &key, could_see) {
                crate::moves::gone(&mark)
            } else {
                cannot_be_made()
            });
        }
        None => {}
    }
    taken_unless_given(view, side, shown, could_see, &key)?;
    let edit = match new.document {
        None => None,
        Some(text) => {
            if kind.shape
                != (Shape::Entity {
                    document: Some(DocumentForm::Text),
                })
            {
                return Err(Refusal::new(
                    words::WRONG_SHAPE,
                    format!("the kind {} declares no text document", kind.name),
                ));
            }
            source_fits_writer(cx.writer.class, new.source)?;
            if !crate::moves::document_rows(view, id)
                .iter()
                .all(|(edit, _)| shown(edit))
            {
                return Err(Refusal::new(
                    words::NOT_SHOWN,
                    "the document has an edit this reader is not shown, and a body replaces a document whole",
                ));
            }
            let now = document_text(view, id);
            (now != text).then(|| DocumentEdit {
                entity: id,
                offset: 0,
                remove: now.chars().count(),
                insert: text,
                writer: cx.writer,
                source: new.source,
                follows: None,
            })
        }
    };
    let mut body = EntityBody::new(kind.name.clone(), new.label);
    (body.fields, body.level) = (new.fields, new.level);
    let batch = put_entity_read(
        view,
        ix,
        kind,
        cx,
        id,
        new.place,
        &body,
        &new.written_from,
        edit.as_ref(),
        read,
    )?;
    Ok((id, batch))
}

/// States a claim (`crate::state_claim`) about a subject the reader is shown, from sources the
/// reader is shown. A subject or a source that is not shown refuses the move; the claim's own
/// rules (who states, what waits for approval, an origin outside its content) are `state_claim`'s.
pub fn state_claim_from_shown(
    view: &dyn View,
    shown: IsShown<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewClaim,
) -> Result<(ClaimId, Batch), Refusal> {
    claim_from_shown(
        view,
        None,
        shown,
        &|_, _| true,
        &admits_none,
        false,
        kind,
        cx,
        new,
        true,
    )
}

/// [`state_claim_from_shown`] under the import Setting: an ordinary claim labelled imported that names among its
/// (shown) sources a row `admits` holds is approved at birth (`crate::approval_at_birth_admitted`). It can NOT settle
/// a critical claim, a claim of another label, or one that disagrees with a person's word.
///
/// A source may be an account the pack keeps as a row of its own plain table, read in `side` (the Gate's whole
/// view; `crate::source_in_batch::claim_sources` says which rows it takes).
pub fn state_claim_from_shown_admitted(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    admits: AdmitsImport<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewClaim,
) -> Result<(ClaimId, Batch), Refusal> {
    claim_from_shown(
        view,
        Some(side),
        shown,
        &|_, _| true,
        admits,
        false,
        kind,
        cx,
        new,
        true,
    )
}

/// [`state_claim_from_shown_admitted`] for a door that knows its reader's judged place: at a claim's id where a row
/// stands that the act is not given, `could_see` decides between `memory.id_taken` and the one word, as it does at
/// an entity's id ([`taken_unless_given`]), so the two doors give one word for one row. It reaches nothing more than
/// [`state_claim_from_shown_admitted`] does, and tells a reader who could not see that row nothing of it.
#[allow(clippy::too_many_arguments)]
pub fn state_claim_from_shown_for(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    admits: AdmitsImport<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewClaim,
) -> Result<(ClaimId, Batch), Refusal> {
    state_claim_from_shown_for_holding_outside(
        view, side, shown, could_see, admits, false, kind, cx, new,
    )
}

/// [`state_claim_from_shown_for`] with [`crate::KEY_HOLD_OUTSIDE_CLAIMS`] (`hold_outside`).
#[allow(clippy::too_many_arguments)]
pub fn state_claim_from_shown_for_holding_outside(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    admits: AdmitsImport<'_>,
    hold_outside: bool,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewClaim,
) -> Result<(ClaimId, Batch), Refusal> {
    claim_from_shown(
        view,
        Some(side),
        shown,
        could_see,
        admits,
        hold_outside,
        kind,
        cx,
        new,
        true,
    )
}

/// Need CHAN-R3: [`state_claim_from_shown`] about the RECORD at `record`: a record of Memory's, a turn of a
/// conversation or one later message of it (a reaction is a claim about either). The claim is stated under
/// [`core_rows::memory::claim_subject_of`] the record, with the record named among its sources, so only a reader of
/// the record reads the claim and an erase of the record takes it. One answer, `memory.not_shown`, where no record
/// the reader is shown stands at `record`. It can NOT reach a record the reader is not shown, nor read the claim
/// looser than the record.
/// `side`, `could_see` and `admits` are read as [`state_claim_from_shown_for`] reads them.
#[allow(clippy::too_many_arguments)]
pub fn state_claim_about_record(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    admits: AdmitsImport<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    record: &RowKey,
    new: NewClaim,
) -> Result<(ClaimId, Batch), Refusal> {
    state_claim_about_record_holding_outside(
        view, side, shown, could_see, admits, false, kind, cx, record, new,
    )
}

/// [`state_claim_about_record`] with [`crate::KEY_HOLD_OUTSIDE_CLAIMS`] (`hold_outside`).
#[allow(clippy::too_many_arguments)]
pub fn state_claim_about_record_holding_outside(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    admits: AdmitsImport<'_>,
    hold_outside: bool,
    kind: &KindDecl,
    cx: &WriteContext,
    record: &RowKey,
    mut new: NewClaim,
) -> Result<(ClaimId, Batch), Refusal> {
    new.subject = core_rows::memory::claim_subject_of(record)
        .filter(|_| shown(record) && view.get(record).is_some())
        .ok_or_else(|| {
            Refusal::new(
                words::NOT_SHOWN,
                "no record this reader is shown stands at this key",
            )
        })?;
    if !new.written_from.contains(record) {
        new.written_from.push(record.clone());
    }
    claim_from_shown(
        view,
        Some(side),
        shown,
        could_see,
        admits,
        hold_outside,
        kind,
        cx,
        new,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn claim_from_shown(
    view: &dyn View,
    accounts: Option<SideRows<'_>>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    admits: AdmitsImport<'_>,
    hold_outside: bool,
    kind: &KindDecl,
    cx: &WriteContext,
    new: NewClaim,
    about_entity: bool,
) -> Result<(ClaimId, Batch), Refusal> {
    sources_shown(&new.written_from, shown)?;
    if about_entity && !shown(&entity_key(new.subject)) {
        return Err(not_shown());
    }
    let key = claim_key(
        new.subject,
        claim_id(new.subject, &new.predicate, &new.origin),
    );
    taken_unless_given(
        view,
        accounts.unwrap_or(SideRows(view)),
        shown,
        could_see,
        &key,
    )?;
    let (reading, plain) = claim_sources(view, accounts, &kind.name, &new.written_from)?;
    crate::moves::state_claim_admitted(
        &reading,
        kind,
        cx,
        new,
        admits,
        hold_outside,
        &plain,
        about_entity,
    )
}

/// The ONE answer for a claim a body's move may not change: none stands at the key, the key is no claim's, or the
/// act's view does not give it. A body must not learn which.
fn claim_not_shown() -> Refusal {
    Refusal::new(
        words::NOT_SHOWN,
        "no claim this reader is shown stands at this key",
    )
}

/// Accepts a claim held for approval (`crate::accept_claim`), for a body: the claim must be one the reader is
/// SHOWN, and the writer a person. A claim is held so that a person looks at it (ARCH-0040, "the human gate"); a
/// writer of another class is refused with the word of a model set over a person. The class is the one the Gate
/// proved; Memory reads it as handed.
pub fn accept_claim_shown(
    view: &dyn View,
    shown: IsShown<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    subject: EntityId,
    id: ClaimId,
) -> Result<Batch, Refusal> {
    if !shown(&claim_key(subject, id)) {
        return Err(claim_not_shown());
    }
    if cx.writer.class != WriterClass::Human {
        return Err(Refusal::new(
            words::MODEL_OVER_PERSON,
            "a claim held for approval is accepted by a person",
        ));
    }
    crate::moves::accept_claim(view, kind, cx, subject, id)
}

/// Withdraws the believed claim at `key` (`crate::withdraw_claim`), for a body: the claim must be one the reader
/// is SHOWN.
pub fn withdraw_claim_shown(
    view: &dyn View,
    shown: IsShown<'_>,
    cx: &WriteContext,
    key: &RowKey,
) -> Result<Batch, Refusal> {
    let (subject, id) = claim_of_key(key)
        .filter(|_| shown(key))
        .ok_or_else(claim_not_shown)?;
    crate::moves::withdraw_claim(view, cx, subject, id)
}

/// Need C-7: supersedes the believed claim at `old` ([`crate::supersede_claim`]) with `new`, for a body: the old claim
/// must be one the reader is SHOWN, of `kind`, about `new.subject`; else the one answer `memory.not_shown`. The new
/// claim is checked as [`state_claim_from_shown`] checks one (its subject and sources shown, its key not taken), names
/// the old (`ClaimBody::supersedes`), and closes the old as replaced (`replaced_by`) once it is believed. It can NOT
/// reach a claim of another kind or one the reader is not shown, nor change a word of the old claim; a model's claim
/// never replaces what a person stated (ME-2). Whether `kind` is the pack's own is the door's to refuse.
pub fn supersede_claim_shown(
    view: &dyn View,
    shown: IsShown<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    old: &RowKey,
    new: NewClaim,
) -> Result<(ClaimId, Batch), Refusal> {
    supersede_claim_shown_holding_outside(view, shown, kind, cx, old, new, false)
}

/// [`supersede_claim_shown`] with [`crate::KEY_HOLD_OUTSIDE_CLAIMS`] (`hold_outside`).
pub fn supersede_claim_shown_holding_outside(
    view: &dyn View,
    shown: IsShown<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    old: &RowKey,
    new: NewClaim,
    hold_outside: bool,
) -> Result<(ClaimId, Batch), Refusal> {
    let of_kind = view.get(old).is_some_and(|row| row.kind == kind.name);
    let (subject, id) = claim_of_key(old)
        .filter(|(subject, _)| of_kind && shown(old) && *subject == new.subject)
        .ok_or_else(claim_not_shown)?;
    sources_shown(&new.written_from, shown)?;
    if !shown(&entity_key(subject)) {
        return Err(not_shown());
    }
    taken_unless_given(
        view,
        SideRows(view),
        shown,
        &|_, _| true,
        &claim_key(subject, claim_id(subject, &new.predicate, &new.origin)),
    )?;
    crate::moves::supersede_claim_holding_outside(view, kind, cx, id, new, hold_outside)
}

/// How the readers stand to the rows that the row at `row` names as its sources (`Lineage::written_from`, the keys
/// its writer handed in): shown, standing and withheld, or gone. `side` is the Gate's whole view; of what is read
/// through it (the row, its lineage, and whether each source stands) the body is answered three counts and no
/// byte. Answered only for a row whose OWN place, moment and band admit every reader, so that its sources are all
/// that can withhold it: a row that sits where a reader does not reach answers `None`, as a key where nothing
/// stands, and so does a row that names no source. Whose row it is, is the caller's to judge first.
pub fn sources_seen<'a>(
    side: SideRows<'_>,
    shown: IsShown<'_>,
    readers: impl IntoIterator<Item = &'a ScopeValue>,
    row: &RowKey,
) -> Option<SourcesSeen> {
    let own = side.0.get(row)?;
    let band = crate::shapes::level_of(side.0, row, &own)
        .or_else(|| crate::word_band::plain_own_band(side.0, row, &own))?;
    let mut readers = readers.into_iter().peekable();
    if readers.peek().is_none()
        || !readers.all(|reader| reader.admits(&own.place, own.stamp.when, band))
    {
        return None;
    }
    let lineage = crate::lineage::lineage_of(side.0, row).filter(|l| !l.written_from.is_empty())?;
    let stands = |source: &RowKey| {
        side.0.get(source).is_some()
            && matches!(
                crate::presence(side.0, source),
                Some(PresenceState::Shown | PresenceState::Archived | PresenceState::Sealed)
            )
    };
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
    let named = shown(row)
        .then(|| crate::lineage::lineage_of(side.0, row))
        .flatten()?
        .written_from;
    let (given, not_given): (Vec<RowKey>, Vec<RowKey>) =
        named.into_iter().partition(|source| shown(source));
    (!given.is_empty() || !not_given.is_empty()).then_some(SourcesOf {
        shown: given,
        not_shown: not_given.len(),
    })
}

/// The rows written from `source` (`crate::lineage::written_from`: named by it directly), for a body: the key of
/// every such row whose kind `own_kind` takes and that `shown` gives, in key order. Empty where `source` itself is
/// not shown, so a body learns of no link to a row its reader may not read. `side` is the Gate's whole view: every
/// lineage row is read through it, and of a row that is not shown, or of another's kind, nothing is answered, not
/// a count.
pub fn rows_written_from(
    side: SideRows<'_>,
    shown: IsShown<'_>,
    own_kind: &dyn Fn(&Name) -> bool,
    source: &RowKey,
) -> Vec<RowKey> {
    if !shown(source) {
        return Vec::new();
    }
    let of_own_kind = |row: &RowKey| side.0.get(row).is_some_and(|stands| own_kind(&stands.kind));
    let mut rows: Vec<RowKey> = crate::lineage::written_from(side.0, source)
        .into_iter()
        .filter(|row| of_own_kind(row) && shown(row))
        .collect();
    rows.sort();
    rows
}

/// True when a key that `key` hangs on carries an erase mark, in whatever table that row was. The erase took
/// every declared row under that key (`crate::erased_with`), and no later erase of it is taken
/// (`memory.erase_begun`): a row put there afterwards would outlive the row it is about.
/// Found by the rows beside the erase marks ([`erase_marks_at`]): one prefix read at each key `key` hangs on, so
/// the rows read for a put do not grow with the marks the vault keeps. Where this machine has not written that
/// those rows are all there, by [`hangs_on_an_erased_row_by_scan`]: the answer is the same, and no mark is missed.
pub(crate) fn hangs_on_an_erased_row(side: SideRows<'_>, key: &RowKey) -> bool {
    hangs_on_an_erased_row_where(side, key, &|_| true)
}

/// [`hangs_on_an_erased_row`], counting only the erased rows `counts` takes (by the erased row's key).
fn hangs_on_an_erased_row_where(
    side: SideRows<'_>,
    key: &RowKey,
    counts: &dyn Fn(&RowKey) -> bool,
) -> bool {
    if subject_of_key(&key.key).is_none() || !erase_marks_all_by_key(side.0) {
        return hangs_on_an_erased_row_by_scan(side, key, counts);
    }
    let mut above = (33..=key.key.len())
        .map(|ends| &key.key[..ends])
        .filter(|above| hangs_on(above, &key.key));
    above.any(|above| {
        erase_marks_at(side.0, above)
            .iter()
            .any(|marked| marked != key && counts(marked))
    })
}

/// [`hangs_on_an_erased_row_where`] by a scan of every mark: the cost of one put grows with the marks the vault keeps.
/// The way of a vault whose rows beside the erase marks are not all written (`crate::marks::erase_marks_by_key`).
pub(crate) fn hangs_on_an_erased_row_by_scan(
    side: SideRows<'_>,
    key: &RowKey,
    counts: &dyn Fn(&RowKey) -> bool,
) -> bool {
    subject_of_key(&key.key).is_some()
        && side
            .0
            .scan(&TABLE_MARK, b"")
            .into_iter()
            .any(|(marked, mark)| {
                let under = key_from_bytes(&marked).is_some_and(|marked| {
                    marked != *key
                        && subject_of_key(&marked.key).is_some()
                        && hangs_on(&marked.key, &key.key)
                        && counts(&marked)
                });
                under && matches!(mark.body::<Mark>(), Some(Mark::Erased { .. }))
            })
}

/// True when Memory's marks keep a plain row from being made at `key`: the row there was erased or deleted, or
/// the key hangs on the key of an erased row. [`put_table_row`] asks it; and the Gate's commit check asks it for a
/// BARE draft of a plain row in a body's batch, which passes no move of Memory's. It reads marks only, through
/// the whole view, and its answer is for the core's judgement: to a body it is one word and no more.
pub fn kept_out_by_a_mark(side: SideRows<'_>, key: &RowKey) -> bool {
    mark_of(side.0, key).is_some_and(|mark| mark.keeps_out()) || hangs_on_an_erased_row(side, key)
}

/// Why Memory's marks keep a plain row put now out at `key`, if they do ([`kept_out_by_a_mark`]), as one word, for
/// a caller that holds the table and whose judged place is the whole world of every erased row: the answer of
/// [`closed_by_a_mark_for`] where every erased row counts as one its caller could see. A door that knows its
/// reader's judged place asks [`closed_by_a_mark_for`].
pub fn closed_by_a_mark(side: SideRows<'_>, key: &RowKey) -> Option<Refusal> {
    closed_by_a_mark_for(side, key, &|_, _| true)
}

/// Why Memory's marks keep a row put now out at `key`, if they do, as one word. The row there was erased, itself
/// or with a row it went with, or the key hangs on an erased row of that same table: the key is closed for good.
/// The answer is `memory.row_erased` (a body can tell it from every other refusal and pass over it) ONLY where
/// `could_see` holds for the erased row: it is handed the kind the erase mark keeps (`None` where the mark keeps
/// none) and the place the mark keeps, the WHOLE world of the erased row (a mark names no facet, relationship or
/// project: `crate::marks::mark_draft`), and says whether that kind is the caller's own and that place lies inside
/// its judged place. Anywhere else, and for a deleted row or a key that hangs only on an erased row of another
/// table (a person under whose id it is kept): the one word of a row that cannot be made ([`cannot_be_made`]),
/// as for a row that stands unseen. Neither answer names the erased row or the erase's moment.
/// It can NOT tell a caller whose judged place is one room of a world that a row of that room was erased: the
/// mark does not keep the room, so such a caller is answered the one word.
pub fn closed_by_a_mark_for(
    side: SideRows<'_>,
    key: &RowKey,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
) -> Option<Refusal> {
    let erased = || {
        Refusal::new(
            words::ROW_ERASED,
            "the key was closed by an erase: no row is made at it again",
        )
    };
    let seen = |marked: &RowKey| {
        matches!(mark_of(side.0, marked), Some(Mark::Erased { .. }))
            && mark_seen(side, marked, could_see)
    };
    match mark_of(side.0, key) {
        Some(Mark::Erased { .. }) => Some(if seen(key) {
            erased()
        } else {
            cannot_be_made()
        }),
        Some(mark) if mark.keeps_out() => Some(cannot_be_made()),
        _ if hangs_on_an_erased_row_where(side, key, &|marked| {
            marked.table == key.table && seen(marked)
        }) =>
        {
            Some(erased())
        }
        _ => hangs_on_an_erased_row(side, key).then(cannot_be_made),
    }
}

/// True when the mark at `marked` keeps its row out (a delete or an erase) and `could_see` holds for the kind and the
/// place the mark keeps: the row's word may then be told; else the one word ([`cannot_be_made`]).
fn mark_seen(
    side: SideRows<'_>,
    marked: &RowKey,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
) -> bool {
    match (
        mark_of(side.0, marked),
        crate::marks::mark_row(side.0, marked),
    ) {
        (Some(mark), Some(row)) if mark.keeps_out() => could_see(mark.kept_kind(), &row.place),
        _ => false,
    }
}

/// True when a reader of `scope`, for the pack `pack`, could have been shown an erased row whose mark keeps `kind`
/// and `place` (the arguments of [`closed_by_a_mark_for`]'s `could_see`), WHATEVER moment the row was written and
/// whatever band it was stamped: the mark keeps neither, so the reader is judged at the strictest of both. One of
/// its sights must hold the place over every moment from the start through the ask (`scope.at`; a row is erased
/// only after it was written) at the sealed band, which only the Owner's scope reaches. Any other reader, and a
/// kind that is not the pack's own, is answered the one word. It can NOT tell anyone that a row of a room it joined
/// later, or of a band above its floor, was erased.
pub fn could_see_erased(
    scope: &ScopeValue,
    pack: &Name,
    kind: Option<&Name>,
    place: &Place,
) -> bool {
    kind.is_some_and(|kind| kind.is_under(pack))
        && scope.sights.iter().any(|s| {
            place.is_inside(&s.place)
                && s.window.contains(core_rows::scope::Moment(0))
                && s.window.contains(scope.at)
                && s.floor >= level::SEALED
        })
}

/// Judges a BARE delete of a row of a plain table in a body's batch (it passes no move of Memory's), beside the
/// judgement of a bare put there: a row that stands at `key`, of a kind that declares a reader rule, is deleted only
/// where the act's own view gave it (`given`). Else the one answer of a put at that key ([`cannot_be_made`],
/// `memory.not_shown`), so a caller the rule shuts out cannot make a pack remove a row it was never shown, nor
/// learn that one stands. `side` is the Gate's whole view; only the row at `key` is read, and none of it answered.
/// A key where nothing stands, a row of a kind without a rule, and a row of Memory's own tables pass.
pub fn delete_of_table_row(
    side: SideRows<'_>,
    given: IsShown<'_>,
    kinds: &Register<KindDecl>,
    key: &RowKey,
) -> Result<(), Refusal> {
    let ruled = |kind: &KindDecl| {
        kind.shape == Shape::Table && !kind.table.is_under(&MEMORY) && !kind.readers.is_undeclared()
    };
    let unseen = side
        .0
        .get(key)
        .is_some_and(|stands| kinds.get(&stands.kind).is_some_and(ruled) && !given(key));
    if unseen {
        Err(cannot_be_made())
    } else {
        Ok(())
    }
}

/// Deletes the row at `key` of the calling pack's OWN kind (`own_kind` takes its kind's name) for an act of that
/// pack, WHATEVER wrote it (the pack's job or a person's earlier act): Memory's delete with what the kinds in force
/// declare as going with it (`crate::delete_with`), as ONE batch the body joins to its own, so the delete lands in
/// the act's own commit (needs SHARE-PIECE-PURGE, CAL-N3, CE1-N2). `side` is the Gate's whole view, which the
/// delete is made over. The row must stand and be one the act's reader is shown; every row the delete takes beside
/// it (Memory's side rows apart) must be of the pack's own kinds and shown too. Else ONE word, `memory.not_shown`,
/// for a row that is not there, not shown, or of a kind that is not the pack's. It can NOT reach: a row of another
/// pack's kind or of the core's, a row its reader is not shown, or one an erase or a delete already took.
pub fn delete_of_own_kind(
    side: SideRows<'_>,
    shown: IsShown<'_>,
    own_kind: &dyn Fn(&Name) -> bool,
    kinds: &Register<KindDecl>,
    cx: &WriteContext,
    key: &RowKey,
) -> Result<Batch, Refusal> {
    delete_of_own_kind_by(side, shown, own_kind, kinds, cx, key, None)
}

/// [`delete_of_own_kind`] of an entity whose kind names its parent in `field` (need TASK-DEL), with the caller's
/// pick for its children ([`crate::delete_with_children`]): every row a cascade takes, every child a promote
/// writes again and the parent it hands them to must be of the pack's own kinds and shown, as the deleted row must. It can NOT reach more than
/// [`delete_of_own_kind`] can.
#[allow(clippy::too_many_arguments)]
pub fn delete_of_own_kind_with_children(
    side: SideRows<'_>,
    shown: IsShown<'_>,
    own_kind: &dyn Fn(&Name) -> bool,
    kinds: &Register<KindDecl>,
    cx: &WriteContext,
    key: &RowKey,
    field: &str,
    pick: Option<crate::ChildPick>,
) -> Result<Batch, Refusal> {
    delete_of_own_kind_by(side, shown, own_kind, kinds, cx, key, Some((field, pick)))
}

fn delete_of_own_kind_by(
    side: SideRows<'_>,
    shown: IsShown<'_>,
    own_kind: &dyn Fn(&Name) -> bool,
    kinds: &Register<KindDecl>,
    cx: &WriteContext,
    key: &RowKey,
    children: Option<(&str, Option<crate::ChildPick>)>,
) -> Result<Batch, Refusal> {
    let not_given = || {
        Refusal::new(
            words::NOT_SHOWN,
            "no row of this pack's kinds that this reader is shown stands at this key",
        )
    };
    let given = |key: &RowKey| {
        shown(key)
            && side
                .0
                .get(key)
                .is_some_and(|row| own_kind(&row.kind) || key.table == TABLE_DOCUMENT)
    };
    let standing = crate::presence(side.0, key)
        .is_some_and(|state| state != PresenceState::Deleted && !state.is_erase());
    if !standing || key.table == TABLE_DOCUMENT || !given(key) {
        return Err(not_given());
    }
    let (statement, batch) = match children {
        None => {
            crate::moves::delete_with(side.0, kinds, cx, key, crate::moves::DeleteCause::Asked)?
        }
        Some((field, pick)) => {
            if pick == Some(crate::ChildPick::Promote)
                && !crate::children_of(side.0, key, field)
                    .iter()
                    .all(|child| given(child))
            {
                return Err(not_given());
            }
            crate::delete_with_children(
                side.0,
                &given,
                kinds,
                cx,
                key,
                crate::moves::DeleteCause::Asked,
                field,
                pick,
            )?
        }
    };
    let a_statement = |key: &RowKey| {
        crate::keys::row_of_side_key(key).is_none()
            && !key.table.is_under(&crate::index::INDEX_PREFIX)
    };
    if statement
        .reach
        .iter()
        .all(|reached| !a_statement(&reached.key) || given(&reached.key))
    {
        Ok(batch)
    } else {
        Err(not_given())
    }
}

/// Puts one row of a pack's plain table that names its sources, or rewrites it in place: the row
/// as the body drafted it and its lineage (which a put again replaces: need CHID-N8), so that the reader rule of its kind
/// and an erase, a redaction or a retention drop of a source reach it. The row's own mark and lineage
/// are read through `side`, since the body's `view` does not give them, and what is read there is
/// answered with one word ([`cannot_be_made`], `memory.not_shown`): a row over a delete mark is not made
/// again, nor one whose key hangs on a key that carries an erase mark; a row over its own erase mark is
/// refused `memory.row_erased`, and never made again ([`closed_by_a_mark`]); a row that stands in `side` and that `view` does not give as it stands there (the
/// view is the body's to hand in: a row of its own making at the key is not that row) is not written over; and
/// a row whose lineage is sealed or does not read is not rewritten. A row whose lineage names a row the reader is
/// not shown is rewritten only where that source stays on it with no byte of it in the batch: this write reads it
/// again by its key at a band no lower than the lineage holds (a source saved again since is read at its new moment),
/// or adds nothing to the lineage, which then stands unwritten, where the row stands at the draft's own place (need
/// HEALTH-PUT-AGAIN); so the batch answered holds no byte of a lineage its reader was not shown. A source
/// that is ARCHIVED is not shown either, and is as any source not shown: it stays on the row, and the write
/// is refused only where any source not shown would refuse it, never for the archive alone. A write that adds
/// nothing leaves the lineage under its older stamp; where it meets another machine's write of the row, Replica
/// stands beside the row that stands the lineage of that row's own write, whatever the two stamps say.
/// It writes into no table of Memory's, takes no source the reader is not shown, and refuses a key
/// that is not in parts (`core_rows::store::key_in_parts`), so that what hangs on a row by its key is
/// exact. Whether the kind is the calling pack's own is the door's to refuse (`ScopedMemory`).
pub fn put_table_row(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    kind: &KindDecl,
    cx: &WriteContext,
    row: Draft,
    written_from: &[RowKey],
) -> Result<Batch, Refusal> {
    put_table_row_over(
        view,
        side,
        shown,
        &|_| true,
        &|_, _| true,
        kind,
        cx,
        row,
        written_from,
    )
}

/// [`put_table_row`] for a door that knows its reader's judged place: at a key an erase closed, `could_see` decides
/// between the erase's word and the one word, as [`closed_by_a_mark_for`] says. It reaches nothing more than
/// [`put_table_row`] does.
#[allow(clippy::too_many_arguments)]
pub fn put_table_row_for(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    kind: &KindDecl,
    cx: &WriteContext,
    row: Draft,
    written_from: &[RowKey],
) -> Result<Batch, Refusal> {
    put_table_row_over(
        view,
        side,
        shown,
        &|_| true,
        could_see,
        kind,
        cx,
        row,
        written_from,
    )
}

/// [`put_table_row`] for a door with ONE reader: `stands_shown` says whether that reader is shown the row that
/// STANDS at the key, judged over the whole view (`side`). A row that stands and is not shown is answered the one
/// word, whatever the body's view gives: a body that hands the very bytes of a row its reader is no longer shown
/// (kept from an earlier act) cannot tell that row from an erased or a deleted one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn put_table_row_over(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    stands_shown: &dyn Fn(&Row) -> bool,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    kind: &KindDecl,
    cx: &WriteContext,
    row: Draft,
    written_from: &[RowKey],
) -> Result<Batch, Refusal> {
    put_table_row_read(
        view,
        side,
        shown,
        stands_shown,
        could_see,
        kind,
        cx,
        row,
        written_from,
        &|| lineage_for(view, written_from),
    )
}

/// [`put_table_row_over`] with the reading of the sources handed in (`read`): the vault's as `view` gives it, or
/// the reading of `crate::source_in_batch`, which takes a source the same batch puts. `shown` answers for every
/// source named, whoever reads it; `could_see` judges an erased row at the key ([`closed_by_a_mark_for`]).
#[allow(clippy::too_many_arguments)]
pub(crate) fn put_table_row_read(
    view: &dyn View,
    side: SideRows<'_>,
    shown: IsShown<'_>,
    stands_shown: &dyn Fn(&Row) -> bool,
    could_see: &dyn Fn(Option<&Name>, &Place) -> bool,
    kind: &KindDecl,
    cx: &WriteContext,
    row: Draft,
    written_from: &[RowKey],
    read: &dyn Fn() -> Result<Lineage, Refusal>,
) -> Result<Batch, Refusal> {
    let fits = kind.shape == Shape::Table
        && row.kind == kind.name
        && row.key.table == kind.table
        && !kind.table.is_under(&MEMORY);
    if !fits {
        return Err(Refusal::new(
            words::WRONG_SHAPE,
            format!(
                "the kind {} is not a plain table's, or the row is not of it",
                kind.name
            ),
        ));
    }
    if !key_in_parts(&row.key.key) {
        return Err(Refusal::new(
            words::WRONG_SHAPE,
            "a key that starts with a stored id is whole stored ids, then parts that each begin with '/'",
        ));
    }
    writes_content(cx.writer.class)?;
    sources_shown(written_from, shown)?;
    if kind.readers == ReaderRule::ReadersOfSources && written_from.is_empty() {
        return Err(Refusal::new(
            words::NO_SOURCE_NAMED,
            format!(
                "a row of {} is read by the readers of its sources and names none",
                kind.name
            ),
        ));
    }
    let key = row.key.clone();
    if let Some(closed) = closed_by_a_mark_for(side, &key, could_see) {
        return Err(closed);
    }
    // Whether a row stands is the side rows' to say; the body's view counts only where it gives that very row.
    let stands_unseen = side
        .0
        .get(&key)
        .is_some_and(|stands| !stands_shown(&stands) || view.get(&key) != Some(stands));
    let old = match lineage_held(side.0, &key) {
        Held::Ground => None,
        Held::Lineage(old) if old.sealed.is_none() => Some(old),
        Held::Lineage(_) | Held::Unreadable => return Err(cannot_be_made()),
    };
    if stands_unseen {
        return Err(cannot_be_made());
    }
    // Need CHID-N8: a put again REPLACES the sources the row had that its act is shown, and a lineage left behind by a
    // bare delete is no source of the row made again at its key. A source named again keeps the highest band any
    // write read it at (`Lineage::join_named`).
    let mut lineage = read()?;
    let as_read = |view: &dyn View, key: &RowKey| {
        view.get(key)
            .map_or(Expected::Absent, |old| Expected::Version(old.version()))
    };
    let place = row.place;
    // The lineage row is expected as it was read: a seal written after this view (a source redacted or dropped
    // meanwhile) refuses this batch as stale, and is never written over.
    let lineage_as_read = as_read(side.0, &lineage_key(&key));
    let batch = Batch::new()
        .expect(key.clone(), as_read(view, &key))
        .expect(lineage_key(&key), lineage_as_read.clone())
        .put(row);
    if let Some(old) = old {
        // Need HEALTH-PUT-AGAIN: a source of the old lineage the act is not shown is never dropped (its erase still
        // reaches the row) and never handed to the body (the batch names no reading the act did not make itself).
        // Either this write reads every such source again, by its key at a band no lower than the old lineage holds
        // (an imported document's own source, carried by the document, also after it was saved again), and the
        // lineage is joined as above, so it holds this write's own readings of them; or this write adds nothing to
        // the old lineage, which then stands as it is, unwritten, beside a row that stands at the draft's own place
        // (the row and its lineage never sit at two places, and a bare delete's lineage is no row's); else the one
        // word, as before.
        let unseen_read_again = old
            .sources
            .keys()
            .chain(&old.written_from)
            .filter(|source| !shown(source))
            .all(|source| lineage.reads_again(&old, source));
        if !unseen_read_again {
            let stands_here = side.0.get(&key).is_some_and(|stands| stands.place == place);
            return if stands_here && lineage.adds_nothing_to(&old) {
                Ok(batch)
            } else {
                Err(cannot_be_made())
            };
        }
        lineage.join_named(old);
    }
    Ok(match (lineage.written_from.is_empty(), lineage_as_read) {
        (false, _) => batch.put(lineage_draft(&key, place, &lineage)),
        (true, Expected::Absent) => batch,
        (true, _) => batch.delete(lineage_key(&key)),
    })
}

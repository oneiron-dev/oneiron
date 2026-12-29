//! Aging and the monthly proposal (NOTE-I3): a job archives; only a person's yes deletes. `notes.age` archives each
//! note that is past its kind's time; `notes.tombstone.review` proposes to the Owner the notes that stayed archived
//! for a multiple of that time, linked from nothing and read by nobody. Neither deletes a row.
// PORTED FROM crates/oneiron/src/note/tombstone_review.rs and vault_cleanup/retention.rs (the scan; the rules are `note_aging`).

use super::note::{Note, hangs_on, note_and_part, note_key};
use super::reads::{READ_RECORD_BY_NOTE, READ_RECORD_UNKEYED, RecordedReads, indexed_rows};
use super::{Act, by_rule, wrote};
use crate::forms::Proposed;
use crate::note_aging::{ArchivedNote, note_past_its_time, tombstone_proposal_days};
use crate::{PACK, jobs as job, keys, kinds};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{Filter, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Batch, Draft, Row, RowIndex};
use core_pack_api::{ActInput, Answer, InnerCall};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// What stands beside a note that `notes.age` archived: when, and when its deletion was proposed to the Owner for
/// this same archive, with the days of its kind then. Ids and moments only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgedRow {
    pub archived_at: Moment,
    /// When a person took the note back: its time counts from then, and it is archived no more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restored_at: Option<Moment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_at: Option<Moment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_days: Option<u32>,
}

/// Internal slice carried by self-calls of `notes.age` so ordinary notes (`notes.note`) commit with
/// no held served floor, and each `writer_only` (`notes.private_note`) commits in isolation without
/// tainting ordinary notes or another writer's private notes.
#[derive(Clone, Debug, Serialize, Deserialize)]
enum AgeSlice {
    Open(Place),
    OneNote(Id),
}

/// Internal slice carried by self-calls of `notes.tombstone.review` for the same isolation.
#[derive(Clone, Debug, Serialize, Deserialize)]
enum ReviewSlice {
    Open(Place),
    OneNote(Id),
}

/// Index of `notes.aged` separating ordinary (`open`, `readers.is_none()`) rows from held (`held`,
/// `readers.is_some()`) rows so `notes.tombstone.review` updates ordinary rows without being served
/// any held `writer_only` row in the same commit.
pub(crate) const AGED_BY_PRIVACY: RowIndex = RowIndex {
    name: Name::new("notes.aged_by_privacy"),
    table: kinds::AGED,
    keys: aged_privacy_keys,
};

const AGED_OPEN: &[u8] = b"open";
const AGED_HELD: &[u8] = b"held";

fn aged_privacy_keys(row: &Row) -> BTreeSet<Vec<u8>> {
    let tag = if row.readers.is_some() {
        AGED_HELD
    } else {
        AGED_OPEN
    };
    BTreeSet::from([tag.to_vec()])
}

fn secs(at: Moment) -> u64 {
    at.0 / 1000
}

fn decode_slice<T: serde::de::DeserializeOwned>(input: &[u8]) -> Option<T> {
    let frame: ActInput = postcard::from_bytes(input).ok()?;
    postcard::from_bytes(&frame.args).ok()
}

fn call_job_slice<T: Serialize>(
    act: &Act,
    verb: &Name,
    place: Option<Place>,
    slice: &T,
    allow_wait: bool,
) -> Result<Result<u64, core_pack_api::HeldAct>, Refusal> {
    let input = ActInput {
        place,
        args: postcard::to_allocvec(slice).expect("a job slice encodes"),
        ..ActInput::default()
    }
    .encode();
    match act.core.call_verb(verb, &input) {
        InnerCall::Done(output) => Ok(Ok(postcard::from_bytes::<u64>(&output).unwrap_or(0))),
        InnerCall::DoneNotAtHand(_) => Ok(Ok(0)),
        InnerCall::Held(held) if allow_wait => Ok(Err(held)),
        InnerCall::Held(_) => Err(by_rule("a private note job step waits for a yes")),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

impl Act<'_> {
    /// The reach of a job's verb for one note row kind: the pack's own top-level firing reads what
    /// its Grant gives; a call by hand or an inner slice is cut to the call's place.
    fn job_filter_for(&self, kind: Name, whole_vault: bool) -> Filter {
        let inside = if whole_vault {
            None
        } else {
            Some(self.cx.place)
        };
        Filter {
            kinds: vec![kind],
            inside,
            written: Window::ALWAYS,
        }
    }

    pub fn aged_draft(&self, note: &Note, row: &AgedRow) -> Result<Draft, Refusal> {
        Draft::in_form(
            hangs_on(kinds::AGED, note.id, "/aged"),
            kinds::AGED,
            note.row.place,
            row,
        )
        .map_err(|_| by_rule("the row does not encode"))
    }
}

fn note_is_due(act: &Act, note: &Note, own: bool) -> bool {
    if !own && act.note(note.id).is_err() {
        return false;
    }
    let restored = act
        .view
        .get(&hangs_on(kinds::AGED, note.id, "/aged"))
        .and_then(|row| row.read_in_form::<AgedRow>().ok())
        .and_then(|aged| aged.restored_at);
    let born = note.row.stamp.when.max(restored.unwrap_or(Moment(0)));
    note_past_its_time(&act.defaults_of(note), secs(born), secs(act.cx.at))
}

fn archive_one_note(act: &Act, note: &Note) -> Result<Batch, Refusal> {
    Ok(act
        .core
        .memory()
        .archive(act.view, &act.write_context(), &note_key(note.id))?
        .and(act.put_on_note(
            kinds::AGED,
            note,
            "/aged",
            &AgedRow {
                archived_at: act.cx.at,
                restored_at: None,
                proposed_at: None,
                proposed_days: None,
            },
        )?))
}

fn age_open_at_place(act: &Act) -> Result<(u64, Batch), Refusal> {
    let own = act.cx.is_own_act_of(&PACK);
    let mut batch = Batch::new();
    let mut archived = 0u64;
    for seen in act.core.memory().read_rows(
        act.view,
        &TABLE_ENTITY,
        &act.job_filter_for(kinds::NOTE, false),
        0,
    ) {
        let Some(id) = Id::from_stored(&seen.key.key) else {
            continue;
        };
        let Some(body) = seen.row.read() else {
            continue;
        };
        let note = Note {
            id,
            row: seen.row,
            body,
        };
        if !note_is_due(act, &note, own) {
            continue;
        }
        batch = batch.and(archive_one_note(act, &note)?);
        archived += 1;
    }
    Ok((archived, batch))
}

fn age_one_private_note(act: &Act, id: Id) -> Result<(u64, Batch), Refusal> {
    let own = act.cx.is_own_act_of(&PACK);
    let Some(row) = act.core.memory().read_row(act.view, &note_key(id)) else {
        return Ok((0, Batch::new()));
    };
    if row.kind != kinds::PRIVATE_NOTE || !row.place.is_inside(&act.cx.place) {
        return Ok((0, Batch::new()));
    }
    let Some(body) = row.read() else {
        return Ok((0, Batch::new()));
    };
    let note = Note { id, row, body };
    if !note_is_due(act, &note, own) {
        return Ok((0, Batch::new()));
    }
    let batch = archive_one_note(act, &note)?;
    Ok((1, batch))
}

/// The job `notes.age`: each note past its kind's time (its own override first) is archived, once: an archived
/// note is no longer among the rows the job reads. Ordinary notes (`notes.note`) and each `writer_only` note
/// (`notes.private_note`) commit in isolated inner acts so a `writer_only` note never taints ordinary notes'
/// `AGED` rows or another writer's `AGED` rows. Its output: how many it archived.
pub fn age(act: &Act, input: &[u8]) -> Result<Answer, Refusal> {
    if act.core.calling_pack().as_ref() == Some(&PACK) {
        let (archived, batch) = match decode_slice::<AgeSlice>(input) {
            Some(AgeSlice::Open(_)) | None => age_open_at_place(act)?,
            Some(AgeSlice::OneNote(id)) => age_one_private_note(act, id)?,
        };
        return wrote(&archived, batch);
    }
    let own = act.cx.is_own_act_of(&PACK);
    let mut open_places = BTreeSet::new();
    for seen in act.core.memory().read_rows(
        act.view,
        &TABLE_ENTITY,
        &act.job_filter_for(kinds::NOTE, own),
        0,
    ) {
        let Some(id) = Id::from_stored(&seen.key.key) else {
            continue;
        };
        let Some(body) = seen.row.read() else {
            continue;
        };
        let note = Note {
            id,
            row: seen.row,
            body,
        };
        if note_is_due(act, &note, own) {
            open_places.insert(if own { note.row.place } else { act.cx.place });
        }
    }
    let mut total = 0u64;
    for place in open_places {
        let target = own.then_some(place);
        match call_job_slice(act, &job::AGE, target, &AgeSlice::Open(place), true)? {
            Ok(n) => total += n,
            Err(held) => {
                return Ok(Answer {
                    waits_on: Some(held),
                    ..Answer::default()
                });
            }
        }
    }
    let mut private_due: Vec<(Id, Place)> = Vec::new();
    for seen in act.core.memory().read_rows(
        act.view,
        &TABLE_ENTITY,
        &act.job_filter_for(kinds::PRIVATE_NOTE, own),
        0,
    ) {
        let Some(id) = Id::from_stored(&seen.key.key) else {
            continue;
        };
        let Some(body) = seen.row.read() else {
            continue;
        };
        let note = Note {
            id,
            row: seen.row,
            body,
        };
        if note_is_due(act, &note, own) {
            private_due.push((id, note.row.place));
        }
    }
    for (id, place) in private_due {
        let target = own.then_some(place);
        if let Ok(n) = call_job_slice(act, &job::AGE, target, &AgeSlice::OneNote(id), false)? {
            total += n;
        }
    }
    wrote(&total, Batch::new())
}

fn aged_rows(act: &Act, held: bool) -> Vec<(Vec<u8>, Row)> {
    let tag = if held { AGED_HELD } else { AGED_OPEN };
    if let Some(rows) = indexed_rows(act.view, &AGED_BY_PRIVACY, tag) {
        return rows;
    }
    act.view
        .scan(&kinds::AGED, b"")
        .into_iter()
        .filter(|(_, row)| row.readers.is_some() == held)
        .collect()
}

fn review_one_aged_row(
    act: &Act,
    id: Id,
    aged: AgedRow,
    propose_after: u64,
    unkeyed_reads: Option<&RecordedReads>,
    fallback_reads: Option<&RecordedReads>,
) -> Result<Option<Draft>, Refusal> {
    if aged.proposed_at.is_some() {
        return Ok(None);
    }
    // The note as it stands archived; one that was restored, deleted or erased is not proposed.
    let Some(archived) = act.core.memory().read_archived_row(act.view, &note_key(id)) else {
        return Ok(None);
    };
    let Some(body) = archived.read() else {
        return Ok(None);
    };
    let note = Note {
        id,
        row: archived,
        body,
    };
    // Linked: another row of this pack's was written from it (a note made from it).
    // What hangs on the note itself is no link.
    let own_tables = [
        kinds::SEAL,
        kinds::CITATION,
        kinds::REVIEW,
        kinds::AGED,
        kinds::READ_RECORD,
        kinds::RELAY_EVIDENCE,
        kinds::READS_CLEARED,
    ];
    let linked = act
        .core
        .memory()
        .rows_written_from(act.view, &note_key(id))
        .iter()
        .any(|from| !own_tables.contains(&from.table));
    let read_since_archive = match (unkeyed_reads, fallback_reads) {
        (Some(unkeyed), _) => {
            let mut reads = unkeyed.clone();
            if let Some(note_reads) = indexed_rows(act.view, &READ_RECORD_BY_NOTE, &id.to_stored())
            {
                for (_, r) in &note_reads {
                    reads.count(r);
                }
            }
            reads.read_since(id, aged.archived_at)
        }
        (None, Some(latest)) => latest.read_since(id, aged.archived_at),
        (None, None) => false,
    };
    let seen = ArchivedNote {
        archived_by_age: true,
        archived_at: secs(aged.archived_at),
        defaults: act.defaults_of(&note),
        linked,
        read_since_archive,
        asked_in_this_archive: aged.proposed_at.is_some(),
    };
    let Some(days) = tombstone_proposal_days(&seen, secs(act.cx.at), propose_after) else {
        return Ok(None);
    };
    Ok(Some(act.aged_draft(
        &note,
        &AgedRow {
            proposed_at: Some(act.cx.at),
            proposed_days: Some(days),
            ..aged
        },
    )?))
}

fn unkeyed_and_fallback_reads(act: &Act) -> (Option<RecordedReads>, Option<RecordedReads>) {
    let unkeyed_rows = indexed_rows(act.view, &READ_RECORD_BY_NOTE, READ_RECORD_UNKEYED);
    let fallback_reads = unkeyed_rows.is_none().then(|| act.latest_recorded_reads());
    let unkeyed_reads = unkeyed_rows.map(|rows| {
        let mut reads = RecordedReads::default();
        for (_, row) in rows {
            reads.count(&row);
        }
        reads
    });
    (unkeyed_reads, fallback_reads)
}

fn review_open_at_place(act: &Act) -> Result<(u64, Batch), Refusal> {
    let propose_after =
        u64::try_from(act.setting_int(&keys::TOMBSTONE_PROPOSE_AFTER).unwrap_or(2)).unwrap_or(0);
    let (unkeyed_reads, fallback_reads) = unkeyed_and_fallback_reads(act);
    let mut batch = Batch::new();
    let mut proposed = 0u64;
    for (key, row) in aged_rows(act, false) {
        let (Some((id, _)), Ok(aged)) = (note_and_part(&key), row.read_in_form::<AgedRow>()) else {
            continue;
        };
        if row.kind != kinds::AGED || !row.place.is_inside(&act.cx.place) {
            continue;
        }
        if let Some(draft) = review_one_aged_row(
            act,
            id,
            aged,
            propose_after,
            unkeyed_reads.as_ref(),
            fallback_reads.as_ref(),
        )? {
            batch = batch.put(draft);
            proposed += 1;
        }
    }
    Ok((proposed, batch))
}

fn review_one_held_note(act: &Act, id: Id) -> Result<(u64, Batch), Refusal> {
    let Some(row) = act.view.get(&hangs_on(kinds::AGED, id, "/aged")) else {
        return Ok((0, Batch::new()));
    };
    if row.kind != kinds::AGED || !row.place.is_inside(&act.cx.place) {
        return Ok((0, Batch::new()));
    }
    let Ok(aged) = row.read_in_form::<AgedRow>() else {
        return Ok((0, Batch::new()));
    };
    let propose_after =
        u64::try_from(act.setting_int(&keys::TOMBSTONE_PROPOSE_AFTER).unwrap_or(2)).unwrap_or(0);
    let (unkeyed_reads, fallback_reads) = unkeyed_and_fallback_reads(act);
    let Some(draft) = review_one_aged_row(
        act,
        id,
        aged,
        propose_after,
        unkeyed_reads.as_ref(),
        fallback_reads.as_ref(),
    )?
    else {
        return Ok((0, Batch::new()));
    };
    Ok((1, Batch::new().put(draft)))
}

/// The job `notes.tombstone.review`: for each note that `notes.age` archived and that stayed archived longer than
/// `notes.tombstone.propose_after` times its kind's days, one proposal, once for this archive. It deletes nothing:
/// the proposal is a mark on the note's aged row, and the delete is the Owner's own act. Its output: how many it proposed.
pub fn tombstone_review(act: &Act, input: &[u8]) -> Result<Answer, Refusal> {
    if act.core.calling_pack().as_ref() == Some(&PACK) {
        let (proposed, batch) = match decode_slice::<ReviewSlice>(input) {
            Some(ReviewSlice::Open(_)) | None => review_open_at_place(act)?,
            Some(ReviewSlice::OneNote(id)) => review_one_held_note(act, id)?,
        };
        return wrote(&proposed, batch);
    }
    let own = act.cx.is_own_act_of(&PACK);
    let mut open_places = BTreeSet::new();
    for (_, row) in aged_rows(act, false) {
        if row.kind != kinds::AGED || (!own && !row.place.is_inside(&act.cx.place)) {
            continue;
        }
        if row
            .read_in_form::<AgedRow>()
            .is_ok_and(|aged| aged.proposed_at.is_none())
        {
            open_places.insert(if own { row.place } else { act.cx.place });
        }
    }
    let mut total = 0u64;
    for place in open_places {
        let target = own.then_some(place);
        match call_job_slice(
            act,
            &job::TOMBSTONE_REVIEW,
            target,
            &ReviewSlice::Open(place),
            true,
        )? {
            Ok(n) => total += n,
            Err(held) => {
                return Ok(Answer {
                    waits_on: Some(held),
                    ..Answer::default()
                });
            }
        }
    }
    let mut held_candidates: Vec<(Id, Place)> = Vec::new();
    for (key, row) in aged_rows(act, true) {
        let (Some((id, _)), Ok(aged)) = (note_and_part(&key), row.read_in_form::<AgedRow>()) else {
            continue;
        };
        if row.kind != kinds::AGED
            || (!own && !row.place.is_inside(&act.cx.place))
            || aged.proposed_at.is_some()
        {
            continue;
        }
        held_candidates.push((id, row.place));
    }
    for (id, place) in held_candidates {
        let target = own.then_some(place);
        if let Ok(n) = call_job_slice(
            act,
            &job::TOMBSTONE_REVIEW,
            target,
            &ReviewSlice::OneNote(id),
            false,
        )? {
            total += n;
        }
    }
    wrote(&total, Batch::new())
}

/// `notes.tombstone.proposed`: what the review proposed, inside the call's place, the oldest archive first. The
/// delete of a proposed note is the Owner's own act with the core's verb; this pack holds no power to delete.
pub fn proposed(act: &Act) -> Result<Answer, Refusal> {
    let is_owner = act.cx.actor_is_owner(&act.core.owners()?);
    let mut proposed: Vec<Proposed> = act
        .view
        .scan(&kinds::AGED, b"")
        .into_iter()
        .filter_map(|(key, row)| {
            let (id, aged) = (note_and_part(&key)?.0, row.read_in_form::<AgedRow>().ok()?);
            let (proposed_at, days) = (aged.proposed_at?, aged.proposed_days?);
            if row.kind != kinds::AGED || !row.place.is_inside(&act.cx.place) {
                return None;
            }
            // The title, where a LIST would name the archived note to this reader: a writer-only
            // note names itself to its writer alone and a note read only by name (`explicit_only`)
            // to nobody; for those the proposal holds the id, moments and days for the Owner alone.
            // Any non-Owner caller who cannot read the note has the row skipped completely.
            let title = act.archived_note_as(id, false).map(|note| note.body.label);
            if title.is_none() && !is_owner {
                return None;
            }
            Some(Proposed {
                note: id,
                title,
                archived_at: aged.archived_at,
                proposed_at,
                days,
            })
        })
        .collect();
    proposed.sort_by(|a, b| {
        a.archived_at
            .cmp(&b.archived_at)
            .then_with(|| a.note.cmp(&b.note))
    });
    super::read(&proposed)
}

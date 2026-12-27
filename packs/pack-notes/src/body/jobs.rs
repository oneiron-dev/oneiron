//! Aging and the monthly proposal (NOTE-I3): a job archives; only a person's yes deletes. `notes.age` archives each
//! note that is past its kind's time; `notes.tombstone.review` proposes to the Owner the notes that stayed archived
//! for a multiple of that time, linked from nothing and read by nobody. Neither deletes a row.
// PORTED FROM crates/oneiron/src/note/tombstone_review.rs and vault_cleanup/retention.rs (the scan; the rules are `note_aging`).

use super::note::{Note, hangs_on, note_and_part, note_key};
use super::{Act, by_rule, wrote};
use crate::forms::Proposed;
use crate::note_aging::{ArchivedNote, note_past_its_time, tombstone_proposal_days};
use crate::{PACK, keys, kinds};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{Filter, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Window};
use core_pack_api::rows::store::{Batch, Draft};
use core_pack_api::Answer;
use serde::{Deserialize, Serialize};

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

fn secs(at: Moment) -> u64 {
    at.0 / 1000
}

impl Act<'_> {
    /// The reach of a job's verb: the pack's own firing reads what its Grant gives; a call by hand is cut to the
    /// call's place.
    fn job_filter(&self) -> Filter {
        let inside = if self.cx.is_own_act_of(&PACK) { None } else { Some(self.cx.place) };
        Filter { kinds: super::note::ROW_KINDS.to_vec(), inside, written: Window::ALWAYS }
    }

    pub fn aged_draft(&self, note: &Note, row: &AgedRow) -> Result<Draft, Refusal> {
        Draft::in_form(hangs_on(kinds::AGED, note.id, "/aged"), kinds::AGED, note.row.place, row).map_err(|_| by_rule("the row does not encode"))
    }
}

/// The job `notes.age`: each note past its kind's time (its own override first) is archived, once: an archived
/// note is no longer among the rows the job reads. Its output: how many it archived.
pub fn age(act: &Act) -> Result<Answer, Refusal> {
    let own = act.cx.is_own_act_of(&PACK);
    let mut batch = Batch::new();
    let mut archived = 0u64;
    for seen in act.core.memory().read_rows(act.view, &TABLE_ENTITY, &act.job_filter(), 0) {
        let Some(id) = Id::from_stored(&seen.key.key) else { continue };
        let Some(body) = seen.row.read() else { continue };
        let note = Note { id, row: seen.row, body };
        if !own && act.note(note.id).is_err() {
            continue;
        }
        // A note a person took back out of the archive counts its time from then.
        let restored = act.view.get(&hangs_on(kinds::AGED, note.id, "/aged")).and_then(|row| row.read_in_form::<AgedRow>().ok()).and_then(|aged| aged.restored_at);
        let born = note.row.stamp.when.max(restored.unwrap_or(Moment(0)));
        if !note_past_its_time(&act.defaults_of(&note), secs(born), secs(act.cx.at)) {
            continue;
        }
        batch = batch
            .and(act.core.memory().archive(act.view, &act.write_context(), &note_key(note.id))?)
            .put(act.aged_draft(&note, &AgedRow {
                archived_at: act.cx.at,
                restored_at: None,
                proposed_at: None,
                proposed_days: None,
            })?);
        archived += 1;
    }
    wrote(&archived, batch)
}

/// The job `notes.tombstone.review`: for each note that `notes.age` archived and that stayed archived longer than
/// `notes.tombstone.propose_after` times its kind's days, one proposal, once for this archive. It deletes nothing:
/// the proposal is a mark on the note's aged row, and the delete is the Owner's own act. Its output: how many it proposed.
pub fn tombstone_review(act: &Act) -> Result<Answer, Refusal> {
    let own = act.cx.is_own_act_of(&PACK);
    let propose_after = u64::try_from(act.setting_int(&keys::TOMBSTONE_PROPOSE_AFTER).unwrap_or(2)).unwrap_or(0);
    let mut batch = Batch::new();
    let mut proposed = 0u64;
    // The recorded reads: a note somebody read since its archive is not proposed (FIX 2419). Every door that serves
    // an archived note's words is a recorded read; the map of each note's latest is built once.
    let latest_read = act.latest_recorded_reads();
    for (key, row) in act.view.scan(&kinds::AGED, b"") {
        let (Some((id, _)), Ok(aged)) = (note_and_part(&key), row.read_in_form::<AgedRow>()) else { continue };
        if row.kind != kinds::AGED || (!own && !row.place.is_inside(&act.cx.place)) {
            continue;
        }
        // The note as it stands archived; one that was restored, deleted or erased is not proposed.
        let Some(archived) = act.core.memory().read_archived_row(act.view, &note_key(id)) else {
            continue;
        };
        let Some(body) = archived.read() else { continue };
        let note = Note { id, row: archived, body };
        // Linked: another row of this pack's was written from it (a note made from it). What hangs on the note itself is no link.
        let own = [kinds::SEAL, kinds::CITATION, kinds::REVIEW, kinds::AGED];
        let linked = act.core
            .memory()
            .rows_written_from(act.view, &note_key(id))
            .iter()
            .any(|from| !own.contains(&from.table));
        let read_since_archive = latest_read.read_since(id, aged.archived_at);
        let seen = ArchivedNote { archived_by_age: true, archived_at: secs(aged.archived_at), defaults: act.defaults_of(&note), linked, read_since_archive, asked_in_this_archive: aged.proposed_at.is_some() };
        let Some(days) = tombstone_proposal_days(&seen, secs(act.cx.at), propose_after) else { continue };
        batch = batch.put(act.aged_draft(&note, &AgedRow { proposed_at: Some(act.cx.at), proposed_days: Some(days), ..aged })?);
        proposed += 1;
    }
    wrote(&proposed, batch)
}

/// `notes.tombstone.proposed`: what the review proposed, inside the call's place, the oldest archive first. The
/// delete of a proposed note is the Owner's own act with the core's verb; this pack holds no power to delete.
pub fn proposed(act: &Act) -> Result<Answer, Refusal> {
    let mut proposed: Vec<Proposed> = act.view.scan(&kinds::AGED, b"").into_iter().filter_map(|(key, row)| {
        let (id, aged) = (note_and_part(&key)?.0, row.read_in_form::<AgedRow>().ok()?);
        let (proposed_at, days) = (aged.proposed_at?, aged.proposed_days?);
        if row.kind != kinds::AGED || !row.place.is_inside(&act.cx.place) {
            return None;
        }
        // The title, where a LIST would name the archived note to this reader: a writer-only note names itself to
        // its writer alone and a note read only by name (`explicit_only`) to nobody; for those the proposal holds
        // the id, the moments and the days of the kind, and no word. This is the one door that serves a word of an
        // archived note with no record: a record here would count as a read and end the proposal it lists.
        let title = act.archived_note_as(id, false).map(|note| note.body.label);
        Some(Proposed { note: id, title, archived_at: aged.archived_at, proposed_at, days })
    }).collect();
    proposed.sort_by(|a, b| a.archived_at.cmp(&b.archived_at).then_with(|| a.note.cmp(&b.note)));
    super::read(&proposed)
}

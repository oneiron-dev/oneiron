//! Aging and the monthly proposal (NOTE-I3): a job archives; only a person's yes deletes. `notes.age` archives each
//! note that is past its kind's time; `notes.tombstone.review` proposes to the Owner the notes that stayed archived
//! for a multiple of that time, linked from nothing and read by nobody. Neither deletes a row.
// PORTED FROM crates/oneiron/src/note/tombstone_review.rs and vault_cleanup/retention.rs (the scan; the rules are `note_aging`).

use super::note::{Note, hangs_on, note_key};
use super::{Act, by_rule, wrote};
use crate::note_aging::{ArchivedNote, DAY_SECS, note_past_its_time, tombstone_proposal_days};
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
        Filter { kinds: vec![kinds::NOTE], inside, written: Window::ALWAYS }
    }

    fn aged_draft(&self, note: &Note, row: &AgedRow) -> Result<Draft, Refusal> {
        Draft::in_form(hangs_on(kinds::AGED, note.id, "/aged"), kinds::AGED, note.row.place, row).map_err(|_| by_rule("the row does not encode"))
    }
}

/// The job `notes.age`: each note past its kind's time (its own override first) is archived, once: an archived
/// note is no longer among the rows the job reads. Its output: how many it archived.
pub fn age(act: &Act) -> Result<Answer, Refusal> {
    let own = act.cx.is_own_act_of(&PACK);
    let mut batch = Batch::new();
    let mut archived = 0u64;
    for seen in act.memory().read_rows(act.view, &TABLE_ENTITY, &act.job_filter(), 0) {
        let Some(id) = Id::from_stored(&seen.key.key) else { continue };
        let Some(body) = seen.row.read() else { continue };
        let note = Note { id, row: seen.row, body };
        if !own && act.note(note.id).is_err() {
            continue;
        }
        if !note_past_its_time(&act.defaults_of(&note), secs(note.row.stamp.when), secs(act.cx.at)) {
            continue;
        }
        batch = batch.and(act.memory().archive(act.view, &act.write_context(), &note_key(note.id))?).put(act.aged_draft(&note, &AgedRow { archived_at: act.cx.at, proposed_at: None, proposed_days: None })?);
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
    for (key, row) in act.view.scan(&kinds::AGED, b"") {
        let (Some(id), Ok(aged)) = (key.get(..33).and_then(Id::from_stored), row.read_in_form::<AgedRow>()) else { continue };
        if row.kind != kinds::AGED || (!own && !row.place.is_inside(&act.cx.place)) {
            continue;
        }
        // The note as it stands archived; one that was restored, deleted or erased is not proposed.
        let Some(archived) = act.memory().read_archived_row(act.view, &note_key(id)) else { continue };
        let Some(body) = archived.read() else { continue };
        let note = Note { id, row: archived, body };
        let linked = !act.memory().rows_written_from(act.view, &note_key(id)).is_empty();
        let seen = ArchivedNote { archived_by_age: true, archived_at: secs(aged.archived_at), defaults: act.defaults_of(&note), linked, read_since_archive: false, asked_in_this_archive: aged.proposed_at.is_some() };
        let Some(days) = tombstone_proposal_days(&seen, secs(act.cx.at), propose_after) else { continue };
        batch = batch.put(act.aged_draft(&note, &AgedRow { proposed_at: Some(act.cx.at), proposed_days: Some(days), ..aged })?);
        proposed += 1;
    }
    let _ = DAY_SECS;
    wrote(&proposed, batch)
}

// PORTED FROM crates/oneiron-server/src/gpu_execution_node/jobs/journal.rs @ fc850abbb26
// PORTED FROM crates/oneiron-server/src/gpu_execution_node/jobs/journal_file.rs @ fc850abbb26
//! The run's record (step 2, seam 6; the pack contract's R7), the parts that are lists: what the
//! view served a try, the renewals of its claim (its journal), the proved parent of a spawned
//! agent, and the rows that end with a try (RN-17). The act, the Grant and the hold are fields of
//! the try ([`RunRecord`](crate::RunRecord)).
//!
//! Kept from the old job journal: a start is recorded before its effect (entry 0, expected
//! absent); an entry's number only goes up (its number is its key, and a key is written once); a
//! closed try takes no further entry. Not brought: the journal's own file, its framing and its
//! sync, which are the Store's log here, and the twelve event types of the old job node.

use crate::executor::fence_stands;
use crate::rows::{JournalEntry, Loaded, TryRef, TryRow, in_form, journal_key};
use crate::{KIND_OWNED, KIND_SERVED, SpawnParent, TABLE_JOURNAL, TABLE_OWNED, TABLE_SERVED, TABLE_SPAWN, TryId, words};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_rows::scope::Place;
use core_rows::store::{Batch, RowKey, View};
use serde::{Deserialize, Serialize};

/// One row a try's view served it: the key, the version it had, its place, and which part of it.
/// The floor of a send is taken from these (#10623), an answer through a port can name them
/// (#9395), and the try's read coverage is summed from them (`read_coverage.rs`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Served {
    pub key: RowKey,
    pub version: Id,
    pub place: Place,
    /// The part of the row's bytes that was served, from and up to; `None`: the whole row. Only
    /// the core's view can witness a part; no pack can add it later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<(u64, u64)>,
}

/// The key of a served entry: the whole row under the list's own key; a part under 0x01 and its
/// two ends before the row's key, so that the parts of one row are entries of their own. The
/// version served ends the key: the same row, or the same part, served at two versions is two
/// entries, and neither witness writes over the other.
fn served_key(try_id: TryId, served: &Served) -> RowKey {
    let mut key = match served.part {
        None => listed_key(TABLE_SERVED, try_id, &served.key).key,
        Some((from, up_to)) => {
            let mut key = try_id.0.to_stored().to_vec();
            key.extend_from_slice(served.key.table.as_str().as_bytes());
            key.push(1);
            key.extend_from_slice(&from.to_be_bytes());
            key.extend_from_slice(&up_to.to_be_bytes());
            key.extend_from_slice(&served.key.key);
            key
        }
    };
    key.extend_from_slice(&served.version.to_stored());
    RowKey::new(TABLE_SERVED, key)
}

/// The key of an entry in a per-try list: the try, then the listed row's table, 0x00, its key.
fn listed_key(table: core_base::register::Name, try_id: TryId, listed: &RowKey) -> RowKey {
    let mut key = try_id.0.to_stored().to_vec();
    key.extend_from_slice(listed.table.as_str().as_bytes());
    key.push(0);
    key.extend_from_slice(&listed.key);
    RowKey::new(table, key)
}

fn open_here(loaded: &Loaded, at: TryRef, here: core_machine::MachineId) -> Result<(), Refusal> {
    if at.fence != loaded.tr.value.fence {
        return Err(Refusal::new(words::FENCE_STOOD_DOWN, "the move names another fence number than its try's"));
    }
    fence_stands(&loaded.work.value, loaded.root.as_ref().map(|r| &r.value), &loaded.tr.value, here).map(|_| ())
}

/// Records what the view served the try, in the commit of the step that read it. A row, or one
/// part of a row, served twice at one version is one entry. Refused for a try that is closed or
/// under a fence that no longer stands (RN-3).
pub fn record_served(view: &dyn View, here: &crate::Here, at: TryRef, rows: &[Served]) -> Result<Batch, Refusal> {
    let loaded = Loaded::read(view, at.try_id)?;
    open_here(&loaded, at, here.machine)?;
    let place = loaded.tr.place();
    rows.iter().try_fold(loaded.expect_unchanged(Batch::new()), |batch, served| {
        Ok(batch.put(in_form(served_key(at.try_id, served), KIND_SERVED, place, served)?))
    })
}

/// Keeps what made the words of the try's acts from here on (need N4), in the commit of the step that named it.
/// `model`: the model that answered the step, and the model the answer itself named when it was another one; it
/// takes the place of both that were kept. `kit`: the kit the step handed on; it takes the place of the kit kept.
/// What a step does not name stays as it is, and a step that names what is kept already writes nothing. The first
/// step of a try that names one takes over what the try it goes on from kept (`made_with_so_far`), so the row of a
/// second try says both: the kit of the first and the model the second asked anew. Refused
/// for a try that is closed or under a fence that no longer stands (RN-3).
pub fn keep_made_with(view: &dyn View, here: &crate::Here, at: TryRef, model: Option<(String, Option<String>)>, kit: Option<Id>) -> Result<Batch, Refusal> {
    let loaded = Loaded::read(view, at.try_id)?;
    open_here(&loaded, at, here.machine)?;
    let mut tr = loaded.tr.value.clone();
    let so_far = tr.named_so_far(view);
    (tr.answered_by_model, tr.model_the_answer_named, tr.handed_kit) = (so_far.answered_by_model, so_far.model_the_answer_named, so_far.handed_kit);
    if let Some((model, named)) = model {
        (tr.answered_by_model, tr.model_the_answer_named) = (Some(model), named);
    }
    tr.handed_kit = kit.or(tr.handed_kit);
    if tr == loaded.tr.value {
        return Ok(Batch::new());
    }
    Ok(loaded.expect_unchanged(Batch::new()).put(crate::rows::try_draft(loaded.tr.place(), &tr)?))
}

/// What the view served the try, in key order.
pub fn served(view: &dyn View, try_id: TryId) -> Vec<Served> {
    view.scan(&TABLE_SERVED, &try_id.0.to_stored()).into_iter().filter_map(|(_, row)| row.read_in_form().ok()).collect()
}

/// The renewals of the try's claim, as journalled (#10501), in order.
pub fn renewals(view: &dyn View, try_id: TryId) -> Vec<JournalEntry> {
    view.scan(&TABLE_JOURNAL, &try_id.0.to_stored())
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<JournalEntry>().ok())
        .filter(|entry| matches!(entry, JournalEntry::Renewed { .. }))
        .collect()
}

/// The tries a try goes on from, nearest first, back to the first try this machine holds: a view
/// over the try rows, not a second state. Each try once, in the order of its links; a loop, so a
/// long line costs no stack and has no depth at which it stops. A link that does not lead to an
/// earlier try of the same work ends the walk.
pub fn line_of_tries(view: &dyn View, try_id: TryId) -> Vec<TryRow> {
    let mut line: Vec<TryRow> = Vec::new();
    let mut next = Some(try_id);
    while let Some(tr) = next.and_then(|id| crate::rows::read_try(view, id)) {
        if line.last().is_some_and(|later| later.work != tr.work || later.number <= tr.number) {
            break;
        }
        next = tr.goes_on_from;
        line.push(tr);
    }
    line
}

/// True when the journal holds "started" for the try.
pub(crate) fn journal_says_started(view: &dyn View, try_id: TryId) -> bool {
    view.get(&journal_key(try_id, 0)).is_some()
}

pub(crate) fn spawn_key(agent: Id) -> RowKey {
    RowKey::by_id(TABLE_SPAWN, agent)
}

/// The proved parent of a spawned agent, for Check-in's second rung (#8792).
pub fn read_spawn_parent(view: &dyn View, agent: Id) -> Option<SpawnParent> {
    view.get(&spawn_key(agent))?.read_in_form().ok()
}

/// Lists a row that a pack declared as ending with this try (RN-17; #7699, a wake's pad).
pub fn own_row(view: &dyn View, here: &crate::Here, at: TryRef, row: RowKey) -> Result<Batch, Refusal> {
    let loaded = Loaded::read(view, at.try_id)?;
    open_here(&loaded, at, here.machine)?;
    let key = listed_key(TABLE_OWNED, at.try_id, &row);
    Ok(loaded.expect_unchanged(Batch::new()).put(in_form(key, KIND_OWNED, loaded.tr.place(), &row)?))
}

/// The rows that end with the try, in key order.
pub fn owned_rows(view: &dyn View, try_id: TryId) -> Vec<RowKey> {
    view.scan(&TABLE_OWNED, &try_id.0.to_stored()).into_iter().filter_map(|(_, row)| row.read_in_form().ok()).collect()
}

/// The try's list of owned rows removed, in the batch that closes the try.
// TRIAL[run-6]: Run cannot close a pack's row; it drops its list in the closing commit and the Gate joins the pack's close of each listed row to that commit.
pub(crate) fn end_owned(view: &dyn View, try_id: TryId, batch: Batch) -> Batch {
    view.scan(&TABLE_OWNED, &try_id.0.to_stored())
        .into_iter()
        .fold(batch, |batch, (key, _)| batch.delete(RowKey::new(TABLE_OWNED, key)))
}

/// What, outside Run, still reads what a try was served (step 2, seam 6 and R7), as the Gate
/// finds it: Run sees neither the Gate's intents nor a replay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServedNeed {
    /// Sends of the try's act whose floor is not yet frozen in their own intent rows (#10623: the
    /// core takes the floor of what a run sends out from what it was served).
    pub sends_unfrozen: u32,
    /// Exact replays read what the try was given until this moment (#9395); `None`: nothing
    /// replays this try.
    pub replay_until: Option<core_rows::scope::Moment>,
}

/// Drops the rows of what a try's view served it, once its record is no longer needed for the
/// floor of a send: the try is closed or written off (an open try may still be served rows and
/// still journal a send), every send of it has its floor frozen in its own row, and no replay
/// reads it any more, as `need` says. One batch: the try expected as read, every listed row
/// removed. On the try's machine only, where the rows are.
// TRIAL[run-22]: the design says what a run was served is kept and never says until when; built: dropped on the Gate's word, with the condition as a value.
pub fn drop_served(view: &dyn View, here: &crate::Here, try_id: TryId, need: ServedNeed) -> Result<Batch, Refusal> {
    let loaded = Loaded::read(view, try_id)?;
    if loaded.tr.value.machine() != here.machine {
        return Err(Refusal::new(words::NOT_THE_EXECUTOR, "what a try was served is kept on the machine that ran it"));
    }
    if loaded.tr.value.state().is_open() {
        return Err(Refusal::new(words::STILL_NEEDED, "an open try may still be served rows and send"));
    }
    if need.sends_unfrozen > 0 {
        return Err(Refusal::new(words::STILL_NEEDED, format!("{} send(s) of the try still take their floor from it", need.sends_unfrozen)));
    }
    if need.replay_until.is_some_and(|until| until > here.now) {
        return Err(Refusal::new(words::STILL_NEEDED, "a replay still reads what the try was given"));
    }
    let batch = loaded.tr.expect_unchanged(Batch::new());
    Ok(view
        .scan(&TABLE_SERVED, &try_id.0.to_stored())
        .into_iter()
        .fold(batch, |batch, (key, _)| batch.delete(RowKey::new(TABLE_SERVED, key))))
}

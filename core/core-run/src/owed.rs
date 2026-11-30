//! The mark that an outcome is owed to a pack is work in Run (card T12; chapter 8, "An effect
//! outside the vault", step "Tell the pack"; step 3, table 1.17, the row "closed, the outcome
//! owed").
//!
//! The commit that records the outcome of an effect outside makes the owed work: a work's row
//! named by the request's key, its first try, and one entry in the index of owed outcomes. It
//! has one executor, and the delivery (the call of the pack's entry) is a try of it, behind the
//! fence. The mark ends in three ways: the entry's commit landed ([`outcome_delivered`], joined to
//! that commit); the pack was removed, or a holder let it go ([`outcome_no_longer_owed`]). A stop
//! of the machine between the outcome and the delivery leaves the work and its index entry, so the
//! outcome stays owed; the try of the earlier process lapses and the next try delivers.
//!
//! One outcome, one delivery: the entry's batch and the end of the try are one commit, and that
//! commit expects the try and its work exactly as they were read. A try under a fence that no
//! longer stands, a try of an earlier process and a try whose work was let go all end nothing, so
//! their entry's batch does not land either. The owed work may be taken again without a person
//! because the delivery writes only into this vault: a try that did not land delivered nothing.
//!
//! Every move here is values in and a batch part out; the Gate makes the calls and writes each
//! receipt. Who may let an outcome go is judged by the Gate before the call.

use crate::rows::{NewWork, StartedUnder, TryRef, WorkKind, WorkOutcome, in_form, load_try, read_work};
use crate::executor::fence_check;
use crate::tries::{cancel, end, enqueue};
use crate::{EndHow, Here, Holder, KIND_OUTCOME_OWED, TABLE_OUTCOME_OWED, TryId, WorkId, words};
use core_base::register::{Name, Refusal};
use core_machine::MachineId;
use core_rows::scope::Place;
use core_rows::store::{Batch, Expected, RowKey, View};
use std::collections::BTreeSet;

/// The kind of work "tell the pack the outcome of its effect".
pub const KIND_OUTCOME_OWED_WORK: Name = Name::new("run.tell_the_pack");

/// The work that owes the outcome of the request with this key: one request, one work.
pub fn owed_work(request_key: &[u8]) -> WorkId {
    WorkId::of(&[b"run.outcome_owed", request_key])
}

fn owed_key(request_key: &[u8]) -> RowKey {
    RowKey::new(TABLE_OUTCOME_OWED, request_key.to_vec())
}

/// What the commit that records an outcome hands in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwedOutcome<'a> {
    /// The request's key (the act's id and a number): the outcome's key.
    pub request_key: &'a [u8],
    /// The act's place: the entry runs there.
    pub place: Place,
    /// The machines that may call the entry beside this one (they hold the pack's body): one of
    /// them may take the delivery over. The machine that records the outcome is always named.
    pub named: BTreeSet<MachineId>,
    /// The act that sent, and the pack's own Grant, under which the entry runs.
    pub started_under: StartedUnder,
}

/// Make the owed work, for the commit that records the outcome: the work's row, its first try
/// (ready on this machine, which is its executor at fence 1) and its entry in the index of owed
/// outcomes. An outcome recorded twice gives the try that exists and an empty batch.
pub fn owe_outcome(view: &dyn View, here: &Here, owed: OwedOutcome<'_>, lease_ms: u64) -> Result<(TryId, Batch), Refusal> {
    let work = owed_work(owed.request_key);
    // The record of an outcome never waits for a pack (GA-1): the machine that records it is
    // named whatever was handed in, so this move has no refusal of its own for a new outcome.
    let mut named = owed.named;
    named.insert(here.machine);
    let new = NewWork {
        work,
        kind: WorkKind::new(KIND_OUTCOME_OWED_WORK).may_be_taken_again(),
        place: owed.place,
        paid: false,
        named,
        root: None,
        started_under: owed.started_under,
        parent: None,
    };
    let (try_id, batch) = enqueue(view, here, new, lease_ms)?;
    if batch.is_empty() {
        return Ok((try_id, batch));
    }
    let key = owed_key(owed.request_key);
    Ok((try_id, batch.expect(key.clone(), Expected::Absent).put(in_form(key, KIND_OUTCOME_OWED, owed.place, &work)?)))
}

/// The outcomes owed, as this machine's Store holds them: each request's key with its work, in
/// key order. One scan of the index; an outcome whose mark has ended is not in it.
pub fn outcomes_owed(view: &dyn View) -> Vec<(Vec<u8>, WorkId)> {
    view.scan(&TABLE_OUTCOME_OWED, &[]).into_iter().filter_map(|(key, row)| Some((key, row.read_in_form().ok()?))).collect()
}

fn owed_entry_removed(view: &dyn View, request_key: &[u8], batch: Batch) -> Batch {
    let key = owed_key(request_key);
    match view.get(&key) {
        Some(row) => batch.expect(key.clone(), Expected::Version(row.version())).delete(key),
        None => batch,
    }
}

/// The first end: the pack's entry landed. The batch part is joined to the entry's own commit: the
/// running try of the owed work ends done, under its fence and by its holder, and the outcome
/// leaves the index. Refused for a try of other work, where the fence check before an effect
/// refuses ([`fence_check`](crate::fence_check)) and wherever [`end`](crate::end) refuses: then
/// the entry's batch must not land.
pub fn outcome_delivered(view: &dyn View, here: &Here, request_key: &[u8], at: TryRef, holder: &Holder) -> Result<Batch, Refusal> {
    let work = owed_work(request_key);
    if load_try(view, at.try_id)?.value.work != work {
        return Err(Refusal::new(words::NOT_THE_HOLDER, "the try is not a try of the work that owes this outcome"));
    }
    // RN-13, as before an effect outside: this machine is the executor at the try's fence, the try
    // runs, and neither lease has run out by this machine's clock. Without it an executor whose
    // lease ran out, and that has not yet seen the machine that took the work over, would deliver too.
    fence_check(view, here, at)?;
    Ok(owed_entry_removed(view, request_key, end(view, here, at, holder, EndHow::Done)?))
}

/// The second and the third end: the pack was removed, or a holder let the outcome go (the Gate
/// judged who may, and its receipt says which of the two). The owed work is cancelled, so no try
/// follows on any machine, a running delivery is asked to stop and its commit cannot land; the
/// outcome leaves the index. An outcome that was delivered, or is not owed, gives an empty batch.
pub fn outcome_no_longer_owed(view: &dyn View, here: &Here, request_key: &[u8]) -> Result<Batch, Refusal> {
    let work = owed_work(request_key);
    match read_work(view, work).map(|row| row.outcome().cloned()) {
        None | Some(Some(WorkOutcome::Done)) => Ok(owed_entry_removed(view, request_key, Batch::new())),
        Some(_) => Ok(owed_entry_removed(view, request_key, cancel(view, here, work)?)),
    }
}

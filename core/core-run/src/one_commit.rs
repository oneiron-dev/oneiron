//! Fewer commits per try (gate-g7-15: "three commits before each send and one after, so one mail
//! leaves five receipts"). For work whose effect begins right after the commit (a send, a firing),
//! the rows of the claim, its lease and the journal's "started" go in ONE batch.
//!
//! Which sentence of step 3 1.14 this compresses: the two rows "ready | claim | ... | the holder and
//! the lease end; the ready entry is removed: one transaction | claimed" and "claimed | start | the
//! holder. The Grant is looked up again ... | "started" in its journal, before the work exists |
//! running" (and, for [`enqueue_and_start`], the row "none | enqueue" before them). It is not a new
//! row: every check of each row is made, in the table's order, and `TRY_LIFE` is passed through
//! both rows (`Ready -> Claimed`, then `Claimed -> Running`) in memory; only the state "claimed" is
//! never written. The table asks for "one transaction" for the claim (RN-2) and for "started"
//! before the work (RN-1, RN-9); it never asks for the claim and the start to be two commits.
//!
//! What this changes, said plainly (TRIAL run-12): the claim's look-up of the Grant and the
//! start's look-up again are one look-up at one moment, so RN-10's "live at the claim and at the
//! start" is met by one fact; and step 3's crash case "a crash between claim and start" has no
//! window left: a crash before the commit leaves the try ready, a crash after it leaves it started.

use crate::rows::{Loaded, NewWork, journal_key, load_root, read_work, ready_key, try_draft, try_key, work_draft};
use crate::tries::{claim_in_memory, first_try, start_in_memory};
use crate::{Here, Holder, KIND_JOURNAL, TryId, words};
use core_line::HoldSummary;
use core_base::register::Refusal;
use core_rows::store::{Batch, Draft, Expected, View};

/// Claim and start a ready try in ONE batch: the holder, the claim's lease and the executor's
/// fence checked, the ready entry removed, the paid work's hold bound, and "started" as journal
/// entry 0 (expected absent). Apply it, then make the effect: "started" is committed before it.
///
/// Invariants kept, each as the separate moves keep it: RN-1 (entry 0 expected absent, so two
/// such batches from one view land once, and a try that started is never started again); RN-2
/// (the try and its ready entry expected as read and the entry removed: one claim per try, of
/// two claims from one view one lands); RN-3 (the fence that stands is checked and the work row
/// expected as read); RN-9 ("started" names this boot); RN-10 (`grant_live` is the Gate's look-up
/// inside this commit; a Grant that is gone refuses the claim, so nothing starts); RN-13 (the
/// Gate's `fence_check` before the effect is unchanged); LN-4 (`may_claim_paid`).
// TRIAL[run-12]: the claim and the start, two rows of step 3's table, written in one commit; the claim's and the start's look-up of the Grant are one look-up.
pub fn claim_and_start(
    view: &dyn View,
    here: &Here,
    try_id: TryId,
    holder: Holder,
    lease_ms: u64,
    grant_live: bool,
    hold: Option<&HoldSummary>,
) -> Result<Batch, Refusal> {
    let loaded = Loaded::read(view, try_id)?;
    let mut work = loaded.work.value.clone();
    let mut tr = loaded.tr.value.clone();
    let executor = claim_in_memory(&mut work, loaded.root.as_ref().map(|r| &r.value), &mut tr, here, holder, lease_ms, hold)?;
    if !grant_live {
        return Err(Refusal::new(words::GRANT_GONE, "the Grant the work started under is gone at its claim (RN-10)"));
    }
    let entry = start_in_memory(&mut work, &mut tr, executor, here, &holder, hold)?;
    let journal = journal_key(try_id, 0);
    Ok(loaded
        .expect_unchanged(Batch::new())
        .expect(ready_key(try_id), Expected::Present)
        .expect(journal.clone(), Expected::Absent)
        .delete(ready_key(try_id))
        .put(Draft::of(journal, KIND_JOURNAL, loaded.tr.place(), &entry))
        .put(try_draft(loaded.tr.place(), &tr))
        .put(work_draft(loaded.work.place(), &work)))
}

/// Enqueue, claim and start a NEW piece of work in ONE batch: the work's row (it travels) with its
/// executor named at fence 1, try 1 claimed by `holder`, and "started". No ready entry is ever
/// written. With it a send costs two commits: this one before the send, and its outcome after.
/// Work that exists is refused (`run.work_exists`): its ready try goes through [`claim_and_start`].
// TRIAL[run-12]: enqueue, claim and start, three rows of step 3's table, written in one commit.
pub fn enqueue_and_start(
    view: &dyn View,
    here: &Here,
    new: NewWork,
    holder: Holder,
    lease_ms: u64,
    grant_live: bool,
    hold: Option<&HoldSummary>,
) -> Result<(TryId, Batch), Refusal> {
    if read_work(view, new.work).is_some() {
        return Err(Refusal::new(words::WORK_EXISTS, "the work exists: claim and start its ready try, or ask for its next try"));
    }
    if !grant_live {
        return Err(Refusal::new(words::GRANT_GONE, "the Grant the work would start under is gone (RN-10)"));
    }
    let place = new.place;
    let (mut work, mut tr, batch) = first_try(view, here, new, lease_ms)?;
    let root = load_root(view, &work)?;
    let executor = claim_in_memory(&mut work, root.as_ref().map(|r| &r.value), &mut tr, here, holder, lease_ms, hold)?;
    let entry = start_in_memory(&mut work, &mut tr, executor, here, &holder, hold)?;
    let journal = journal_key(tr.id, 0);
    let batch = batch
        .expect(try_key(tr.id), Expected::Absent)
        .expect(journal.clone(), Expected::Absent)
        .put(Draft::of(journal, KIND_JOURNAL, place, &entry))
        .put(try_draft(place, &tr))
        .put(work_draft(place, &work));
    Ok((tr.id, batch))
}

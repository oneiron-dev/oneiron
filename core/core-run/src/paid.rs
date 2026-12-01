//! A paid try (step 2, seam 1; step 3 1.11 and 1.14; LN-1, LN-4, LN-6; CHOICE C37): the one rule
//! that says whether a try of work that may make money leave may be claimed, and started, with
//! the hold the Gate hands in or with none. `claim`, `start`, `claim_and_start`,
//! `enqueue_and_start`, `claim_due` and `claim_due_and_start` all call it; nothing else decides it.
//!
//! The hold is bound to the try once, at its claim, in the try's record (R7: "the hold it
//! carries on a line"); the start, and every later look, finds that one hold and refuses another.
//! Whether a firing of a job is paid is said by the job's declaration (`JobDecl.paid`, card T17).

use crate::rows::{TryRow, WorkRow};
use crate::{TriedAgain, TryId, WorkId, words};
use core_base::fingerprint::Id;
use core_line::{HoldId, HoldState, HoldSummary};
use core_base::register::Refusal;

/// Whether a try of `work` may be claimed or started with `hold` (or with none), and the hold it
/// then carries. Work that is not paid carries what it carries (none, or the hold it named). Paid
/// work needs a hold that is held, held for this try, its work or its act, and, once the try names
/// a hold, that same hold (LN-4: no effect that can make money leave starts without its hold).
// CHOICE[C37]: a hold names the act or the piece of work it is for; paid work is claimed and started only with one that is held.
/// A due row reaches this rule through its job's declaration: the work of a job declared paid is paid (card T17).
pub fn may_claim_paid(work: &WorkRow, tr: &TryRow, hold: Option<&HoldSummary>) -> Result<Option<HoldId>, Refusal> {
    if !work.paid() {
        return Ok(tr.record().hold);
    }
    let paid = PaidTry { try_id: tr.id(), work: work.work(), act: tr.record().act, named: tr.record().hold };
    if let Some(spent) = hold.filter(|h| work.kind().tried_again == TriedAgain::ByTheSchedule && landed(&paid, h)) {
        return Ok(Some(spent.hold));
    }
    hold_for(paid, hold)
}

/// A job's occurrence fired again under the act whose own hold is spent: the act landed before the machine stopped
/// (an act's commit spends its hold; an occurrence has one act, whatever the try), so this try is the repeat of a
/// landed act (GA-3). It starts no effect and makes no money leave: it is claimed with the spent hold, takes no
/// second one, and the repeat's first answer closes it.
fn landed(paid: &PaidTry, hold: &HoldSummary) -> bool {
    hold.state == HoldState::Spent && hold.held_for == paid.act && paid.named.is_none_or(|named| named == hold.hold)
}

/// What the rule reads of a paid try: its ids, and the hold it names already, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaidTry {
    pub try_id: TryId,
    pub work: WorkId,
    /// The act the try runs under (its record's act; a firing's own act).
    pub act: Id,
    /// The hold the try already carries.
    pub named: Option<HoldId>,
}

/// The rule itself, on the ids alone: for a firing whose try is not yet made, the Gate can ask
/// before it builds the claim (`PaidTry { named: None, .. }`).
pub fn hold_for(paid: PaidTry, hold: Option<&HoldSummary>) -> Result<Option<HoldId>, Refusal> {
    let refuse = |why: String| Err(Refusal::new(words::HOLD_NOT_HELD, why));
    let Some(hold) = hold else { return refuse("paid work is claimed and started only with a hold that is held".into()) };
    if hold.state != HoldState::Held {
        return refuse(format!("the hold is {:?}, not held", hold.state));
    }
    if paid.named.is_some_and(|named| named != hold.hold) {
        return refuse("the try names another hold".into());
    }
    if ![paid.try_id.0, paid.work.0, paid.act].contains(&hold.held_for) {
        return refuse("the hold is for another act or try".into());
    }
    Ok(Some(hold.hold))
}

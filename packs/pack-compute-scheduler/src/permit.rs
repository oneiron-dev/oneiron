//! The phases of one attempt: at most one machine or provider is asked for it at a time. Every write of a permit's
//! phase goes through [`step`], and every draw on something accounts share through [`lock`].
//!
//! A provider is asked in the one write that takes a permit from `Issuing`, or from the Owner's yes, to `Requested`.
//! So a permit that is not there yet has surely asked nobody, and one that is asks nobody else until its hold was
//! given back on proof. `AttemptPhase::Proposed` is never stored: a choice and its locks are one write.

use crate::forms::rent::{ComputeOffer, UpOutcome};
use crate::forms::seen::Blocked;
use crate::forms::{
    AccountRow, AttemptKey, AttemptPhase, DenialAt, DomainRow, DomainStatus, MeterLink, PermitRow,
    Revision,
};
use crate::names::words;
use crate::spec::blocked;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;

/// The denials an attempt keeps: the last ones, which are the ones that still hold.
const DENIALS_KEPT: usize = 32;

/// The one offer of a round, what it is paid under and what it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub offer: Box<ComputeOffer>,
    pub effect: Id,
    pub domains: Vec<Id>,
    pub approved: Vec<Revision>,
}

/// What happens to an attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Move {
    /// An owned machine was chosen.
    TakeOwned,
    /// A provider's offer that costs no cash was chosen, over what the accounts share.
    Choose(Choice),
    /// Nothing without cash fits: this one offer waits for the Owner's yes. It holds nothing, and no domain.
    AskCash(Choice),
    /// The offer that waits for a yes is over.
    Withdraw,
    /// What was chosen may not be drawn, or was proved never to have been.
    Deny(DenialAt),
    /// Its money is held, and the create is journalled.
    Request {
        meter: MeterLink,
        yes: Option<Revision>,
        domains: Vec<Id>,
    },
    /// The provider's word on the create. It frees no money.
    Told(UpOutcome),
    /// The provider shows the box.
    Stands,
    End,
    /// The provider proved that nothing stands.
    Gone,
    /// The issuer wrote the final charge.
    Charged,
    /// The order is taken back, or its time is over.
    Cancel(Name),
}

/// The attempt is not where this can happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stuck;

/// The permit after the move.
pub fn step(permit: &PermitRow, what: Move, now: Moment) -> Result<PermitRow, Stuck> {
    use AttemptPhase as P;
    let mut next = permit.clone();
    let phase = match (permit.phase, what) {
        (P::Waiting | P::AwaitYes, Move::TakeOwned) => {
            fresh(permit, &mut next)?;
            P::LocalChosen
        }
        (P::Waiting | P::AwaitYes, Move::Choose(it)) => {
            fresh(permit, &mut next)?;
            chosen(&mut next, it);
            P::Issuing
        }
        (P::Waiting | P::AwaitYes, Move::AskCash(it)) => {
            fresh(permit, &mut next)?;
            chosen(&mut next, it);
            P::AwaitYes
        }
        (P::AwaitYes, Move::Withdraw) => {
            clear(&mut next)?;
            P::Waiting
        }
        (P::LocalChosen | P::Issuing | P::AwaitInvoice, Move::Deny(denial)) => {
            clear(&mut next)?;
            next.rejected.push(denial);
            let old = next.rejected.len().saturating_sub(DENIALS_KEPT);
            next.rejected.drain(..old);
            match next.cancel {
                Some(_) => P::Cancelled,
                None => P::Waiting,
            }
        }
        (
            P::Issuing,
            Move::Request {
                meter, yes: None, ..
            },
        ) => {
            next.meter = Some(meter);
            P::Requested
        }
        (
            P::AwaitYes,
            Move::Request {
                meter,
                yes: Some(yes),
                domains,
            },
        ) => {
            (next.meter, next.yes, next.domains) = (Some(meter), Some(yes), domains);
            P::Requested
        }
        (P::Requested | P::Doubt, Move::Told(UpOutcome::Sent) | Move::Stands) => P::Active,
        (P::Requested, Move::Told(UpOutcome::NotConfirmed)) => P::Doubt,
        // Nothing was made, says the provider. The hold is the issuer's to give back, and until it did nobody else
        // is asked.
        (
            P::Requested | P::Doubt,
            Move::Told(UpOutcome::DefinitelyUnsent | UpOutcome::RejectedFinal) | Move::Gone,
        ) => P::AwaitInvoice,
        // A word that comes late, or twice, changes nothing.
        (_, Move::Told(_)) if permit.meter.is_some() => permit.phase,
        (P::Requested | P::Active | P::Doubt | P::Ending, Move::End) => P::Ending,
        (P::Ending, Move::Stands) => P::Ending,
        // A box of a create that was told as not taken: it is there after all.
        (P::Active | P::AwaitInvoice, Move::Stands) => P::Active,
        (P::Active | P::Ending | P::AwaitInvoice, Move::Gone) => P::AwaitInvoice,
        (P::AwaitInvoice | P::LocalChosen, Move::Charged) => P::Finished,
        // Nobody was asked: an issuer that holds money for it finds another version of the row, and is refused. What it
        // may hold is followed until it is given back ([`is_unsettled`]).
        (P::Waiting | P::AwaitYes | P::Issuing, Move::Cancel(why)) => {
            next.cancel = Some(why);
            P::Cancelled
        }
        // Something may stand: it is ended, and only then is the attempt over.
        (P::Finished | P::Cancelled, _) => return Err(Stuck),
        (phase, Move::Cancel(why)) => {
            next.cancel.get_or_insert(why);
            phase
        }
        _ => return Err(Stuck),
    };
    if phase != permit.phase {
        (next.phase, next.since) = (phase, now);
    }
    Ok(next)
}

/// Another choice of this attempt: nothing of the one before is left in it.
fn clear(next: &mut PermitRow) -> Result<(), Stuck> {
    next.round = next.round.checked_add(1).ok_or(Stuck)?;
    (next.plan, next.effect, next.meter, next.yes) = (None, None, None, None);
    (next.domains, next.approved, next.placed) = (Vec::new(), Vec::new(), false);
    Ok(())
}

fn chosen(next: &mut PermitRow, it: Choice) {
    (next.plan, next.effect) = (Some(*it.offer), Some(it.effect));
    (next.domains, next.approved) = (it.domains, it.approved);
    // Should it be looked for again, everybody is asked.
    next.quotes_from = 0;
}

/// The round of a new choice. One that was denied or withdrawn counted it already.
fn fresh(permit: &PermitRow, next: &mut PermitRow) -> Result<(), Stuck> {
    permit.plan.as_ref().map_or(Ok(()), |_| clear(next))
}

/// The round the next choice of this attempt is made in.
pub fn next_round(permit: &PermitRow) -> Option<u32> {
    permit.round.checked_add(u32::from(permit.plan.is_some()))
}

/// Nothing happens to it any more.
pub fn is_over(phase: AttemptPhase) -> bool {
    matches!(phase, AttemptPhase::Finished | AttemptPhase::Cancelled)
}

/// It was taken back while the issuer may have been reserving for it: what it draws on stays in its row until the Gate
/// said what became of the money.
pub fn is_unsettled(permit: &PermitRow) -> bool {
    permit.phase == AttemptPhase::Cancelled && permit.meter.is_none() && !permit.domains.is_empty()
}

/// Something may stand at a provider for it, or may still have to be paid.
pub fn may_stand(phase: AttemptPhase) -> bool {
    use AttemptPhase as P;
    matches!(
        phase,
        P::Requested | P::Active | P::Doubt | P::Ending | P::AwaitInvoice
    )
}

// ---- What accounts share ----

/// Everything a draw on the account shares with other accounts, in the one order in which it is locked.
pub fn domains_of(account: &AccountRow) -> Vec<Id> {
    let mut all = vec![
        account.billing_domain,
        account.storage_domain,
        account.quota_domain,
    ];
    all.sort();
    all.dedup();
    all
}

/// Whether anything new may draw on it.
pub fn is_open(row: &DomainRow) -> Result<(), Blocked> {
    Err(blocked(match row.status {
        DomainStatus::Open => return Ok(()),
        DomainStatus::StopNew => words::STOP_NEW,
        DomainStatus::EndAll => words::END_ALL,
        DomainStatus::Quarantined => words::IN_DOUBT,
        DomainStatus::Retired => words::ACCOUNT_OFF,
    }))
}

/// Whether the attempt may draw on it now: it is open, and no other attempt is being placed there.
pub fn may_lock(row: &DomainRow, by: &AttemptKey) -> Result<(), Blocked> {
    is_open(row)?;
    let free = row.locked_by.is_none_or(|holder| holder == *by);
    free.then_some(()).ok_or_else(|| blocked(words::BUSY))
}

/// The row with the attempt's lock on it: two that read one version of it never both write it.
pub fn lock(row: &DomainRow, by: &AttemptKey) -> Result<DomainRow, Blocked> {
    may_lock(row, by)?;
    Ok(DomainRow {
        epoch: row.epoch.saturating_add(1),
        locked_by: Some(*by),
        ..row.clone()
    })
}

/// The row shut until the Owner looked. `None`: it is, or every lease on it ends, which is not to end fewer.
pub fn quarantine(row: &DomainRow) -> Option<DomainRow> {
    matches!(row.status, DomainStatus::Open | DomainStatus::StopNew).then(|| DomainRow {
        epoch: row.epoch.saturating_add(1),
        status: DomainStatus::Quarantined,
        ..row.clone()
    })
}

/// The row without the attempt's lock. `None`: it holds none here.
pub fn unlock(row: &DomainRow, by: &AttemptKey) -> Option<DomainRow> {
    (row.locked_by.as_ref() == Some(by)).then(|| DomainRow {
        epoch: row.epoch.saturating_add(1),
        locked_by: None,
        ..row.clone()
    })
}

//! How a hold closes: once, on evidence, and never by a guess.

use crate::evidence::{TerminalEvidence, every, is_open};
use core_base::{fingerprint::Id, register::Refusal};
use core_gate::meter::{End, Reading, Reconciliation, Stage};
use core_gate::{Gate, types::Times};
use forms_compute::{SettleBasis, kit::money};
use pack_compute_scheduler::forms::PermitRow;

/// What the evidence makes of an open hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettleDecision {
    /// It closes with this end, within what was held.
    Close(End),
    /// More was charged than was held: the difference is written down and the domain is stopped.
    Excess(Reconciliation),
    /// The evidence does not settle it: the whole hold stays.
    Keep,
    /// It was closed already.
    Closed,
}

pub(crate) type Settled = Result<SettleDecision, Refusal>;

/// What `evidence` would do to the hold of `effect`. It changes nothing.
pub fn reconcile(gate: &Gate, effect: Id, evidence: &TerminalEvidence, times: Times) -> Settled {
    let Some(read) = gate.read_metered(effect, times)? else { return Ok(SettleDecision::Keep) };
    if !is_open(&read) {
        return Ok(SettleDecision::Closed);
    }
    let (evidence, amount) = match *evidence {
        TerminalEvidence::NeverMade { .. } if read.stage == Stage::Accepted => return Ok(SettleDecision::Keep),
        TerminalEvidence::NeverMade { evidence } => return Ok(SettleDecision::Close(End::NotSent { evidence })),
        TerminalEvidence::Posted { evidence, amount } => (evidence, Some(amount)),
        TerminalEvidence::Clocked { evidence, billed_ms } => (evidence, at_tariff(gate, effect, billed_ms)?),
    };
    Ok(match amount {
        None => SettleDecision::Keep,
        Some(amount) if amount <= read.hold.amount => SettleDecision::Close(End::Invoiced { evidence, amount }),
        Some(reported) => SettleDecision::Excess(Reconciliation::Excess { evidence, reported }),
    })
}

/// The time at the tariff the offer was pinned to, rounded up; `None` where its bucket settles on postings, where the
/// offer is no more, or where no number holds it.
fn at_tariff(gate: &Gate, effect: Id, ms: u64) -> Result<Option<u64>, Refusal> {
    let mut permits = every::<PermitRow>(&gate.store_snapshot())?.into_iter();
    let offer = permits.find(|one| one.effect == Some(effect)).and_then(|one| one.plan);
    let of = offer.filter(|one| one.settle == SettleBasis::TariffTimesProviderClock).map(|one| one.facts);
    Ok(of.and_then(|of| money::for_time(of.peak_per_hour, ms, of.rounding_ms, of.least_billed_ms)))
}

/// Closes the hold that was `read` as far as the evidence does, and says what it did.
pub(crate) fn settle(gate: &mut Gate, read: &Reading, by: &TerminalEvidence, times: Times) -> Settled {
    let lease = &read.admission.lease;
    let decision = reconcile(gate, lease.effect, by, times)?;
    match (&decision, by) {
        (SettleDecision::Close(end), _) => gate.finish_metered(lease, end, times).map(drop)?,
        (SettleDecision::Excess(more), _) => gate.reconcile_metered(lease, more, times).map(drop)?,
        // An excess has two commits. A stop between them left a hold that is charged in full, with no word of the rest.
        // Said again the Gate writes what is missing and no more; of a hold that closed on another word, nothing.
        (SettleDecision::Closed, &TerminalEvidence::Posted { evidence, amount: reported }) => {
            let more = Reconciliation::Excess { evidence, reported };
            let wrote = reported > read.hold.amount && gate.reconcile_metered(lease, &more, times).is_ok();
            let now = gate.read_metered(lease.effect, times)?.map_or(0, |now| now.receipts.len());
            if wrote && now > read.receipts.len() {
                return Ok(SettleDecision::Excess(more));
            }
        }
        _ => {}
    }
    Ok(decision)
}

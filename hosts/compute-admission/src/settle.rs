//! How a hold closes: once, on evidence, and never by a guess.

use crate::evidence::{TerminalEvidence, every, is_open, kept};
use SettleDecision::{Close, Closed, Excess, Keep};
use core_base::{fingerprint::Id, fingerprint::Purpose, register::Refusal};
use core_gate::meter::{End, Lease, Reading, Reconciliation, Stage};
use core_gate::{Gate, types::Times};
use forms_compute::{SettleBasis, kit::idem, kit::money, names::words};
use pack_compute_scheduler::forms::{BoxUsageRow, PermitRow, stored};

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
    let Some(read) = gate.read_metered(effect, times)? else { return Ok(Keep) };
    let made = kept::<BoxUsageRow>(&gate.store_snapshot(), &stored::box_usage(&idem::create_key(&effect)));
    let bad = made.map_or_else(|no| no.word != words::NOT_FOUND, |(_, made)| made.bad_posting.is_some());
    let (evidence, amount) = match *evidence {
        _ if !is_open(&read) => return Ok(Closed),
        _ if bad => return Ok(Keep),
        TerminalEvidence::NeverMade { .. } if read.stage == Stage::Accepted => return Ok(Keep),
        TerminalEvidence::NeverMade { evidence } => return Ok(Close(not_sent(&read.admission.lease, evidence))),
        TerminalEvidence::Posted { evidence, amount } => (evidence, Some(amount)),
        TerminalEvidence::Clocked { evidence, billed_ms } => (evidence, at_tariff(gate, effect, billed_ms)?),
    };
    Ok(match amount {
        None => Keep,
        Some(amount) if amount <= read.hold.amount => Close(End::Invoiced { evidence, amount }),
        Some(reported) => Excess(Reconciliation::Excess { evidence, reported }),
    })
}

/// The end of a take nothing was sent for. The Gate takes each proof once, and one word may be told of many creates.
pub(crate) fn not_sent(lease: &Lease, source: Id) -> End {
    let parts = [&lease.effect.to_stored()[..], &lease.take.to_be_bytes(), &source.to_stored()];
    End::NotSent { evidence: Id::of(Purpose::new("compute.admission.not_sent.v1"), &parts) }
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
        (Close(end), _) => gate.finish_metered(lease, end, times).map(drop)?,
        (Excess(more), _) => gate.reconcile_metered(lease, more, times).map(drop)?,
        // An excess has two commits. A stop between them left a hold that is charged in full, with no word of the rest.
        // Said again the Gate writes what is missing and no more, or answers with the receipt it has. What it refuses,
        // as another excess than the one that was written, is matched by nobody.
        (Closed, &TerminalEvidence::Posted { evidence, amount }) if amount > read.hold.amount => {
            let more = Reconciliation::Excess { evidence, reported: amount };
            if !read.receipts.contains(&gate.reconcile_metered(lease, &more, times)?) {
                return Ok(Excess(more));
            }
        }
        _ => {}
    }
    Ok(decision)
}

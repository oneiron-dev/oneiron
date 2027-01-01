//! The issuer's side of a rented box, on the one machine that issues the line. The scheduler's pack chooses, and can
//! read no line and take no hold that outlives its act. This crate reads the line, its cap and the Owner's signed
//! limits, holds the whole of what the box may cost, runs the paid act under that hold and closes it on evidence.

pub mod admit;
pub mod cash;
pub mod evidence;
pub mod gpu_compat;
pub mod recover;
pub mod settle;

use core_base::{fingerprint::Id, register::Name, register::Refusal};
use core_gate::{Gate, types::HeldId, types::Times};
use core_rows::scope::Place;
use forms_compute::{AttemptKey, AttemptPhase, DenialAt};
use pack_compute_scheduler::forms::PermitRow;

pub use admit::admit;
pub use cash::admit_cash;
pub use evidence::{AuthoritativeView, ScopedQuery, TerminalEvidence, inspect};
pub use recover::{Recovered, recover};
pub use settle::{SettleDecision, reconcile};

/// Proves one call of the key that holds the power: the issuer's own for credit, the Owner's device for cash.
pub type Prove<'a> = &'a dyn Fn(&core_people::Challenge) -> core_people::Presented;

/// What became of one attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Admitted {
    /// The hold stands and the create is journalled.
    Claimed { effect: Id },
    /// The paid act waits for an answer; its hold stands.
    Asked { held: HeldId },
    /// Nothing is held and nothing was sent.
    Denied(DenialAt),
}

pub(crate) type Taken = Result<Admitted, Refusal>;

/// What one tick of the issuer did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PumpReport {
    pub recovered: Recovered,
    pub admitted: Vec<(AttemptKey, Admitted)>,
    pub settled: Vec<(Id, SettleDecision)>,
    /// The attempts it could not take up, each with why.
    pub missed: Vec<(AttemptKey, Refusal)>,
}

/// One tick of the issuer, safe to repeat: what a stop left open and what has its final charge first, then the attempts
/// that wait for a hold. Cash is not among them: the Owner alone pays it.
pub fn pump(gate: &mut Gate, place: Place, times: Times, prove: Prove) -> PumpReport {
    let (recovered, settled) = recover::sweep(gate, place, times);
    let mut report = PumpReport { recovered, settled, ..PumpReport::default() };
    let permits = evidence::every::<PermitRow>(&gate.store_snapshot());
    report.recovered.whole &= permits.is_ok();
    if !report.recovered.whole {
        return report;
    }
    let waits = |one: &PermitRow| one.phase == AttemptPhase::Issuing && one.key.place == place;
    for PermitRow { key, .. } in permits.into_iter().flatten().filter(waits) {
        match admit(gate, &key, times, prove) {
            Ok(done) => report.admitted.push((key, done)),
            Err(refusal) => report.missed.push((key, refusal)),
        }
    }
    report
}

pub(crate) fn need(so: bool, word: Name, why: &str) -> Result<(), Refusal> {
    so.then_some(()).ok_or_else(|| refuse(word, why))
}

pub(crate) fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

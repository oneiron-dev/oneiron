//! The issuer's side of a rented box. The scheduler's pack chooses; it cannot read a line of the core, and a hold that
//! outlives its act is no pack's to take. This crate does both on the one machine that issues the line: it reads the
//! line, its cap and the Owner's signed limits, reserves the whole of what the box may cost, runs the pack's paid act
//! under that hold, and closes the hold on evidence.
//!
//! It chooses nothing and ranks nothing: what it admits is the offer that stands in the attempt's permit.
//!
//! - [`evidence`]: what stands on a line, and what a provider's final word is;
//! - [`admit`](mod@admit): one attempt, from credit; [`cash`]: one attempt, on the Owner's yes;
//! - [`settle`]: how a hold closes; [`recover`](mod@recover): what a stop left open;
//! - [`gpu_compat`]: what the older rents of the pack `gpu` must not share with these.
//!
//! This build holds the surface alone: each entry refuses with `compute.not_built` or reports that it did nothing. No
//! hold is taken and no act is run.

pub mod admit;
pub mod cash;
pub mod evidence;
pub mod gpu_compat;
pub mod recover;
pub mod settle;

use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_gate::Gate;
use core_gate::types::{HeldId, Times};
use core_rows::scope::Place;
use forms_compute::{AttemptKey, DenialAt, names::words};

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

/// What one tick of the issuer did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PumpReport {
    pub recovered: Recovered,
    pub admitted: Vec<(AttemptKey, Admitted)>,
    pub settled: Vec<(Id, SettleDecision)>,
    /// The attempts it could not take up, each with why.
    pub missed: Vec<(AttemptKey, Refusal)>,
}

/// One tick of the issuer, safe to repeat: what a stop left open first, then the attempts that wait for a hold, then
/// those that wait for their final charge.
pub fn pump(gate: &mut Gate, place: Place, times: Times, prove: Prove) -> PumpReport {
    PumpReport {
        recovered: recover(gate, place, times, prove),
        ..PumpReport::default()
    }
}

pub(crate) fn not_built(what: &str) -> Refusal {
    Refusal::new(words::NOT_BUILT, format!("{what} is not written yet"))
}

//! One attempt paid from credit or from a pool: every check the pack cannot make, the hold, and the act under it.

use crate::{Admitted, Prove, not_built};
use core_base::register::Refusal;
use core_gate::Gate;
use core_gate::types::Times;
use forms_compute::AttemptKey;

/// Reserves what the offer in the attempt's permit may cost and runs the act that rents it. Cash is refused here.
pub fn admit(
    _gate: &mut Gate,
    _key: &AttemptKey,
    _times: Times,
    _prove: Prove,
) -> Result<Admitted, Refusal> {
    Err(not_built("the admission of an attempt"))
}

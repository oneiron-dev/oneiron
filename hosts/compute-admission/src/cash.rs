//! One attempt paid from cash: only on the Owner's own yes to this exact offer, and only by the Owner.

use crate::{Admitted, Prove, not_built};
use core_base::register::Refusal;
use core_gate::Gate;
use core_gate::types::Times;
use forms_compute::{AttemptKey, Revision};

/// As [`crate::admit`], from cash. `yes` is the row of the Owner's one yes as they saw it, and `owner` the proof of the
/// Owner's device: a rule, a silence or a standing answer is no yes.
pub fn admit_cash(
    _gate: &mut Gate,
    _key: &AttemptKey,
    _yes: &Revision,
    _times: Times,
    _owner: Prove,
) -> Result<Admitted, Refusal> {
    Err(not_built("the admission of an attempt from cash"))
}

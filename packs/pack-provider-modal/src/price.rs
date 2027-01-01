//! What a box costs at Modal. Not built: no tariff is pinned, so nothing is offered.

use forms_compute::SettleBasis;

/// What the final charge of a lease is read from.
pub const SETTLE: SettleBasis = SettleBasis::PerEffectPosting;

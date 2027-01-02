//! What a box costs at the stand-in: its listed rates, over the whole time it can stand.

use crate::wire::Listed;
use core_pack_api::rows::scope::Moment;
use forms_compute::SettleBasis;
use forms_compute::kit::money;
use forms_compute::rent::OfferFacts;

/// What the final charge of a lease is read from.
pub const SETTLE: SettleBasis = SettleBasis::PerEffectPosting;

/// From the create to surely gone: the start, the run, and the end.
pub fn span_ms(one: &Listed, run_ms: u64) -> Option<u64> {
    money::sum([one.startup_ms, run_ms, one.teardown_ms])
}

/// Each part of the maximum by itself, rounded up. A listing with no rate has no price.
pub fn facts(one: &Listed, run_ms: u64, as_of: Moment) -> Option<OfferFacts> {
    if one.per_hour == 0 {
        return None;
    }
    let cost = |rate: u64, ms: u64| money::for_time(rate, ms, one.rounding_ms, 0);
    Some(OfferFacts {
        run_max: cost(one.per_hour, run_ms)?,
        startup_max: cost(one.per_hour, one.startup_ms)?,
        storage_max: cost(one.disk_per_hour, span_ms(one, run_ms)?)?,
        teardown_max: cost(one.per_hour, one.teardown_ms)?,
        peak_per_hour: money::sum([one.per_hour, one.disk_per_hour])?,
        rounding_ms: one.rounding_ms,
        least_billed_ms: 0,
        vcpus: one.threads,
        slots: 1,
        tariff: one.tariff,
        tariff_as_of: as_of,
    })
}

pub fn maximum(facts: &OfferFacts) -> Option<u64> {
    money::sum([
        facts.run_max,
        facts.startup_max,
        facts.storage_max,
        facts.teardown_max,
    ])
}

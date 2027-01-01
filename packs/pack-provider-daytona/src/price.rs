//! What a box costs at Daytona: its tariff by the hour, over the whole time a box can stand, its idle time too.

use crate::{guard, purposes};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use forms_compute::SettleBasis;
use forms_compute::kit::money;
use forms_compute::rent::OfferFacts;
use serde::{Deserialize, Serialize};

/// What the final charge of a lease is read from.
pub const SETTLE: SettleBasis = SettleBasis::PerEffectPosting;

/// Daytona's price page of 18 Dec 2026, in millionths of a dollar an hour: one vCPU, one GiB of memory, and one GiB
/// of disk above the free ones. Another price is another version of this pack.
const CPU_HOUR: u64 = 50_400;
const MEMORY_HOUR: u64 = 16_200;
const DISK_HOUR: u64 = 108;
const DISK_FREE_GIB: u64 = 5;

/// A box is billed by the second.
const ROUNDING_MS: u64 = 1_000;
/// From the create to ready, and from the end to surely gone. The offer is priced with both; Daytona proves neither.
pub const STARTUP_MS: u64 = 60_000;
pub const TEARDOWN_MS: u64 = 60_000;

/// The size a box is made with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub cpu: u32,
    pub memory_gib: u64,
    pub disk_gib: u64,
}

/// The digest of the tariff the offers are priced by.
pub fn tariff() -> Id {
    let rates = [CPU_HOUR, MEMORY_HOUR, DISK_HOUR, DISK_FREE_GIB].map(u64::to_be_bytes);
    Id::of(purposes::EVIDENCE, &[b"2026-12-18", rates.as_flattened()])
}

/// What a stopped box bills by the hour: its disk above the free size, and nothing else.
pub fn stopped_per_hour(size: Size) -> Option<u64> {
    DISK_HOUR.checked_mul(size.disk_gib.saturating_sub(DISK_FREE_GIB))
}

/// What a running box bills by the hour.
pub fn running_per_hour(size: Size) -> Option<u64> {
    money::sum([
        CPU_HOUR.checked_mul(u64::from(size.cpu))?,
        MEMORY_HOUR.checked_mul(size.memory_gib)?,
        stopped_per_hour(size)?,
    ])
}

/// From the create to surely stopped, when nobody but Daytona ends the box: a touch at the last moment of the run
/// starts the idle time anew. Its disk may stand for [`guard::DELETED_WITHIN_MS`] after that. The offer says the two
/// apart, `ends_at` and its end's `delete_after_stop_ms`: the scheduler arms the box's stop by the first, and a stop
/// that waited for the second would be billed at the whole rate.
pub fn span_ms(run_ms: u64) -> Option<u64> {
    money::sum([STARTUP_MS, run_ms, guard::IDLE_STOP_MS, TEARDOWN_MS])
}

/// Each part of the maximum by itself, rounded up. The idle time is billed as the run is, and after it the disk of the
/// stopped box for as long as its delete may take.
pub fn facts(size: Size, run_ms: u64, as_of: Moment) -> Option<OfferFacts> {
    let rate = running_per_hour(size)?;
    let cost = |rate: u64, ms: u64| money::for_time(rate, ms, ROUNDING_MS, 0);
    Some(OfferFacts {
        run_max: cost(rate, money::sum([run_ms, guard::IDLE_STOP_MS])?)?,
        startup_max: cost(rate, STARTUP_MS)?,
        storage_max: cost(stopped_per_hour(size)?, guard::DELETED_WITHIN_MS)?,
        teardown_max: cost(rate, TEARDOWN_MS)?,
        peak_per_hour: rate,
        rounding_ms: ROUNDING_MS,
        least_billed_ms: 0,
        vcpus: size.cpu,
        slots: 1,
        tariff: tariff(),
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

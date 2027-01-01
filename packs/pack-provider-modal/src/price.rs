//! What a box costs at Modal: the tariff its control app states, over the whole time a box can stand.

use crate::purposes;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use forms_compute::SettleBasis;
use forms_compute::kit::{moment, money};
use forms_compute::rent::OfferFacts;
use std::collections::BTreeMap;

/// What the final charge of a lease is read from.
pub const SETTLE: SettleBasis = SettleBasis::PerEffectPosting;

/// From the create to ready, which is part of the time a box is made with, and from its end to surely gone. The offer
/// is priced with both; Modal proves neither.
pub const STARTUP_MS: u64 = 10_000;
pub const TEARDOWN_MS: u64 = 5_000;

/// The price list of a workspace as its control app states it: an hour of each thing, in millionths of a dollar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tariff {
    pub id: String,
    /// A box is billed in whole stretches of so long.
    pub rounding_ms: u64,
    pub vcpu_hour: u64,
    pub gib_hour: u64,
    /// By the names of [`GPUS`].
    pub gpu_hour: BTreeMap<String, u64>,
    /// An hour of the control app's own container, and the seconds one call to it can hold one.
    pub control_hour: u64,
    pub control_call_s: u64,
}

/// The accelerators a box may have one of: the feature a claim asks for it with, and the MiB of its own memory.
pub const GPUS: [(&str, u64); 8] = [
    ("t4", 15_360),
    ("l4", 23_034),
    ("a10g", 23_028),
    ("l40s", 46_068),
    ("a100", 40_960),
    ("h100", 81_559),
    ("h200", 143_771),
    ("b200", 183_359),
];

/// The size a box is made with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Size {
    pub vcpus: u32,
    pub memory_mib: u64,
    pub gpu: Option<&'static str>,
}

/// What stands for a tariff of this name, as the offers and the meter say it. The prices under the name stand in the
/// control app's own file, whose digest the pack holds.
pub fn tariff_id(name: &str) -> Id {
    Id::of(purposes::EVIDENCE, &[b"tariff", name.as_bytes()])
}

/// What a box bills by the hour. A part that has no price has no sum.
pub fn per_hour(tariff: &Tariff, size: &Size) -> Option<u64> {
    let of_gpu = |name| tariff.gpu_hour.get(name).copied();
    let gpu = size.gpu.map_or(Some(0), of_gpu)?;
    let cpu = tariff.vcpu_hour.checked_mul(size.vcpus.into())?;
    let memory = money::mul_div_up(tariff.gib_hour, size.memory_mib, 1_024)?;
    money::sum([cpu, memory, gpu])
}

/// From the create to surely gone.
pub fn span_ms(run_ms: u64) -> Option<u64> {
    money::sum([STARTUP_MS, run_ms, TEARDOWN_MS])
}

/// The seconds a box is made with: Modal counts them from the create, and ends it there.
pub fn timeout_s(run_ms: u64) -> Option<u64> {
    Some(moment::seconds_up(money::sum([STARTUP_MS, run_ms])?))
}

/// The parts of the maximum. The run is rounded up, and each part after it adds what the whole so far comes to more:
/// their sum is the price of the whole span, rounded up once. A volume under the cap costs nothing by itself.
pub fn facts(tariff: &Tariff, size: &Size, run_ms: u64, as_of: Moment) -> Option<OfferFacts> {
    let rate = per_hour(tariff, size).filter(|rate| *rate > 0)?;
    let until = |ms: u64| money::for_time(rate, ms, tariff.rounding_ms, 0);
    let run = until(run_ms)?;
    let started = until(money::sum([run_ms, STARTUP_MS])?)?;
    Some(OfferFacts {
        run_max: run,
        startup_max: started.checked_sub(run)?,
        storage_max: 0,
        teardown_max: until(span_ms(run_ms)?)?.checked_sub(started)?,
        peak_per_hour: rate,
        rounding_ms: tariff.rounding_ms,
        least_billed_ms: 0,
        vcpus: size.vcpus,
        slots: 1,
        tariff: tariff_id(&tariff.id),
        tariff_as_of: as_of,
    })
}

pub fn maximum(facts: &OfferFacts) -> Option<u64> {
    let around = money::sum([facts.startup_max, facts.teardown_max])?;
    money::sum([facts.run_max, facts.storage_max, around])
}

/// The most so many calls to the control app cost, each rounded up by itself: what the workspace uses beside its
/// boxes.
pub fn control_app(tariff: &Tariff, calls: u64) -> Option<u64> {
    let held_ms = tariff.control_call_s.checked_mul(1_000)?;
    money::for_time(tariff.control_hour, held_ms, 1, 0)?.checked_mul(calls)
}

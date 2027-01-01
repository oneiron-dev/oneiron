//! What an instance costs at Agent37: a month of 730 hours at the published rates, by the second, over the whole time it
//! can stand. Worked out in whole numbers and rounded up once for each part.

use crate::{purposes, wire};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use forms_compute::kit::money;
use forms_compute::names::unit;
use forms_compute::rent::OfferFacts;
use forms_compute::{BillUnit, BillUnitClass, ComputeSpec, SettleBasis, encode};

/// What the final charge of a lease is read from.
pub const SETTLE: SettleBasis = SettleBasis::TariffTimesProviderClock;

/// 730 hours.
const MONTH_MS: u64 = 730 * 3_600_000;
const ROUNDING_MS: u64 = 1_000;
/// A month in millionths of a US dollar: of one vCPU, of one GB of memory, of one GB of disk.
const VCPU: u64 = 800_000;
const MEMORY: u64 = 700_000;
const DISK: u64 = 80_000;
/// What the vCPUs and the memory of a `vm` cost beside a container's, as a fraction. Its disk costs the same.
const VM: (u64, u64) = (5, 2);
/// When these rates were read: 2027-01-01.
const READ_ON: Moment = Moment(1_798_761_600_000);

/// The `type` of an instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// A container.
    Default,
    /// An instance with a kernel of its own, in Agent37's words.
    Vm,
}

impl Class {
    pub const ALL: [Class; 2] = [Class::Default, Class::Vm];

    pub fn name(self) -> &'static str {
        match self {
            Class::Default => "default",
            Class::Vm => "vm",
        }
    }

    pub fn of(name: &str) -> Option<Class> {
        Class::ALL.into_iter().find(|one| one.name() == name)
    }
}

/// What an instance is asked for with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cpu: u32,
    pub memory_gb: u64,
    pub disk_gb: u64,
}

impl Size {
    /// The smallest whole size that holds the workload.
    pub fn of(spec: &ComputeSpec) -> Size {
        let (res, gb) = (&spec.resources, |mib: u64| mib.div_ceil(1_024).max(1));
        Size {
            cpu: res.threads.max(1),
            memory_gb: gb(res.memory_mib),
            disk_gb: gb(res.disk_mib.saturating_add(spec.ext.scratch_mib)),
        }
    }

    /// A month of its vCPUs and memory, and a month of its disk.
    fn month(&self, class: Class) -> Option<(u64, u64)> {
        let (cpu, memory) = (u64::from(self.cpu).checked_mul(VCPU)?, self.memory_gb);
        let compute = money::sum([cpu, memory.checked_mul(MEMORY)?])?;
        let (times, per) = match class {
            Class::Default => (1, 1),
            Class::Vm => VM,
        };
        let compute = money::mul_div_up(compute, times, per)?;
        Some((compute, self.disk_gb.checked_mul(DISK)?))
    }

    /// What it costs for so long, in millionths of a US dollar.
    pub fn charge(&self, class: Class, ms: u64) -> Option<u64> {
        let (compute, disk) = self.month(class)?;
        for_time(money::sum([compute, disk])?, ms)
    }
}

fn for_time(month: u64, ms: u64) -> Option<u64> {
    let billed = ms.checked_next_multiple_of(ROUNDING_MS)?;
    money::mul_div_up(month, billed, MONTH_MS)
}

/// The name of these rates.
pub fn tariff() -> Id {
    let rates = (VCPU, MEMORY, DISK, VM, MONTH_MS, ROUNDING_MS);
    Id::of(purposes::TARIFF, &[&encode(&rates), wire::API.as_bytes()])
}

/// How long it may stand: from its create to ready, at work, and from there to gone.
#[derive(Clone, Copy, Debug)]
pub struct Stands {
    pub startup_ms: u64,
    pub run_ms: u64,
    pub end_ms: u64,
}

impl Stands {
    /// From its create to surely gone.
    pub fn whole_ms(&self) -> Option<u64> {
        money::sum([self.startup_ms, self.run_ms, self.end_ms])
    }
}

/// Each part of the maximum by itself, rounded up, and the maximum. The prepaid balance is in US dollars and pays alone:
/// no other unit has a price.
pub fn facts(
    size: &Size,
    class: Class,
    unit: &BillUnit,
    stands: Stands,
) -> Option<(OfferFacts, u64)> {
    let credit = unit.class == BillUnitClass::Credit && unit.name == unit::USD_MICRO;
    let (compute, disk) = size.month(class).filter(|_| credit)?;
    let whole = stands.whole_ms()?;
    let run_max = for_time(compute, stands.run_ms)?;
    let startup_max = for_time(compute, stands.startup_ms)?;
    let storage_max = for_time(disk, whole)?;
    let teardown_max = for_time(compute, stands.end_ms)?;
    let maximum = money::sum([run_max, startup_max, storage_max, teardown_max])?;
    let facts = OfferFacts {
        run_max,
        startup_max,
        storage_max,
        teardown_max,
        peak_per_hour: for_time(money::sum([compute, disk])?, 3_600_000)?,
        rounding_ms: ROUNDING_MS,
        least_billed_ms: 0,
        vcpus: size.cpu,
        slots: 1,
        tariff: tariff(),
        tariff_as_of: READ_ON,
    };
    Some((facts, maximum))
}

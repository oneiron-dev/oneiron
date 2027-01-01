//! What an instance costs at AWS: the rates the Owner wrote from Amazon's price list (`provider.aws.classes`), in US
//! dollars, over the whole time it can stand. A Spot instance is priced at the most it may be charged, its `MaxPrice`.

use crate::{purposes, wire};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use forms_compute::kit::{moment, money};
use forms_compute::names::unit;
use forms_compute::rent::OfferFacts;
use forms_compute::{BillUnit, BillUnitClass, SettleBasis, encode};
use serde::Serialize;
use std::collections::BTreeMap;

/// What the final charge of a lease is read from.
pub const SETTLE: SettleBasis = SettleBasis::TariffTimesProviderClock;

/// Amazon bills an instance by the second, and for a minute at the least.
const ROUNDING_MS: u64 = 1_000;
const LEAST_BILLED_MS: u64 = 60_000;

/// One class in one region, as the Owner listed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Listed {
    /// The instance type, and `/spot` behind it when Amazon may take it back.
    pub class: String,
    pub region: String,
    pub threads: u32,
    pub memory_mib: u64,
    pub disk_gb: u64,
    /// An hour of the instance, in millionths of a dollar: on demand, or the most a Spot instance pays.
    pub per_hour: u64,
    /// An hour of its whole volume.
    pub disk_per_hour: u64,
    /// What its devices are called in an ask (`gpu`); none when it has no device.
    pub device_kind: Option<Name>,
    pub devices: u32,
    pub device_memory_mib: u64,
    pub startup_ms: u64,
    pub teardown_ms: u64,
    /// When the rates were read, and from where.
    pub as_of: Moment,
    pub source: String,
}

impl Listed {
    pub const SPOT: &str = "/spot";

    pub fn spot(&self) -> bool {
        self.class.ends_with(Listed::SPOT)
    }

    pub fn instance_type(&self) -> &str {
        self.class.strip_suffix(Listed::SPOT).unwrap_or(&self.class)
    }

    pub fn disk_mib(&self) -> u64 {
        self.disk_gb.saturating_mul(1024)
    }

    /// The name of these rates: any other field is another tariff.
    pub fn tariff(&self) -> Id {
        Id::of(purposes::TARIFF, &[&encode(self)])
    }
}

/// Every class of the Setting's value: instance type, then region, then its fields. One with a Spot rate is two classes. A
/// row that breaks a rule is not offered.
pub fn listed(value: Option<&Value>) -> Vec<Listed> {
    let map = |value: &Value| match value {
        Value::Map(fields) => Some(fields.clone()),
        _ => None,
    };
    let mut out = Vec::new();
    for (class, regions) in value.and_then(map).unwrap_or_default() {
        for (region, fields) in map(&regions).unwrap_or_default() {
            out.extend(map(&fields).and_then(|fields| row(&class, &region, &fields)));
        }
    }
    out.concat()
}

fn row(class: &str, region: &str, fields: &BTreeMap<String, Value>) -> Option<Vec<Listed>> {
    let number = |name: &str| match fields.get(name) {
        Some(Value::Int(n)) => u64::try_from(*n).ok(),
        None => Some(0),
        _ => None,
    };
    let text = |name: &str| match fields.get(name) {
        Some(Value::Text(text)) => Some(text.clone()),
        None => Some(String::new()),
        _ => None,
    };
    let (on_demand, spot) = (
        number("usd_micro_per_hour")?,
        number("spot_micro_per_hour")?,
    );
    let one = Listed {
        class: class.to_owned(),
        region: region.to_owned(),
        threads: u32::try_from(number("threads")?).ok()?,
        memory_mib: number("memory_mib")?,
        disk_gb: number("disk_gb")?,
        per_hour: on_demand,
        disk_per_hour: number("disk_micro_per_hour")?,
        device_kind: match text("device_kind")?.as_str() {
            "" => None,
            kind => Some(Name::parse(kind).ok()?),
        },
        devices: u32::try_from(number("devices")?).ok()?,
        device_memory_mib: number("device_memory_mib")?,
        startup_ms: number("startup_ms")?,
        teardown_ms: number("teardown_ms")?,
        as_of: moment::read(&text("as_of")?)?,
        source: text("source")?,
    };
    let needed = [
        on_demand,
        one.disk_per_hour,
        one.memory_mib,
        one.disk_gb,
        one.startup_ms,
        one.teardown_ms,
    ];
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'.' || b == b'-';
    let good = (1..=64).contains(&class.len())
        && class.bytes().all(plain)
        && wire::REGIONS.contains(&region)
        && one.threads > 0
        && !needed.contains(&0)
        // Nobody bids more than the same machine costs for certain.
        && spot <= on_demand
        && one.device_kind.is_some() == (one.devices > 0)
        && !one.source.trim().is_empty();
    let lent = Listed {
        class: format!("{class}{}", Listed::SPOT),
        per_hour: spot,
        ..one.clone()
    };
    let both = [one, lent].into_iter().filter(|one| one.per_hour > 0);
    good.then(|| both.collect())
}

/// From the create to surely gone.
pub fn span_ms(one: &Listed, run_ms: u64) -> Option<u64> {
    money::sum([one.startup_ms, run_ms, one.teardown_ms])
}

/// Each part of the maximum by itself, rounded up, and the maximum. The rates are in US dollars: no other unit has a price.
pub fn facts(one: &Listed, asked: &BillUnit, run_ms: u64) -> Option<(OfferFacts, u64)> {
    let credit = asked.class == BillUnitClass::Credit && asked.name == unit::USD_MICRO;
    let rate = credit.then_some(one.per_hour)?;
    let cost = |per_hour, ms, least| money::for_time(per_hour, ms, ROUNDING_MS, least);
    let run_max = cost(rate, run_ms, LEAST_BILLED_MS)?;
    let startup_max = cost(rate, one.startup_ms, 0)?;
    let storage_max = cost(one.disk_per_hour, span_ms(one, run_ms)?, LEAST_BILLED_MS)?;
    let teardown_max = cost(rate, one.teardown_ms, 0)?;
    let maximum = money::sum([run_max, startup_max, storage_max, teardown_max])?;
    let facts = OfferFacts {
        run_max,
        startup_max,
        storage_max,
        teardown_max,
        peak_per_hour: money::sum([rate, one.disk_per_hour])?,
        rounding_ms: ROUNDING_MS,
        least_billed_ms: LEAST_BILLED_MS,
        vcpus: one.threads,
        slots: 1,
        tariff: one.tariff(),
        tariff_as_of: one.as_of,
    };
    Some((facts, maximum))
}

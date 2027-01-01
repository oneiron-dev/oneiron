//! What a machine costs at Google Cloud: the rates the Owner wrote from Google's price list (`provider.gcp.classes`),
//! in the currency of the credit that pays, over the whole time the machine can stand.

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

/// Google bills a machine by the second, and for a minute at the least.
const ROUNDING_MS: u64 = 1_000;
const LEAST_BILLED_MS: u64 = 60_000;

/// What a class costs in one hour, in millionths of one currency.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Rate {
    /// The machine, its devices and its address.
    pub machine: u64,
    /// Its whole disk.
    pub disk: u64,
}

/// One class in one region, as the Owner listed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Listed {
    /// The machine type, and `/spot` behind it when Google may take it back.
    pub class: String,
    pub region: String,
    pub zone: String,
    pub threads: u32,
    pub memory_mib: u64,
    pub disk_gb: u64,
    pub usd: Option<Rate>,
    pub jpy: Option<Rate>,
    /// What its devices are called in an ask (`gpu`); none when it has no device. Only a type that brings its own is
    /// listed with one: nothing is attached beside a machine.
    pub device_kind: Option<Name>,
    pub devices: u32,
    pub device_memory_mib: u64,
    pub startup_ms: u64,
    pub teardown_ms: u64,
    /// The Owner found it, in this region, outside Google's list of what the free trial does not pay for.
    pub trial_covers: bool,
    /// When the rates were read, and from where.
    pub as_of: Moment,
    pub source: String,
}

const SPOT: &str = "/spot";

impl Listed {
    pub fn spot(&self) -> bool {
        self.class.ends_with(SPOT)
    }

    pub fn machine_type(&self) -> &str {
        self.class.strip_suffix(SPOT).unwrap_or(&self.class)
    }

    pub fn family(&self) -> &str {
        self.class.split('-').next().unwrap_or_default()
    }

    pub fn disk_mib(&self) -> u64 {
        self.disk_gb.saturating_mul(1024)
    }

    /// The name of these rates: any other field is another tariff.
    pub fn tariff(&self) -> Id {
        Id::of(purposes::TARIFF, &[&encode(self)])
    }

    fn rate(&self, asked: &BillUnit) -> Option<Rate> {
        match (asked.class, &asked.name) {
            (BillUnitClass::Credit, name) if name == &unit::USD_MICRO => self.usd,
            (BillUnitClass::Credit, name) if name == &unit::JPY_MICRO => self.jpy,
            _ => None,
        }
    }
}

/// Every class of the Setting's value: class, then region, then its fields. A row that breaks a rule is not offered.
pub fn listed(value: Option<&Value>) -> Vec<Listed> {
    let map = |value: &Value| match value {
        Value::Map(fields) => Some(fields.clone()),
        _ => None,
    };
    let mut out = Vec::new();
    for (class, regions) in value.and_then(map).unwrap_or_default() {
        let regions = map(&regions).unwrap_or_default().into_iter();
        out.extend(regions.filter_map(|(region, fields)| row(&class, &region, &map(&fields)?)));
    }
    out
}

fn row(class: &str, region: &str, fields: &BTreeMap<String, Value>) -> Option<Listed> {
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
    let rate = |machine: &str, disk: &str| {
        let (machine, disk) = (number(machine)?, number(disk)?);
        // A disk that bills nothing is a rate somebody forgot.
        Some((machine > 0 && disk > 0).then_some(Rate { machine, disk }))
    };
    let one = Listed {
        class: class.to_owned(),
        region: region.to_owned(),
        zone: text("zone")?,
        threads: u32::try_from(number("threads")?).ok()?,
        memory_mib: number("memory_mib")?,
        disk_gb: number("disk_gb")?,
        usd: rate("usd_micro_per_hour", "usd_micro_disk_per_hour")?,
        jpy: rate("jpy_micro_per_hour", "jpy_micro_disk_per_hour")?,
        device_kind: match text("device_kind")?.as_str() {
            "" => None,
            kind => Some(Name::parse(kind).ok()?),
        },
        devices: u32::try_from(number("devices")?).ok()?,
        device_memory_mib: number("device_memory_mib")?,
        startup_ms: number("startup_ms")?,
        teardown_ms: number("teardown_ms")?,
        trial_covers: matches!(fields.get("trial_covers"), Some(Value::Bool(true))),
        as_of: moment::read(&text("as_of")?)?,
        source: text("source")?,
    };
    let sizes = [one.memory_mib, one.disk_gb, one.startup_ms, one.teardown_ms];
    let good = wire::plain(one.machine_type())
        && wire::plain(&one.zone)
        && wire::region_of(&one.zone) == region
        && one.threads > 0
        && !sizes.contains(&0)
        && one.device_kind.is_some() == (one.devices > 0)
        && !one.source.trim().is_empty();
    good.then_some(one)
}

/// From the create to surely gone.
pub fn span_ms(one: &Listed, run_ms: u64) -> Option<u64> {
    money::sum([one.startup_ms, run_ms, one.teardown_ms])
}

/// Each part of the maximum by itself, rounded up, and the maximum. A class with no rate in this unit has no price, and no
/// currency is turned into another.
pub fn facts(one: &Listed, asked: &BillUnit, run_ms: u64) -> Option<(OfferFacts, u64)> {
    let rate = one.rate(asked)?;
    let cost = |per_hour, ms, least| money::for_time(per_hour, ms, ROUNDING_MS, least);
    let run_max = cost(rate.machine, run_ms, LEAST_BILLED_MS)?;
    let startup_max = cost(rate.machine, one.startup_ms, 0)?;
    let storage_max = cost(rate.disk, span_ms(one, run_ms)?, LEAST_BILLED_MS)?;
    let teardown_max = cost(rate.machine, one.teardown_ms, 0)?;
    let maximum = money::sum([run_max, startup_max, storage_max, teardown_max])?;
    let facts = OfferFacts {
        run_max,
        startup_max,
        storage_max,
        teardown_max,
        peak_per_hour: money::sum([rate.machine, rate.disk])?,
        rounding_ms: ROUNDING_MS,
        least_billed_ms: LEAST_BILLED_MS,
        vcpus: one.threads,
        slots: 1,
        tariff: one.tariff(),
        tariff_as_of: one.as_of,
    };
    Some((facts, maximum))
}

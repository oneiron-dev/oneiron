//! The rows of `rented.gce.classes`: for each class (a GCE machine type) and region, the rate, the zone, spot or
//! not, the seconds of the quote and the reason. Pure.
//!
//! REWRITE of the offer half of old `crates/oneiron-server/src/config/gpu_jobs.rs` (`GpuOfferFile::resolve`): an
//! offer's class and region are names with no whitespace or control characters, its price per second is above
//! zero, and it names the price list its price comes from (here `reason`). A row that breaks one is not offered.

use crate::rent_port::Request;
use core_pack_api::decls::setting::Value;
use std::collections::BTreeMap;

/// One row: a class at a region.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassRow {
    pub class: String,
    pub region: String,
    /// Per second, in the unit of the payer's line.
    pub rate: u64,
    /// The zone of the region boxes of this row are made in.
    pub zone: String,
    pub spot: bool,
    /// GCE can end a box of this class by itself (`terminationTime`); a row that says it cannot is quoted so, and
    /// no box is made for it.
    pub ends: bool,
    pub startup_ms: u64,
    pub teardown_ms: u64,
    pub rounding_ms: u64,
    /// Per second, the disk a stop keeps (CHOICE[GQ-4]). Every create stops and keeps its disk, so a row that names
    /// none is not offered: its quote would be silent on a cost that bills.
    pub disk_rate: u64,
    /// What the machine type holds, read against an order's request.
    pub threads: u32,
    pub memory_mib: u64,
    pub device_kind: String,
    pub devices: u32,
    /// The price list the rate is from, and why.
    pub reason: String,
}

/// The old `plain_name`: not empty, no whitespace or control characters.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && !name.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn row(class: &str, region: &str, fields: &BTreeMap<String, Value>) -> Option<ClassRow> {
    let int = |name: &str| match fields.get(name) {
        Some(Value::Int(n)) => u64::try_from(*n).ok(),
        None => Some(0),
        _ => None,
    };
    let text = |name: &str| match fields.get(name) {
        Some(Value::Text(text)) => Some(text.clone()),
        None => Some(String::new()),
        _ => None,
    };
    let flag = |name: &str, absent: bool| match fields.get(name) {
        Some(Value::Bool(on)) => Some(*on),
        None => Some(absent),
        _ => None,
    };
    let row = ClassRow {
        class: class.to_string(),
        region: region.to_string(),
        rate: int("rate")?,
        zone: text("zone")?,
        spot: flag("spot", false)?,
        ends: flag("ends", true)?,
        startup_ms: int("startup_ms")?,
        teardown_ms: int("teardown_ms")?,
        rounding_ms: int("rounding_ms")?,
        disk_rate: int("disk_rate")?,
        threads: u32::try_from(int("threads")?).ok()?,
        memory_mib: int("memory_mib")?,
        device_kind: text("device_kind")?,
        devices: u32::try_from(int("devices")?).ok()?,
        reason: text("reason")?,
    };
    let zone_in_region = row.zone.strip_prefix(region).is_some_and(|rest| rest.starts_with('-'));
    let kept = plain_name(class) && plain_name(region) && row.rate > 0 && row.disk_rate > 0 && !row.reason.trim().is_empty() && super::wire::plain_segment(class) && super::wire::plain_segment(&row.zone) && zone_in_region;
    kept.then_some(row)
}

/// Every row the value offers, in the order of the map (class, then region). A row that breaks a rule, or a value
/// that is not the map's shape, offers nothing.
pub fn rows(value: Option<&Value>) -> Vec<ClassRow> {
    let Some(Value::Map(classes)) = value else { return Vec::new() };
    let mut out = Vec::new();
    for (class, regions) in classes {
        let Value::Map(regions) = regions else { continue };
        for (region, fields) in regions {
            if let Value::Map(fields) = fields {
                out.extend(row(class, region, fields));
            }
        }
    }
    out
}

/// The row meets the request: enough threads and memory, and every device it claims of the row's kind, as many.
pub fn meets(row: &ClassRow, request: &Request) -> bool {
    let wanted: u64 = request.devices.iter().map(|claim| u64::from(claim.count)).sum();
    let kinds_fit = request.devices.iter().all(|claim| claim.kind.as_str() == row.device_kind);
    row.threads >= request.threads && row.memory_mib >= request.memory_mib && kinds_fit && wanted <= u64::from(row.devices)
}

/// The row a quote is made from: among the rows of the class and region asked for (either empty: any) that meet the
/// request, the cheapest (ties: the first in the map's order).
pub fn pick<'a>(rows: &'a [ClassRow], class: &str, region: &str, request: &Request) -> Option<&'a ClassRow> {
    let fits = |row: &&ClassRow| (class.is_empty() || row.class == class) && (region.is_empty() || row.region == region);
    rows.iter().filter(fits).filter(|row| meets(row, request)).min_by_key(|row| row.rate)
}

/// GCE's machine families whose machine types carry their GPUs (A2, A3, A4, G2): a create names no accelerator for
/// them; any other names the row's devices (GCE's public reference, "GPU machine types").
pub fn bundles_gpus(class: &str) -> bool {
    ["a2-", "a3-", "a4-", "g2-"].iter().any(|family| class.starts_with(family))
}

// PORTED FROM crates/oneiron/src/job_workload/device.rs @ fc850abbb26
//! Devices in a request: what an attempt claims, what a machine offers of each device, and the one placement
//! rule both sides apply. A device is matched by its kind, its features and its memory, never by a vendor or a
//! model name. A request with no device claim takes no device.
//!
//! Ported from the old `crates/oneiron/src/job_workload/device.rs`: values in, values out.

use crate::forms::{Blocker, DeviceClaim, DeviceFacts, Request, Sharing};
use crate::{blocker, words};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// True when `device` meets `claim`: the kind, every feature, the least memory. Whether it is free is not asked
/// here. Old: `DeviceClaim::is_met_by`.
pub fn is_met_by(claim: &DeviceClaim, device: &DeviceFacts) -> bool {
    device.kind == claim.kind && claim.features.iter().all(|feature| device.features.contains(feature)) && device.memory_mib >= claim.memory_mib
}

/// True when a device held by another attempt still admits `claim` (both share). Old: `HeldDevice::admits`.
pub fn held_admits(held_shared: bool, claim: &DeviceClaim) -> bool {
    held_shared && claim.sharing == Sharing::Shared
}

/// Whether `device` admits `claim` now: free, or held by a holder that shares. An offer does not say how its
/// holder holds a device, so a held device is read as held alone (the old placing side's reading; the serving
/// machine knows its holders).
fn admits_now(claim: &DeviceClaim, device: &DeviceFacts) -> bool {
    is_met_by(claim, device) && (device.held_by.is_none() || held_admits(false, claim))
}

/// The most devices of one offer the match reads, and the most one attempt takes: the match costs the units
/// squared times the devices, and both lists come from outside (the machine's offer, the caller's request). Set
/// high, to keep the process alive; no policy. Over either, the answer is `gpu.above_ceiling`.
pub const OFFER_DEVICES_MAX: usize = 1_024;
pub const ATTEMPT_DEVICES_MAX: u64 = 256;

/// The ids of the devices that `request` takes among `devices`, restricted to `allowed` (empty: any): every claim
/// gets its count of distinct devices, matched so that a device two claims could take goes where both are served
/// (the old augmenting match). `Err` with every reason (`gpu.no_device`: none of the kind and features exists;
/// `gpu.above_ceiling`: none has the memory; `gpu.device_busy` with the moment the first frees).
/// Old: `ResourceRequest::place_devices`, `leasable`, `match_units`, `augment`.
pub fn place_devices(request: &Request, devices: &[DeviceFacts], allowed: &[String]) -> Result<Vec<String>, Vec<Blocker>> {
    let claims: Vec<&DeviceClaim> = request.devices.iter().filter(|claim| claim.count > 0).collect();
    if claims.is_empty() {
        return Ok(Vec::new());
    }
    // Least memory first, then the id: the match takes the first device that fits, so the least device memory
    // goes unclaimed (the old placing side's order).
    if devices.len() > OFFER_DEVICES_MAX {
        return Err(vec![blocker::because(words::ABOVE_CEILING, None)]);
    }
    let mut devices = leasable(devices, allowed);
    devices.sort_by(|a, b| a.memory_mib.cmp(&b.memory_mib).then_with(|| a.id.cmp(&b.id)));
    let mut blocked = Vec::new();
    // More devices asked than the machine has: counted before any claim is expanded, so nothing is allocated per
    // device asked.
    let mut needed = 0_u64;
    let mut too_many = false;
    for claim in &claims {
        let kind_and_features = devices.iter().any(|device| device.kind == claim.kind && claim.features.iter().all(|feature| device.features.contains(feature)));
        if !kind_and_features {
            blocked.push(blocker::because(words::NO_DEVICE, None));
        } else if !devices.iter().any(|device| is_met_by(claim, device)) {
            blocked.push(blocker::because(words::ABOVE_CEILING, None));
        }
        needed = needed.saturating_add(u64::from(claim.count));
        too_many |= needed > devices.len() as u64;
    }
    if !blocked.is_empty() {
        return Err(blocked);
    }
    if too_many {
        return Err(vec![blocker::because(words::NO_DEVICE, None)]);
    }
    if needed > ATTEMPT_DEVICES_MAX {
        return Err(vec![blocker::because(words::ABOVE_CEILING, None)]);
    }
    let units: Vec<&DeviceClaim> = claims.iter().flat_map(|claim| std::iter::repeat_n(*claim, claim.count as usize)).collect();
    if match_units(&units, &devices, is_met_by).is_none() {
        return Err(vec![blocker::because(words::NO_DEVICE, None)]);
    }
    let Some(owners) = match_units(&units, &devices, admits_now) else {
        let clears_at = devices.iter().filter(|device| device.held_by.is_some() && units.iter().any(|claim| is_met_by(claim, device))).filter_map(|device| device.busy_until).min();
        return Err(vec![Blocker { clears_at, ..blocker::because(words::DEVICE_BUSY, None) }]);
    };
    // In the order of the claims, as the old leases were sorted by claim.
    let mut taken: Vec<(usize, &str)> = devices.iter().zip(&owners).filter_map(|(device, unit)| unit.map(|unit| (unit, device.id.as_str()))).collect();
    taken.sort();
    Ok(taken.into_iter().map(|(_, id)| id.to_string()).collect())
}

/// The devices that may be leased: those `allowed` names (empty: any), and none whose id two entries of the offer
/// share (a doubled id is no one device). Old: `leasable`.
fn leasable<'a>(devices: &'a [DeviceFacts], allowed: &[String]) -> Vec<&'a DeviceFacts> {
    let mut rows_of: BTreeMap<&str, usize> = BTreeMap::new();
    for device in devices {
        *rows_of.entry(device.id.as_str()).or_default() += 1;
    }
    let allowed: BTreeSet<&str> = allowed.iter().map(String::as_str).collect();
    devices.iter().filter(|device| rows_of.get(device.id.as_str()) == Some(&1) && (allowed.is_empty() || allowed.contains(device.id.as_str()))).collect()
}

/// A matching of every unit to a distinct device that `fits`: for each device, the unit that holds it. `None` when
/// some unit cannot be served. Old: `match_units`.
fn match_units(units: &[&DeviceClaim], devices: &[&DeviceFacts], fits: fn(&DeviceClaim, &DeviceFacts) -> bool) -> Option<Vec<Option<usize>>> {
    let mut owners: Vec<Option<usize>> = vec![None; devices.len()];
    (0..units.len()).all(|root| augment(root, units, devices, fits, &mut owners)).then_some(owners)
}

/// One breadth-first search for a free device for `root`, moving holders along the way. Old: `augment`.
fn augment(root: usize, units: &[&DeviceClaim], devices: &[&DeviceFacts], fits: fn(&DeviceClaim, &DeviceFacts) -> bool, owners: &mut [Option<usize>]) -> bool {
    let mut seen = vec![false; devices.len()];
    // The unit that reached each device, which takes it if its holder moves.
    let mut wanted_by = vec![0_usize; devices.len()];
    // The device each unit holds and gives up when it moves.
    let mut gives_up: Vec<Option<usize>> = vec![None; units.len()];
    let mut queue = VecDeque::from([root]);
    while let Some(unit) = queue.pop_front() {
        for (device, held) in devices.iter().enumerate() {
            if seen[device] || !fits(units[unit], held) {
                continue;
            }
            seen[device] = true;
            wanted_by[device] = unit;
            if let Some(holder) = owners[device] {
                gives_up[holder] = Some(device);
                queue.push_back(holder);
                continue;
            }
            let (mut free, mut taker) = (device, unit);
            loop {
                owners[free] = Some(taker);
                let Some(held) = gives_up[taker] else { return true };
                free = held;
                taker = wanted_by[held];
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::purposes;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::Moment;

    fn device(id: &str, memory_mib: u64, features: &[&str]) -> DeviceFacts {
        DeviceFacts { id: id.into(), kind: Name::new("gpu"), memory_mib, features: features.iter().map(|f| f.to_string()).collect(), held_by: None, busy_until: None }
    }
    fn claim(count: u32, memory_mib: u64, features: &[&str]) -> DeviceClaim {
        DeviceClaim { kind: Name::new("gpu"), count, memory_mib, features: features.iter().map(|f| f.to_string()).collect(), sharing: Sharing::Exclusive }
    }
    fn request(claims: Vec<DeviceClaim>) -> Request {
        Request { devices: claims, ..Request::default() }
    }
    fn words_of(blocked: &[Blocker]) -> Vec<&str> {
        blocked.iter().map(|b| b.word.as_str()).collect()
    }

    /// A device two claims could take goes where both are served: the greedy pick of the first claim would starve
    /// the second (the old augmenting match).
    #[test]
    fn a_device_two_claims_could_take_goes_where_both_are_served() {
        let devices = [device("a", 16, &["fp8"]), device("b", 16, &[])];
        let asked = request(vec![claim(1, 0, &[]), claim(1, 0, &["fp8"])]);
        assert_eq!(place_devices(&asked, &devices, &[]), Ok(vec!["b".to_string(), "a".to_string()]));
    }

    /// The least device memory goes unclaimed: the smallest device that meets the claim is taken.
    #[test]
    fn the_smallest_device_that_meets_the_claim_is_taken() {
        let devices = [device("big", 80, &[]), device("small", 24, &[])];
        assert_eq!(place_devices(&request(vec![claim(1, 16, &[])]), &devices, &[]), Ok(vec!["small".to_string()]));
    }

    /// More devices asked than the machine has are refused before any claim is expanded.
    #[test]
    fn a_count_above_the_machine_is_refused_before_it_is_expanded() {
        let devices = [device("a", 16, &[])];
        assert_eq!(place_devices(&request(vec![claim(u32::MAX, 0, &[])]), &devices, &[]).map_err(|b| words_of(&b).join(",")), Err("gpu.no_device".to_string()));
    }

    /// The ceilings in code: an offer of more devices than the match reads, or an attempt of more devices than it
    /// takes, is above the ceiling, and nothing is expanded.
    #[test]
    fn an_offer_or_an_attempt_above_the_ceiling_is_refused_before_the_match() {
        let many: Vec<DeviceFacts> = (0..=OFFER_DEVICES_MAX).map(|n| device(&format!("d{n}"), 16, &[])).collect();
        assert_eq!(place_devices(&request(vec![claim(1, 0, &[])]), &many, &[]).map_err(|b| words_of(&b).join(",")), Err("gpu.above_ceiling".into()));
        let enough = &many[..OFFER_DEVICES_MAX];
        assert_eq!(place_devices(&request(vec![claim(ATTEMPT_DEVICES_MAX as u32 + 1, 0, &[])]), enough, &[]).map_err(|b| words_of(&b).join(",")), Err("gpu.above_ceiling".into()));
        assert_eq!(place_devices(&request(vec![claim(ATTEMPT_DEVICES_MAX as u32, 0, &[])]), enough, &[]).map(|taken| taken.len()), Ok(ATTEMPT_DEVICES_MAX as usize));
    }

    /// Each reason by its word: no kind, no memory, every device held (with the moment the first frees).
    #[test]
    fn no_kind_no_memory_and_busy_each_say_their_word() {
        let devices = [device("a", 16, &[])];
        assert_eq!(place_devices(&request(vec![claim(1, 0, &["nvlink"])]), &devices, &[]).map_err(|b| words_of(&b).join(",")), Err("gpu.no_device".into()));
        assert_eq!(place_devices(&request(vec![claim(1, 32, &[])]), &devices, &[]).map_err(|b| words_of(&b).join(",")), Err("gpu.above_ceiling".into()));
        let held = DeviceFacts { held_by: Some(Id::of(purposes::ATTEMPT_KEY, &[b"k"])), busy_until: Some(Moment(9)), ..device("a", 16, &[]) };
        assert_eq!(place_devices(&request(vec![claim(1, 0, &[])]), &[held], &[]), Err(vec![Blocker { word: words::DEVICE_BUSY, machine: None, key: None, clears_at: Some(Moment(9)) }]));
    }

    /// A doubled id is no one device, and a device the order's limit does not name is not taken.
    #[test]
    fn a_doubled_id_and_a_device_outside_the_limit_are_not_taken() {
        let devices = [device("a", 16, &[]), device("a", 16, &[]), device("b", 16, &[])];
        assert_eq!(place_devices(&request(vec![claim(1, 0, &[])]), &devices, &[]), Ok(vec!["b".to_string()]));
        assert!(place_devices(&request(vec![claim(1, 0, &[])]), &devices, &["a".to_string()]).is_err());
    }

    /// A request with no device claim (or a claim of count 0) takes none; a shared claim shares only with a holder
    /// that shares.
    #[test]
    fn no_claim_takes_no_device_and_sharing_needs_both_sides() {
        assert_eq!(place_devices(&request(vec![claim(0, 0, &[])]), &[], &[]), Ok(Vec::new()));
        let shared = DeviceClaim { sharing: Sharing::Shared, ..claim(1, 0, &[]) };
        assert!(held_admits(true, &shared) && !held_admits(false, &shared) && !held_admits(true, &claim(1, 0, &[])));
    }
}

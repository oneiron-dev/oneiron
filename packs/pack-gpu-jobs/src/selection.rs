// PORTED FROM crates/oneiron-server/src/gpu_execution_node/selection.rs @ fc850abbb26
//! The pick of a machine's device for an order before a quote. A machine is a candidate when the caller admits it
//! and its offer lists a device that meets the request; whether a device is free comes from the machine's own
//! offer now: an offer older than `fresh_ms` is not live, and stale data never admits. The pick takes nothing on
//! any machine.
//!
//! Ported from the old `crates/oneiron-server/src/gpu_execution_node/selection.rs`: values in, values out.
use crate::forms::{Blocker, OfferRow, Request};
use crate::{blocker, device, words};
use std::collections::{BTreeMap, BTreeSet};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;

/// The admitted machines whose offer lists devices that meet `request`, whatever is free, in id order.
/// Old: `gpu_node_candidates`.
pub fn candidates(request: &Request, machines: &[(Id, &OfferRow)], admitted: &[Id]) -> Vec<Id> {
    let admitted: BTreeSet<&Id> = admitted.iter().collect();
    let mut found: Vec<Id> = machines.iter().filter(|(machine, offer)| admitted.contains(machine) && lists_devices_for(request, offer)).map(|(machine, _)| *machine).collect();
    found.sort();
    found.dedup();
    found
}

/// The offer lists a device, and a device for every claim of `request`, free or not.
fn lists_devices_for(request: &Request, offer: &OfferRow) -> bool {
    let devices = &offer.facts.devices;
    !devices.is_empty() && request.devices.iter().filter(|claim| claim.count > 0).all(|claim| devices.iter().any(|device| device::is_met_by(claim, device)))
}

/// The machine and the devices `request` would take now among the candidates, or every reason none does
/// (no candidate: `gpu.no_device`; a candidate whose offer is older than `fresh_ms`: `gpu.machine_not_ready`;
/// all busy: `gpu.device_busy` with the earliest moment). Old: `select_gpu_slot`.
pub fn select(request: &Request, machines: &[(Id, &OfferRow)], admitted: &[Id], now: Moment, fresh_ms: u64) -> Result<(Id, Vec<String>), Vec<Blocker>> {
    let matching = candidates(request, machines, admitted);
    if matching.is_empty() {
        return Err(vec![blocker::because(words::NO_DEVICE, None)]);
    }
    let mut free: Vec<(u64, Id, Vec<String>)> = Vec::new();
    let mut reasons = Vec::new();
    // Each candidate once, in id order; an offer is found by its machine through an ordered map, not a scan.
    let offers: BTreeMap<Id, &OfferRow> = machines.iter().map(|(machine, offer)| (*machine, *offer)).collect();
    for machine in matching {
        let Some(offer) = offers.get(&machine) else { continue };
        // Stale data never admits: an offer older than `fresh_ms` is a machine that did not answer now.
        if now.0.saturating_sub(offer.seen_at.0) > fresh_ms {
            reasons.push(blocker::because(words::MACHINE_NOT_READY, Some(machine)));
            continue;
        }
        match device::place_devices(request, &offer.facts.devices, &[]) {
            Ok(devices) => {
                let taken: BTreeSet<&String> = devices.iter().collect();
                let memory = offer.facts.devices.iter().filter(|device| taken.contains(&device.id)).map(|device| device.memory_mib).fold(0_u64, u64::saturating_add);
                free.push((memory, machine, devices));
            }
            Err(blocked) => reasons.extend(blocked.into_iter().map(|reason| Blocker { machine: Some(machine), ..reason })),
        }
    }
    // Best fit: the least device memory first, then the machine's id, then the devices' ids.
    free.sort();
    free.into_iter().next().map(|(_, machine, devices)| (machine, devices)).ok_or(reasons)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::fixtures::{gpu, gpu_claim, id, offer};

    fn one_gpu() -> Request {
        Request { devices: vec![gpu_claim(1)], ..Request::default() }
    }

    /// Only an admitted machine whose offer lists a device that meets the request is a candidate, in id order.
    #[test]
    fn a_candidate_is_admitted_and_lists_a_device_that_meets_the_request() {
        let (a, b, c) = (id("a"), id("b"), id("c"));
        let (with, without) = (offer(a, vec![gpu("x", 16)]), offer(b, Vec::new()));
        let other = offer(c, vec![gpu("y", 16)]);
        let mut expected = vec![a, c];
        expected.sort();
        assert_eq!(candidates(&one_gpu(), &[(c, &other), (a, &with), (b, &without)], &[a, b, c, a]), expected);
        assert_eq!(candidates(&one_gpu(), &[(a, &with)], &[]), Vec::<Id>::new());
    }

    /// Stale data never admits; among the live, the least device memory is picked; all busy says when one frees.
    #[test]
    fn stale_never_admits_and_the_least_memory_is_picked() {
        let (a, b) = (id("a"), id("b"));
        let big = offer(a, vec![gpu("x", 80)]);
        let small = OfferRow { seen_at: Moment(0), ..offer(b, vec![gpu("y", 24)]) };
        assert_eq!(select(&one_gpu(), &[(a, &big), (b, &small)], &[a, b], Moment(5), 10), Ok((b, vec!["y".to_string()])));
        let stale = select(&one_gpu(), &[(b, &small)], &[b], Moment(11), 10).unwrap_err();
        assert_eq!(stale.iter().map(|r| r.word.as_str()).collect::<Vec<_>>(), ["gpu.machine_not_ready"]);
        let mut held = offer(a, vec![gpu("x", 80)]);
        held.facts.devices[0].held_by = Some(id("k"));
        held.facts.devices[0].busy_until = Some(Moment(70));
        let busy = select(&one_gpu(), &[(a, &held)], &[a], Moment(0), 10).unwrap_err();
        assert_eq!((busy[0].word.clone(), busy[0].machine, busy[0].clears_at), (words::DEVICE_BUSY, Some(a), Some(Moment(70))));
        assert_eq!(select(&one_gpu(), &[], &[a], Moment(0), 10).unwrap_err()[0].word, words::NO_DEVICE);
    }
}

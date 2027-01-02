//! What a workload needs only ever narrows where it runs (CS-2).

use super::made_up::*;
use crate::forms::*;
use crate::names::words;
use crate::spec::{Fit, Site, devices, fits, mounts};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use proofs_host::models::id;
use proptest::prelude::*;
use std::collections::BTreeSet;

const GPU: Name = Name::new("gpu");
const TIERS: [IsolationTier; 5] = [
    IsolationTier::MicroVm,
    IsolationTier::Container,
    IsolationTier::InProgram,
    IsolationTier::DedicatedVm,
    IsolationTier::Host,
];

fn site<'a>(capacity: &'a Capacity, egress: &'a NetworkEgress) -> Site<'a> {
    Site {
        capacity,
        isolation: IsolationTier::MicroVm,
        inner: None,
        egress,
        preemptible: false,
        image: "",
        start_bound_ms: Some(30_000),
        volumes: true,
        until: Moment(u64::MAX),
    }
}

fn word_of(spec: &ComputeSpec, site: &Site<'_>) -> Vec<Name> {
    let why = fits(spec, CodeTrust::Own, site, NOW);
    why.err()
        .unwrap_or_default()
        .into_iter()
        .map(|one| one.word)
        .collect()
}

#[test]
fn a_fence_is_equal_or_it_is_not_and_an_open_host_runs_no_foreign_code() {
    let (capacity, egress) = (capacity(), NetworkEgress::None);
    for want in TIERS {
        for have in TIERS {
            for trust in [CodeTrust::Own, CodeTrust::Foreign] {
                for inner in [
                    None,
                    Some(IsolationTier::MicroVm),
                    Some(IsolationTier::Host),
                ] {
                    let mut asked = spec();
                    asked.ext.isolation_tier = want;
                    let here = Site {
                        isolation: have,
                        inner,
                        ..site(&capacity, &egress)
                    };
                    let open = have == IsolationTier::Host
                        || (have == IsolationTier::DedicatedVm
                            && inner != Some(IsolationTier::MicroVm));
                    let holds = want == have && !(trust == CodeTrust::Foreign && open);
                    assert_eq!(
                        fits(&asked, trust, &here, NOW).is_ok(),
                        holds,
                        "{want:?} {have:?} {trust:?} {inner:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_network_is_the_one_that_was_asked_for() {
    let capacity = capacity();
    let listed = |policy: &str, revision: &str| NetworkEgress::Allowlist {
        policy: id(policy),
        revision: id(revision),
    };
    let all = [
        NetworkEgress::None,
        NetworkEgress::Relay,
        NetworkEgress::Direct,
        listed("a", "1"),
        listed("a", "2"),
        listed("b", "1"),
    ];
    for want in &all {
        for have in &all {
            let mut asked = spec();
            asked.ext.network_egress = want.clone();
            assert_eq!(
                fits(&asked, CodeTrust::Own, &site(&capacity, have), NOW).is_ok(),
                want == have
            );
        }
    }
}

#[test]
fn a_start_is_in_time_only_on_a_bound_that_was_proved() {
    let (capacity, egress) = (capacity(), NetworkEgress::None);
    let case = |most: Option<u64>, bound: Option<u64>, ready: Option<u64>, deadline: u64| {
        let mut asked = spec();
        asked.ext.cold_start_ms_max = most;
        asked.ext.ready_by = ready.map(|ms| Moment(NOW.0 + ms));
        asked.ext.deadline = Moment(NOW.0 + deadline);
        word_of(
            &asked,
            &Site {
                start_bound_ms: bound,
                ..site(&capacity, &egress)
            },
        )
    };
    let run = 600_000;
    assert!(case(None, None, None, run).is_empty());
    assert!(case(Some(30_000), Some(30_000), Some(30_000), run + 30_000).is_empty());
    assert_eq!(
        case(Some(29_999), Some(30_000), None, HOUR),
        [words::NO_START_BOUND]
    );
    assert_eq!(case(Some(HOUR), None, None, HOUR), [words::NO_START_BOUND]);
    assert_eq!(case(None, None, Some(HOUR), HOUR), [words::NO_START_BOUND]);
    assert_eq!(
        case(None, Some(30_000), Some(29_999), HOUR),
        [words::DEADLINE]
    );
    assert_eq!(
        case(None, Some(30_000), None, run + 29_999),
        [words::DEADLINE]
    );
    assert_eq!(case(None, Some(u64::MAX), None, HOUR), [words::DEADLINE]);
    // What is made there is gone at a moment of its own, and the earlier of the two holds.
    let until = |ms| Site {
        until: Moment(NOW.0 + ms),
        ..site(&capacity, &egress)
    };
    assert!(word_of(&spec(), &until(run + 30_000)).is_empty());
    assert_eq!(word_of(&spec(), &until(run + 29_999)), [words::DEADLINE]);
}

#[test]
fn an_interruption_is_required_allowed_or_forbidden() {
    let (capacity, egress) = (capacity(), NetworkEgress::None);
    let holds = [
        (Preemptible::Required, [false, true]),
        (Preemptible::Allowed, [true, true]),
        (Preemptible::Forbidden, [true, false]),
    ];
    for (asked, by) in holds {
        for (preemptible, holds) in [false, true].into_iter().zip(by) {
            let mut spec = spec();
            spec.ext.preemptible = asked;
            let here = Site {
                preemptible,
                ..site(&capacity, &egress)
            };
            assert_eq!(word_of(&spec, &here).is_empty(), holds);
        }
    }
}

#[test]
fn a_sum_that_does_not_fit_a_number_fits_nowhere() {
    let egress = NetworkEgress::None;
    let huge = Capacity {
        disk_mib: u64::MAX,
        ..capacity()
    };
    let mut asked = spec();
    (asked.resources.disk_mib, asked.ext.scratch_mib) = (u64::MAX, 0);
    assert!(word_of(&asked, &site(&huge, &egress)).is_empty());
    asked.ext.scratch_mib = 1;
    assert_eq!(word_of(&asked, &site(&huge, &egress))[0], words::TOO_LARGE);
}

#[test]
fn mounts_stand_apart_and_grow_by_a_bound() {
    let mount = |volume: &str, target: &str, mode, write_growth_mib| VolumeMount {
        volume: id(volume),
        version: id("v"),
        target: target.into(),
        mode,
        scratch: false,
        write_growth_mib,
    };
    let (ro, rw) = (MountMode::ReadOnly, MountMode::ReadWrite);
    assert!(mounts(&[mount("a", "/data", ro, 0), mount("b", "/out", rw, 1)]).is_ok());
    let wrong = [
        vec![mount("a", "/data", ro, 1)],
        vec![mount("a", "/data", rw, 0)],
        vec![mount("a", "/data/../etc", ro, 0)],
        vec![mount("a", "data", ro, 0)],
        vec![mount("a", "/proc", ro, 0)],
        vec![mount("a", "/data", ro, 0), mount("b", "/data/in", ro, 0)],
        vec![mount("a", "/data", rw, 1), mount("a", "/out", ro, 0)],
    ];
    for mounted in wrong {
        assert_eq!(
            mounts(&mounted).unwrap_err().word,
            words::MOUNT,
            "{mounted:?}"
        );
    }
}

// ---- Devices, against every way to give them out ----

fn slot() -> impl Strategy<Value = DeviceSlot> {
    (
        0u8..6,
        prop::bool::weighted(0.85),
        0u64..=4,
        0u64..=4,
        0u8..8,
        any::<bool>(),
        prop::bool::weighted(0.2),
        0u32..2,
    )
        .prop_map(
            |(n, gpu, memory, free, features, shareable, held_alone, sharers)| DeviceSlot {
                id: format!("dev-{n}"),
                kind: if gpu { GPU } else { Name::new("npu") },
                memory_mib: memory,
                free_mib: free,
                features: features_of(features),
                shareable,
                held_alone,
                sharers,
            },
        )
}

fn features_of(bits: u8) -> Vec<String> {
    (0..3)
        .filter(|n| bits & (1 << n) != 0)
        .map(|n| format!("f{n}"))
        .collect()
}

fn claim() -> impl Strategy<Value = DeviceClaim> {
    (
        0u32..=2,
        0u64..=4,
        prop_oneof![2 => Just(0u8), 1 => 0u8..8],
        any::<bool>(),
    )
        .prop_map(|(count, memory_mib, features, alone)| DeviceClaim {
            kind: GPU,
            count,
            memory_mib,
            features: features_of(features),
            sharing: if alone {
                Sharing::Exclusive
            } else {
                Sharing::Shared
            },
        })
}

/// The rule of one unit on one device, written down again.
fn may(claim: &DeviceClaim, slot: &DeviceSlot) -> bool {
    let featured = claim.features.iter().all(|f| slot.features.contains(f));
    let room = match (claim.sharing, claim.memory_mib) {
        (Sharing::Exclusive, _) | (_, 0) => {
            slot.sharers == 0 && !slot.held_alone && claim.memory_mib <= slot.memory_mib
        }
        _ => {
            slot.shareable
                && !slot.held_alone
                && claim.memory_mib <= slot.free_mib
                && claim.memory_mib <= slot.memory_mib
        }
    };
    claim.kind == slot.kind && featured && room
}

/// Every set of devices that serves all the units, by trying each.
fn every_way(
    units: &[&DeviceClaim],
    slots: &[&DeviceSlot],
    taken: &mut Vec<String>,
    ways: &mut BTreeSet<Vec<String>>,
) {
    let Some((unit, rest)) = units.split_first() else {
        let mut way = taken.clone();
        way.sort();
        ways.insert(way);
        return;
    };
    for slot in slots {
        if may(unit, slot) && !taken.contains(&slot.id) {
            taken.push(slot.id.clone());
            every_way(rest, slots, taken, ways);
            taken.pop();
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn devices_are_found_when_any_way_exists_and_the_first_ids_are_taken(
        claims in prop::collection::vec(claim(), 0..=3),
        slots in prop::collection::vec(slot(), 0..=6),
        turn in 0usize..6,
    ) {
        let asked = Request { devices: claims.clone(), ..Request::default() };
        let found = devices(&asked, &slots);
        let units: Vec<&DeviceClaim> = claims
            .iter()
            .flat_map(|c| (0..c.count).map(move |_| c))
            .collect();
        let once =
            |slot: &&DeviceSlot| slots.iter().filter(|other| other.id == slot.id).count() == 1;
        let single: Vec<&DeviceSlot> = slots.iter().filter(once).collect();
        let mut ways = BTreeSet::new();
        every_way(&units, &single, &mut Vec::new(), &mut ways);
        prop_assert_eq!(found.as_ref().ok(), ways.first());
        // The order in which either came changes nothing.
        let (mut turned, mut back) = (slots.clone(), claims);
        turned.rotate_left(turn.min(slots.len()));
        back.reverse();
        let again = devices(&Request { devices: back, ..Request::default() }, &turned);
        prop_assert_eq!(again.ok(), found.ok());
    }

    /// One step that asks for more, or has less, never makes a fit of what was none.
    #[test]
    fn asking_for_more_or_having_less_never_makes_it_fit(
        claims in prop::collection::vec(claim(), 0..=2),
        slots in prop::collection::vec(slot(), 0..=4),
        sizes in (3u32..=5, 8_191u64..=8_193, 19_455u64..=19_457),
        start in prop::option::of(29_999u64..=30_001),
        tier in 0usize..5,
        foreign in any::<bool>(),
        step in 0u8..12,
        n in 0usize..4,
    ) {
        let trust = if foreign { CodeTrust::Foreign } else { CodeTrust::Own };
        let mut asked = spec();
        asked.resources.devices = claims;
        (asked.resources.threads, asked.resources.memory_mib, asked.resources.disk_mib) = sizes;
        asked.ext.cold_start_ms_max = start;
        asked.ext.isolation_tier = TIERS[tier];
        let mut has = Capacity {
            devices: slots,
            tools: vec![Tool { name: "cc".into(), version: "1".into() }],
            ..capacity()
        };
        let egress = NetworkEgress::None;
        let fit = |asked: &ComputeSpec, has: &Capacity, trust| -> Option<Fit> {
            let here = Site { isolation: TIERS[tier], ..site(has, &egress) };
            fits(asked, trust, &here, NOW).ok()
        };
        let before = fit(&asked, &has, trust).is_some();
        let mut trust_after = trust;
        // Two devices of one id are none, so taking one of the two away leaves one: the only step that gives.
        let twice = step == 8 && has.devices.get(n).is_some_and(|gone| {
            has.devices.iter().filter(|one| one.id == gone.id).count() == 2
        });
        match step {
            0 => asked.resources.threads += 1,
            1 => asked.resources.memory_mib += 1,
            2 => asked.ext.scratch_mib += 1,
            3 => asked.ext.cold_start_ms_max = Some(asked.ext.cold_start_ms_max.unwrap_or(30_001) - 1),
            4 => asked.ext.ready_by = Some(Moment(NOW.0 + 30_000)),
            5 => asked.resources.tools.push(Tool { name: "cc".into(), version: "2".into() }),
            6 => if let Some(one) = asked.resources.devices.get_mut(n) { one.count += 1 },
            7 => if let Some(one) = asked.resources.devices.get_mut(n) { one.features.push("f2".into()) },
            8 => if n < has.devices.len() { has.devices.remove(n); },
            9 => if let Some(one) = has.devices.get_mut(n) { one.features.clear() },
            10 => has.tools.clear(),
            _ => trust_after = CodeTrust::Foreign,
        }
        let after = fit(&asked, &has, trust_after).is_some();
        prop_assert!(before || !after || twice, "step {step} made it fit");
    }
}

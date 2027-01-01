//! What this pack asks the pack `gpu` is what that pack reads.

use crate::forms::encode;
use crate::forms::gpu as ours;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::fleet::pick as theirs;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test"), &[name.as_bytes()])
}

#[test]
fn each_side_reads_the_other_side_of_a_pick() {
    for (locality, capabilities) in [
        (ours::Locality::Any, ours::Capabilities::All(Vec::new())),
        (
            ours::Locality::Home,
            ours::Capabilities::Any(vec![Name::new("made_up.strength")]),
        ),
        (ours::Locality::Cloud, ours::Capabilities::All(Vec::new())),
    ] {
        let ask = ours::PickAsk {
            workload: id("workload"),
            request: Some(ours::Request::default()),
            wishes: ours::Wishes::default(),
            capabilities,
            machine: Some(id("node-gpu-1")),
            devices: vec!["device-0".into()],
            avoid: vec![id("node-gpu-2")],
            locality,
            offset: 3,
            limit: 7,
        };
        let read: theirs::PickAsk = postcard::from_bytes(&encode(&ask)).expect("the ask reads");
        assert_eq!(encode(&read), encode(&ask));
        assert_eq!(format!("{read:?}"), format!("{ask:?}"));
    }
    let seen = theirs::PickSeen {
        default: None,
        fits: 1,
        count: 2,
        candidates: vec![theirs::Candidate {
            machine: id("node-gpu-1"),
            blocked: vec![ours::Blocker {
                word: Name::new("gpu.no_offer"),
                machine: Some(id("node-gpu-1")),
                key: None,
                clears_at: Some(Moment(5)),
            }],
            offered_at: Some(Moment(1)),
            sampled_at: None,
        }],
    };
    let read: ours::PickSeen = postcard::from_bytes(&encode(&seen)).expect("the answer reads");
    assert_eq!(encode(&read), encode(&seen));
    assert_eq!(read.candidates[0].blocked, seen.candidates[0].blocked);
}

#[test]
fn each_side_reads_the_other_side_of_a_workload() {
    use pack_gpu_jobs::forms as first;
    for withdrawn in [false, true] {
        let pin = ours::WorkloadPin {
            spec: vec![1, 2],
            scope_form: Name::new("made_up.scope"),
            args: vec!["--one".into()],
            request: ours::Request::default(),
            network: Name::new("made_up.none"),
            require: Vec::new(),
            outputs: Vec::new(),
            retry_safe: true,
            resumable: false,
        };
        let seen = first::WorkloadSeen {
            workload: id("workload"),
            row: first::WorkloadRow { pin, withdrawn },
        };
        let read: ours::WorkloadSeen =
            postcard::from_bytes(&encode(&seen)).expect("the answer reads");
        assert_eq!(encode(&read), encode(&seen));
        assert_eq!(
            (read.workload, read.row.withdrawn),
            (seen.workload, withdrawn)
        );
    }
}

#[test]
fn the_names_are_that_packs_own() {
    use pack_gpu_jobs::{purposes, verbs, words};
    assert_eq!(crate::gpu::PACK, pack_gpu_jobs::PACK);
    assert_eq!(crate::gpu::MACHINE_PICK, theirs::PICK);
    let verbs = [
        (crate::gpu::ORDER_PLACE, verbs::ORDER_PLACE),
        (crate::gpu::ORDER_PLACE_OPEN, verbs::ORDER_PLACE_OPEN),
        (crate::gpu::ORDER_CANCEL, verbs::ORDER_CANCEL),
        (crate::gpu::ORDER_READ, verbs::ORDER_READ),
        (crate::gpu::WORKLOAD_READ, verbs::WORKLOAD_READ),
        (crate::gpu::NO_SUCH_ORDER, words::NO_SUCH_ORDER),
        (crate::gpu::NEEDS_PLACE_OPEN, words::NEEDS_PLACE_OPEN),
    ];
    for (ours, theirs) in verbs {
        assert_eq!(ours, theirs);
    }
    let _ = purposes::ORDER_BY_KEY;
}

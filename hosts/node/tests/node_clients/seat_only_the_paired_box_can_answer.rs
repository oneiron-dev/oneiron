//! A box paired for jobs takes them from its issuer of now, and an issuer that was restored learns from it what earlier
//! ones left running.

use core_base::{Id, Purpose};
use core_machine::MachineId;
use core_pack_api::ContentHash;
use core_secret::Keystore;
use host_node::outside::job_journal::Resource;
use host_node::outside::paired_job::*;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.paired_job"), &[label.as_bytes()])
}

/// The seconds of a job nobody knows any more are counted under the generation that issued it, however often the issuer
/// asks; a reservation that ran out holds its device no longer.
#[test]
fn multi_generation_orphans_and_expired_reservation_unblocks_device() {
    let mut keys = Keystore::in_memory();
    let (issuers, nodes) = (keys.generate(), keys.generate());
    let (issuers_key, nodes_key) = (keys.public(&issuers).unwrap(), keys.public(&nodes).unwrap());
    let (issuer, machine) = (
        MachineId::of_key(&issuers_key),
        MachineId::of_key(&nodes_key),
    );
    let peer = Peer {
        proved: issuers_key,
        describe: issuer,
    };
    let mut authority = Authority::new(issuer, 1);
    authority.pair(issuers_key);
    authority.pair_node(nodes_key);
    let mut node = Node::new(
        &keys,
        &nodes,
        id("boot"),
        vec!["gpu-0".into(), "gpu-1".into()],
    );
    let job = |generation, key, device: &str, issued_at_ms, not_after_ms| Submit {
        issuer,
        generation,
        key: id(key),
        order: id("order"),
        pin: ContentHash::of(b"pinned"),
        starter: id("starter"),
        machine,
        resource: Resource::WholeDevice(device.into()),
        maximum_secs: 60,
        issued_at_ms,
        not_after_ms,
    };
    let first = job(1, "first", "gpu-0", 1_000, 5_000);
    let reserved = job(1, "reserved", "gpu-1", 1_000, 2_000);
    let second = job(2, "second", "gpu-1", 10_000, 15_000);
    for (generation, now, known, jobs) in [
        (1, 1_000, vec![], vec![(&first, false), (&reserved, true)]),
        (2, 10_000, vec![first.clone()], vec![(&second, false)]),
    ] {
        authority.set_issuer(issuer, generation);
        let mut from = Issuer::new(&keys, &issuers, generation, known);
        from.reconcile(&authority, std::slice::from_mut(&mut node), now)
            .unwrap();
        for (submit, only_reserves) in jobs {
            let signed = from.issue(&authority, submit.clone(), now).unwrap();
            let ask = if only_reserves {
                Request::Reserve(signed)
            } else {
                Request::Submit(signed)
            };
            let answer = node
                .serve(&authority, &peer, PROTOCOL_JOB, ask, now)
                .unwrap();
            match (only_reserves, answer) {
                (true, Answer::Reserved) => {}
                (false, Answer::Receipt(signed)) => {
                    assert_eq!(signed.receipt.submit, *submit);
                    assert!(signed.receipt.cause.is_none());
                }
                (_, other) => panic!("unexpected response: {other:?}"),
            }
        }
        if generation == 1 {
            node.finish(first.key, "done", vec![], 8_000).unwrap();
        }
    }
    authority.set_issuer(issuer, 3);
    let mut restored = Issuer::new(&keys, &issuers, 3, vec![]);
    for now in [22_000, 25_000] {
        restored
            .reconcile(&authority, std::slice::from_mut(&mut node), now)
            .unwrap();
        assert!(restored.is_orphan(first.key) && restored.is_orphan(second.key));
        assert_eq!(
            [1, 2, 3].map(|generation| restored.orphan_secs(generation)),
            [7, 12, 0]
        );
    }
}

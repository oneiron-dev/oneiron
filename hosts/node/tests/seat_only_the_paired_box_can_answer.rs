//! Integration tests for `host_node::outside::paired_job` (ARCH-0084 §7.1, §7.2, §7.7, §8.5, §8.7).
//! Uses disposable in-memory keys, in-process calls, and fake millisecond timestamps only.

use core_base::{Id, Purpose};
use core_machine::MachineId;
use core_pack_api::ContentHash;
use core_secret::{KeyHandle, Keystore, PublicKey};
use host_node::outside::job_journal::Resource;
use host_node::outside::paired_job::{
    Answer, Authority, Issuer, Node, PROTOCOL_JOB, Peer, Request, SignedReceipt, Submit,
};

fn test_id(label: &[u8]) -> Id {
    Id::of(Purpose::new("test.paired_job"), &[label])
}

struct Machine {
    handle: KeyHandle,
    public: PublicKey,
    id: MachineId,
}

impl Machine {
    fn new(keys: &mut Keystore) -> Self {
        let handle = keys.generate();
        let public = keys.public(&handle).expect("generated key is kept");
        let id = MachineId::of_key(&public);
        Self { handle, public, id }
    }

    fn peer(&self) -> Peer {
        Peer {
            proved: self.public,
            describe: self.id,
        }
    }
}

fn make_submit(
    issuer: MachineId,
    generation: u64,
    key_label: &[u8],
    machine: MachineId,
    device: &str,
    issued_at_ms: u64,
    not_after_ms: u64,
) -> Submit {
    Submit {
        issuer,
        generation,
        key: test_id(key_label),
        order: test_id(b"order"),
        pin: ContentHash::of(b"pinned-binary"),
        starter: test_id(b"starter"),
        machine,
        resource: Resource::WholeDevice(device.to_owned()),
        maximum_secs: 60,
        issued_at_ms,
        not_after_ms,
    }
}

fn admit_job(
    auth: &Authority,
    issuer: &mut Issuer,
    issuer_peer: &Peer,
    node: &mut Node,
    submit: Submit,
    now_ms: u64,
) -> SignedReceipt {
    let signed = issuer
        .issue(auth, submit.clone(), now_ms)
        .expect("issue succeeds");
    let answer = node
        .serve(
            auth,
            issuer_peer,
            PROTOCOL_JOB,
            Request::Submit(signed),
            now_ms,
        )
        .expect("submit admitted");
    let Answer::Receipt(receipt) = answer else {
        panic!("expected receipt from Submit, got {answer:?}");
    };
    assert!(receipt.receipt.cause.is_none());
    assert_eq!(receipt.receipt.submit, submit);
    receipt
}

#[test]
fn multi_generation_orphans_and_expired_reservation_unblocks_device() {
    let mut keys = Keystore::in_memory();
    let issuer_m = Machine::new(&mut keys);
    let node_m = Machine::new(&mut keys);

    let mut auth = Authority::new(issuer_m.id, 1);
    auth.pair(issuer_m.public);
    auth.pair_node(node_m.public);

    let mut node = Node::new(
        &keys,
        &node_m.handle,
        test_id(b"boot-mg"),
        vec!["gpu-0".into(), "gpu-1".into()],
    );

    // Gen 1 ended orphan (occupied 7s) + expired reservation on gpu-1.
    let mut g1 = Issuer::new(&keys, &issuer_m.handle, 1, vec![]);
    g1.reconcile(&auth, std::slice::from_mut(&mut node), 1_000)
        .unwrap();
    let o1 = make_submit(
        issuer_m.id,
        1,
        b"orphan-g1",
        node_m.id,
        "gpu-0",
        1_000,
        5_000,
    );
    admit_job(
        &auth,
        &mut g1,
        &issuer_m.peer(),
        &mut node,
        o1.clone(),
        1_000,
    );
    node.finish(o1.key, "done", vec![], 8_000).unwrap();

    let exp_res = make_submit(issuer_m.id, 1, b"exp-res", node_m.id, "gpu-1", 1_000, 2_000);
    let exp_signed = g1.issue(&auth, exp_res, 1_000).unwrap();
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB,
            Request::Reserve(exp_signed),
            1_000
        )
        .is_ok()
    );

    // Gen 2 live orphan on gpu-1 (unblocked after gen 1 reservation expired at t = 2_000).
    auth.set_issuer(issuer_m.id, 2);
    let mut g2 = Issuer::new(&keys, &issuer_m.handle, 2, vec![o1.clone()]);
    g2.reconcile(&auth, std::slice::from_mut(&mut node), 10_000)
        .unwrap();
    let o2 = make_submit(
        issuer_m.id,
        2,
        b"orphan-g2",
        node_m.id,
        "gpu-1",
        10_000,
        15_000,
    );
    admit_job(
        &auth,
        &mut g2,
        &issuer_m.peer(),
        &mut node,
        o2.clone(),
        10_000,
    );

    // Gen 3 restored issuer knows neither o1 nor o2: each orphan's seconds bind to its own generation.
    auth.set_issuer(issuer_m.id, 3);
    let mut g3 = Issuer::new(&keys, &issuer_m.handle, 3, vec![]);
    g3.reconcile(&auth, std::slice::from_mut(&mut node), 22_000)
        .unwrap();
    assert!(g3.is_orphan(o1.key));
    assert!(g3.is_orphan(o2.key));
    assert_eq!(g3.orphan_secs(1), 7);
    assert_eq!(g3.orphan_secs(2), 12);
    assert_eq!(g3.orphan_secs(3), 0);

    // Replaying reconcile leaves both generations' orphan seconds unchanged.
    g3.reconcile(&auth, std::slice::from_mut(&mut node), 25_000)
        .unwrap();
    assert_eq!(g3.orphan_secs(1), 7);
    assert_eq!(g3.orphan_secs(2), 12);
}

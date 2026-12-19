//! Integration tests for `host_node::outside::paired_job` (ARCH-0084 §7.1, §7.2, §7.7, §8.5, §8.7).
//! Uses disposable in-memory keys, in-process calls, and fake millisecond timestamps only.

use core_base::{Id, Purpose};
use core_machine::MachineId;
use core_pack_api::ContentHash;
use core_secret::{KeyHandle, Keystore, PublicKey};
use host_node::outside::job_journal::Resource;
use host_node::outside::paired_job::{
    Answer, Authority, Issuer, Node, PROTOCOL_JOB, PROTOCOL_JOB_STATUS, Peer, RECEIPT_DOMAIN,
    Request, SUBMIT_DOMAIN, SignedReceipt, Submit, sign_receipt, sign_submit,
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

    fn peer_claiming(&self, describe: MachineId) -> Peer {
        Peer {
            proved: self.public,
            describe,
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
fn identity_bound_to_proved_key_never_describe() {
    let mut keys = Keystore::in_memory();
    let issuer_m = Machine::new(&mut keys);
    let node_m = Machine::new(&mut keys);
    let other_m = Machine::new(&mut keys);
    let rogue_m = Machine::new(&mut keys);

    let mut auth = Authority::new(issuer_m.id, 1);
    auth.pair(issuer_m.public);
    auth.pair(other_m.public);
    auth.pair_node(node_m.public);

    let mut node = Node::new(
        &keys,
        &node_m.handle,
        test_id(b"boot-1"),
        vec!["gpu-0".into()],
    );
    let mut issuer = Issuer::new(&keys, &issuer_m.handle, 1, vec![]);
    issuer
        .reconcile(&auth, std::slice::from_mut(&mut node), 1_000)
        .unwrap();

    // Legitimate issuer with a bogus `describe` still succeeds (identity comes from `proved`).
    let s1 = make_submit(issuer_m.id, 1, b"k1", node_m.id, "gpu-0", 1_000, 5_000);
    let issuer_lying = issuer_m.peer_claiming(other_m.id);
    let r1 = admit_job(
        &auth,
        &mut issuer,
        &issuer_lying,
        &mut node,
        s1.clone(),
        1_000,
    );

    // Legitimate node with a bogus `describe` still has its receipt accepted.
    let node_lying = node_m.peer_claiming(rogue_m.id);
    issuer.accept(&auth, &node_lying, &r1).unwrap();

    // Unpaired rogue claiming `describe: issuer_m.id` is rejected everywhere.
    let rogue_spoof = rogue_m.peer_claiming(issuer_m.id);
    assert!(
        node.serve(&auth, &rogue_spoof, PROTOCOL_JOB, Request::Node, 1_100)
            .is_err()
    );
    assert!(
        node.serve(
            &auth,
            &rogue_spoof,
            PROTOCOL_JOB,
            Request::Availability,
            1_100
        )
        .is_err()
    );
    assert!(
        node.serve(
            &auth,
            &rogue_spoof,
            PROTOCOL_JOB_STATUS,
            Request::Keys,
            1_100
        )
        .is_err()
    );
    assert!(
        node.serve(
            &auth,
            &rogue_spoof,
            PROTOCOL_JOB_STATUS,
            Request::Find { key: s1.key },
            1_100,
        )
        .is_err()
    );

    // Paired non-issuer `other_m` claiming `describe: issuer_m.id` cannot inspect/stop `issuer_m`'s key
    // and sees only its own (empty) key list on `Keys`.
    let other_spoof = other_m.peer_claiming(issuer_m.id);
    for req in [
        Request::Find { key: s1.key },
        Request::Status { key: s1.key },
        Request::Signal { key: s1.key },
        Request::Stop { key: s1.key },
        Request::Fetch { key: s1.key },
        Request::Ack { key: s1.key },
    ] {
        assert!(
            node.serve(&auth, &other_spoof, PROTOCOL_JOB_STATUS, req, 1_200)
                .is_err()
        );
    }
    let other_keys = node
        .serve(
            &auth,
            &other_spoof,
            PROTOCOL_JOB_STATUS,
            Request::Keys,
            1_200,
        )
        .unwrap();
    assert!(matches!(other_keys, Answer::Keys(list) if list.is_empty()));

    // `other_m` spoofing `describe: issuer_m.id` cannot submit even a validly signed submit of `issuer_m`.
    let s2 = make_submit(issuer_m.id, 1, b"k2", node_m.id, "gpu-0", 1_200, 5_000);
    let signed_by_issuer = sign_submit(&s2, &keys, &issuer_m.handle).unwrap();
    assert!(
        node.serve(
            &auth,
            &other_spoof,
            PROTOCOL_JOB,
            Request::Submit(signed_by_issuer),
            1_200,
        )
        .is_err()
    );

    // `Issuer::accept` rejects receipts from unpaired rogue or wrong paired peer claiming `describe: node_m.id`.
    let r_end = node
        .finish(s1.key, "ok", vec![b"out".to_vec()], 4_000)
        .unwrap();
    assert!(
        issuer
            .accept(&auth, &rogue_m.peer_claiming(node_m.id), &r_end)
            .is_err()
    );
    assert!(
        issuer
            .accept(&auth, &other_m.peer_claiming(node_m.id), &r_end)
            .is_err()
    );

    // Live authority check on every request: removing issuer immediately blocks its next status query.
    auth.remove(issuer_m.id);
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Find { key: s1.key },
            4_100,
        )
        .is_err()
    );
}

#[test]
fn protocol_separation_and_cross_protocol_rejection() {
    assert_eq!(PROTOCOL_JOB, "oneiron/job/1");
    assert_eq!(PROTOCOL_JOB_STATUS, "oneiron/job-status/1");
    assert_eq!(SUBMIT_DOMAIN, "oneiron/job-submit/v1");
    assert_eq!(RECEIPT_DOMAIN, "oneiron/job-receipt/v1");

    let mut keys = Keystore::in_memory();
    let issuer_m = Machine::new(&mut keys);
    let node_m = Machine::new(&mut keys);

    let mut auth = Authority::new(issuer_m.id, 1);
    auth.pair(issuer_m.public);
    auth.pair_node(node_m.public);

    let mut node = Node::new(
        &keys,
        &node_m.handle,
        test_id(b"boot-p"),
        vec!["gpu-0".into()],
    );
    let mut issuer = Issuer::new(&keys, &issuer_m.handle, 1, vec![]);
    issuer
        .reconcile(&auth, std::slice::from_mut(&mut node), 1_000)
        .unwrap();

    let s1 = make_submit(issuer_m.id, 1, b"k1", node_m.id, "gpu-0", 1_000, 5_000);
    let signed = issuer.issue(&auth, s1.clone(), 1_000).unwrap();

    // Job requests rejected on PROTOCOL_JOB_STATUS and unknown protocol.
    for req in [
        Request::Node,
        Request::Availability,
        Request::Reserve(signed.clone()),
        Request::Release { key: s1.key },
        Request::Submit(signed.clone()),
    ] {
        assert!(
            node.serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB_STATUS,
                req.clone(),
                1_000
            )
            .is_err()
        );
        assert!(
            node.serve(&auth, &issuer_m.peer(), "oneiron/job/99", req, 1_000)
                .is_err()
        );
    }

    // Admit job on PROTOCOL_JOB, then confirm all status requests are rejected on PROTOCOL_JOB.
    node.serve(
        &auth,
        &issuer_m.peer(),
        PROTOCOL_JOB,
        Request::Submit(signed),
        1_000,
    )
    .unwrap();
    for req in [
        Request::Find { key: s1.key },
        Request::Status { key: s1.key },
        Request::Signal { key: s1.key },
        Request::Stop { key: s1.key },
        Request::Keys,
        Request::Fetch { key: s1.key },
        Request::Ack { key: s1.key },
    ] {
        assert!(
            node.serve(&auth, &issuer_m.peer(), PROTOCOL_JOB, req, 1_100)
                .is_err()
        );
    }
}

#[test]
fn revoking_job_stops_admission_while_status_stays_open() {
    let mut keys = Keystore::in_memory();
    let issuer_m = Machine::new(&mut keys);
    let node_m = Machine::new(&mut keys);

    let mut auth = Authority::new(issuer_m.id, 1);
    auth.pair(issuer_m.public);
    auth.pair_node(node_m.public);

    let mut node = Node::new(
        &keys,
        &node_m.handle,
        test_id(b"boot-r"),
        vec!["gpu-0".into(), "gpu-1".into(), "gpu-2".into()],
    );
    let mut issuer = Issuer::new(&keys, &issuer_m.handle, 1, vec![]);
    issuer
        .reconcile(&auth, std::slice::from_mut(&mut node), 1_000)
        .unwrap();

    let s_fin = make_submit(issuer_m.id, 1, b"k-fin", node_m.id, "gpu-0", 1_000, 10_000);
    let s_stop = make_submit(issuer_m.id, 1, b"k-stop", node_m.id, "gpu-1", 1_000, 10_000);
    let r_fin_live = admit_job(
        &auth,
        &mut issuer,
        &issuer_m.peer(),
        &mut node,
        s_fin.clone(),
        1_000,
    );
    let r_stop_live = admit_job(
        &auth,
        &mut issuer,
        &issuer_m.peer(),
        &mut node,
        s_stop.clone(),
        1_000,
    );
    issuer.accept(&auth, &node_m.peer(), &r_fin_live).unwrap();
    issuer.accept(&auth, &node_m.peer(), &r_stop_live).unwrap();

    // Revoke PROTOCOL_JOB on node: all new work admission stops immediately.
    auth.revoke(node_m.id, PROTOCOL_JOB);
    let s_new = make_submit(issuer_m.id, 1, b"k-new", node_m.id, "gpu-2", 2_000, 10_000);
    let signed_new = sign_submit(&s_new, &keys, &issuer_m.handle).unwrap();
    assert!(
        node.serve(&auth, &issuer_m.peer(), PROTOCOL_JOB, Request::Node, 2_000)
            .is_err()
    );
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB,
            Request::Availability,
            2_000
        )
        .is_err()
    );
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB,
            Request::Reserve(signed_new.clone()),
            2_000
        )
        .is_err()
    );
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB,
            Request::Submit(signed_new.clone()),
            2_000
        )
        .is_err()
    );

    // PROTOCOL_JOB_STATUS stays open: inspect, signal, stop, fetch outputs, ack, accept receipts all work.
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Signal { key: s_stop.key },
            2_000
        )
        .is_ok()
    );
    let Answer::Receipt(r_stop_end) = node
        .serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Stop { key: s_stop.key },
            3_000,
        )
        .unwrap()
    else {
        panic!("expected end receipt from Stop");
    };
    assert!(r_stop_end.receipt.cause.is_some());
    issuer.accept(&auth, &node_m.peer(), &r_stop_end).unwrap();

    let payload = b"result-bytes".to_vec();
    let r_fin_end = node
        .finish(s_fin.key, "completed", vec![payload.clone()], 4_000)
        .unwrap();
    let Answer::Receipt(r_found) = node
        .serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Find { key: s_fin.key },
            4_100,
        )
        .unwrap()
    else {
        panic!("expected receipt from Find");
    };
    assert_eq!(r_found.receipt.outputs, vec![ContentHash::of(&payload)]);
    let Answer::Outputs(outs) = node
        .serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Fetch { key: s_fin.key },
            4_100,
        )
        .unwrap()
    else {
        panic!("expected outputs from Fetch");
    };
    assert_eq!(outs, vec![payload]);
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Ack { key: s_fin.key },
            4_100
        )
        .is_ok()
    );
    let Answer::Keys(listed) = node
        .serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Keys,
            4_100,
        )
        .unwrap()
    else {
        panic!("expected Keys");
    };
    assert_eq!(listed.len(), 2);
    issuer.accept(&auth, &node_m.peer(), &r_fin_end).unwrap();
    assert!(issuer.unconfirmed().is_empty());

    // Granting PROTOCOL_JOB back restores admission.
    auth.grant(node_m.id, PROTOCOL_JOB);
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB,
            Request::Submit(signed_new),
            4_200
        )
        .is_ok()
    );
}

#[test]
fn removing_machine_or_revoking_both_cuts_all_and_keeps_unconfirmed() {
    let mut keys = Keystore::in_memory();
    let issuer_m = Machine::new(&mut keys);
    let node_m = Machine::new(&mut keys);

    let mut auth = Authority::new(issuer_m.id, 1);
    auth.pair(issuer_m.public);
    auth.pair_node(node_m.public);

    let mut node = Node::new(
        &keys,
        &node_m.handle,
        test_id(b"boot-rm"),
        vec!["gpu-0".into()],
    );
    let mut issuer = Issuer::new(&keys, &issuer_m.handle, 1, vec![]);
    issuer
        .reconcile(&auth, std::slice::from_mut(&mut node), 1_000)
        .unwrap();

    let s1 = make_submit(
        issuer_m.id,
        1,
        b"k-unconf",
        node_m.id,
        "gpu-0",
        1_000,
        10_000,
    );
    let r1 = admit_job(
        &auth,
        &mut issuer,
        &issuer_m.peer(),
        &mut node,
        s1.clone(),
        1_000,
    );
    issuer.accept(&auth, &node_m.peer(), &r1).unwrap();
    assert_eq!(issuer.unconfirmed(), vec![s1.key]);

    // Revoking both protocols cuts all operations and keeps unconfirmed keys exposed.
    auth.revoke(node_m.id, PROTOCOL_JOB);
    auth.revoke(node_m.id, PROTOCOL_JOB_STATUS);
    assert!(
        node.serve(&auth, &issuer_m.peer(), PROTOCOL_JOB, Request::Node, 2_000)
            .is_err()
    );
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Keys,
            2_000
        )
        .is_err()
    );
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Find { key: s1.key },
            2_000
        )
        .is_err()
    );
    let r_end = node.finish(s1.key, "done", vec![], 3_000).unwrap();
    assert!(issuer.accept(&auth, &node_m.peer(), &r_end).is_err());
    assert_eq!(issuer.unconfirmed(), vec![s1.key]);

    // Removing the machine cuts all operations; `grant` cannot resurrect a removed machine.
    auth.remove(node_m.id);
    auth.grant(node_m.id, PROTOCOL_JOB);
    auth.grant(node_m.id, PROTOCOL_JOB_STATUS);
    assert!(
        node.serve(&auth, &issuer_m.peer(), PROTOCOL_JOB, Request::Node, 3_100)
            .is_err()
    );
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Keys,
            3_100
        )
        .is_err()
    );
    assert!(issuer.accept(&auth, &node_m.peer(), &r_end).is_err());
    assert_eq!(issuer.unconfirmed(), vec![s1.key]);

    // Re-pairing restores standing with both protocols afresh.
    auth.pair_node(node_m.public);
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB,
            Request::Availability,
            3_200
        )
        .is_ok()
    );
    issuer.accept(&auth, &node_m.peer(), &r_end).unwrap();
    assert!(issuer.unconfirmed().is_empty());
}

#[test]
fn submit_validation_rejects_expiry_target_device_gen_tamper_and_rogue_signer() {
    let mut keys = Keystore::in_memory();
    let other_keys = Keystore::in_memory();
    let issuer_m = Machine::new(&mut keys);
    let node1_m = Machine::new(&mut keys);
    let node2_m = Machine::new(&mut keys);
    let rogue_m = Machine::new(&mut keys);

    let mut auth = Authority::new(issuer_m.id, 3);
    auth.pair(issuer_m.public);
    auth.pair(rogue_m.public);
    auth.pair_node(node1_m.public);
    auth.pair_node(node2_m.public);

    let mut node1 = Node::new(&keys, &node1_m.handle, test_id(b"b1"), vec!["gpu-0".into()]);
    let mut node2 = Node::new(&keys, &node2_m.handle, test_id(b"b2"), vec!["gpu-0".into()]);
    let mut issuer = Issuer::new(&keys, &issuer_m.handle, 3, vec![]);
    let mut nodes = [node1, node2];
    issuer.reconcile(&auth, &mut nodes, 1_000).unwrap();
    [node1, node2] = nodes;

    let base = make_submit(issuer_m.id, 3, b"k-base", node1_m.id, "gpu-0", 2_000, 5_000);
    assert!(sign_submit(&base, &other_keys, &issuer_m.handle).is_none());
    let valid_signed = sign_submit(&base, &keys, &issuer_m.handle).unwrap();

    // Time window: reject before issued_at_ms and after not_after_ms.
    assert!(
        node1
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Submit(valid_signed.clone()),
                1_999
            )
            .is_err()
    );
    assert!(
        node1
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Submit(valid_signed.clone()),
                5_001
            )
            .is_err()
    );

    // Wrong target machine (node2 receiving submit placed on node1).
    assert!(
        node2
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Submit(valid_signed.clone()),
                2_000
            )
            .is_err()
    );

    // Wrong device / Resource::Cpu.
    let mut wrong_dev = base.clone();
    wrong_dev.resource = Resource::WholeDevice("gpu-99".into());
    let wrong_dev_signed = sign_submit(&wrong_dev, &keys, &issuer_m.handle).unwrap();
    assert!(
        node1
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Submit(wrong_dev_signed),
                2_000
            )
            .is_err()
    );

    let mut cpu_req = base.clone();
    cpu_req.resource = Resource::Cpu;
    let cpu_signed = sign_submit(&cpu_req, &keys, &issuer_m.handle).unwrap();
    assert!(
        node1
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Submit(cpu_signed),
                2_000
            )
            .is_err()
    );

    // Stale generation and future generation.
    for bad_gen in [2_u64, 4_u64] {
        let mut s = base.clone();
        s.generation = bad_gen;
        let signed = sign_submit(&s, &keys, &issuer_m.handle).unwrap();
        assert!(
            node1
                .serve(
                    &auth,
                    &issuer_m.peer(),
                    PROTOCOL_JOB,
                    Request::Submit(signed),
                    2_000
                )
                .is_err()
        );
    }

    // Wrong signer key (signed by rogue_m).
    let wrong_signer = sign_submit(&base, &keys, &rogue_m.handle).unwrap();
    assert!(
        node1
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Submit(wrong_signer),
                2_000
            )
            .is_err()
    );

    // Tampering any signed field fails signature verification.
    let mut tampered_pin = valid_signed.clone();
    tampered_pin.submit.pin = ContentHash::of(b"evil-binary");
    assert!(
        node1
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Submit(tampered_pin),
                2_000
            )
            .is_err()
    );

    let mut tampered_cutoff = valid_signed.clone();
    tampered_cutoff.submit.maximum_secs = 999_999;
    assert!(
        node1
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Submit(tampered_cutoff),
                2_000
            )
            .is_err()
    );

    // Reserve -> contention -> Release -> Reserve -> Submit at exact not_after_ms boundary.
    assert!(
        node1
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Reserve(valid_signed.clone()),
                2_000
            )
            .is_ok()
    );
    let s_other = make_submit(
        issuer_m.id,
        3,
        b"k-other",
        node1_m.id,
        "gpu-0",
        2_000,
        5_000,
    );
    let signed_other = sign_submit(&s_other, &keys, &issuer_m.handle).unwrap();
    assert!(
        node1
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Submit(signed_other.clone()),
                2_000
            )
            .is_err()
    );
    assert!(
        node1
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Release { key: base.key },
                2_000
            )
            .is_ok()
    );
    assert!(
        node1
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Reserve(valid_signed.clone()),
                5_000
            )
            .is_ok()
    );
    let Answer::Receipt(r_live) = node1
        .serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB,
            Request::Submit(valid_signed),
            5_000,
        )
        .unwrap()
    else {
        panic!("expected live receipt");
    };
    assert_eq!(r_live.receipt.boot_id, test_id(b"b1"));
    assert!(r_live.receipt.cause.is_none());

    // Domain separation: receipt signature cannot substitute for submit signature.
    let mut swapped_submit = sign_submit(&s_other, &keys, &issuer_m.handle).unwrap();
    swapped_submit.signature = r_live.signature;
    assert!(
        node1
            .serve(
                &auth,
                &issuer_m.peer(),
                PROTOCOL_JOB,
                Request::Submit(swapped_submit),
                5_000
            )
            .is_err()
    );
}

#[test]
fn receipt_validation_and_key_scoped_isolation() {
    let mut keys = Keystore::in_memory();
    let empty_keys = Keystore::in_memory();
    let issuer1_m = Machine::new(&mut keys);
    let issuer2_m = Machine::new(&mut keys);
    let node_m = Machine::new(&mut keys);
    let rogue_m = Machine::new(&mut keys);

    let mut auth = Authority::new(issuer1_m.id, 1);
    auth.pair(issuer1_m.public);
    auth.pair(issuer2_m.public);
    auth.pair_node(node_m.public);

    let mut node = Node::new(
        &keys,
        &node_m.handle,
        test_id(b"boot-rec"),
        vec!["gpu-0".into(), "gpu-1".into()],
    );
    let mut issuer1 = Issuer::new(&keys, &issuer1_m.handle, 1, vec![]);
    issuer1
        .reconcile(&auth, std::slice::from_mut(&mut node), 1_000)
        .unwrap();

    let s1 = make_submit(issuer1_m.id, 1, b"k1", node_m.id, "gpu-0", 1_000, 10_000);
    let r1 = admit_job(
        &auth,
        &mut issuer1,
        &issuer1_m.peer(),
        &mut node,
        s1.clone(),
        1_000,
    );
    issuer1.accept(&auth, &node_m.peer(), &r1).unwrap();

    // Status on live key yields strictly higher seq; replaying older/same seq is rejected.
    let Answer::Receipt(r2) = node
        .serve(
            &auth,
            &issuer1_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Status { key: s1.key },
            4_000,
        )
        .unwrap()
    else {
        panic!("expected status receipt");
    };
    assert!(r2.receipt.seq > r1.receipt.seq);
    issuer1.accept(&auth, &node_m.peer(), &r2).unwrap();
    assert!(issuer1.accept(&auth, &node_m.peer(), &r1).is_err());
    assert!(issuer1.accept(&auth, &node_m.peer(), &r2).is_err());

    // Fetch/Ack fail while live; succeed after finish.
    assert!(
        node.serve(
            &auth,
            &issuer1_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Fetch { key: s1.key },
            4_000
        )
        .is_err()
    );
    assert!(
        node.serve(
            &auth,
            &issuer1_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Ack { key: s1.key },
            4_000
        )
        .is_err()
    );

    let out_a = b"artifact-a".to_vec();
    let out_b = b"artifact-b".to_vec();
    let r_end = node
        .finish(
            s1.key,
            "exited-0",
            vec![out_a.clone(), out_b.clone()],
            8_000,
        )
        .unwrap();
    assert!(r_end.receipt.seq > r2.receipt.seq);
    assert!(sign_receipt(&r_end.receipt, &empty_keys, &node_m.handle).is_none());

    // Reject edited output hash.
    let mut edited_out = r_end.clone();
    edited_out.receipt.outputs[0] = ContentHash::of(b"tampered");
    assert!(issuer1.accept(&auth, &node_m.peer(), &edited_out).is_err());

    // Reject wrong device even when re-signed by the node.
    let mut wrong_dev = r_end.receipt.clone();
    wrong_dev.submit.resource = Resource::WholeDevice("gpu-1".into());
    let wrong_dev_signed = sign_receipt(&wrong_dev, &keys, &node_m.handle).unwrap();
    assert!(
        issuer1
            .accept(&auth, &node_m.peer(), &wrong_dev_signed)
            .is_err()
    );

    // Reject mismatched tuple (pin, key, generation) even when re-signed by the node.
    let mut bad_pin = r_end.receipt.clone();
    bad_pin.submit.pin = ContentHash::of(b"different");
    assert!(
        issuer1
            .accept(
                &auth,
                &node_m.peer(),
                &sign_receipt(&bad_pin, &keys, &node_m.handle).unwrap()
            )
            .is_err()
    );

    let mut bad_key = r_end.receipt.clone();
    bad_key.submit.key = test_id(b"unknown-key");
    assert!(
        issuer1
            .accept(
                &auth,
                &node_m.peer(),
                &sign_receipt(&bad_key, &keys, &node_m.handle).unwrap()
            )
            .is_err()
    );

    // Reject wrong signer and regressing seq (0 and 1).
    let rogue_signed = sign_receipt(&r_end.receipt, &keys, &rogue_m.handle).unwrap();
    assert!(
        issuer1
            .accept(&auth, &node_m.peer(), &rogue_signed)
            .is_err()
    );

    let mut regressed = r_end.receipt.clone();
    regressed.seq = r2.receipt.seq;
    assert!(
        issuer1
            .accept(
                &auth,
                &node_m.peer(),
                &sign_receipt(&regressed, &keys, &node_m.handle).unwrap()
            )
            .is_err()
    );

    // Valid end receipt is accepted and clears unconfirmed; post-terminal receipt is rejected.
    issuer1.accept(&auth, &node_m.peer(), &r_end).unwrap();
    assert!(issuer1.unconfirmed().is_empty());
    let mut post_term = r_end.receipt.clone();
    post_term.seq += 1;
    assert!(
        issuer1
            .accept(
                &auth,
                &node_m.peer(),
                &sign_receipt(&post_term, &keys, &node_m.handle).unwrap()
            )
            .is_err()
    );

    // Switch issuer to issuer2 on gen 2, submit a key for issuer2, and verify strict per-issuer key scoping.
    auth.set_issuer(issuer2_m.id, 2);
    let mut issuer2 = Issuer::new(&keys, &issuer2_m.handle, 2, vec![]);
    issuer2
        .reconcile(&auth, std::slice::from_mut(&mut node), 9_000)
        .unwrap();
    let s2 = make_submit(issuer2_m.id, 2, b"k2", node_m.id, "gpu-1", 9_000, 15_000);
    admit_job(
        &auth,
        &mut issuer2,
        &issuer2_m.peer(),
        &mut node,
        s2.clone(),
        9_000,
    );

    let Answer::Keys(k_list_1) = node
        .serve(
            &auth,
            &issuer1_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Keys,
            9_100,
        )
        .unwrap()
    else {
        panic!("expected keys for issuer1");
    };
    let Answer::Keys(k_list_2) = node
        .serve(
            &auth,
            &issuer2_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Keys,
            9_100,
        )
        .unwrap()
    else {
        panic!("expected keys for issuer2");
    };
    assert_eq!(k_list_1.len(), 1);
    assert_eq!(k_list_1[0].receipt.submit.key, s1.key);
    assert_eq!(k_list_2.len(), 1);
    assert_eq!(k_list_2[0].receipt.submit.key, s2.key);
    assert!(
        node.serve(
            &auth,
            &issuer2_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Find { key: s1.key },
            9_100
        )
        .is_err()
    );
    assert!(
        node.serve(
            &auth,
            &issuer1_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Stop { key: s2.key },
            9_100
        )
        .is_err()
    );
}

#[test]
fn restore_reconciliation_barrier_orphans_and_idempotency() {
    let mut keys = Keystore::in_memory();
    let issuer_m = Machine::new(&mut keys);
    let node1_m = Machine::new(&mut keys);
    let node2_m = Machine::new(&mut keys);

    let mut auth = Authority::new(issuer_m.id, 1);
    auth.pair(issuer_m.public);
    auth.pair_node(node1_m.public);
    auth.pair_node(node2_m.public);

    let mut node1 = Node::new(
        &keys,
        &node1_m.handle,
        test_id(b"boot-n1"),
        vec!["gpu-0".into(), "gpu-1".into()],
    );
    let mut node2 = Node::new(
        &keys,
        &node2_m.handle,
        test_id(b"boot-n2"),
        vec!["gpu-0".into(), "gpu-1".into()],
    );

    let mut gen1 = Issuer::new(&keys, &issuer_m.handle, 1, vec![]);
    let mut nodes = [node1, node2];
    gen1.reconcile(&auth, &mut nodes, 1_000).unwrap();
    [node1, node2] = nodes;

    let known_live = make_submit(
        issuer_m.id,
        1,
        b"known-live",
        node1_m.id,
        "gpu-0",
        1_000,
        10_000,
    );
    let orphan_live = make_submit(
        issuer_m.id,
        1,
        b"orphan-live",
        node1_m.id,
        "gpu-1",
        1_000,
        10_000,
    );
    let known_ended = make_submit(
        issuer_m.id,
        1,
        b"known-ended",
        node2_m.id,
        "gpu-0",
        1_000,
        10_000,
    );
    let orphan_ended = make_submit(
        issuer_m.id,
        1,
        b"orphan-ended",
        node2_m.id,
        "gpu-1",
        1_000,
        10_000,
    );

    admit_job(
        &auth,
        &mut gen1,
        &issuer_m.peer(),
        &mut node1,
        known_live.clone(),
        1_000,
    );
    admit_job(
        &auth,
        &mut gen1,
        &issuer_m.peer(),
        &mut node1,
        orphan_live.clone(),
        1_000,
    );
    admit_job(
        &auth,
        &mut gen1,
        &issuer_m.peer(),
        &mut node2,
        known_ended.clone(),
        1_000,
    );
    admit_job(
        &auth,
        &mut gen1,
        &issuer_m.peer(),
        &mut node2,
        orphan_ended.clone(),
        1_000,
    );

    node2.finish(known_ended.key, "ok", vec![], 6_000).unwrap();
    let orphan_ended_r = node2
        .finish(orphan_ended.key, "ok", vec![], 16_000)
        .unwrap();
    assert_eq!(orphan_ended_r.receipt.occupied_secs, 15);

    // Home restore on generation 2: knows only `known_live` and `known_ended`.
    auth.set_issuer(issuer_m.id, 2);
    let mut restored = Issuer::new(
        &keys,
        &issuer_m.handle,
        2,
        vec![known_live.clone(), known_ended.clone()],
    );

    let next_submit = make_submit(
        issuer_m.id,
        2,
        b"gen2-job",
        node1_m.id,
        "gpu-1",
        21_000,
        30_000,
    );

    // Admission blocked before reconciliation.
    assert!(restored.issue(&auth, next_submit.clone(), 21_000).is_err());

    // Fail closed when one paired node is missing / unreachable.
    assert!(
        restored
            .reconcile(&auth, std::slice::from_mut(&mut node1), 21_000)
            .is_err()
    );
    assert!(restored.issue(&auth, next_submit.clone(), 21_000).is_err());

    // Fail closed when one paired node refuses `Keys` (status protocol revoked).
    auth.revoke(node2_m.id, PROTOCOL_JOB_STATUS);
    let mut nodes = [node1, node2];
    assert!(restored.reconcile(&auth, &mut nodes, 21_000).is_err());
    assert!(restored.issue(&auth, next_submit.clone(), 21_000).is_err());

    // Re-grant status on node2 (even with PROTOCOL_JOB revoked on node2, reconciliation succeeds).
    auth.grant(node2_m.id, PROTOCOL_JOB_STATUS);
    auth.revoke(node2_m.id, PROTOCOL_JOB);
    restored.reconcile(&auth, &mut nodes, 21_000).unwrap();
    [node1, node2] = nodes;

    // Orphans are identified, live orphan is stopped, known live is untouched, known ended is confirmed.
    assert!(restored.is_orphan(orphan_live.key));
    assert!(restored.is_orphan(orphan_ended.key));
    assert!(!restored.is_orphan(known_live.key));
    assert!(!restored.is_orphan(known_ended.key));
    assert_eq!(restored.unconfirmed(), vec![known_live.key]);

    let Answer::Receipt(stopped_orphan) = node1
        .serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Find {
                key: orphan_live.key,
            },
            21_000,
        )
        .unwrap()
    else {
        panic!("expected stopped receipt for live orphan");
    };
    assert!(stopped_orphan.receipt.cause.is_some());
    assert_eq!(stopped_orphan.receipt.occupied_secs, 20);
    assert_eq!(restored.orphan_secs(1), 20 + 15);
    assert_eq!(restored.orphan_secs(2), 0);

    // Duplicate/replayed reconciliation must NOT double-count orphan seconds.
    let mut nodes = [node1, node2];
    restored.reconcile(&auth, &mut nodes, 22_000).unwrap();
    restored.reconcile(&auth, &mut nodes, 23_000).unwrap();
    [node1, _] = nodes;
    assert_eq!(restored.orphan_secs(1), 35);

    // Now generation 2 admission is unblocked and the freed device `gpu-1` accepts `next_submit`.
    let r_gen2 = admit_job(
        &auth,
        &mut restored,
        &issuer_m.peer(),
        &mut node1,
        next_submit,
        21_000,
    );
    assert!(r_gen2.receipt.cause.is_none());
}

#[test]
fn stale_replica_fence_blocks_older_generation_and_non_issuer() {
    let mut keys = Keystore::in_memory();
    let issuer1_m = Machine::new(&mut keys);
    let issuer2_m = Machine::new(&mut keys);
    let node_m = Machine::new(&mut keys);

    let mut auth = Authority::new(issuer1_m.id, 1);
    auth.pair(issuer1_m.public);
    auth.pair(issuer2_m.public);
    auth.pair_node(node_m.public);

    let mut node = Node::new(
        &keys,
        &node_m.handle,
        test_id(b"boot-f"),
        vec!["gpu-0".into()],
    );
    let mut stale_gen1 = Issuer::new(&keys, &issuer1_m.handle, 1, vec![]);
    stale_gen1
        .reconcile(&auth, std::slice::from_mut(&mut node), 1_000)
        .unwrap();

    // Advance generation on same machine: gen 1 replica is fenced at both issuer and node.
    let pre_signed_gen1 = stale_gen1
        .issue(
            &auth,
            make_submit(
                issuer1_m.id,
                1,
                b"stale-pre",
                node_m.id,
                "gpu-0",
                1_000,
                10_000,
            ),
            1_000,
        )
        .unwrap();
    auth.set_issuer(issuer1_m.id, 2);

    assert!(
        stale_gen1
            .reconcile(&auth, std::slice::from_mut(&mut node), 2_000)
            .is_err()
    );
    assert!(
        stale_gen1
            .issue(
                &auth,
                make_submit(
                    issuer1_m.id,
                    1,
                    b"stale-new",
                    node_m.id,
                    "gpu-0",
                    2_000,
                    10_000
                ),
                2_000,
            )
            .is_err()
    );
    assert!(
        node.serve(
            &auth,
            &issuer1_m.peer(),
            PROTOCOL_JOB,
            Request::Submit(pre_signed_gen1),
            2_000,
        )
        .is_err()
    );

    // Non-issuer machine (issuer2 on gen 2 while auth names issuer1) is fenced at both issuer and node.
    let mut non_issuer = Issuer::new(&keys, &issuer2_m.handle, 2, vec![]);
    assert!(
        non_issuer
            .reconcile(&auth, std::slice::from_mut(&mut node), 2_000)
            .is_err()
    );
    let s_other = make_submit(
        issuer2_m.id,
        2,
        b"rogue-gen2",
        node_m.id,
        "gpu-0",
        2_000,
        10_000,
    );
    assert!(non_issuer.issue(&auth, s_other.clone(), 2_000).is_err());
    let forged = sign_submit(&s_other, &keys, &issuer2_m.handle).unwrap();
    assert!(
        node.serve(
            &auth,
            &issuer2_m.peer(),
            PROTOCOL_JOB,
            Request::Submit(forged),
            2_000
        )
        .is_err()
    );

    // Move issuer to issuer2 on gen 3: issuer1 (even gen 2) is fenced; issuer2 succeeds after reconcile.
    let mut gen2_issuer1 = Issuer::new(&keys, &issuer1_m.handle, 2, vec![]);
    gen2_issuer1
        .reconcile(&auth, std::slice::from_mut(&mut node), 2_100)
        .unwrap();
    auth.set_issuer(issuer2_m.id, 3);

    assert!(
        gen2_issuer1
            .issue(
                &auth,
                make_submit(
                    issuer1_m.id,
                    2,
                    b"old-home",
                    node_m.id,
                    "gpu-0",
                    3_000,
                    10_000
                ),
                3_000,
            )
            .is_err()
    );

    let mut gen3_issuer2 = Issuer::new(&keys, &issuer2_m.handle, 3, vec![]);
    gen3_issuer2
        .reconcile(&auth, std::slice::from_mut(&mut node), 3_000)
        .unwrap();
    let s_gen3 = make_submit(
        issuer2_m.id,
        3,
        b"new-home",
        node_m.id,
        "gpu-0",
        3_000,
        10_000,
    );
    admit_job(
        &auth,
        &mut gen3_issuer2,
        &issuer2_m.peer(),
        &mut node,
        s_gen3,
        3_000,
    );
}

#[test]
fn revoking_job_on_issuer_and_closed_or_conflicting_resubmit_rejection() {
    let mut keys = Keystore::in_memory();
    let issuer_m = Machine::new(&mut keys);
    let node_m = Machine::new(&mut keys);

    let mut auth = Authority::new(issuer_m.id, 1);
    auth.pair(issuer_m.public);
    auth.pair_node(node_m.public);

    let mut node = Node::new(
        &keys,
        &node_m.handle,
        test_id(b"boot-is"),
        vec!["gpu-0".into(), "gpu-1".into()],
    );
    let mut issuer = Issuer::new(&keys, &issuer_m.handle, 1, vec![]);
    issuer
        .reconcile(&auth, std::slice::from_mut(&mut node), 1_000)
        .unwrap();

    let s1 = make_submit(issuer_m.id, 1, b"k-one", node_m.id, "gpu-0", 1_000, 10_000);
    let r1 = admit_job(
        &auth,
        &mut issuer,
        &issuer_m.peer(),
        &mut node,
        s1.clone(),
        1_000,
    );
    issuer.accept(&auth, &node_m.peer(), &r1).unwrap();

    // Conflicting submit with the same key is rejected at both issuer and node.
    let mut conflict = s1.clone();
    conflict.pin = ContentHash::of(b"different-pin");
    assert!(issuer.issue(&auth, conflict.clone(), 1_500).is_err());
    let conflict_signed = sign_submit(&conflict, &keys, &issuer_m.handle).unwrap();
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB,
            Request::Submit(conflict_signed),
            1_500
        )
        .is_err()
    );

    // Revoking PROTOCOL_JOB on the issuer stops new admission while status stays open.
    auth.revoke(issuer_m.id, PROTOCOL_JOB);
    let s2 = make_submit(issuer_m.id, 1, b"k-two", node_m.id, "gpu-1", 2_000, 10_000);
    let s2_signed = sign_submit(&s2, &keys, &issuer_m.handle).unwrap();
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB,
            Request::Submit(s2_signed),
            2_000
        )
        .is_err()
    );
    let Answer::Receipt(stopped) = node
        .serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB_STATUS,
            Request::Stop { key: s1.key },
            3_000,
        )
        .unwrap()
    else {
        panic!("expected end receipt");
    };
    issuer.accept(&auth, &node_m.peer(), &stopped).unwrap();

    // Re-granting PROTOCOL_JOB still rejects re-submitting the already-ended key.
    auth.grant(issuer_m.id, PROTOCOL_JOB);
    let s1_signed = sign_submit(&s1, &keys, &issuer_m.handle).unwrap();
    assert!(
        node.serve(
            &auth,
            &issuer_m.peer(),
            PROTOCOL_JOB,
            Request::Submit(s1_signed),
            3_500
        )
        .is_err()
    );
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

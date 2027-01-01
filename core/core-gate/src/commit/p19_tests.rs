use super::*;
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tables::keys;
use crate::types::{CallId, CommitPlan};
use core_base::fingerprint::{Id, Purpose};
use core_decls::grant::Holder;
use core_decls::setting::Value as SettingValue;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, RowKey};
use core_setting::SettingPlace;

use super::tests::{admit, chain, host_plan, times as at};
use crate::tables::ReceiptSuitePolicy::{DualSlhDsa, FastPq};
use core_memory::index::{DocumentHeadSummary, TABLE_DOC_HEAD, doc_head_key};
use core_memory::shapes::TABLE_DOCUMENT;
use core_rows::memory::{MemoryCalls, NewEntity, Source, WriteContext, Writer, WriterClass};
use core_rows::scope::Window;
use core_secret::{
    DualSuite::{Ed25519MlDsa87 as ML, Ed25519SlhDsa as SLH},
    Keystore,
};
use std::path::{Path, PathBuf};

const P: Purpose = Purpose::new("test.gate.p19.commit");
const PUT: Name = Name::new("gate.page_data.put");

/// Trust comes from the two signed and folded acts, never from the machine's local key slot.
pub(crate) fn enroll_machine_pq_pins(gate: &mut Gate, ms: u64) {
    gate.line_raise_allowed = true;
    std::sync::Arc::make_mut(&mut gate.tables).line_raise_allowed = true;
    let machine = core_machine::MachineId(gate.machine);
    let machine_pub = gate
        .folded
        .machine
        .record(&machine)
        .expect("rooted gate has machine record")
        .key;
    if gate.folded.vault.pins_of(&machine_pub).is_some() {
        return;
    }
    let vault = gate.folded.vault.vault().expect("rooted vault");
    let first = gate
        .folded
        .people
        .first_person()
        .expect("first person admitted");
    let machine_handle = core_secret::KeyHandle(machine_pub.id());
    let pinned = core_vault::signer_pinned(&gate.keystore, &machine_handle, vault)
        .expect("machine key PQ pins");
    let possession_msg = core_people::acts::possession_message(
        Some(vault),
        first,
        machine_pub,
        core_people::acts::KeyClass::Device,
    );
    let possession = gate
        .keystore
        .sign(
            &machine_handle,
            core_people::acts::PURPOSE_KEY_POSSESSION,
            &possession_msg,
        )
        .expect("machine possession proof");

    let offer = core_vault::part::PinOffered {
        pinned,
        key: machine_pub,
    };
    let enrol = core_people::acts::KeyEnrolment {
        person: first,
        key: machine_pub,
        class: core_people::acts::KeyClass::Device,
        possession: Some(possession),
    };
    let call = CallId::of(&[b"p19-enroll-machine-pq-pins", &machine_pub.id().to_stored()]);
    let mut plan = host_plan(
        call,
        Name::new("people.enrol_key"),
        Holder::person(first),
        core_vault::log::log_place(),
        Batch::new(),
    );
    plan.acts = chain(
        gate,
        vec![
            (
                core_vault::part::KIND_SIGNER_PINNED,
                postcard::to_allocvec(&offer).unwrap(),
            ),
            (
                core_people::acts::KIND_KEY_ENROLLED,
                postcard::to_allocvec(&enrol).unwrap(),
            ),
        ],
        ms,
    );
    commit_at(gate, plan, at(ms)).expect("machine PQ pin enrolment commits");
    let pins = gate.folded.vault.pins_of(&machine_pub).unwrap();
    assert!(pins.lattice.is_some() && pins.hash_based.is_some());
}

fn rooted(store: StoreAt, ks: Keystore, ms: u64) -> OpenArgs {
    OpenArgs::new(store, ks, at(ms))
        .start(Start::OwnersKey)
        .first_person("owner")
}

fn pinned(args: OpenArgs) -> Gate {
    let ms = args.times.recording.0;
    let mut gate = crate::open::OpenRequest::from(args)
        .line_raise_allowed(true)
        .open()
        .unwrap();
    enroll_machine_pq_pins(&mut gate, ms + 1);
    gate
}

fn open_disk(dir: &Path, ms: u64) -> Gate {
    let ks = Keystore::open(&dir.join("keys")).unwrap();
    pinned(rooted(StoreAt::Folder(dir.join("data")), ks, ms))
}

fn memory_gate() -> Gate {
    pinned(rooted(StoreAt::InMemory, Keystore::in_memory(), 100))
}

fn machine_plan(gate: &Gate, tag: &str, verb: Name, batch: Batch) -> CommitPlan {
    host_plan(
        CallId::of(&[b"p19-call", tag.as_bytes()]),
        verb,
        Holder::machine(gate.machine),
        vault_place(),
        batch,
    )
}

fn setting(gate: &Gate, key: &Name, value: SettingValue, ms: u64) -> CommitPlan {
    let batch = core_setting::set(
        &gate.store.snapshot(),
        &gate.tables.keys,
        key,
        SettingPlace::Vault,
        value,
    )
    .unwrap();
    let call = CallId::of(&[b"p19-set", key.as_str().as_bytes(), &ms.to_le_bytes()]);
    host_plan(
        call,
        Name::new("setting.set"),
        Holder::machine(gate.machine),
        vault_place(),
        batch,
    )
}

pub(crate) fn set_vault_setting(gate: &mut Gate, key: &Name, val: SettingValue, ms: u64) {
    let plan = setting(gate, key, val, ms);
    commit_at(gate, plan, at(ms)).expect("setting commit lands");
}

fn request(tag: &str, plan: CommitPlan, ms: u64) -> GroupWriteRequest {
    GroupWriteRequest {
        logical_write_id: Id::of(P, &[b"logical", tag.as_bytes()]),
        request_digest: Id::of(P, &[b"req", tag.as_bytes()]),
        plan,
        write_class: WriteClass::PageData,
        enqueued_at: at(ms),
        payload_commitment: None,
    }
}

pub(crate) fn page_req(
    gate: &Gate,
    tag: &str,
    key_bytes: &[u8],
    body: &[u8],
    expected: Expected,
    write_class: WriteClass,
    ms: u64,
    place: Place,
) -> GroupWriteRequest {
    let row_key = RowKey::new(core_memory::TABLE_ENTITY, key_bytes.to_vec());
    let draft = Draft::new(
        row_key.clone(),
        core_memory::KIND_CONTACT,
        place,
        body.to_vec(),
    );
    let batch = Batch::new().expect(row_key, expected).put(draft);
    let actor = Holder::machine(gate.machine);
    let call = CallId::of(&[b"p19-call", tag.as_bytes()]);

    let plan = host_plan(call, PUT, actor, place, batch);
    GroupWriteRequest {
        request_digest: Id::of(P, &[b"req", tag.as_bytes(), body]),
        write_class,
        ..request(tag, plan, ms)
    }
}

fn page(gate: &Gate, key: &str, body: &[u8], ms: u64) -> GroupWriteRequest {
    page_req(
        gate,
        key,
        key.as_bytes(),
        body,
        Expected::Absent,
        WriteClass::PageData,
        ms,
        vault_place(),
    )
}

#[track_caller]
fn queue(gate: &mut Gate, req: GroupWriteRequest) -> Moment {
    let id = req.logical_write_id;
    let outcome = gate.submit_group_write(req).unwrap();
    let SubmitOutcome::QueuedProvisional {
        persisted,
        logical_write_id,
        flush_due_at,
        ..
    } = outcome
    else {
        panic!("expected provisional write, got {outcome:?}")
    };
    assert!(!persisted);
    assert_eq!(logical_write_id, id);
    flush_due_at
}

fn queue_page(gate: &mut Gate, key: &str, body: &[u8], ms: u64) -> Id {
    let req = page(gate, key, body, ms);
    let id = req.logical_write_id;
    queue(gate, req);
    id
}

#[track_caller]
fn flush(gate: &mut Gate, ms: u64) -> GroupFlushReport {
    gate.flush_group_commit(FlushReason::WindowElapsed, at(ms))
        .unwrap()
}

#[track_caller]
fn committed(slot: &SlotCommitOutcome) -> (&Receipt, &ProofStatus) {
    assert!(slot.persisted);
    let SlotOutcomeStatus::Committed {
        receipt,
        proof_status,
        ..
    } = &slot.status
    else {
        panic!("{slot:?}")
    };
    (receipt, proof_status)
}

#[track_caller]
fn direct(gate: &mut Gate, req: GroupWriteRequest) -> SlotCommitOutcome {
    let outcome = gate.submit_group_write(req).unwrap();
    let SubmitOutcome::Committed(slot) = outcome else {
        panic!("expected direct write, got {outcome:?}")
    };
    committed(&slot);
    slot
}

#[track_caller]
fn verify(gate: &Gate, r: &Receipt, expected: MixedReceiptVerdict) {
    let opted_out = matches!(
        expected,
        MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ExplicitPolicySkip)
    );
    let actual = verify_view_receipt_proof(
        &gate.store.snapshot(),
        r,
        &gate.trusted_pin_directory(),
        gate.group_policy_history(),
        gate.standing().vault,
        opted_out,
        false,
        &|_| true,
        &|_| false,
    );
    assert_eq!(actual, expected);
    assert_eq!(actual.is_dual_verified(), !opted_out);
}

const HOT: MixedReceiptVerdict = MixedReceiptVerdict::BatchV2Dual {
    suite: ML,
    policy_revision: 1,
    all_places_here: true,
};

#[test]
fn p19_fake_clock_group_commit_cas_window_zero_opt_out_and_presence_lane() {
    let mut gate = memory_gate();
    let place = vault_place();
    let start = gate.store.snapshot().seq();
    let req = page_req(
        &gate,
        "non-page",
        b"non-page-1",
        b"direct-body",
        Expected::Absent,
        WriteClass::DeclaredBatchEligible,
        500,
        place,
    );
    let non_page = direct(&mut gate, req);
    assert!(matches!(
        non_page.status,
        SlotOutcomeStatus::Committed {
            proof_status: ProofStatus::DirectV1Signed { .. },
            batch_seq: None,
            ..
        }
    ));
    assert_eq!(gate.pending_group_writes(), 0);
    assert_eq!(gate.store.snapshot().seq(), start + 1);

    for i in 0..4u64 {
        let tag = format!("w{}", i + 1);
        let req = page(
            &gate,
            &format!("page-{tag}"),
            format!("payload-{tag}").as_bytes(),
            1_000 + 35 * i,
        );
        assert_eq!(queue(&mut gate, req), Moment(1_250));
    }
    let loser = page_req(
        &gate,
        "w1-cas-loser",
        b"page-w1",
        b"loser-payload",
        Expected::Absent,
        WriteClass::PageData,
        1_140,
        place,
    );
    let loser_id = loser.logical_write_id;
    queue(&mut gate, loser);
    assert_eq!(gate.pending_group_writes(), 5);
    assert_eq!(gate.store.snapshot().seq(), start + 1);
    assert!(gate.flush_group_commit_if_due(at(1_249)).unwrap().is_none());
    assert_eq!(gate.pending_group_writes(), 5);
    let report = gate.flush_group_commit_if_due(at(1_250)).unwrap().unwrap();
    assert_eq!(report.reason, FlushReason::WindowElapsed);
    assert_eq!(report.batch_seq, Some(1));
    assert_eq!(gate.pending_group_writes(), 0);
    let metrics = report.metrics.unwrap();
    assert_eq!(metrics.entry_count, 4);
    assert_eq!(metrics.rejected_count, 1);
    assert_eq!(metrics.signature_count, 1);
    assert_eq!(metrics.actual_commit_window_ms, 250);
    assert_eq!(metrics.queue_delays_ms, [250, 215, 180, 145]);
    let mut winners = std::collections::BTreeSet::new();
    assert_eq!(report.outcomes.len(), 5);
    for slot in &report.outcomes {
        if slot.logical_write_id == loser_id {
            assert!(!slot.persisted);
            assert!(matches!(slot.status, SlotOutcomeStatus::CasConflict { .. }));
        } else {
            let (r, status) = committed(slot);
            assert!(matches!(
                status,
                ProofStatus::GroupBatchV2HotPendingArchival {
                    batch_seq: 1,
                    tree_size: 4,
                    suite: ML,
                    policy_revision: 1,
                    ..
                }
            ));
            assert!(winners.insert(r.id));
            verify(&gate, r, HOT);
        }
    }
    assert_eq!(winners.len(), 4);
    let first = RowKey::new(core_memory::TABLE_ENTITY, b"page-w1".to_vec());
    assert_eq!(
        gate.store.snapshot().get(&first).unwrap().body,
        b"payload-w1"
    );

    let mut no_key = memory_gate();
    no_key.keystore = Keystore::in_memory();
    queue_page(&mut no_key, "page-sign-fail", b"body", 2_000);
    let seq = no_key.store.snapshot().seq();
    let err = no_key
        .flush_group_commit(FlushReason::WindowElapsed, at(2_250))
        .unwrap_err();
    assert_eq!(err.word, words::RECEIPT_SIGN_RETRYABLE);
    assert_eq!(no_key.store.snapshot().seq(), seq);
    let key = RowKey::new(core_memory::TABLE_ENTITY, b"page-sign-fail".to_vec());
    assert!(no_key.store.snapshot().get(&key).is_none());

    set_vault_setting(
        &mut gate,
        &keys::DATA_COMMIT_WINDOW_MS,
        SettingValue::Int(0),
        2_000,
    );
    let zero = page(&gate, "page-w0", b"w0-body", 2_010);
    let slot = direct(&mut gate, zero.clone());
    assert!(matches!(
        slot.status,
        SlotOutcomeStatus::Committed {
            proof_status: ProofStatus::DirectV1Signed { suite: ML },
            batch_seq: None,
            ..
        }
    ));
    verify(
        &gate,
        committed(&slot).0,
        MixedReceiptVerdict::DirectV1Dual {
            suite: ML,
            all_places_here: true,
        },
    );
    let seq = gate.store.snapshot().seq();
    assert!(matches!(
        gate.submit_group_write(zero).unwrap(),
        SubmitOutcome::AlreadyCommitted(_)
    ));
    assert_eq!(gate.store.snapshot().seq(), seq);

    set_vault_setting(
        &mut gate,
        &keys::DATA_COMMIT_WINDOW_MS,
        SettingValue::Int(250),
        2_100,
    );
    set_vault_setting(
        &mut gate,
        &keys::RECEIPT_OPT_OUT,
        SettingValue::Bool(true),
        2_110,
    );
    let opt = page(&gate, "page-opt-out", b"opt-out-body", 2_200);
    queue(&mut gate, opt.clone());
    let report = flush(&mut gate, 2_450);
    assert_eq!(report.metrics.unwrap().signature_count, 0);
    let slot = &report.outcomes[0];
    let (r, status) = committed(slot);
    assert!(matches!(
        status,
        ProofStatus::IntentionallyUnreceiptedOptOut
    ));
    assert!(matches!(
        slot.status,
        SlotOutcomeStatus::Committed {
            opted_out: true,
            ..
        }
    ));
    let sig = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, r.id.0);
    assert!(gate.store.snapshot().get(&sig).is_none());
    verify(
        &gate,
        r,
        MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ExplicitPolicySkip),
    );
    let seq = gate.store.snapshot().seq();
    assert!(
        matches!(gate.submit_group_write(opt).unwrap(),SubmitOutcome::AlreadyCommitted(rec)
        if rec.opted_out && rec.receipt.id==r.id)
    );
    assert_eq!(gate.store.snapshot().seq(), seq);
    let mut reused = page(&gate, "page-opt-out", b"different-body", 2_460);
    reused.request_digest = Id::of(P, &[b"different-digest"]);
    assert_eq!(
        gate.submit_group_write(reused).unwrap_err().word,
        crate::words::CALL_ID_REUSED
    );

    let seq = gate.store.snapshot().seq();
    let receipts = every_receipt(&gate.store.snapshot()).len();
    for i in 0..200u64 {
        gate.update_ephemeral_presence(
            format!("room-{}", i % 3),
            format!("actor-{}", i % 10),
            format!("cursor:{i}"),
            "typing".into(),
            3_000 + i,
        );
    }
    assert_eq!(gate.store.snapshot().seq(), seq);
    assert_eq!(every_receipt(&gate.store.snapshot()).len(), receipts);
    assert_eq!(gate.group_commit_telemetry().ephemeral_presence_events, 200);
    assert_eq!(gate.ephemeral_presence_count(), 30);
}

fn slh_setting(gate: &Gate, ms: u64) -> CommitPlan {
    setting(
        gate,
        &keys::RECEIPT_SUITE,
        SettingValue::Text("dual_slh_dsa".into()),
        ms,
    )
}

#[test]
fn p19_direct_commit_preserves_acts_and_slh_dsa_and_fails_closed_without_signing_key() {
    let mut gate = memory_gate();
    let place = vault_place();
    let work = Name::new("test.p19.direct_clear_work");
    let plan = machine_plan(
        &gate,
        "marker",
        Name::new("test.owe"),
        Batch::new().owe(work.clone(), b"marker-1".to_vec()),
    );
    commit_at(&mut gate, plan, at(200)).unwrap();
    let markers = gate.store.markers(&work);
    assert_eq!(markers.len(), 1);

    let person = core_people::PersonId::of(&[b"p19-direct-admitted-person"]);
    let acts = chain(&gate, vec![admit(person)], 300);
    let act_id = acts[0].id();
    let arrived_key = RowKey::new(core_memory::TABLE_ENTITY, b"direct-arrived-k".to_vec());
    let stamp = Stamp {
        who: gate.machine,
        when: Moment(290),
        basis: Id::of(P, &[b"arrived-basis"]),
        machine: gate.machine,
    };
    let arrived = Op::Put {
        key: arrived_key.clone(),
        row: Row::new(
            core_memory::KIND_CONTACT,
            place,
            stamp,
            b"arrived-body".to_vec(),
        ),
    };
    let direct_key = RowKey::new(core_memory::TABLE_ENTITY, b"direct-batch-k".to_vec());
    let owner = Holder::person(gate.folded.people.first_person().unwrap());
    let batch = Batch::new()
        .expect(direct_key.clone(), Expected::Absent)
        .put(Draft::new(
            direct_key.clone(),
            core_memory::KIND_CONTACT,
            place,
            b"direct-body".to_vec(),
        ));
    let plan = CommitPlan {
        acts,
        arrived: vec![arrived],
        clear: markers,
        ..host_plan(
            CallId::of(&[b"p19-direct-full-pipeline"]),
            Name::new("people.admit"),
            owner,
            core_vault::log::log_place(),
            batch,
        )
    };
    let slot = direct(&mut gate, request("full-pipeline", plan, 300));
    assert_eq!(committed(&slot).0.acts, [act_id]);
    assert_eq!(
        gate.folded.people.standing(&person),
        Some(core_people::Standing::In)
    );
    let view = gate.store.snapshot();
    assert_eq!(gate.folded.store_seq, view.seq());
    assert_eq!(view.get(&arrived_key).unwrap().body, b"arrived-body");
    assert!(gate.store.markers(&work).is_empty());
    assert_eq!(view.get(&direct_key).unwrap().body, b"direct-body");

    let req = request("suite", slh_setting(&gate, 400), 400);
    direct(&mut gate, req);
    assert_eq!(gate.group_commit_policy().suite, DualSlhDsa);
    assert_eq!(gate.group_commit_policy_revision(), 2);
    let req = page_req(
        &gate,
        "direct-slh-dsa",
        b"direct-slh-key",
        b"slh-payload",
        Expected::Absent,
        WriteClass::DirectOnly,
        500,
        place,
    );
    let slot = direct(&mut gate, req);
    assert!(matches!(
        slot.status,
        SlotOutcomeStatus::Committed {
            proof_status: ProofStatus::GroupBatchV2DualSlhDsa {
                leaf_index: 0,
                tree_size: 1,
                policy_revision: 2,
                ..
            },
            batch_seq: Some(_),
            leaf_index: Some(0),
            opted_out: false,
            ..
        }
    ));
    let receipt = committed(&slot).0;
    let key = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0);
    let row = gate.store.snapshot().get(&key).unwrap();
    let StoredReceiptProof::GroupBatchV2(record) = decode_stored_receipt_proof(&row.body).unwrap()
    else {
        panic!("expected group batch proof")
    };
    assert_eq!(record.batch.head.suite, SLH);
    assert_eq!(record.batch.head.policy_revision, 2);
    assert!(record.proof.authorized_openings.is_empty());
    verify(
        &gate,
        receipt,
        MixedReceiptVerdict::BatchV2Dual {
            suite: SLH,
            policy_revision: 2,
            all_places_here: true,
        },
    );

    let unpinned = rooted(StoreAt::InMemory, Keystore::in_memory(), 100)
        .open()
        .unwrap();
    let mut wiped = memory_gate();
    wiped.keystore = Keystore::in_memory();
    for (mut gate, label, ms) in [(unpinned, "unpinned", 600), (wiped, "wiped", 700)] {
        let req = page_req(
            &gate,
            label,
            label.as_bytes(),
            b"body",
            Expected::Absent,
            WriteClass::DirectOnly,
            ms,
            place,
        );
        let id = req.logical_write_id;
        let seq = gate.store.snapshot().seq();
        let key = RowKey::new(core_memory::TABLE_ENTITY, label.as_bytes());
        assert_eq!(
            gate.submit_group_write(req).unwrap_err().word,
            words::RECEIPT_SIGN_RETRYABLE
        );
        assert_eq!(gate.store.snapshot().seq(), seq);
        assert!(gate.store.snapshot().get(&key).is_none());
        assert!(gate.lookup_recovered_slot(&id).is_none());
    }
}

#[test]
fn p19_intra_batch_delete_writer_fence_and_policy_flip_cursor_integrity() {
    let mut gate = memory_gate();
    let place = vault_place();
    let key = RowKey::new(core_memory::TABLE_ENTITY, b"intra-batch-k".to_vec());
    queue_page(&mut gate, "intra-batch-k", b"created-in-slot-1", 1_000);
    let delete = Batch::new()
        .expect(key.clone(), Expected::Present)
        .delete(key.clone());
    let plan = machine_plan(
        &gate,
        "intra-delete",
        Name::new("gate.page_data.delete"),
        delete,
    );
    queue(&mut gate, request("intra-delete", plan, 1_050));
    let report = flush(&mut gate, 1_250);
    assert_eq!(report.outcomes.len(), 2);
    let view = gate.store.snapshot();
    assert!(view.get(&key).is_none());
    let receipt = committed(&report.outcomes[1]).0;
    assert!(receipt.changed.contains(&key));
    let lines = view.scan(&crate::kinds::TABLE_RECEIPT_LINE, &receipt.id.0.to_stored());
    assert!(
        lines
            .iter()
            .any(|(_, row)| row.read::<ReceiptLine>().unwrap().key == key)
    );
    let StoredReceiptProof::GroupBatchV2(proof) =
        read_stored_receipt_proof(&view, &receipt.id).unwrap()
    else {
        panic!("expected group batch proof")
    };
    assert!(!proof.proof.leaf.place_commitments.is_empty());
    verify(&gate, receipt, HOT);

    let key = RowKey::new(core_memory::TABLE_ENTITY, b"fence-order-q".to_vec());
    let id = queue_page(&mut gate, "fence-order-q", b"queued-first", 2_000);
    assert_eq!(gate.pending_group_writes(), 1);
    assert!(gate.store.snapshot().get(&key).is_none());
    let update = Batch::new()
        .expect(key.clone(), Expected::Present)
        .put(Draft::new(
            key.clone(),
            core_memory::KIND_CONTACT,
            place,
            b"ordinary-second".to_vec(),
        ));
    let plan = machine_plan(
        &gate,
        "after-queued",
        Name::new("gate.ordinary.update"),
        update,
    );
    let done = commit_at(&mut gate, plan, at(2_050)).unwrap();
    assert_eq!(gate.pending_group_writes(), 0);
    assert!(gate.lookup_recovered_slot(&id).unwrap().seq < done.committed.seq);
    assert_eq!(
        gate.store.snapshot().get(&key).unwrap().body,
        b"ordinary-second"
    );

    let old_policy = |gate: &Gate| {
        assert_eq!(gate.pending_group_writes(), 1);
        assert_eq!(gate.group_commit_policy_revision(), 1);
        assert_eq!(gate.writer.group.last_bound_suite, Some(FastPq));
    };
    queue_page(&mut gate, "flip-pending-k", b"old-policy-body", 3_000);
    old_policy(&gate);
    let keys = std::mem::replace(&mut gate.keystore, Keystore::in_memory());
    let plan = slh_setting(&gate, 3_050);
    let batch = plan.batch.clone();
    let err = commit_at(&mut gate, plan, at(3_050)).unwrap_err();
    assert_eq!(err.word, words::RECEIPT_SIGN_RETRYABLE);
    old_policy(&gate);

    // A setting received outside the local writer still has to drain the old policy first.
    let stamp = Stamp {
        who: gate.machine,
        when: Moment(3_080),
        basis: Id::of(P, &[b"raw-setting-basis"]),
        machine: gate.machine,
    };
    let proof = gate
        .writer
        .handle
        .apply_proved(Change::from_batch(batch, &stamp))
        .unwrap();
    std::sync::Arc::make_mut(&mut gate.folded).store_seq = proof.committed().seq;
    gate.writer.last = Some(proof);
    gate.sync_group_commit_policy_after_setting_change(at(3_100));
    old_policy(&gate);

    gate.keystore = keys;
    let old = gate
        .flush_group_commit(FlushReason::PolicyOrKeyChange, at(3_150))
        .unwrap();
    assert_eq!(old.outcomes.len(), 1);
    let cursor: GroupCommitCursorRow = gate
        .store
        .snapshot()
        .get(&group_cursor_key())
        .unwrap()
        .read_in_form()
        .unwrap();
    assert_eq!(cursor.policy_revision, 1);
    assert_eq!(cursor.last_suite, Some(FastPq));
    gate.sync_group_commit_policy_after_setting_change(at(3_160));
    assert_eq!(gate.group_commit_policy_revision(), 2);
    assert_eq!(gate.writer.group.last_bound_suite, Some(DualSlhDsa));
}

#[test]
fn p19_trusted_pins_reject_unpinned_keystore_keys_and_ack_plus_barrier_archival_persist() {
    let mut raw = rooted(StoreAt::InMemory, Keystore::in_memory(), 100)
        .open()
        .unwrap();
    let machine = core_machine::MachineId(raw.machine);
    let public = raw.folded.machine.record(&machine).unwrap().key;
    let keys = raw
        .keystore
        .signer_keys(&core_secret::KeyHandle(public.id()))
        .unwrap();
    assert!(keys.lattice.is_some() && keys.hash_based.is_some());
    assert!(raw.folded.vault.pins_of(&public).is_none());
    assert!(raw.folded.machine.signing_keys_of(&machine).is_none());
    assert!(
        raw.resolve_group_signing_key(&raw.store.snapshot())
            .is_none()
    );
    assert_eq!(
        raw.trusted_pin_directory().lookup(&raw.machine, &public, 1),
        receipt::PinLookup::NotPinned
    );

    raw.state_this_machines_keys(at(200)).unwrap();
    let (_, partial) = raw
        .resolve_group_signing_key(&raw.store.snapshot())
        .unwrap();
    assert!(partial.lattice.is_some() && partial.hash_based.is_none());
    let dir = raw.trusted_pin_directory();
    let receipt::PinLookup::Matched(found) = dir.lookup(&raw.machine, &public, 1) else {
        panic!("missing lattice pin")
    };
    assert!(found.lattice.is_some() && found.hash_based.is_none());
    queue_page(&mut raw, "partial-pin-k", b"body", 300);
    flush(&mut raw, 550);
    let err = raw.flush_archival_signatures(at(600)).unwrap_err();
    assert_eq!(err.word, words::RECEIPT_SIGN_RETRYABLE);

    let disk = tempfile::tempdir().unwrap();
    let ids = {
        let mut gate = open_disk(disk.path(), 1_000);
        let ids = [
            queue_page(&mut gate, "ack-k1", b"v1", 1_100),
            queue_page(&mut gate, "ack-k2", b"v2", 1_120),
        ];
        flush(&mut gate, 1_350);
        assert_eq!(gate.unacknowledged_committed_slots().len(), 2);
        for id in &ids {
            assert!(gate.acknowledge_committed_slot(id));
        }
        assert!(gate.unacknowledged_committed_slots().is_empty());
        ids
    };
    let sealed = |status: &ProofStatus| {
        assert!(
            matches!(
                status,
                ProofStatus::GroupBatchV2ArchivalSealed {
                    archival_suite: SLH,
                    ..
                }
            ),
            "{status:?}"
        );
    };
    let check = |report: &GroupFlushReport| {
        let metrics = report.metrics.as_ref().unwrap();
        assert!(report.archival_flushed >= 1);
        assert!(metrics.archival_signature_count >= 1);
        sealed(&metrics.proof_status);
        sealed(committed(&report.outcomes[0]).1);
    };
    let close_id = {
        let mut gate = open_disk(disk.path(), 2_000);
        assert!(gate.unacknowledged_committed_slots().is_empty());
        for id in ids {
            assert!(gate.lookup_recovered_slot(&id).unwrap().acknowledged);
        }
        let barrier = queue_page(&mut gate, "bar-k1", b"bar-v1", 3_000);
        check(&gate.publish_push_release_barrier(at(3_100)).unwrap());
        sealed(&gate.lookup_recovered_slot(&barrier).unwrap().proof_status);
        let id = queue_page(&mut gate, "close-k1", b"close-v1", 4_000);
        let report = gate.orderly_close_group_commit(at(4_100)).unwrap();
        check(&report);
        assert_eq!(report.archival_flushed, 1);
        assert_eq!(report.metrics.unwrap().archival_signature_count, 1);
        id
    };
    let gate = open_disk(disk.path(), 5_000);
    sealed(&gate.lookup_recovered_slot(&close_id).unwrap().proof_status);
    assert_eq!(gate.pending_archival_batches(), 0);
}

#[test]
fn group_commit_restores_pending_on_failure_and_prune_rejects_unread_fault() {
    use core_rows::store::words::{BLOB_MISSING, DAMAGED};

    fn fixture(ms: u64) -> (tempfile::TempDir, Gate) {
        let dir = tempfile::tempdir().unwrap();
        let mut gate = open_disk(dir.path(), ms);
        gate.writer.handle.compact().unwrap();
        (dir, gate)
    }

    fn pages(dir: &tempfile::TempDir, gate: &mut Gate) -> Vec<PathBuf> {
        let files = || {
            std::fs::read_dir(dir.path().join("data"))
                .unwrap()
                .map(|entry| entry.unwrap())
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_str()
                        .unwrap()
                        .starts_with("oneiron.pages.")
                })
                .map(|entry| entry.path())
                .collect::<std::collections::BTreeSet<_>>()
        };
        let before = files();
        gate.writer.handle.compact().unwrap();
        let added: Vec<_> = files().difference(&before).cloned().collect();
        assert!(!added.is_empty(), "compaction wrote no page file");
        added
    }

    // Keep the header and index readable so the failure occurs on a page read.
    fn corrupt_all_pages(path: &Path) -> Vec<u8> {
        let orig = std::fs::read(path).expect("read page file");
        let mut bytes = orig.clone();
        let head_len = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
        let index_at = u64::from_le_bytes(bytes[28..36].try_into().unwrap()) as usize;
        let start = 44 + head_len;
        assert!(index_at > start, "page file holds at least one page byte");
        for b in &mut bytes[start..index_at] {
            *b ^= 0x55;
        }
        std::fs::write(path, &bytes).expect("write corrupted page file");
        orig
    }
    fn seed(gate: &mut Gate, ms: u64, draft: Draft) {
        let stamp = Stamp {
            who: gate.machine,
            when: Moment(ms),
            basis: Id::of(P, &[b"seed", &ms.to_le_bytes()]),
            machine: gate.machine,
        };
        let change = Change::from_batch(Batch::new().put(draft), &stamp);
        let proof = gate.writer.handle.apply_proved(change).unwrap();
        std::sync::Arc::make_mut(&mut gate.folded).store_seq = proof.committed().seq;
    }

    fn probe(gate: &mut Gate, ms: u64) -> RowKey {
        let key = RowKey::new(core_memory::TABLE_ENTITY, b"unread-probe".to_vec());
        seed(
            gate,
            ms,
            Draft::new(
                key.clone(),
                core_memory::KIND_CONTACT,
                vault_place(),
                b"probe".to_vec(),
            ),
        );
        key
    }

    fn failed_flush(gate: &mut Gate, ms: u64, expected: Name, ids: &[Id]) {
        let bytes = gate.writer.group.pending_bytes;
        assert!(bytes > 0);
        assert_eq!(gate.pending_group_writes(), ids.len());
        let err = gate
            .flush_group_commit(FlushReason::WindowElapsed, at(ms))
            .unwrap_err();
        assert_eq!(err.word, expected);
        assert_eq!(gate.pending_group_writes(), ids.len());
        assert_eq!(gate.writer.group.pending_bytes, bytes);
        assert_eq!(gate.group_commit_telemetry().queued_entries, ids.len());
        assert_eq!(gate.group_commit_telemetry().queued_bytes, bytes);
        let retained: Vec<_> = gate
            .writer
            .group
            .pending
            .iter()
            .map(|q| q.req.logical_write_id)
            .collect();
        assert_eq!(retained, ids);
    }

    fn retry(gate: &mut Gate, ms: u64, ids: &[Id]) -> GroupFlushReport {
        let report = flush(gate, ms);
        assert!(report.committed_seq.is_some());
        assert_eq!(gate.pending_group_writes(), 0);
        assert_eq!(gate.writer.group.pending_bytes, 0);
        for id in ids {
            assert!(gate.lookup_recovered_slot(id).is_some());
        }
        report
    }

    {
        let (dir, mut gate) = fixture(1_000);
        let key = probe(&mut gate, 1_010);
        let files = pages(&dir, &mut gate);
        let saved: Vec<_> = files.iter().map(|path| corrupt_all_pages(path)).collect();
        let ids = [
            queue_page(&mut gate, "restore-k1", b"v1", 1_100),
            queue_page(&mut gate, "restore-k2", b"v2", 1_120),
        ];
        assert!(gate.store.snapshot().get(&key).is_none());
        assert!(gate.store.unread_so_far() > gate.unread_asked);
        failed_flush(&mut gate, 1_400, DAMAGED, &ids);
        for (path, original) in files.iter().zip(saved) {
            std::fs::write(path, original).unwrap();
        }
        assert_eq!(retry(&mut gate, 1_450, &ids).batch_seq, Some(1));

        let bytes = b"pending-retry-blob-payload";
        let hash = core_rows::store::BlobHash::of(bytes);
        let key = RowKey::new(core_memory::TABLE_ENTITY, b"apply-blob-k1".to_vec());
        let mut req = page(&gate, "apply-blob-k1", b"blob-body", 1_600);
        let id = req.logical_write_id;
        req.plan.batch = req.plan.batch.use_blob(key, hash);
        queue(&mut gate, req);
        assert_eq!(gate.store.unread_so_far(), gate.unread_asked);
        failed_flush(&mut gate, 1_900, BLOB_MISSING, &[id]);
        assert_eq!(gate.writer.handle.stage_blob(bytes).unwrap(), hash);
        retry(&mut gate, 1_950, &[id]);
    }
    {
        let (dir, mut gate) = fixture(2_000);
        let cursor = GroupCommitCursorRow {
            term_or_cut: gate.writer.group.term_or_cut,
            next_batch_seq: gate.writer.group.next_batch_seq,
            policy_revision: gate.writer.group.policy_revision,
            epochs: gate.export_policy_epochs(),
            compacted_proof_horizon: None,
            pending_archival_heads: vec![],
            last_suite: None,
        };
        let local = |key, body| Draft::new(key, crate::kinds::KIND_LOCAL, vault_place(), body);
        seed(
            &mut gate,
            2_010,
            local(
                group_cursor_key(),
                core_rows::form::encode(&cursor).unwrap(),
            ),
        );
        for path in pages(&dir, &mut gate) {
            corrupt_all_pages(&path);
        }
        let key = RowKey::new(
            crate::kinds::TABLE_LOCAL,
            b"apply-damaged-local-k1".to_vec(),
        );
        let batch = Batch::new()
            .expect(key.clone(), Expected::Absent)
            .put(local(key, b"body".to_vec()));
        let plan = machine_plan(&gate, "restore-apply-damaged", PUT, batch);
        let req = request("restore-apply-damaged", plan, 2_100);
        let id = req.logical_write_id;
        queue(&mut gate, req);
        assert_eq!(gate.store.unread_so_far(), gate.unread_asked);
        failed_flush(&mut gate, 2_400, DAMAGED, &[id]);
    }

    let retention = |gate: &mut Gate, ms| {
        set_vault_setting(
            gate,
            &keys::RECEIPT_RETENTION,
            SettingValue::Text(crate::tables::RECEIPT_RETENTION_EXPLICIT_UNAVAILABLE.into()),
            ms,
        )
    };
    let failed_prune = |gate: &mut Gate, seq, ms, id| {
        let err = gate
            .compact_group_proofs_under_policy(seq + 1, at(ms))
            .unwrap_err();
        assert_eq!(err.word, DAMAGED);
        assert!(gate.writer.group.compacted_proof_horizon.is_none());
        assert!(gate.writer.group.unavailable_proofs.is_empty());
        assert!(!matches!(
            gate.lookup_recovered_slot(&id).unwrap().proof_status,
            ProofStatus::ExplicitlyUnavailable { .. }
        ));
    };
    {
        let (dir, mut gate) = fixture(3_000);
        let id = queue_page(&mut gate, "prune-fault-k1", b"v1", 3_100);
        let seq = flush(&mut gate, 3_400).committed_seq.unwrap();
        let files = pages(&dir, &mut gate);
        retention(&mut gate, 3_450);
        gate.writer.handle.hold_pages_under(Some(0));
        for path in files {
            corrupt_all_pages(&path);
        }
        assert_eq!(gate.store.unread_so_far(), gate.unread_asked);
        failed_prune(&mut gate, seq, 3_500, id);
    }
    {
        let (dir, mut gate) = fixture(4_000);
        let key = probe(&mut gate, 4_060);
        let files = pages(&dir, &mut gate);
        retention(&mut gate, 4_080);
        let id = queue_page(&mut gate, "prune-unread-k2", b"v2", 4_100);
        let seq = flush(&mut gate, 4_400).committed_seq.unwrap();
        let rec = gate.lookup_recovered_slot(&id).unwrap();
        let sig = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, rec.receipt.id.0);
        assert!(gate.store.snapshot().get(&sig).is_some());
        gate.writer.handle.hold_pages_under(Some(0));
        for path in files {
            corrupt_all_pages(&path);
        }
        assert!(gate.store.snapshot().get(&key).is_none());
        assert!(gate.store.unread_so_far() > gate.unread_asked);
        failed_prune(&mut gate, seq, 4_500, id);
        assert_eq!(gate.store.snapshot().seq(), seq);
        assert!(gate.store.snapshot().get(&sig).is_some());
    }
}

const T0: u64 = 1_000;
const T1: u64 = 1_250;

struct Pages {
    gate: Gate,
    kind: core_rows::store::KindDecl,
}

impl Pages {
    fn new() -> Self {
        let mut gate = memory_gate();
        let page_kind = core_rows::store::KindDecl::new(
            Name::new("notes.page"),
            core_memory::TABLE_ENTITY,
            core_rows::store::Shape::Entity {
                document: Some(core_rows::store::DocumentForm::Text),
            },
        );
        let mut builder = core_base::register::RegisterBuilder::new(gate.tables.kinds.list());
        for d in gate.tables.kinds.iter() {
            builder
                .declare(&d.owner, d.name.clone(), d.what.clone())
                .expect("copy existing kind");
        }
        builder
            .declare(
                &Name::new("notes"),
                page_kind.name.clone(),
                page_kind.clone(),
            )
            .expect("declare notes.page kind");
        std::sync::Arc::make_mut(&mut gate.tables).kinds = builder.close();
        gate.writer
            .handle
            .set_kinds(&gate.tables.kinds)
            .expect("update store kinds");
        gate.refresh_read_handle();

        Self {
            gate,
            kind: page_kind,
        }
    }

    fn writer(&self, ms: u64) -> WriteContext {
        WriteContext {
            writer: Writer {
                id: self.gate.machine,
                class: WriterClass::Human,
            },
            at: Moment(ms),
        }
    }

    fn new_document(&self, origin: &str, text: &str, ms: u64) -> (core_memory::EntityId, Batch) {
        let new = NewEntity {
            origin: origin.as_bytes().to_vec(),
            place: vault_place(),
            label: "note".into(),
            fields: Default::default(),
            level: core_rows::scope::level::PUBLIC,
            document: Some(text.into()),
            source: Source::UserStated,
            written_from: vec![],
        };
        core_memory::put_entity_with_document(
            &self.gate.store.snapshot(),
            &|_| true,
            &self.kind,
            &self.writer(ms),
            new,
        )
        .unwrap()
    }

    fn first_edit(
        &mut self,
        origin: &str,
        text: &str,
        insert: &str,
    ) -> (core_memory::EntityId, Batch) {
        let (entity, batch) = self.new_document(origin, text, 500);
        let plan = machine_plan(&self.gate, origin, PUT, batch);
        commit_at(&mut self.gate, plan, at(500)).unwrap();
        let change = core_memory::DocumentChange {
            offset: 5,
            remove: 0,
            insert: insert.into(),
            source: Source::UserStated,
            written_from: vec![],
        };
        let edit = core_memory::edit_document(
            &self.gate.store.snapshot(),
            &self.kind,
            &self.writer(T0),
            entity,
            change,
        )
        .unwrap();
        (entity, edit)
    }

    fn land<const N: usize>(
        &mut self,
        entity: core_memory::EntityId,
        start: u64,
        batches: [(&str, Batch); N],
    ) {
        for (index, (tag, batch)) in batches.into_iter().enumerate() {
            let plan = machine_plan(&self.gate, tag, PUT, batch);
            queue(
                &mut self.gate,
                request(tag, plan, start + 20 * index as u64),
            );
        }
        let report = flush(&mut self.gate, start + 250);
        assert_eq!(report.outcomes.len(), N);
        for slot in &report.outcomes {
            let receipt = committed(slot).0;
            assert!(!receipt.changed.contains(&doc_head_key(entity)));
        }
    }

    fn head(&self, entity: core_memory::EntityId) -> DocumentHeadSummary {
        self.gate
            .store
            .snapshot()
            .get(&doc_head_key(entity))
            .unwrap()
            .read()
            .unwrap()
    }

    fn view(&self, name: &str, ms: u64, window: Window) -> crate::view::NarrowedView {
        let caller = crate::view::Reader::Value(core_rows::scope::ScopeValue {
            reader: Id::of(P, &[b"doc-reader", name.as_bytes()]),
            at: Moment(ms),
            sights: vec![core_rows::scope::Sight {
                place: vault_place(),
                window,
                floor: core_rows::scope::level::PUBLIC,
            }],
        });
        crate::view::NarrowedView::new(
            &self.gate.read_state(at(ms)),
            crate::view::BodyOf::Pack(Name::new("notes")),
            caller,
            vec![],
        )
    }

    fn read(
        &self,
        entity: core_memory::EntityId,
        name: &str,
        ms: u64,
        window: Window,
    ) -> (
        Option<core_rows::document::Version>,
        Option<(Moment, Id)>,
        bool,
    ) {
        use core_memory::text_ops::{document_edited_scanned, head_edited_scanned};
        let snap = self.gate.store.snapshot();
        let view = || self.view(name, ms, window);
        let raw = view();
        let prefix = entity.0.to_stored();
        let rows = raw.scan(&TABLE_DOCUMENT, &prefix);
        let expected = if raw.get(&core_memory::entity_key(entity)).is_some()
            && rows.len() == snap.scan(&TABLE_DOCUMENT, &prefix).len()
        {
            head_edited_scanned(&raw, entity, Some(rows))
        } else {
            (None, None)
        };
        let fast = view();
        let actual = fast.memory().head_edited(&snap, entity);
        assert_eq!(actual, expected);
        assert!(
            fast.served()
                .iter()
                .any(|r| r.key == core_memory::entity_key(entity))
        );
        let scanned = fast.served().iter().any(|r| r.key.table == TABLE_DOCUMENT);
        let edited = view().memory().document_edited(&snap, entity);
        assert_eq!(edited, expected.1);
        assert_eq!(edited, document_edited_scanned(&view(), entity, None));
        (actual.0, actual.1, scanned)
    }
}

fn until(ms: u64) -> Window {
    Window {
        from: Some(Moment(0)),
        until: Some(Moment(ms)),
    }
}

#[test]
fn group_commit_document_head_recomputes_stamp_from_t0_to_t1_matching_full_scan() {
    let mut pages = Pages::new();
    let (entity, batch) = pages.first_edit("doc-t0-t1", "alpha", " beta");
    let queued = batch
        .wants
        .iter()
        .find_map(|w| match w {
            Want::Put(d) if d.key == doc_head_key(entity) && d.kind == TABLE_DOC_HEAD => {
                postcard::from_bytes::<DocumentHeadSummary>(&d.body).ok()
            }
            _ => None,
        })
        .unwrap();
    let machine = pages.gate.machine;
    assert_eq!(queued.max_when, Moment(T0));
    assert_eq!(queued.edited, Some((Moment(T0), machine)));
    pages.land(entity, T0, [("edit-t0-t1", batch)]);
    let head = pages.head(entity);
    assert!(head.uniform_plain);
    assert_eq!(head.doc_row_count, 2);
    assert_eq!(head.min_when, Moment(500));
    assert_eq!(head.max_when, Moment(T1));
    assert_eq!(head.edited, Some((Moment(T1), machine)));
    assert!(head.version.is_some());
    let (version, edited, scanned) = pages.read(entity, "unbounded", T1, Window::ALWAYS);
    assert_eq!((version, edited), (head.version, head.edited));
    assert!(
        !scanned,
        "a finalized head must avoid scanning document rows"
    );
}

#[test]
fn group_commit_document_head_window_sight_boundary_fails_closed() {
    let mut pages = Pages::new();
    let (entity, batch) = pages.first_edit("doc-window", "alpha", " secret-after-window");
    pages.land(entity, T0, [("edit-window-boundary", batch)]);
    let head = pages.head(entity);
    assert_eq!(head.max_when, Moment(T1));
    let snap = pages.gate.store.snapshot();
    let prefix = entity.0.to_stored();
    let mut times: Vec<_> = snap
        .scan(&TABLE_DOCUMENT, &prefix)
        .into_iter()
        .map(|(_, r)| r.stamp.when)
        .collect();
    times.sort();
    assert_eq!(times, [Moment(500), Moment(T1)]);
    let cut = pages.view("cut", T1, until(T0 + 1));
    assert!(cut.get(&core_memory::entity_key(entity)).is_some());
    assert!(cut.scan(&TABLE_DOCUMENT, &prefix).is_empty());
    for end in [T0 + 1, T1] {
        let (version, edited, _) = pages.read(entity, "cut", T1, until(end));
        assert_eq!((version, edited), (None, None));
    }
    let (version, edited, _) = pages.read(entity, "full", T1, until(T1 + 1));
    assert_eq!(
        (version, edited),
        (head.version, Some((Moment(T1), pages.gate.machine)))
    );
}

#[test]
fn group_commit_document_head_unindexed_touch_deletes_prior_and_same_batch_head() {
    use core_memory::lineage::{Lineage, SealCause, lineage_draft};

    let mut pages = Pages::new();
    let (prior, mut batch) = pages.first_edit("doc-prior", "start", " more");
    let key = doc_head_key(prior);
    assert!(pages.gate.store.snapshot().get(&key).is_some());
    batch.wants.retain(|w| match w {
        Want::Put(d) => d.key.table != TABLE_DOC_HEAD,
        Want::Delete(k) => k.table != TABLE_DOC_HEAD,
        Want::Owe { .. } => true,
    });
    pages.land(prior, T0, [("unindexed-prior", batch)]);
    assert!(pages.gate.store.snapshot().get(&key).is_none());
    let (_, edited, scanned) = pages.read(prior, "all-a", T1, Window::ALWAYS);
    assert_eq!(edited, Some((Moment(T1), pages.gate.machine)));
    assert!(scanned, "an unindexed edit must use the full scan");
    let (version, edited, _) = pages.read(prior, "cut-a", T1, until(T0 + 1));
    assert_eq!((version, edited), (None, None));

    let (same, first) = pages.new_document("doc-same-batch", "fresh", 2_000);
    let key = doc_head_key(same);
    assert!(pages.gate.store.snapshot().get(&key).is_none());
    assert!(
        first
            .wants
            .iter()
            .any(|w| matches!(w,Want::Put(d) if d.key==key))
    );
    let row = first
        .wants
        .iter()
        .find_map(|w| match w {
            Want::Put(d) if d.key.table == TABLE_DOCUMENT => Some(&d.key),
            _ => None,
        })
        .unwrap();
    let seal = Lineage {
        sealed: Some(SealCause::SourceErased),
        ..Default::default()
    };
    let second = Batch::new().put(lineage_draft(row, vault_place(), &seal));
    pages.land(
        same,
        2_000,
        [("same-batch-slot1", first), ("same-batch-slot2", second)],
    );
    assert!(pages.gate.store.snapshot().get(&key).is_none());
    let (version, edited, _) = pages.read(same, "all-b", 2_250, Window::ALWAYS);
    assert_eq!((version, edited), (None, None));
}

use crate::Gate;
use crate::receive::tests::{
    fixture, id, me, pair_on_disk, pair_on_disk_with_keys, put_memo, put_note, t, world, write,
};
use core_base::register::Name;
use core_grant::Reach;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Change, Draft, RowKey, Stamp};
use std::collections::BTreeSet;
use std::path::Path;

use super::Outgoing;
use crate::commit::{
    AuthorizedPlaceOpening, FlushReason, GroupWriteRequest, MixedReceiptVerdict,
    PendingProofReason, PlaceOpening, ReceiptLine, ReplicaProofAvailability, ReplicaProofPackage,
    SlotOutcomeStatus, StoredReceiptProof, TABLE_RECEIPT_PLACE_OPENING, TABLE_RECEIPT_SIGNATURE,
    UnreceiptedReason, WriteClass, commit_at, decode_stored_receipt_proof,
    encode_stored_receipt_proof,
    p19_tests::{enroll_machine_pq_pins, page_req, set_vault_setting},
    read_receipt, read_stored_receipt_proof, receipt_as_seen, scrub_erased_receipt_openings,
    verify_view_receipt_proof,
};
use crate::kinds::{
    TABLE_RECEIPT, TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, TABLE_RECEIPT_OF_ARRIVAL,
};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tables::keys;
use crate::types::{ActHeader, CallId, CommitPlan, Origin, Receipt, ReceiptEnd};
use crate::view::Reader;
use core_decls::grant::{GrantKind, Holder};
use core_decls::setting::Value as SettingValue;
use core_machine::MachineId;
use core_rows::scope::{Axis, Place, ScopeValue, Sight, Window};
use core_rows::store::{Expected, Op, View};
use core_secret::DualSuite::{Ed25519MlDsa87, Ed25519SlhDsa};

fn page(
    gate: &Gate,
    tag: &str,
    key: &[u8],
    body: &[u8],
    place: Place,
    ms: u64,
) -> GroupWriteRequest {
    page_req(
        gate,
        tag,
        key,
        body,
        Expected::Absent,
        WriteClass::PageData,
        ms,
        place,
    )
}

fn add_page(batch: Batch, key: &RowKey, at: Place, body: &[u8]) -> Batch {
    batch.expect(key.clone(), Expected::Absent).put(Draft::new(
        key.clone(),
        core_memory::KIND_CONTACT,
        at,
        body.to_vec(),
    ))
}

fn queued(gate: &mut Gate, req: GroupWriteRequest) {
    let status = gate.submit_group_write(req).unwrap();
    assert!(
        matches!(
            status,
            crate::commit::SubmitOutcome::QueuedProvisional {
                persisted: false,
                ..
            }
        ),
        "{status:?}"
    );
}

fn committed(status: &SlotOutcomeStatus) -> Receipt {
    match status {
        SlotOutcomeStatus::Committed { receipt, .. } => receipt.clone(),
        other => panic!("expected a committed slot, got {other:?}"),
    }
}

fn local_plan(gate: &Gate, verb: Name, place: Place, end: ReceiptEnd, batch: Batch) -> CommitPlan {
    let actor = Holder::machine(gate.machine);
    CommitPlan {
        header: ActHeader {
            call: CallId::of(&[verb.as_str().as_bytes()]),
            verb,
            actor,
            for_whom: actor,
            place,
            origin: Origin::Host,
            under: Vec::new(),
            proved: None,
        },
        end,
        word: None,
        acts: Vec::new(),
        arrived: Vec::new(),
        batch,
        clear: Vec::new(),
        keep_answer: None,
    }
}

// Reproduce on-disk layouts older builds could write, retaining the original stamp.
fn change_stored_row(gate: &mut Gate, op: Op) {
    let committed = gate
        .writer
        .handle
        .apply(Change {
            expects: Vec::new(),
            ops: vec![op],
        })
        .unwrap();
    std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;
}

fn package(
    gate: &Gate,
    peer: MachineId,
    receipt: &Receipt,
    ms: u64,
) -> Option<ReplicaProofPackage> {
    gate.outgoing(peer, t(ms), None, None)
        .unwrap()
        .replica_proof_package(gate, &receipt.id)
}

fn check_projection(
    gate: &Gate,
    pkg: &ReplicaProofPackage,
    at: Place,
    key: &RowKey,
    admits: &dyn Fn(&Place) -> bool,
) {
    assert_eq!(pkg.receipt.changed, std::slice::from_ref(key));
    let ReplicaProofAvailability::Available {
        authorized_openings,
        travelling_lines,
        ..
    } = &pkg.availability
    else {
        panic!("unavailable projection: {:?}", pkg.availability)
    };
    assert_eq!(authorized_openings.len(), 1);
    assert_eq!(authorized_openings[0].place, at);
    assert_eq!(travelling_lines.len(), 1);
    assert_eq!(travelling_lines[0].0, at);
    assert_eq!(&travelling_lines[0].1.key, key);
    let pins = gate.trusted_pin_directory();
    assert_eq!(
        Outgoing::verify_replica_proof_package(pkg, &pins, gate.group_policy_history(), admits),
        MixedReceiptVerdict::BatchV2Dual {
            suite: Ed25519MlDsa87,
            policy_revision: 1,
            all_places_here: false
        }
    );
}

fn page_files(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with("oneiron.pages."))
        .collect()
}

fn compact_new_files(dir: &Path, gate: &mut Gate) -> Vec<String> {
    let before = page_files(dir);
    gate.writer.handle.compact().unwrap();
    let after = page_files(dir);
    let added: Vec<String> = after.difference(&before).cloned().collect();
    assert!(!added.is_empty(), "compaction wrote a new page file");
    added
}

/// Corrupts every page payload byte in `path` while leaving front, head and index intact so
/// the open file stays valid and every page read from it fails with `store.damaged`.
fn corrupt_all_pages(path: &Path) {
    let mut bytes = std::fs::read(path).unwrap();
    let head_len = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
    let index_at = u64::from_le_bytes(bytes[28..36].try_into().unwrap()) as usize;
    let start = 44 + head_len;
    assert!(index_at > start, "page file holds at least one page byte");
    for b in &mut bytes[start..index_at] {
        *b ^= 0x55;
    }
    std::fs::write(path, &bytes).unwrap();
}

#[test]
fn paged_lots_resume_halfway_and_match_the_whole_hand_over() {
    let mut f = fixture(true, Reach::Vault);
    let peer = me(&f.b);
    let table = put_note(&mut f.a, &f.o, "first", "w1", "first", 40).table;
    let mut batch = Batch::new();
    for n in 0..3072u32 {
        let key = RowKey::new(table.clone(), n.to_be_bytes().to_vec());
        batch = batch.put(Draft::of(key, table.clone(), world("w1"), &n));
    }
    write(&mut f.a, &f.o, "notes for paging", batch, 41);
    let at = t(50);
    let all = f.a.units_owed(peer, at, None, None);
    assert!(all.units.len() >= 3072);
    let mut start = None;
    let mut cut =
        f.a.outgoing_with_start(peer, at, None, None, Some(|seq| start = Some(seq)))
            .unwrap();
    assert_eq!(start, Some(cut.commit()));
    assert_eq!(cut.pass().looked(), 0);
    let mut got = cut.next_lot(&f.a, at, 47, 1).unwrap();
    assert_eq!(got.len(), 1);
    let halfway = all.units.len() / 2;
    while got.len() < halfway {
        let limit = 47.min(halfway - got.len());
        let before = cut.pass().looked();
        let lot = cut.next_lot(&f.a, at, limit, 8192).unwrap();
        assert!(lot.len() <= limit);
        assert!(lot.len() <= 1 || lot.iter().map(Vec::len).sum::<usize>() <= 8192);
        assert!(cut.pass().looked() - before <= limit);
        assert!(!cut.finished());
        got.extend(lot);
    }
    let saved = postcard::to_allocvec(&cut.cursor().unwrap()).unwrap();
    let seq = cut.commit();
    drop(cut);
    put_note(&mut f.a, &f.o, "later", "w1", "next pass", 51);
    let at = t(52);
    let mut cut =
        f.a.outgoing_from_cursor(peer, at, postcard::from_bytes(&saved).unwrap())
            .unwrap();
    assert_eq!(cut.commit(), seq);
    let view = f.a.outgoing_view(peer, at).unwrap();
    let got = std::thread::spawn(move || {
        while !cut.finished() {
            let lot = cut.next_lot_on_view(&view, at, 31, 4096).unwrap();
            assert!(lot.len() <= 31);
            assert!(lot.len() <= 1 || lot.iter().map(Vec::len).sum::<usize>() <= 4096);
            got.extend(lot);
        }
        got
    })
    .join()
    .unwrap();
    assert_eq!(got.len(), all.units.len());
    for (index, (paged, whole)) in got.iter().zip(&all.units).enumerate() {
        assert_eq!(paged, whole, "unit {index}");
    }
}

#[test]
fn a_fresh_join_commits_settings_before_gathering_entity_bytes() {
    use crate::receive::tests::{decoded, raw};
    use crate::tables::keys::LARGE_BYTES_ACT_MAX;
    use core_memory::{EntityBody, KIND_CONTACT, contact_id, entity_draft, entity_key};
    use core_replica::Unit;

    let mut f = fixture(true, Reach::Vault);
    let peer = me(&f.b);
    let default = core_setting::accept_default(
        &f.a.store.snapshot(),
        &f.a.tables.keys,
        &LARGE_BYTES_ACT_MAX,
        core_decls::setting::Value::Int(4096),
    )
    .unwrap();
    let entity = contact_id(b"fresh join");
    let key = entity_key(entity);
    let draft = entity_draft(entity, world("w1"), &EntityBody::new(KIND_CONTACT, "new"));
    let hash = crate::commit::stage_blob(&mut f.a, b"larger than one byte").unwrap();
    write(
        &mut f.a,
        &f.o,
        "contact",
        default.put(draft).use_blob(key.clone(), hash),
        40,
    );
    crate::commit::unstage_blob(&mut f.a, &hash);
    let at = t(50);
    let mut cut = f.a.outgoing(peer, at, None, None).unwrap();
    let mut wire = Vec::new();
    while !cut.finished() {
        wire.extend(cut.next_lot(&f.a, at, 11, 8192).unwrap());
    }
    let units = decoded(&wire);
    let setting = core_setting::default_row_key(&LARGE_BYTES_ACT_MAX);
    let limit = units
        .iter()
        .position(|u| matches!(u, Unit::Row(c) if c.key == setting))
        .unwrap();
    let data = units
        .iter()
        .position(|u| matches!(u, Unit::Row(c) if c.key == key && !c.uses.is_empty()))
        .unwrap();
    assert!(limit < data);
    assert!(
        !units[data..]
            .iter()
            .any(|u| matches!(u, Unit::Row(c) if super::SETTING_TABLES.contains(&c.key.table)))
    );
    // Even an out-of-order batch must take the acts and commit the setting rows first.
    let early = wire.remove(data);
    wire.insert(0, early);
    let report =
        f.b.receive_asking(me(&f.a), wire, at, &mut |ask| f.a.piece_for(peer, ask, at));
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(report.waiting, 0);
    assert_eq!(
        crate::tick::bound_in_force(&f.b, &LARGE_BYTES_ACT_MAX).unwrap(),
        Some(4096)
    );
    assert_eq!(raw(&f.b, &key), raw(&f.a, &key));
    assert_eq!(f.b.store.snapshot().blobs_of_row(&key), vec![hash]);
}

#[test]
fn marks_skip_live_rows_but_only_a_changed_admission_stops_the_full_pass() {
    use crate::receive::tests::decoded;
    use core_replica::Unit;

    let mut f = fixture(true, Reach::Vault);
    let peer = me(&f.b);
    let erased = put_memo(&mut f.a, &f.o, "old", "erased", Vec::new(), 40);
    let deleted = put_note(&mut f.a, &f.o, "delete", "w1", "deleted", 41);
    let kept = put_note(&mut f.a, &f.o, "keep", "w1", "kept", 42);
    let mut cut = f.a.outgoing(peer, t(50), None, None).unwrap();
    let base = (cut.commit(), cut.wants());
    assert_eq!(cut.next_part(&f.a, t(50), 1).unwrap().len(), 1);
    let (_, batch) =
        core_memory::erase_begin(&f.a.store.snapshot(), &f.o.writes(51), &erased).unwrap();
    write(&mut f.a, &f.o, "erase", batch, 51);
    let batch = core_replica::mark_delete(&f.a.store.snapshot(), &deleted, Moment(52)).unwrap();
    write(&mut f.a, &f.o, "delete", batch, 52);
    let mut tail = Vec::new();
    while !cut.finished() {
        tail.extend(cut.next_part(&f.a, t(53), 13).unwrap());
    }
    let sent = decoded(&tail);
    assert!(
        !sent
            .iter()
            .any(|u| matches!(u, Unit::Row(c) if c.key == erased || c.key == deleted))
    );
    assert!(
        sent.iter()
            .any(|u| matches!(u, Unit::Row(c) if c.key == kept))
    );
    let mut feed = f.a.outgoing(peer, t(54), Some(base), None).unwrap();
    assert!(feed.cursor().is_none());
    let changes = decoded(&feed.next_lot(&f.a, t(54), usize::MAX, usize::MAX).unwrap());
    assert!(
        changes
            .iter()
            .any(|u| matches!(u, Unit::EraseMark(m) if m.marked().as_ref() == Some(&erased)))
    );
    assert!(
        changes
            .iter()
            .any(|u| matches!(u, Unit::DeleteMark(m) if m.marked().as_ref() == Some(&deleted)))
    );

    let mut cut = f.a.outgoing(peer, t(55), None, None).unwrap();
    cut.next_part(&f.a, t(55), 1).unwrap();
    let cursor = cut.cursor().unwrap();
    let change = core_setting::set(
        &f.a.store.snapshot(),
        &f.a.tables.keys,
        &core_machine::KEY_RESIDENCE,
        core_setting::SettingPlace::Machine(peer.0),
        core_machine::ResidenceLevel::Shallow.value(),
    )
    .unwrap();
    write(&mut f.a, &f.o, "change residence", change, 56);
    assert!(cut.next_lot(&f.a, t(57), 10, 8192).is_none());
    let resumed = f.a.outgoing_from_cursor(peer, t(57), cursor).unwrap();
    assert_ne!(resumed.wants(), base.1);
    assert_eq!(
        resumed.cursor(),
        f.a.outgoing(peer, t(57), None, None).unwrap().cursor()
    );
}

#[test]
fn a_hand_over_with_an_unreadable_mark_page_sends_no_row_past_it() {
    // The same fault can arise in the feed or after pruning it, in the mark table.
    for pruned in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (o, mut a, peer) = pair_on_disk(dir.path());
        let _m1 = put_memo(&mut a, &o, "m1", "alpha", Vec::new(), 40);
        let m2 = put_memo(&mut a, &o, "m2", "bravo", Vec::new(), 41);
        let _m3 = put_memo(&mut a, &o, "m3", "charlie", Vec::new(), 42);
        let _ = compact_new_files(dir.path(), &mut a);

        let mut cut = a.outgoing(peer, t(100), None, None).unwrap();
        assert!(cut.next_part(&a, t(100), 1).is_some());
        assert!(!cut.finished());
        let checked_before = cut.checked;

        let (_, batch) =
            core_memory::erase_begin(&a.store.snapshot(), &o.writes(110), &m2).unwrap();
        write(&mut a, &o, "erase m2", batch, 110);
        let mark_files = compact_new_files(dir.path(), &mut a);

        if pruned {
            a.writer.handle.prune_feed(Moment(1_000_000), 0).unwrap();
        }
        assert_eq!(a.store.feed_pruned_through() > cut.checked, pruned);
        for file in mark_files {
            corrupt_all_pages(&dir.path().join(file));
        }
        assert!(!cut.still_allowed(&a, t(111)));
        assert_eq!(cut.checked, checked_before);
        assert!(cut.next_part(&a, t(111), 64).is_none());
    }

    // A fault on the pinned snapshot must abandon the pass before firing its start callback.
    let dir = tempfile::tempdir().unwrap();
    let (o, mut a, peer) = pair_on_disk(dir.path());
    let before_notes = a.outgoing(peer, t(35), None, None).unwrap();
    let base = Some((before_notes.commit(), before_notes.wants()));

    for i in 0..4u64 {
        put_note(
            &mut a,
            &o,
            &format!("n{i}"),
            "w1",
            &format!("body-{i}"),
            40 + i,
        );
    }
    let notes_files = compact_new_files(dir.path(), &mut a);

    let mut cut = a.outgoing(peer, t(100), None, None).unwrap();
    while cut.acts.len() > 0 {
        assert!(cut.next_part(&a, t(100), 1).is_some());
    }
    assert!(!cut.finished(), "notes remain to be read from snapshot");

    for file in &notes_files {
        corrupt_all_pages(&dir.path().join(file));
    }

    assert!(
        cut.next_part(&a, t(100), 64).is_none(),
        "next_part must abandon the cut on a snapshot page fault"
    );
    assert!(cut.abandoned);
    assert!(
        cut.next_part(&a, t(100), 64).is_none(),
        "abandoned cut stays abandoned"
    );

    for previous in [None, base] {
        let mut started = false;
        let error = a
            .outgoing_with_start(peer, t(100), previous, None, Some(|_| started = true))
            .err()
            .expect("damaged page must not produce a short pass");
        assert_eq!(error.word, core_rows::store::words::DAMAGED);
        assert!(!started);
    }
}
#[test]
fn owes_at_most_does_not_answer_from_a_cut_feed() {
    let dir = tempfile::tempdir().unwrap();
    let (o, mut a, peer) = pair_on_disk(dir.path());
    let cut0 = a.outgoing(peer, t(50), None, None).unwrap();
    let base = Some((cut0.commit(), cut0.wants()));

    for i in 0..5u64 {
        put_note(
            &mut a,
            &o,
            &format!("f{i}"),
            "w1",
            &format!("text-{i}"),
            60 + i,
        );
    }
    let feed_files = compact_new_files(dir.path(), &mut a);

    assert!(
        !a.owes_at_most(peer, t(70), base, 2),
        "5 changes exceed limit 2 before corruption"
    );
    assert!(
        a.owes_at_most(peer, t(70), base, 100),
        "5 changes fit within limit 100 before corruption"
    );

    for file in &feed_files {
        corrupt_all_pages(&dir.path().join(file));
    }

    assert!(
        !a.owes_at_most(peer, t(70), base, 2),
        "owes_at_most must never answer true from a cut feed (limit 2)"
    );
    assert!(
        !a.owes_at_most(peer, t(70), base, 100),
        "owes_at_most must never answer true from a cut feed (limit 100)"
    );
}

#[test]
fn outgoing_with_start_probe_matches_full_output_and_skips_unadmitted_changes() {
    let mut f = fixture(true, Reach::Vault);
    let peer = me(&f.b);
    let cut0 = f.a.outgoing(peer, t(40), None, None).unwrap();
    let base = Some((cut0.commit(), cut0.wants()));

    let local_table = crate::kinds::TABLE_RECEIPT_LINE_HERE;
    let local_kind = crate::kinds::KIND_RECEIPT_LINE_HERE;
    let note_table = Name::new("notes.note");
    let who = f.o.first.0;
    let apply_row = |gate: &mut Gate, table: Name, kind: Name, key: &str, text: &str, at: u64| {
        let k = RowKey::new(table, key.as_bytes().to_vec());
        let batch = Batch::new().put(Draft::of(k, kind, world("w1"), &text.to_string()));
        let stamp = Stamp {
            who,
            when: Moment(at),
            basis: id("probe"),
            machine: gate.machine,
        };
        gate.writer
            .handle
            .apply(Change::from_batch(batch, &stamp))
            .expect("apply row");
    };

    // Only local-only changes: start must not fire and probed keys are dropped.
    for i in 0..4u64 {
        apply_row(
            &mut f.a,
            local_table.clone(),
            local_kind.clone(),
            &format!("l{i}"),
            "local",
            50 + i,
        );
    }
    let mut started = false;
    let mut cut =
        f.a.outgoing_with_start(peer, t(60), base, None, Some(|_| started = true))
            .unwrap();
    assert!(!started, "start must not fire when no changed key is owed");
    assert!(
        cut.finished(),
        "leading non-travelling keys are pruned during probe"
    );
    assert_eq!(cut.next_part(&f.a, t(60), 16), Some(Vec::new()));

    // Mixed leading local-only keys + travelling note: start fires and units match outgoing().
    apply_row(
        &mut f.a,
        note_table.clone(),
        note_table,
        "m1",
        "admitted",
        65,
    );
    let mut started_mixed = false;
    let mut with_start =
        f.a.outgoing_with_start(peer, t(70), base, None, Some(|_| started_mixed = true))
            .unwrap();
    assert!(started_mixed, "start must fire when a changed key is owed");
    let mut plain = f.a.outgoing(peer, t(70), base, None).unwrap();
    assert_eq!(with_start.pass(), plain.pass());

    let drain = |c: &mut super::Outgoing| {
        let mut out = Vec::new();
        while !c.finished() {
            out.extend(c.next_part(&f.a, t(70), 2).unwrap());
        }
        out
    };
    let got_start = drain(&mut with_start);
    let got_plain = drain(&mut plain);
    assert!(!got_start.is_empty());
    assert_eq!(
        got_start, got_plain,
        "probed cut emits the exact same units as plain outgoing"
    );

    // Full pass with start fires and matches plain outgoing.
    let mut started_full = false;
    let mut full_start =
        f.a.outgoing_with_start(peer, t(70), None, None, Some(|_| started_full = true))
            .unwrap();
    assert!(started_full, "start must fire on non-empty full pass");
    let mut full_plain = f.a.outgoing(peer, t(70), None, None).unwrap();
    assert_eq!(drain(&mut full_start), drain(&mut full_plain));
}

#[test]
fn p19_crash_recovery_replica_proofs_suite_flip_and_comparison_metrics() {
    use crate::commit::{ProofStatus, SubmitOutcome};
    let disk = tempfile::tempdir().unwrap();
    let open = |ms| {
        let store = StoreAt::Folder(disk.path().join("data"));
        let keys = core_secret::Keystore::open(&disk.path().join("keys")).unwrap();
        let args = OpenArgs::new(store, keys, t(ms))
            .start(Start::OwnersKey)
            .first_person("owner");
        let mut gate = crate::open::OpenRequest::from(args)
            .line_raise_allowed(true)
            .open()
            .unwrap();
        enroll_machine_pq_pins(&mut gate, ms + 1);
        gate
    };

    // Drop the volatile queue before the Store commit.
    let mut gate = open(100);
    let place = vault_place();
    let initial = gate.store.snapshot().seq();
    let requests = [
        page(&gate, "a", b"vol-key-a", b"body-a", place, 500),
        page(&gate, "b", b"vol-key-b", b"body-b", place, 520),
    ];
    for request in &requests {
        queued(&mut gate, request.clone());
    }
    assert_eq!(gate.pending_group_writes(), 2);
    drop(gate);

    let mut gate = open(800);
    assert_eq!(gate.store.snapshot().seq(), initial);
    for label in ["vol-key-a", "vol-key-b"] {
        let key = RowKey::new(core_memory::TABLE_ENTITY, label.as_bytes());
        assert!(gate.store.snapshot().get(&key).is_none());
    }
    for request in &requests {
        assert!(
            gate.lookup_recovered_slot(&request.logical_write_id)
                .is_none()
        );
        queued(&mut gate, request.clone());
    }
    let flush = gate
        .flush_group_commit(FlushReason::WindowElapsed, t(1050))
        .unwrap();
    assert_eq!(flush.outcomes.len(), 2);
    assert_eq!(gate.pending_archival_batches(), 1);
    let seq = flush.committed_seq.unwrap();
    let term = gate.group_commit_term();
    drop(gate);

    // Drop after Store but before ACK. Replay must reuse the same committed slot exactly once.
    let mut gate = open(1200);
    assert!(gate.group_commit_term() > term);
    assert_eq!(gate.unacknowledged_committed_slots().len(), 2);
    assert_eq!(gate.pending_archival_batches(), 1);
    let before = gate.store.snapshot().seq();
    for request in &requests {
        let replay = gate.submit_group_write(request.clone()).unwrap();
        let SubmitOutcome::AlreadyCommitted(rec) = replay else {
            panic!("unexpected replay {replay:?}")
        };
        assert_eq!(rec.seq, seq);
        assert_eq!(rec.logical_write_id, request.logical_write_id);
        assert!(!rec.acknowledged);
    }
    assert_eq!(gate.store.snapshot().seq(), before);
    for request in &requests {
        assert!(gate.acknowledge_committed_slot(&request.logical_write_id));
    }
    assert!(gate.unacknowledged_committed_slots().is_empty());
    for request in &requests {
        assert!(
            gate.lookup_recovered_slot(&request.logical_write_id)
                .is_some()
        );
    }
    let barrier = gate.publish_push_release_barrier(t(1250)).unwrap();
    assert_eq!(barrier.archival_flushed, 1);
    assert_eq!(gate.pending_archival_batches(), 0);
    assert_eq!(
        gate.archival_seal_for_batch(1).unwrap().head.suite,
        Ed25519SlhDsa
    );

    // A delegate that expires between enqueue and flush cannot write.
    let person = core_people::PersonId::of(&[b"delegate-p19"]);
    let give = core_grant::fold::Give {
        holder: Holder::person(person),
        role: None,
        powers: [core_decls::grant::powers::READ].into(),
        reach: Reach::Vault,
        kind: GrantKind::Delegate { ends: Moment(2100) },
        line_maxima: Default::default(),
        widens: None,
    };
    let admit = core_people::acts::Admitted {
        person,
        kind: core_people::PersonKind::Human,
        invitation: None,
        rooting: false,
        first: false,
    };
    let drafts = vec![
        (
            core_people::acts::KIND_PERSON_ADMITTED,
            postcard::to_allocvec(&admit).unwrap(),
        ),
        (
            core_grant::fold::act_kinds::GIVE,
            core_grant::fold::payload(&give),
        ),
    ];
    let acts = crate::receive::tests::signed_acts(&gate, &gate.signing_key.unwrap(), drafts, 1900);
    let grant = core_grant::GrantId::of(&[&acts[1].id().0.to_stored()]);
    let owner = Holder::person(gate.folded.people.first_person().unwrap());
    let mut plan = local_plan(
        &gate,
        Name::new("grant.give"),
        core_vault::log::log_place(),
        ReceiptEnd::Applied,
        Batch::new(),
    );
    plan.header.actor = owner;
    plan.header.for_whom = owner;
    plan.acts = acts;
    commit_at(&mut gate, plan, t(1900)).unwrap();
    let mut stale = page(
        &gate,
        "stale-auth",
        b"stale-auth-key",
        b"should-not-land",
        place,
        2000,
    );
    stale.plan.header.under.push(grant.0);
    queued(&mut gate, stale);
    let flush = gate
        .flush_group_commit(FlushReason::WindowElapsed, t(2250))
        .unwrap();
    assert_eq!(flush.outcomes.len(), 1);
    assert!(!flush.outcomes[0].persisted);
    assert!(
        matches!(&flush.outcomes[0].status,SlotOutcomeStatus::AuthorityRefused {refusal} if refusal.word==crate::words::POWER_ENDED)
    );
    let key = RowKey::new(core_memory::TABLE_ENTITY, b"stale-auth-key");
    assert!(gate.store.snapshot().get(&key).is_none());

    assert_eq!(gate.group_commit_policy_revision(), 1);
    set_vault_setting(
        &mut gate,
        &keys::RECEIPT_SUITE,
        SettingValue::Text("dual_slh_dsa".into()),
        2500,
    );
    assert_eq!(gate.group_commit_policy_revision(), 2);
    let next = page(&gate, "rev2-slh", b"rev2-key", b"slh-dsa-body", place, 2600);
    queued(&mut gate, next);
    let flush = gate
        .flush_group_commit(FlushReason::WindowElapsed, t(2850))
        .unwrap();
    assert_eq!(gate.pending_archival_batches(), 0);
    let status = &flush.outcomes[0].status;
    assert!(matches!(
        status,
        SlotOutcomeStatus::Committed {
            proof_status: ProofStatus::GroupBatchV2DualSlhDsa {
                policy_revision: 2,
                ..
            },
            ..
        }
    ));
    let old = gate
        .lookup_recovered_slot(&requests[0].logical_write_id)
        .unwrap()
        .receipt
        .clone();
    let view = gate.store.snapshot();
    let pins = gate.trusted_pin_directory();
    let history = gate.group_policy_history();
    for (receipt, suite, policy_revision) in [
        (old, Ed25519MlDsa87, 1),
        (committed(status), Ed25519SlhDsa, 2),
    ] {
        let verdict = verify_view_receipt_proof(
            &view,
            &receipt,
            &pins,
            history,
            gate.standing().vault,
            false,
            false,
            &|_| true,
            &|_| false,
        );
        assert_eq!(
            verdict,
            MixedReceiptVerdict::BatchV2Dual {
                suite,
                policy_revision,
                all_places_here: true
            }
        );
    }
    assert!(!history.allows(2, Ed25519MlDsa87));
    drop(view);
    drop(gate);
    interrupted_replica_delivery_retains_proofs_until_compaction_policy_changes();
    grouped_and_direct_receipts_compare_identical_workloads();
}

fn interrupted_replica_delivery_retains_proofs_until_compaction_policy_changes() {
    let disk = tempfile::tempdir().unwrap();
    let (_, mut gate, peer) = pair_on_disk(disk.path());
    enroll_machine_pq_pins(&mut gate, 100);
    let place = vault_place();
    for (tag, key, body, ms) in [
        ("rep-1", b"rep-k1", b"rep-v1", 5000),
        ("rep-2", b"rep-k2", b"rep-v2", 5050),
    ] {
        let request = page(&gate, tag, key, body, place, ms);
        gate.submit_group_write(request).unwrap();
    }
    let flush = gate
        .flush_group_commit(FlushReason::WindowElapsed, t(5250))
        .unwrap();
    let first = committed(&flush.outcomes[0].status);
    let second = committed(&flush.outcomes[1].status);
    assert_eq!(gate.pending_archival_batches(), 1);
    let mut interrupted = gate
        .outgoing_after_barrier(peer, t(5300), None, None)
        .unwrap();
    assert_eq!(gate.pending_archival_batches(), 0);
    assert!(!interrupted.next_part(&gate, t(5300), 1).unwrap().is_empty());
    drop(interrupted);
    let mut resumed = gate.outgoing(peer, t(5310), None, None).unwrap();
    let mut delivered = Vec::new();
    while !resumed.finished() {
        delivered.extend(resumed.next_part(&gate, t(5310), 4).unwrap());
    }
    assert!(!delivered.is_empty());
    let pkg = resumed.replica_proof_package(&gate, &first.id).unwrap();
    assert!(pkg.checkpoint.archival_sealed);
    assert!(pkg.checkpoint.archival_batch.is_some());
    assert_eq!(pkg.checkpoint.policy_revision, 1);
    let pins = gate.trusted_pin_directory();
    let verify = |gate: &Gate, pkg: &ReplicaProofPackage| {
        Outgoing::verify_replica_proof_package(pkg, &pins, gate.group_policy_history(), &|p| {
            *p == place
        })
    };
    assert_eq!(
        verify(&gate, &pkg),
        MixedReceiptVerdict::BatchV2Dual {
            suite: Ed25519MlDsa87,
            policy_revision: 1,
            all_places_here: true
        }
    );
    let mut extra = pkg;
    let ReplicaProofAvailability::Available {
        stored_proof: StoredReceiptProof::GroupBatchV2(record),
        ..
    } = &mut extra.availability
    else {
        panic!("missing batch")
    };
    record
        .proof
        .authorized_openings
        .push(AuthorizedPlaceOpening {
            place: world("unauthorized"),
            opening: PlaceOpening {
                receipt: first.id,
                salt: [7; 32],
            },
        });
    record.proof.authorized_openings.sort_by_key(|o| o.place);
    assert_eq!(verify(&gate, &extra), MixedReceiptVerdict::Refused);

    gate.writer.handle.compact().unwrap();
    let cut = gate.store.snapshot().seq() + 1;
    assert_eq!(
        gate.compact_group_proofs_under_policy(cut, t(5400))
            .unwrap(),
        0
    );
    let retained = package(&gate, peer, &first, 5410).unwrap();
    assert!(verify(&gate, &retained).is_dual_verified());
    let erased = RowKey::new(core_memory::TABLE_ENTITY, b"rep-k2");
    let count =
        crate::tick::peer_receipt_lines::scrub_erased_derivatives(&mut gate, &[erased], t(5500))
            .unwrap();
    assert!(count >= 1);
    assert!(gate.is_place_erased_for_receipt(&second.id, &place));
    assert!(
        gate.store
            .snapshot()
            .scan(&TABLE_RECEIPT_PLACE_OPENING, &second.id.0.to_stored())
            .is_empty()
    );
    let scrubbed = package(&gate, peer, &second, 5510).unwrap();
    assert!(
        matches!(scrubbed.availability,ReplicaProofAvailability::Available{authorized_openings,..} if authorized_openings.is_empty())
    );

    set_vault_setting(
        &mut gate,
        &keys::RECEIPT_RETENTION,
        SettingValue::Text("explicit_unavailable".into()),
        5600,
    );
    let cut = gate.store.snapshot().seq() + 1;
    assert!(
        gate.compact_group_proofs_under_policy(cut, t(5610))
            .unwrap()
            >= 1
    );
    assert_eq!(gate.is_proof_explicitly_unavailable(&first.id), Some(cut));
    let unavailable = package(&gate, peer, &first, 5620).unwrap();
    assert!(
        matches!(unavailable.availability,ReplicaProofAvailability::ExplicitlyUnavailable{compacted_before_seq,..} if compacted_before_seq==cut)
    );
    let verdict = verify(&gate, &unavailable);
    assert_eq!(
        verdict,
        MixedReceiptVerdict::PendingUnproved(PendingProofReason::MissingBatchHead)
    );
    assert!(!verdict.is_dual_verified());
}

fn grouped_and_direct_receipts_compare_identical_workloads() {
    let open = || {
        let mut gate = OpenArgs::new(
            StoreAt::InMemory,
            core_secret::Keystore::in_memory(),
            t(100),
        )
        .start(Start::OwnersKey)
        .first_person("owner")
        .open()
        .unwrap();
        enroll_machine_pq_pins(&mut gate, 101);
        gate
    };
    let mut group_gate = open();
    let mut direct_gate = open();
    set_vault_setting(
        &mut direct_gate,
        &keys::DATA_COMMIT_WINDOW_MS,
        SettingValue::Int(0),
        200,
    );
    let workload_n = 12u64;
    for i in 0..workload_n {
        let tag = format!("cmp-{i}");
        let key = format!("cmp-key-{i}");
        let body = format!("cmp-payload-{i:04}");
        for gate in [&mut group_gate, &mut direct_gate] {
            let req = page(
                gate,
                &tag,
                key.as_bytes(),
                body.as_bytes(),
                vault_place(),
                10_000 + i * 20,
            );
            gate.submit_group_write(req).unwrap();
        }
    }
    group_gate
        .flush_group_commit(FlushReason::WindowElapsed, t(10_250))
        .unwrap();
    let g = group_gate.group_commit_telemetry().group_summary();
    let d = direct_gate.group_commit_telemetry().direct_summary();
    assert_eq!(g.write_count, workload_n);
    assert_eq!(d.write_count, workload_n);
    assert_eq!(g.signer_count, 1);
    assert_eq!(d.signer_count, workload_n);
    assert!(g.signer_count < d.signer_count);
    assert!((1..=250).contains(&g.p50_queue_delay_ms));
    assert!((g.p50_queue_delay_ms..=250).contains(&g.p95_queue_delay_ms));
    assert_eq!((d.p50_queue_delay_ms, d.p95_queue_delay_ms), (0, 0));
    assert!(g.bytes_per_write > 0.0 && d.bytes_per_write > 0.0);
}

#[test]
fn p19_replica_proof_package_enforces_peer_admission_narrows_changed_and_verifies_archival_slh_dsa()
{
    let w1 = world("w1");
    let w2 = world("w2");
    let mut f = fixture(true, Reach::At(w1));
    let gate = &mut f.a;
    enroll_machine_pq_pins(gate, 100);
    let peer = me(&f.b);
    let keep = Place {
        facet: Axis::One(id("keep")),
        ..w1
    };
    let erase = Place {
        facet: Axis::One(id("erase")),
        ..w1
    };
    let outside = page(gate, "outside", b"outside", b"secret-w2", w2, 500);
    gate.submit_group_write(outside).unwrap();
    let first = gate.publish_push_release_barrier(t(600)).unwrap();
    let hidden = committed(&first.outcomes[0].status);
    assert!(package(gate, peer, &hidden, 610).is_none());

    // The receipt itself is admitted. Of three entity lines and a local line only one may travel.
    let [kept, erased, private] = ["keep", "erase", "private"]
        .map(|label| RowKey::new(core_memory::TABLE_ENTITY, label.as_bytes()));
    let mut mixed = page(gate, "mixed", &kept.key, b"kept", keep, 1000);
    mixed.plan.header.place = w1;
    let batch = add_page(mixed.plan.batch, &erased, erase, b"erase");
    mixed.plan.batch = add_page(batch, &private, w2, b"other world");
    gate.submit_group_write(mixed).unwrap();
    let batch = gate.publish_push_release_barrier(t(1100)).unwrap();
    let receipt = committed(&batch.outcomes[0].status);
    let view = gate.store.snapshot();
    assert!(!lines(&view, &receipt, TABLE_RECEIPT_LINE_HERE).is_empty());
    let travelling = lines(&view, &receipt, TABLE_RECEIPT_LINE);
    for key in [&kept, &erased, &private] {
        assert!(travelling.iter().any(|(k, ..)| k == key), "{key:?}");
    }
    drop(view);
    gate.scrub_erased_receipt_derivatives(&[erased], t(1150))
        .unwrap();
    let pkg = package(gate, peer, &receipt, 1200).unwrap();
    let admit = |pl: &Place| pl.is_inside(&w1);
    check_projection(gate, &pkg, keep, &kept, &admit);

    let pins = gate.trusted_pin_directory();
    let verify = |gate: &Gate, pkg: &ReplicaProofPackage| {
        Outgoing::verify_replica_proof_package(pkg, &pins, gate.group_policy_history(), &admit)
    };
    let ReplicaProofAvailability::Available {
        stored_proof: StoredReceiptProof::GroupBatchV2(record),
        ..
    } = &pkg.availability
    else {
        panic!("missing hot proof")
    };
    assert_eq!(record.batch.head.suite, Ed25519MlDsa87);
    let other = gate.archival_seal_for_batch(1).unwrap();
    assert_ne!(other.head.batch_seq, pkg.checkpoint.batch_seq.unwrap());
    let reject = |label: &str, cp: crate::commit::ReplicaCheckpointDependency| {
        let changed = ReplicaProofPackage {
            checkpoint: cp,
            ..pkg.clone()
        };
        assert_eq!(
            verify(gate, &changed),
            MixedReceiptVerdict::Refused,
            "{label}"
        );
    };
    for (label, archival_batch) in [
        ("hot batch", Some(record.batch.clone())),
        ("missing archival seal", None),
        ("another batch", Some(other.clone())),
    ] {
        let mut cp = pkg.checkpoint.clone();
        cp.archival_sealed = true;
        cp.archival_batch = archival_batch;
        reject(label, cp);
    }
    let mut cp = pkg.checkpoint.clone();
    cp.batch_seq = Some(999);
    reject("batch sequence", cp);
    let mut cp = pkg.checkpoint.clone();
    cp.policy_revision += 1;
    reject("policy revision", cp);
    let mut cp = pkg.checkpoint.clone();
    cp.required_suite = Some(Ed25519SlhDsa);
    reject("suite", cp);

    // A signature outside the peer's reach withholds the package. A missing signature is pending.
    let key = signature_key(&receipt);
    let mut row = gate.store.snapshot().get(&key).unwrap();
    row.place = w2;
    change_stored_row(
        gate,
        Op::Put {
            key: key.clone(),
            row,
        },
    );
    assert!(package(gate, peer, &receipt, 1300).is_none());
    change_stored_row(gate, Op::Delete { key });
    let pending = package(gate, peer, &receipt, 1400).unwrap();
    assert_eq!(
        pending.availability,
        ReplicaProofAvailability::PendingAwaitingSeal
    );
    assert_eq!(
        verify(gate, &pending),
        MixedReceiptVerdict::PendingUnproved(PendingProofReason::AwaitingBatchSeal)
    );

    let plan = local_plan(
        gate,
        Name::new("receive.apply"),
        w1,
        ReceiptEnd::Received,
        Batch::new(),
    );
    let arrival = commit_at(gate, plan, t(1500)).unwrap();
    let arrival = package(gate, peer, &arrival.receipt, 1510).unwrap();
    assert_eq!(
        arrival.availability,
        ReplicaProofAvailability::ArrivalStaysLocal
    );
    assert_eq!(
        verify(gate, &arrival),
        MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ArrivalStaysLocal)
    );
    set_vault_setting(gate, &keys::RECEIPT_OPT_OUT, SettingValue::Bool(true), 1600);
    let request = page(gate, "opt-out", b"opted-out-k", b"opt-body", w1, 1700);
    gate.submit_group_write(request).unwrap();
    let flushed = gate
        .flush_group_commit(FlushReason::WindowElapsed, t(1950))
        .unwrap();
    let receipt = committed(&flushed.outcomes[0].status);
    let opted_out = package(gate, peer, &receipt, 1960).unwrap();
    assert_eq!(
        opted_out.availability,
        ReplicaProofAvailability::IntentionallyOptedOut
    );
    assert_eq!(
        verify(gate, &opted_out),
        MixedReceiptVerdict::IntentionallyUnreceipted(UnreceiptedReason::ExplicitPolicySkip)
    );
}

const SECRET: &[u8] = b"the heron nests by the marsh";
fn contains_secret(bytes: &[u8]) -> bool {
    bytes.windows(SECRET.len()).any(|w| w == SECRET)
}

fn signature_key(r: &Receipt) -> RowKey {
    RowKey::by_id(TABLE_RECEIPT_SIGNATURE, r.id.0)
}

fn openings(proof: StoredReceiptProof) -> Vec<AuthorizedPlaceOpening> {
    let StoredReceiptProof::GroupBatchV2(record) = proof else {
        panic!("expected a V2 batch")
    };
    record.proof.authorized_openings
}

fn lines(view: &dyn View, receipt: &Receipt, table: Name) -> Vec<(RowKey, Place, Moment)> {
    view.scan(&table, &receipt.id.0.to_stored())
        .into_iter()
        .map(|(_, row)| {
            let line = row.read::<ReceiptLine>().unwrap();
            (line.key, row.place, row.stamp.when)
        })
        .collect()
}

struct Erasure {
    gate: Gate,
    disk: tempfile::TempDir,
    peer: MachineId,
    kept: RowKey,
    erased: RowKey,
    legacy: RowKey,
    place: Place,
    multi: Receipt,
    old: Receipt,
}

impl Erasure {
    fn run() -> Self {
        let disk = tempfile::tempdir().unwrap();
        let data = disk.path().join("data");
        let keys = disk.path().join("keys");
        let (_, mut gate, peer) = pair_on_disk_with_keys(&data, &keys, Reach::Vault);
        enroll_machine_pq_pins(&mut gate, 100);
        let place = world("erase");
        let [kept, erased, legacy] = ["keep", "erase", "legacy"]
            .map(|label| RowKey::new(core_memory::TABLE_ENTITY, label.as_bytes()));
        let mut both = page(&gate, "mixed", &kept.key, b"kept", vault_place(), 1000);
        both.plan.batch = add_page(both.plan.batch, &erased, place, SECRET);
        let prior = page(&gate, "legacy", &legacy.key, SECRET, place, 1020);
        gate.submit_group_write(both).unwrap();
        gate.submit_group_write(prior).unwrap();
        let flush = gate.publish_push_release_barrier(t(1250)).unwrap();
        let multi = committed(&flush.outcomes[0].status);
        let old = committed(&flush.outcomes[1].status);
        assert!(multi.at < Moment(2000) && old.at < Moment(2000));

        let view = gate.store.snapshot();
        assert!(contains_secret(&view.get(&erased).unwrap().body));
        assert!(
            lines(&view, &multi, TABLE_RECEIPT_LINE_HERE)
                .iter()
                .all(|(key, ..)| key != &kept && key != &erased)
        );
        let signature = view.get(&signature_key(&multi)).unwrap();
        assert!(openings(decode_stored_receipt_proof(&signature.body).unwrap()).is_empty());
        let rows = view.scan(&TABLE_RECEIPT_PLACE_OPENING, &multi.id.0.to_stored());
        assert_eq!(rows.len(), 2);
        for (_, row) in rows {
            let opening = row.read_in_form::<PlaceOpening>().unwrap();
            assert!(!signature.body.windows(32).any(|w| w == opening.salt));
        }
        assert_eq!(
            openings(read_stored_receipt_proof(&view, &multi.id).unwrap()).len(),
            2
        );

        // Only the legacy signature embeds its opening. Both formats must be scrubbed.
        let key = signature_key(&old);
        let mut row = view.get(&key).unwrap();
        let hydrated = read_stored_receipt_proof(&view, &old.id).unwrap();
        row.body = encode_stored_receipt_proof(&hydrated).unwrap();
        assert_eq!(openings(hydrated)[0].place, place);
        drop(view);
        change_stored_row(&mut gate, Op::Put { key, row });

        let mark = core_memory::Mark::Erased {
            at: Moment(2000),
            case: erased.clone(),
            stage: core_memory::PresenceState::ErasedCompleteOnMachine,
            detail: None,
            kind: Some(core_memory::KIND_CONTACT),
        };
        let batch = Batch::new()
            .put(Draft::of(
                core_memory::mark_key_of(&erased),
                core_memory::shapes::KIND_ERASE_MARK,
                place,
                &mark,
            ))
            .delete(erased.clone());
        let plan = local_plan(
            &gate,
            Name::new("memory.erase"),
            place,
            ReceiptEnd::Applied,
            batch,
        );
        let done = commit_at(&mut gate, plan, t(2000)).unwrap();
        assert!(
            done.receipt
                .changed
                .iter()
                .all(|k| k.table != TABLE_RECEIPT_LINE_HERE && k.table != TABLE_RECEIPT_LINE)
        );

        let mut state = Self {
            gate,
            disk,
            peer,
            kept,
            erased,
            legacy,
            place,
            multi,
            old,
        };
        // Check the real erase commit before the explicit legacy cleanup can mask its effects.
        state.check_multi();
        let n = state
            .gate
            .scrub_erased_receipt_derivatives(std::slice::from_ref(&state.legacy), t(2050))
            .unwrap();
        assert!(
            n >= 3,
            "opening, travelling line and embedded legacy opening"
        );
        state
    }

    fn reopen(mut self) -> Self {
        drop(self.gate);
        let ks = core_secret::Keystore::open(&self.disk.path().join("keys")).unwrap();
        let store = StoreAt::Folder(self.disk.path().join("data"));
        self.gate = crate::open::OpenRequest::from(OpenArgs::new(store, ks, t(3000)))
            .line_raise_allowed(true)
            .open()
            .unwrap();
        self
    }

    fn check_multi(&self) {
        let view = self.gate.store.snapshot();
        let travelling = lines(&view, &self.multi, TABLE_RECEIPT_LINE);
        assert_eq!(
            travelling,
            [(self.kept.clone(), vault_place(), self.multi.at)]
        );
        let mut local = lines(&view, &self.multi, TABLE_RECEIPT_LINE_HERE);
        local.retain(|(key, ..)| key == &self.erased);
        assert_eq!(local, [(self.erased.clone(), self.place, self.multi.at)]);
        let local = read_receipt(&view, &self.multi.id).unwrap();
        assert!(local.changed.contains(&self.kept) && local.changed.contains(&self.erased));
    }

    fn check_projection(&self) {
        self.check_multi();
        let g = &self.gate;
        let view = g.store.snapshot();
        assert!(!g.is_place_erased_for_receipt(&self.multi.id, &vault_place()));
        for receipt in [&self.multi, &self.old] {
            assert!(g.is_place_erased_for_receipt(&receipt.id, &self.place));
            let sig = view.get(&signature_key(receipt)).unwrap();
            assert!(openings(decode_stored_receipt_proof(&sig.body).unwrap()).is_empty());
        }
        assert!(lines(&view, &self.old, TABLE_RECEIPT_LINE).is_empty());
        assert!(
            view.scan(&TABLE_RECEIPT_PLACE_OPENING, &self.old.id.0.to_stored())
                .is_empty()
        );
        let kept = view.scan(&TABLE_RECEIPT_PLACE_OPENING, &self.multi.id.0.to_stored());
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].1.place, vault_place());
        let hydrated = openings(read_stored_receipt_proof(&view, &self.multi.id).unwrap());
        assert_eq!(hydrated.len(), 1);
        assert_eq!(hydrated[0].place, vault_place());
        let pkg = package(g, self.peer, &self.multi, 2200).unwrap();
        check_projection(g, &pkg, vault_place(), &self.kept, &|_| true);
    }

    fn check_audit(&self) {
        self.check_projection();
        let view = self.gate.store.snapshot();
        let later = Window {
            from: Some(Moment(2000)),
            until: Some(Moment(2100)),
        };
        let reader = |at, window, places: &[Place]| {
            Reader::Value(ScopeValue {
                reader: id("audit"),
                at,
                sights: places
                    .iter()
                    .map(|&place| Sight {
                        place,
                        window,
                        floor: 0,
                    })
                    .collect(),
            })
        };
        let after = reader(Moment(2050), later, &[vault_place(), self.place]);
        for (receipt, removed, places) in [
            (&self.multi, &self.erased, vec![vault_place(), self.place]),
            (&self.old, &self.legacy, vec![self.place]),
        ] {
            let local = lines(&view, receipt, TABLE_RECEIPT_LINE_HERE);
            assert!(local.contains(&(removed.clone(), self.place, receipt.at)));
            let window = Window {
                from: Some(receipt.at),
                until: Some(Moment(receipt.at.0 + 1)),
            };
            assert!(window.contains(receipt.at));
            assert!(!window.contains(Moment(2000)) && !window.contains(Moment(2050)));
            let original = reader(receipt.at, window, &places);
            let all = read_receipt(&view, &receipt.id).unwrap();
            let seen = receipt_as_seen(&view, &receipt.id, &original).unwrap();
            for key in [&self.kept, removed] {
                if receipt.id == self.multi.id || key == removed {
                    assert!(all.changed.contains(key) && seen.changed.contains(key));
                }
            }
            let later = receipt_as_seen(&view, &receipt.id, &after).unwrap();
            assert!(later.changed.is_empty());
        }
        for (_, r) in view.scan(&TABLE_RECEIPT_LINE, b"") {
            let key = r.read::<ReceiptLine>().unwrap().key;
            assert_ne!(key, self.erased);
            assert_ne!(key, self.legacy);
        }
        for table in [
            TABLE_RECEIPT,
            TABLE_RECEIPT_OF_ARRIVAL,
            TABLE_RECEIPT_LINE,
            TABLE_RECEIPT_LINE_HERE,
            TABLE_RECEIPT_SIGNATURE,
            TABLE_RECEIPT_PLACE_OPENING,
        ] {
            for (_, row) in view.scan(&table, b"") {
                assert!(
                    !contains_secret(&row.body),
                    "erased contents remain in {table}"
                );
            }
        }
    }
}

#[test]
fn p19_erasure_scrubs_signature_openings_travelling_lines_and_survives_restart() {
    let erased = Erasure::run();
    erased.check_projection();
    erased.reopen().check_projection();
}

#[test]
fn p19_erasure_scrubs_travelling_line_and_openings_while_preserving_ga26_local_audit_line() {
    let mut case = Erasure::run();
    let keys = [case.erased.clone(), case.legacy.clone()];
    case.gate
        .scrub_erased_receipt_derivatives(&keys[..1], t(2055))
        .unwrap();
    for (key, ms) in keys.iter().zip([2060, 2061]) {
        assert_eq!(
            case.gate
                .scrub_erased_receipt_derivatives(std::slice::from_ref(key), t(ms))
                .unwrap(),
            0
        );
    }
    let (batch, preserved, affected) =
        scrub_erased_receipt_openings(&case.gate.store.snapshot(), &keys);
    assert!(batch.wants.is_empty() && preserved.is_empty());
    for receipt in [&case.multi, &case.old] {
        assert!(affected.contains(&(receipt.id, case.place)));
    }
    case.check_audit();
    let mut reopened = case.reopen();
    reopened.check_audit();
    assert_eq!(
        reopened
            .gate
            .scrub_erased_receipt_derivatives(&keys, t(3100))
            .unwrap(),
        0
    );
    reopened.check_audit();
}

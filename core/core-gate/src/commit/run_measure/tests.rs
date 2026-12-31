//! Unit and property tests for `commit::run_measure`.

use super::joins::{
    classify_wait_event, decode_form_top_map, hold_take_key, start_binding_key, task_standing_key,
};
use super::sources::{
    CommitView, DepRole, DepTarget, LostSources, SourceWitness, dep_key_for_index,
    dep_key_for_measure, has_dependent_measures, invalidation_ops, measure_dep_ops,
    normalize_witnesses, sweep_erased_or_redacted, witness_stands,
};
use super::*;
use crate::kinds::{KIND_RUN_MEASURE, KIND_RUN_MEASURE_INDEX, TABLE_RECEIPT};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::Holder;
use core_line::{HeldFor, HoldId, LineId, UnitClass};
use core_pack_api::run_evidence::AttemptRef;
use core_pack_api::{ContentHash, Version};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Draft, Op, OverLive, RowKey, Shape, Stamp, View};
use core_run::activity::Life;
use core_run::{TryId, WorkId};
use core_store::Store;
use proofs_harness::proptest;
use proofs_harness::proptest::prelude::*;
use serde::Serialize;

const TP: Purpose = Purpose::new("test.gate.run_measure");

fn id(tag: u64) -> Id {
    Id::of(TP, &[&tag.to_le_bytes()])
}

fn place(tag: u64) -> Place {
    Place::whole_world(id(tag))
}

fn sample_measure(
    receipt_tag: u64,
    call_tag: u64,
    at_ms: u64,
    outcome: CallOutcome,
    call_kind: CallKind,
    redundancy: TeamRedundancy,
    stage: SettlementStage,
    spent: Option<u64>,
) -> RunMeasure {
    let receipt = ReceiptId(id(receipt_tag));
    let call = CallId(id(call_tag));
    let actor = Holder::person(id(10));
    let pl = place(20);
    let try_id = TryId(id(30));
    let work = WorkId(id(31));
    RunMeasure {
        receipt,
        at: Moment(at_ms),
        call,
        verb: Name::new("test.verb"),
        place: pl,
        end: match outcome {
            CallOutcome::Applied => ReceiptEnd::Applied,
            CallOutcome::Refused => ReceiptEnd::Refused,
            CallOutcome::Held => ReceiptEnd::Held,
            CallOutcome::Dropped => ReceiptEnd::Dropped,
            CallOutcome::IntentWritten => ReceiptEnd::IntentWritten,
            CallOutcome::OutcomeRecorded => ReceiptEnd::OutcomeRecorded,
        },
        word: Some(Name::new("test.word")),
        proof: ProofBinding {
            actor,
            for_whom: actor,
            agent: actor.id,
            machine: id(40),
            proved: Some(ProvedHow::OwnKey),
            under: vec![id(50)],
            producer: Some(ProducerWitness {
                pack: Name::new("stub"),
                version: Version::new(1, 0, 0),
                pin_hash: ContentHash::of(b"stub-decl"),
                verb: Name::new("stub.act"),
            }),
            outer: None,
            signed: true,
        },
        try_binding: Some(TryBinding {
            try_id,
            work,
            fence: 2,
            number: 1,
            work_kind: Some(Name::new("stub.work")),
            governing_fence: 2,
            task: Some(id(60)),
            plan: Some(id(61)),
            team: TeamBinding {
                team: matches!(
                    redundancy,
                    TeamRedundancy::Planned | TeamRedundancy::Exclusive
                )
                .then(|| id(62)),
                redundancy,
                members: vec![id(63)],
            },
            expected_spend: Some(ExpectedSpend {
                plan: id(61),
                amount: 1000,
                unit: Some(Name::new("tokens")),
            }),
        }),
        settlement: Some(SettlementBinding {
            hold: HoldId(id(70)),
            take: 1,
            line: LineId(id(71)),
            generation: 0,
            unit_class: UnitClass::Credit,
            unit: Name::new("tokens"),
            payer: id(72),
            held_for: HeldFor::Act(call.0),
            stage,
            amount: 500,
            settled_spend: (stage == SettlementStage::Spent).then_some(spent.unwrap_or(0)),
            reported: spent,
            hold_receipt: Some(ReceiptId(id(73))),
            meter_effect: None,
            try_id: Some(try_id),
            hold_row_version: id(74),
        }),
        call_measure: Some(CallMeasure {
            verb: Name::new("test.verb"),
            request_digest: id(80),
            input_digest: Some(id(81)),
            result_digest: id(82),
            outcome,
            word: Some(Name::new("test.word")),
            failure_digest: matches!(outcome, CallOutcome::Refused | CallOutcome::Dropped)
                .then(|| id(83)),
            call_kind,
            is_read: call_kind == CallKind::Read,
            waits: call_kind == CallKind::Wait,
            spent: (stage == SettlementStage::Spent).then_some(spent.unwrap_or(0)),
            held_id: Some(HeldId(id(84))),
            ask_id: Some(AskId(id(85))),
        }),
        transitions: Vec::new(),
        producer_facts: vec![ProducerMeasure::Task {
            producer: ProducerWitness {
                pack: Name::new("stub"),
                version: Version::new(1, 0, 0),
                pin_hash: ContentHash::of(b"stub-decl"),
                verb: Name::new("stub.act"),
            },
            task: id(60),
            attempt: Some(AttemptRef {
                attempt: id(90),
                work: None,
                generation: 1,
            }),
            closing_result: Some(id(91)),
            required_support: RequiredSupport::Unknown,
            sources: vec![SourceWitness {
                key: RowKey::by_id(Name::new("stub.row"), id(92)),
                version: id(93),
                place: pl,
                role: DepRole::ProducerSource,
                required_live: true,
            }],
        }],
        opening_denial: None,
        supporting_receipts: vec![ReceiptId(id(73))],
        dependencies: vec![SourceWitness {
            key: RowKey::by_id(Name::new("stub.row"), id(92)),
            version: id(93),
            place: pl,
            role: DepRole::Served,
            required_live: false,
        }],
    }
}

// Exercise the commit door on the same bench as the receipt tests. Two batches
// give the scan distinct places and stamp times, independent of the receipt time.
pub(crate) fn measured_scan(plain: u64, held: u64, join: bool) -> (Gate, Row) {
    use crate::commit::tests::{gate, note, plan, times};
    use crate::commit::{commit_at, commit_measured_at, set_kinds};
    use core_rows::memory::{EntityBody, EntityId, Holders, KIND_HOLDERS, entity_draft};

    let mut gate = gate();
    let tables = gate.tables.clone();
    set_kinds(&mut gate, &tables.kinds).unwrap();
    let mut ctx = CallContext::for_request(proofs_host::seats::id("bulk scan"));
    let mut scan = plan("scan", ReceiptEnd::Applied, Batch::new());
    let body = EntityBody::new(core_memory::KIND_CONTACT, "public");
    let first = proofs_host::log_place();
    for (when, pl, range) in [
        (10, first, 0..plain / 2),
        (20, place(2), plain / 2..plain + held),
    ] {
        let mut batch = Batch::new();
        for n in range.clone() {
            let draft = entity_draft(EntityId(id(n)), pl, &body);
            if n >= plain {
                batch = batch.put(Draft::of(
                    core_memory::holders_key(&draft.key),
                    KIND_HOLDERS,
                    pl,
                    &Holders::of_writer(scan.header.actor.id),
                ));
            }
            batch = batch.put(draft);
        }
        let seed = plan("contacts", ReceiptEnd::Applied, batch);
        commit_at(&mut gate, seed, times(when)).unwrap();
        let view = gate.store.snapshot();
        for n in range {
            let key = core_memory::entity_key(EntityId(id(n)));
            let row = view.get(&key).unwrap();
            ctx.served.push((key, row.version(), row.place));
        }
    }
    if join {
        let live = note("live", "backing source");
        let seed = plan(
            "source",
            ReceiptEnd::Applied,
            Batch::new().put(live.clone()),
        );
        let head = commit_at(&mut gate, seed, times(21)).unwrap().receipt;
        let dep = SourceWitness {
            version: gate.store.snapshot().get(&live.key).unwrap().version(),
            key: live.key,
            place: live.place,
            role: DepRole::Served,
            required_live: true,
        };
        // A prior call stage feeds a required source through the real keyed join.
        let call = scan.header.call;
        let prior = joins::CallBindingEntry {
            call,
            open_receipt: head.id,
            latest_receipt: head.id,
            request_digest: ctx.request_digest,
            try_binding: None,
            work: None,
            held_id: None,
            ask_id: None,
            served_deps: vec![dep.clone()],
            sources: vec![dep],
        };
        let key = [b"c".as_slice(), &call.0.to_stored()].concat();
        let binding = Draft::of(
            RowKey::new(crate::kinds::TABLE_RUN_MEASURE_INDEX, key),
            KIND_RUN_MEASURE_INDEX,
            head.place,
            &prior,
        );
        let seed = plan("prior", ReceiptEnd::Applied, Batch::new().put(binding));
        commit_at(&mut gate, seed, times(22)).unwrap();
        scan.batch = scan.batch.put(note("changed", "updated"));
    }
    let done =
        commit_measured_at(&mut gate, scan, times(30), None, Default::default(), ctx).unwrap();
    let row = gate
        .store
        .snapshot()
        .get(&measure_key(&done.receipt.id))
        .unwrap();
    (gate, row)
}

#[test]
fn run_measure_bounded_small_commit_keeps_exact_raw_postcard() {
    let (_, row) = measured_scan(64, 0, false);
    assert!(!row.body.starts_with(V2_ENVELOPE_MAGIC));
    let measure = row.read::<RunMeasure>().unwrap();
    assert_eq!(measure.dependencies.len(), 64);
    assert!(
        measure
            .dependencies
            .iter()
            .all(|d| d.role == DepRole::Served)
    );
    assert_eq!(row.body, postcard::to_allocvec(&measure).unwrap());
    assert_eq!(
        decode_stored_measure(&row),
        Some(StoredRunMeasure {
            measure,
            overflow: None
        })
    );
}

#[test]
fn run_measure_bounded_bulk_scan_under_2kib_and_preserves_non_served() {
    use crate::commit::tests::note;

    let (gate, row) = measured_scan(500, 0, true);
    let view = gate.store.snapshot();
    assert!(row.body.starts_with(V2_ENVELOPE_MAGIC));
    assert!(row.to_stored().len() < 2048);
    let stored = decode_stored_measure(&row).unwrap();
    let ov = stored.overflow.unwrap();
    assert_eq!(ov.count, 500);
    assert!(!ov.has_restricted);
    let mut places = vec![proofs_host::log_place(), place(2)];
    places.sort();
    assert_eq!(ov.places, places);
    assert_eq!((ov.min_when, ov.max_when), (Moment(10), Moment(20)));
    let measure = stored.measure;
    let expected = |name, role, required_live| {
        let key = note(name, "").key;
        let row = view.get(&key).unwrap();
        SourceWitness {
            key,
            role,
            required_live,
            version: row.version(),
            place: row.place,
        }
    };
    assert_eq!(
        measure.dependencies,
        vec![
            expected("changed", DepRole::Changed, false),
            expected("live", DepRole::JoinedSource, true),
        ]
    );
    assert_eq!(measure_for_receipt(&view, &measure.receipt), Some(measure));
}

#[test]
fn run_measure_bounded_erase_and_redaction_sweep_by_place_and_unknown_place() {
    use core_memory::shapes::{KIND_ERASE_MARK, KIND_REDACTION_MARK};
    use core_rows::store::Want;

    let (gate, row) = measured_scan(65, 0, true);
    let base = gate.store.snapshot();
    let stored = decode_stored_measure(&row).unwrap();
    let receipt = stored.measure.receipt;
    let live = stored
        .measure
        .dependencies
        .iter()
        .find(|d| d.required_live)
        .unwrap();
    let targets = [
        measure_key(&receipt),
        dep_key_for_measure(&live.key, receipt),
    ];
    assert!(targets.iter().all(|k| base.get(k).is_some()));

    // Even a key outside the original scan can invalidate a place summary.
    let key = core_memory::entity_key(core_rows::memory::EntityId(id(900)));
    let here = proofs_host::log_place();
    for (place, missing, sweep) in [
        (here, false, true),
        (place(3), false, false),
        (here, true, true),
    ] {
        let mut ops = Vec::new();
        if !missing {
            let scanned = core_memory::entity_key(core_rows::memory::EntityId(id(0)));
            let mut source = base.get(&scanned).unwrap();
            source.place = place;
            ops.push(Op::Put {
                key: key.clone(),
                row: source,
            });
        }
        let before = CommitView::new(&base, &ops);
        assert_eq!(has_dependent_measures(&before, &key), sweep);
        let erased = core_memory::Mark::Erased {
            at: Moment(40),
            case: key.clone(),
            stage: core_memory::PresenceState::ErasedSweepOwed,
            detail: None,
            kind: None,
        };
        let redacted = core_memory::Mark::Redacted { at: Moment(40) };
        for (kind, mark) in [(KIND_ERASE_MARK, erased), (KIND_REDACTION_MARK, redacted)] {
            // When the source is gone the later tick must use the mark's place.
            let mark = Draft::of(core_memory::mark_key_of(&key), kind, place, &mark);
            let marked = Change::from_batch(Batch::new().put(mark), &row.stamp);
            let after = CommitView::new(&before, &marked.ops);
            let lost = sources::collect_lost_sources(&before, &after, &marked.ops, &[]);
            let (invalidated, _) = invalidation_ops(&before, &after, &lost);
            let tick = sweep_erased_or_redacted(&after, std::slice::from_ref(&key));
            for target in &targets {
                assert_eq!(
                    invalidated.contains(&Op::Delete {
                        key: target.clone()
                    }),
                    sweep
                );
                assert_eq!(tick.wants.contains(&Want::Delete(target.clone())), sweep);
            }
        }
    }
}

#[test]
fn local_kinds_stay_on_one_machine_and_not_imaged() {
    let all = crate::kinds::kinds();
    for expected in [KIND_RUN_MEASURE, KIND_RUN_MEASURE_INDEX] {
        let decl = all
            .iter()
            .find(|k| k.name == expected)
            .expect("run_measure kind declared");
        assert_eq!(decl.table, expected);
        assert_eq!(decl.shape, Shape::Table);
        assert!(!decl.travels(), "{expected} must stay on one machine");
        assert_eq!(decl.over_live, OverLive::NotImaged);
        assert!(crate::kinds::is_run_measure_kind(&expected));
    }
}

#[test]
fn old_head_without_measure_and_mismatched_head_return_none() {
    let (store, mut writer) = Store::open_in_memory();
    let pl = place(1);
    let actor = Holder::person(id(2));
    let rec_id = ReceiptId(id(3));
    let call_id = CallId(id(4));
    let head = Receipt {
        id: rec_id,
        call: call_id,
        verb: Name::new("test.read"),
        actor,
        for_whom: actor,
        place: pl,
        at: Moment(100),
        machine: id(5),
        under: Vec::new(),
        end: ReceiptEnd::Applied,
        word: None,
        changed: Vec::new(),
        acts: Vec::new(),
        outer: None,
        proved: None,
        made_with: None,
        carried: None,
        cost: None,
        partial: false,
        versions_beside: Vec::new(),
    };
    let stamp = Stamp {
        who: actor.id,
        when: Moment(100),
        basis: rec_id.0,
        machine: id(5),
    };
    let put_head = Change::from_batch(
        core_rows::store::Batch::new().put(
            Draft::in_form(
                RowKey::by_id(TABLE_RECEIPT, rec_id.0),
                TABLE_RECEIPT,
                pl,
                &head,
            )
            .unwrap(),
        ),
        &stamp,
    );
    writer.apply(put_head).unwrap();

    // 1. Old head with no local RunMeasure row must return None (never synthesized).
    assert!(measure_for_receipt(&store.snapshot(), &rec_id).is_none());

    // 2. Measure whose verb/at disagrees with the receipt head must return None.
    let mut mismatched = sample_measure(
        3,
        4,
        999, // mismatches head.at = 100
        CallOutcome::Applied,
        CallKind::Read,
        TeamRedundancy::Unknown,
        SettlementStage::Held,
        None,
    );
    mismatched.proof.actor = actor;
    mismatched.proof.machine = id(5);
    mismatched.verb = Name::new("test.read");
    mismatched.place = pl;
    mismatched.dependencies.clear();
    let put_bad = Change::from_batch(
        core_rows::store::Batch::new().put(Draft::of(
            measure_key(&rec_id),
            KIND_RUN_MEASURE,
            pl,
            &mismatched,
        )),
        &stamp,
    );
    writer.apply(put_bad).unwrap();
    assert!(measure_for_receipt(&store.snapshot(), &rec_id).is_none());

    // 3. Matching head returns Some(measure).
    mismatched.at = Moment(100);
    let put_good = Change::from_batch(
        core_rows::store::Batch::new().put(Draft::of(
            measure_key(&rec_id),
            KIND_RUN_MEASURE,
            pl,
            &mismatched,
        )),
        &stamp,
    );
    writer.apply(put_good).unwrap();
    let found = measure_for_receipt(&store.snapshot(), &rec_id).expect("matching measure");
    assert_eq!(found, mismatched);
}

#[test]
fn decode_form_top_map_extracts_team_and_launch_fields_cleanly() {
    #[derive(Serialize)]
    struct StubTeam {
        task: Id,
        team: Id,
        pattern: String,
        members: Vec<Id>,
    }
    let row = StubTeam {
        task: id(1),
        team: id(2),
        pattern: "committee".to_string(),
        members: vec![id(3), id(4)],
    };
    let bytes = core_rows::form::encode(&row).unwrap();
    let map = decode_form_top_map(&bytes).expect("form map decodes");
    assert!(map.contains_key("task"));
    assert!(map.contains_key("team"));
    assert!(map.contains_key("pattern"));
    assert!(map.contains_key("members"));
}

#[test]
fn required_live_loss_and_sweep_invalidate_measure_and_reverse_deps() {
    let (store, mut writer) = Store::open_in_memory();
    let pl = place(11);
    let actor = Holder::person(id(12));
    let rec_id = ReceiptId(id(13));
    let call_id = CallId(id(14));
    let src_key = RowKey::by_id(Name::new("stub.source"), id(15));
    let stamp = Stamp {
        who: actor.id,
        when: Moment(200),
        basis: rec_id.0,
        machine: id(16),
    };

    // Put source row + receipt head + measure + reverse dependency entry.
    let src_draft = Draft::in_form(src_key.clone(), Name::new("stub.source"), pl, &42u64).unwrap();
    writer
        .apply(Change::from_batch(Batch::new().put(src_draft), &stamp))
        .unwrap();
    let src_ver = store.snapshot().get(&src_key).unwrap().version();

    let head = Receipt {
        id: rec_id,
        call: call_id,
        verb: Name::new("stub.act"),
        actor,
        for_whom: actor,
        place: pl,
        at: Moment(200),
        machine: id(16),
        under: Vec::new(),
        end: ReceiptEnd::Applied,
        word: None,
        changed: Vec::new(),
        acts: Vec::new(),
        outer: None,
        proved: None,
        made_with: None,
        carried: None,
        cost: None,
        partial: false,
        versions_beside: Vec::new(),
    };
    let mut m = sample_measure(
        13,
        14,
        200,
        CallOutcome::Applied,
        CallKind::Work,
        TeamRedundancy::Unknown,
        SettlementStage::Held,
        None,
    );
    m.verb = Name::new("stub.act");
    m.place = pl;
    m.proof.actor = actor;
    m.proof.machine = id(16);
    m.dependencies = vec![SourceWitness {
        key: src_key.clone(),
        version: src_ver,
        place: pl,
        role: DepRole::ProducerSource,
        required_live: true,
    }];

    let mut batch = Batch::new()
        .put(
            Draft::in_form(
                RowKey::by_id(TABLE_RECEIPT, rec_id.0),
                TABLE_RECEIPT,
                pl,
                &head,
            )
            .unwrap(),
        )
        .put(Draft::of(measure_key(&rec_id), KIND_RUN_MEASURE, pl, &m));
    for op in measure_dep_ops(DepTarget::Measure(m.receipt), &m.dependencies, pl, &stamp) {
        if let Op::Put { key, row } = op {
            batch = batch.put(Draft {
                key,
                kind: row.kind,
                place: row.place,
                body: row.body,
                readers: row.readers,
            });
        }
    }
    writer.apply(Change::from_batch(batch, &stamp)).unwrap();

    assert!(has_dependent_measures(&store.snapshot(), &src_key));
    assert_eq!(measure_for_receipt(&store.snapshot(), &rec_id), Some(m));

    // Deleting the required_live source row makes lookup immediately fail closed.
    writer
        .apply(Change::from_batch(
            Batch::new().delete(src_key.clone()),
            &stamp,
        ))
        .unwrap();
    assert!(measure_for_receipt(&store.snapshot(), &rec_id).is_none());

    // Sweeping removes both the stale measure row and its reverse dependency entry.
    let sweep = sweep_erased_or_redacted(&store.snapshot(), &[src_key.clone()]);
    writer.apply(Change::from_batch(sweep, &stamp)).unwrap();
    let snap = store.snapshot();
    assert!(snap.get(&measure_key(&rec_id)).is_none());
    assert!(!has_dependent_measures(&snap, &src_key));
}

#[test]
fn normalize_witnesses_preserves_post_write_version_across_served_inner_and_outer_reads() {
    let key = RowKey::by_id(Name::new("stub.task"), id(300));
    let pl = place(301);
    let v_old = id(302);
    let v_pre = id(303);
    let v_post = id(304);
    let w = |version: Id, role: DepRole, required_live: bool| SourceWitness {
        key: key.clone(),
        version,
        place: pl,
        role,
        required_live,
    };

    // Write followed by Served + InnerRead + OuterRead must retain post-write version & write role.
    let res = normalize_witnesses(vec![
        w(v_post, DepRole::ProducerSource, true),
        w(v_pre, DepRole::Served, false),
        w(v_pre, DepRole::InnerRead, false),
        w(v_pre, DepRole::OuterRead, false),
    ]);
    assert_eq!(res, vec![w(v_post, DepRole::ProducerSource, true)]);

    // Changed followed by Served + InnerRead + OuterRead must not downgrade or clobber version.
    let res = normalize_witnesses(vec![
        w(v_post, DepRole::Changed, false),
        w(v_pre, DepRole::Served, false),
        w(v_pre, DepRole::InnerRead, false),
        w(v_pre, DepRole::OuterRead, false),
    ]);
    assert_eq!(res, vec![w(v_post, DepRole::Changed, false)]);

    // JoinedSource + ProducerSource + reads + Changed keeps post-write version, ProducerSource, live=true.
    let res = normalize_witnesses(vec![
        w(v_old, DepRole::JoinedSource, true),
        w(v_post, DepRole::ProducerSource, true),
        w(v_pre, DepRole::Served, false),
        w(v_pre, DepRole::InnerRead, false),
        w(v_pre, DepRole::OuterRead, false),
        w(v_post, DepRole::Changed, false),
    ]);
    assert_eq!(res, vec![w(v_post, DepRole::ProducerSource, true)]);

    // Reads before write also normalize to post-write version & strongest role.
    let res = normalize_witnesses(vec![
        w(v_pre, DepRole::Served, false),
        w(v_pre, DepRole::InnerRead, false),
        w(v_pre, DepRole::OuterRead, false),
        w(v_post, DepRole::ProducerSource, true),
    ]);
    assert_eq!(res, vec![w(v_post, DepRole::ProducerSource, true)]);

    // Pure reads without a write retain direct Served over InnerRead.
    let res = normalize_witnesses(vec![
        w(v_pre, DepRole::InnerRead, false),
        w(v_pre, DepRole::Served, false),
    ]);
    assert_eq!(res, vec![w(v_pre, DepRole::Served, false)]);
}

fn arb_life() -> impl Strategy<Value = Life> {
    prop_oneof![
        Just(Life::Unknown),
        Just(Life::Ready),
        Just(Life::Claimed),
        Just(Life::Running),
        Just(Life::PersonWait),
        Just(Life::OtherWait),
        Just(Life::Stopping),
        Just(Life::Unconfirmed),
        Just(Life::GivenBack),
        Just(Life::Done),
        Just(Life::Failed),
        Just(Life::Lapsed),
        Just(Life::Revoked),
        Just(Life::Cancelled),
        Just(Life::StoodDown),
        Just(Life::WrittenOff),
    ]
}

proptest! {
    #[test]
    fn prop_run_measure_form_round_trips_deterministically(
        receipt_tag in 1u64..1000,
        call_tag in 1u64..1000,
        at_ms in 0u64..1_000_000,
        outcome_idx in 0usize..6,
        kind_idx in 0usize..5,
        red_idx in 0usize..4,
        stage_idx in 0usize..4,
        spent in proptest::option::of(0u64..100_000),
    ) {
        let outcomes = [
            CallOutcome::Applied,
            CallOutcome::Refused,
            CallOutcome::Held,
            CallOutcome::Dropped,
            CallOutcome::IntentWritten,
            CallOutcome::OutcomeRecorded,
        ];
        let kinds = [
            CallKind::Work,
            CallKind::Read,
            CallKind::Wait,
            CallKind::Outcome,
            CallKind::System,
        ];
        let reds = [
            TeamRedundancy::Unknown,
            TeamRedundancy::Alone,
            TeamRedundancy::Planned,
            TeamRedundancy::Exclusive,
        ];
        let stages = [
            SettlementStage::Held,
            SettlementStage::Spent,
            SettlementStage::GivenBack,
            SettlementStage::WrittenOff,
        ];
        let m = sample_measure(
            receipt_tag,
            call_tag,
            at_ms,
            outcomes[outcome_idx],
            kinds[kind_idx],
            reds[red_idx],
            stages[stage_idx],
            spent,
        );
        let p1 = postcard::to_allocvec(&m).expect("postcard encodes");
        let p_dec: RunMeasure = postcard::from_bytes(&p1).expect("postcard decodes");
        let p2 = postcard::to_allocvec(&p_dec).expect("postcard re-encodes");
        prop_assert_eq!(&m, &p_dec);
        prop_assert_eq!(p1, p2);
        let bytes1 = core_rows::form::encode(&m).expect("form encodes");
        let decoded: RunMeasure = core_rows::form::decode(&bytes1).expect("form decodes");
        let bytes2 = core_rows::form::encode(&decoded).expect("form re-encodes");
        prop_assert_eq!(&m, &decoded);
        prop_assert_eq!(bytes1, bytes2);
    }

    #[test]
    fn prop_hold_take_keys_disjoint_across_takes_and_plain_read_key_isolation(
        hold_a in 1u64..500,
        take_a in 0u32..100,
        take_b in 0u32..100,
        rec_a in 1u64..500,
        rec_b in 1u64..500,
    ) {
        let ha = HoldId(id(hold_a));
        if take_a != take_b {
            prop_assert_ne!(hold_take_key(ha, take_a), hold_take_key(ha, take_b));
        }
        let ra = ReceiptId(id(rec_a));
        let rb = ReceiptId(id(rec_b));
        let src = RowKey::by_id(Name::new("memory.record"), id(hold_a));
        prop_assert!(is_plain_read_measure_key(&measure_key(&ra), &ra));
        prop_assert!(is_plain_read_measure_key(&dep_key_for_measure(&src, ra), &ra));
        if rec_a != rec_b {
            prop_assert!(!is_plain_read_measure_key(&measure_key(&rb), &ra));
            prop_assert!(!is_plain_read_measure_key(&dep_key_for_measure(&src, rb), &ra));
        }
        // Index-target reverse deps and shared index keys are never allowed on plain-read batching.
        let idx_bytes = task_standing_key(place(1), id(hold_a));
        let shared_key = RowKey::new(crate::kinds::TABLE_RUN_MEASURE_INDEX, idx_bytes.clone());
        prop_assert!(!is_plain_read_measure_key(&shared_key, &ra));
        prop_assert!(!is_plain_read_measure_key(&dep_key_for_index(&src, &idx_bytes), &ra));
        // Distinct places or distinct producers produce disjoint standing/start index keys.
        prop_assert_ne!(
            task_standing_key(place(1), id(hold_a)),
            task_standing_key(place(2), id(hold_a)),
        );
        prop_assert_ne!(
            start_binding_key(place(1), &Name::new("pack_a"), id(hold_a)),
            start_binding_key(place(1), &Name::new("pack_b"), id(hold_a)),
        );
    }

    #[test]
    fn prop_wait_event_classification_never_opens_or_closes_unknown(
        seq in proptest::collection::vec(arb_life(), 1..30),
    ) {
        let mut open: Option<WaitClass> = None;
        let mut prev: Option<Life> = None;
        for life in seq {
            if let Some(ev) = classify_wait_event(prev, life) {
                match ev {
                    WaitTransition::Opened(w) => {
                        prop_assert_ne!(w, WaitClass::Unknown);
                        prop_assert_eq!(open, None);
                        open = Some(w);
                    }
                    WaitTransition::Closed(w) => {
                        prop_assert_ne!(w, WaitClass::Unknown);
                        prop_assert_eq!(open, Some(w));
                        open = None;
                    }
                    WaitTransition::Switched { closed, opened } => {
                        prop_assert_ne!(closed, WaitClass::Unknown);
                        prop_assert_ne!(opened, WaitClass::Unknown);
                        prop_assert_ne!(closed, opened);
                        prop_assert_eq!(open, Some(closed));
                        open = Some(opened);
                    }
                }
            }
            prev = Some(life);
        }
    }

    #[test]
    fn prop_decode_form_top_map_never_panics_on_arbitrary_bytes(
        bytes in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        let _ = decode_form_top_map(&bytes);
    }

    #[test]
    fn prop_normalize_witnesses_retains_last_write_strongest_role_and_is_idempotent(
        entries in proptest::collection::vec((0usize..6, 1u64..1000, 1u64..50, any::<bool>()), 1..24),
    ) {
        let roles = [
            DepRole::Served,
            DepRole::InnerRead,
            DepRole::OuterRead,
            DepRole::Changed,
            DepRole::ProducerSource,
            DepRole::JoinedSource,
        ];
        let rank = |r: DepRole| -> u8 {
            match r {
                DepRole::ProducerSource => 5,
                DepRole::Changed => 4,
                DepRole::Served => 3,
                DepRole::InnerRead => 2,
                DepRole::OuterRead => 1,
                DepRole::JoinedSource => 0,
            }
        };
        let key = RowKey::by_id(Name::new("stub.prop"), id(77));
        let raw: Vec<SourceWitness> = entries
            .iter()
            .map(|&(r_idx, v_tag, p_tag, live)| SourceWitness {
                key: key.clone(),
                version: id(v_tag),
                place: place(p_tag),
                role: roles[r_idx],
                required_live: live,
            })
            .collect();

        let normalized = normalize_witnesses(raw.clone());
        prop_assert_eq!(normalized.len(), 1);
        let got = &normalized[0];

        let expected_ver_src = raw
            .iter()
            .rfind(|w| matches!(w.role, DepRole::Changed | DepRole::ProducerSource))
            .unwrap_or_else(|| raw.last().unwrap());
        let expected_role = raw
            .iter()
            .map(|w| w.role)
            .max_by_key(|&r| rank(r))
            .unwrap();
        let expected_live = raw.iter().any(|w| w.required_live);

        prop_assert_eq!(got.version, expected_ver_src.version);
        prop_assert_eq!(got.place, expected_ver_src.place);
        prop_assert_eq!(got.role, expected_role);
        prop_assert_eq!(got.required_live, expected_live);
        prop_assert_eq!(normalize_witnesses(normalized.clone()), normalized);
    }

    #[test]
    fn prop_erase_and_redaction_metadata_and_side_rows_never_survive_or_leak(
        raw_bytes in proptest::collection::vec(any::<u8>(), 1..48),
        role_idx in 0usize..6,
        required_live in any::<bool>(),
    ) {
        let roles = [
            DepRole::Served,
            DepRole::InnerRead,
            DepRole::OuterRead,
            DepRole::Changed,
            DepRole::ProducerSource,
            DepRole::JoinedSource,
        ];
        let role = roles[role_idx];
        let pl = place(401);
        let ver = id(402);
        let target = RowKey::new(Name::new("skills.load_row"), raw_bytes);
        let other = RowKey::by_id(Name::new("stub.other"), id(403));

        // 1. Erase/redaction/delete lifecycle metadata tables are always dropped on normalization
        // and rejected by `witness_stands`, regardless of key bytes, role, or `required_live`.
        let mark_key = core_memory::mark_key_of(&target);
        let target_bytes = postcard::to_allocvec(&target).unwrap();
        let other_bytes = postcard::to_allocvec(&other).unwrap();
        let metadata_keys = [
            mark_key.clone(),
            RowKey::new(core_memory::shapes::TABLE_ERASE_SWEPT, mark_key.key.clone()),
            RowKey::new(core_memory::shapes::TABLE_ERASED_BY_KEY, mark_key.key.clone()),
            RowKey::new(core_replica::TABLE_ERASE_CARRY, target_bytes.clone()),
            RowKey::new(core_replica::TABLE_ERASE_CONFIRMATION, target_bytes.clone()),
            RowKey::new(core_replica::TABLE_DELETE_MARK, mark_key.key.clone()),
        ];
        let (store, mut writer) = Store::open_in_memory();
        let stamp = Stamp { who: id(404), when: Moment(500), basis: id(405), machine: id(406) };
        for meta_key in &metadata_keys {
            let w = SourceWitness {
                key: meta_key.clone(),
                version: ver,
                place: pl,
                role,
                required_live,
            };
            prop_assert!(normalize_witnesses(vec![w.clone()]).is_empty());
            prop_assert!(!witness_stands(&store.snapshot(), &w));
        }

        // 2. Memory side-rows naming an erased target are matched by `LostSources::affects`,
        // fail closed under `witness_stands` once erased, and are swept by `invalidation_ops` and
        // `sweep_erased_or_redacted`.
        let goes_named = RowKey::new(
            core_memory::TABLE_GOES_WITH,
            [target_bytes.as_slice(), other_bytes.as_slice()].concat(),
        );
        let goes_entity = RowKey::new(
            core_memory::TABLE_GOES_WITH,
            [other_bytes.as_slice(), target_bytes.as_slice()].concat(),
        );
        let side_keys = [
            core_memory::lineage_key(&target),
            core_memory::archive_key_of(&target),
            core_memory::holders_key(&target),
            goes_named,
            goes_entity,
        ];
        let mut lost = LostSources::default();
        lost.erased.insert(target.clone());
        let mark = core_memory::Mark::Erased {
            at: Moment(500),
            case: target.clone(),
            stage: core_memory::PresenceState::ErasedSweepOwed,
            detail: Some(core_memory::EraseCase {
                reach: vec![target.clone()],
                ..core_memory::EraseCase::default()
            }),
            kind: None,
        };
        writer
            .apply(Change::from_batch(
                Batch::new().put(Draft::of(
                    mark_key,
                    core_memory::shapes::KIND_ERASE_MARK,
                    pl,
                    &mark,
                )),
                &stamp,
            ))
            .unwrap();
        let snap = store.snapshot();
        for side_key in &side_keys {
            prop_assert!(lost.affects(side_key));
            let w = SourceWitness {
                key: side_key.clone(),
                version: ver,
                place: pl,
                role,
                required_live,
            };
            prop_assert!(!witness_stands(&snap, &w));
        }

        // Put a measure whose only dependency is `memory.lineage(&target)` and verify both
        // `invalidation_ops` and `sweep_erased_or_redacted` delete it.
        let rec_id = ReceiptId(id(407));
        let mut m = sample_measure(
            407,
            408,
            500,
            CallOutcome::Applied,
            CallKind::Work,
            TeamRedundancy::Unknown,
            SettlementStage::Held,
            None,
        );
        m.dependencies = vec![SourceWitness {
            key: core_memory::lineage_key(&target),
            version: ver,
            place: pl,
            role: DepRole::Changed,
            required_live: false,
        }];
        writer
            .apply(Change::from_batch(
                Batch::new().put(Draft::of(measure_key(&rec_id), KIND_RUN_MEASURE, pl, &m)),
                &stamp,
            ))
            .unwrap();
        let before = store.snapshot();
        prop_assert!(has_dependent_measures(&before, &target));
        let after = CommitView::new(&before, &[]);
        let (inv_ops, _) = invalidation_ops(&before, &after, &lost);
        let expected_delete = Op::Delete {
            key: measure_key(&rec_id),
        };
        prop_assert!(inv_ops.contains(&expected_delete));
        let sweep = sweep_erased_or_redacted(&before, std::slice::from_ref(&target));
        let swept = sweep
            .wants
            .iter()
            .any(|w| matches!(w, core_rows::store::Want::Delete(k) if *k == measure_key(&rec_id)));
        prop_assert!(swept);
    }
}

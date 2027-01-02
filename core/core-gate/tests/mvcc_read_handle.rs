//! Gate reads: pinned snapshots and subscription invalidation across commits.

mod precision_sub_invalidation;

use core_base::register::Name;
use core_decls::grant::{GrantKind, Holder, keys as grant_keys};
use core_decls::schedule::DAY_MS;
use core_decls::setting::Value as SettingValue;
use core_gate::core_body::part_b::vault::{RECEIPTS, ReceiptsAsk};
use core_gate::{CallAnswer, CallId, CallReq, PinnedRead, PureReadOutcome, Times};
use core_grant::Reach;
use core_people::Presented;
use core_rows::scope::Moment;
use core_secret::KeyHandle;
use proofs_host::calling_pack::CALL;
use proofs_host::read_pair::{HOOKED, LOGGED, ONE, PAIR, open, request};
use proofs_host::{Vault, decode, done, frame, log_place};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Mutex};

fn observation(pin: &PinnedRead, req: &CallReq, times: Times) -> usize {
    let result = pin.try_call_pure_read(req, times, None);
    let PureReadOutcome::Done { output, .. } = result else {
        panic!("a pair of pure reads must run without the writer: {result:?}");
    };
    let (outer, inner): ((u64, usize), (u64, usize)) = decode(&output);
    assert_eq!(outer, inner);
    assert_eq!(outer.0, pin.seq());
    outer.1
}

#[test]
fn mvcc_read_handle_matches_gate_call_and_isolates_snapshots_across_commits() {
    let mut vault = open();
    let handle = vault.host().gate().read_handle();
    let (req, times) = request(&mut vault, PAIR, ONE);
    let old = handle.pin();
    assert_eq!(observation(&old, &req, times), 0);
    done(vault.owner_answer(CALL, &(), log_place()), &CALL);
    let new = handle.pin();
    assert!(new.seq() > old.seq());
    assert_eq!(observation(&old, &req, times), 0);
    assert_eq!(observation(&new, &req, times), 1);
    assert_eq!(vault.host().gate().seq(), new.seq());

    let (mut receipts, times) = request(&mut vault, RECEIPTS, ONE);
    receipts.input = proofs_host::openings::plain(&ReceiptsAsk {
        from: Moment(0),
        to: Moment(u64::MAX),
        after: None,
    })
    .encode();
    let trace = Arc::new(Mutex::new(core_store::ReadTrace::default()));
    let got = handle.try_call_pure_read(&receipts, times, Some(trace.clone()));
    let PureReadOutcome::Done {
        output,
        receipt,
        partial,
    } = got
    else {
        panic!("{got:?}")
    };
    {
        let trace = trace.lock().unwrap();
        let index = core_gate::kinds::RECEIPT_BY_TIME;
        assert_eq!(trace.index_tables.get(&index.name), Some(&index.table));
        assert!(
            trace
                .indexed_ranges
                .contains(&(index.name, 0u64.to_be_bytes().to_vec(), None))
        );
    }
    let (expected, applied) = done(vault.host().call(receipts.clone()), &RECEIPTS);
    assert_eq!(output, expected);
    assert_eq!(receipt.id, applied.id);
    assert_eq!(partial, applied.partial);
    receipts.presented = Presented::OneMachine;
    let PureReadOutcome::Refused(reason) = handle.try_call_pure_read(&receipts, times, None) else {
        panic!("unproved caller")
    };
    let CallAnswer::Refused { refusal, .. } = vault.host().call(receipts) else {
        panic!("unproved caller")
    };
    assert_eq!(reason, refusal);
}

#[test]
fn mvcc_read_handle_serves_16_concurrent_readers_while_writer_commits() {
    let mut vault = open();
    let (req, times) = request(&mut vault, PAIR, ONE);
    let mut denied = req.clone();
    denied.presented = Presented::OneMachine;
    let handle = vault.host().gate().read_handle();
    let start = Barrier::new(17);
    let finished = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..16 {
            scope.spawn(|| {
                let mut seq = handle.seq();
                start.wait();
                loop {
                    let last = finished.load(Ordering::Acquire);
                    let pin = handle.pin();
                    assert!(pin.seq() >= seq);
                    seq = pin.seq();
                    let rows = observation(&pin, &req, times);
                    assert!(matches!(
                        pin.try_call_pure_read(&denied, times, None),
                        PureReadOutcome::Refused(_)
                    ));
                    if last {
                        assert_eq!(rows, 50);
                        break;
                    }
                }
            });
        }
        start.wait();
        let writes = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for _ in 0..50 {
                done(vault.owner_answer(CALL, &(), log_place()), &CALL);
                assert_eq!(handle.seq(), vault.host().gate().seq());
            }
        }));
        finished.store(true, Ordering::Release);
        writes.unwrap();
    });
}

#[test]
fn mvcc_read_handle_defers_writes_and_logged_reads_to_gate_thread() {
    let mut vault = open();
    let handle = vault.host().gate().read_handle();
    let before = handle.seq();
    for (verb, target) in [(CALL, ONE), (HOOKED, ONE), (LOGGED, ONE), (PAIR, CALL)] {
        let (req, times) = request(&mut vault, verb, target);
        assert!(matches!(
            handle.try_call_pure_read(&req, times, None),
            PureReadOutcome::NeedsGateThread
        ));
    }
    assert_eq!(vault.host().gate().seq(), before);
}

fn request_as(
    vault: &mut Vault,
    who: Option<&KeyHandle>,
    tag: &[u8],
    verb: Name,
) -> (CallReq, Times) {
    let at = Moment(vault.now());
    let times = Times {
        recording: at,
        authority: at,
    };
    let call = CallId::of(&[verb.as_str().as_bytes(), ONE.as_str().as_bytes(), tag]);
    let presented = match who {
        Some(key) => {
            let challenge = vault.host().gate().challenge_for(call, times);
            vault.device_keys().proof(key, &challenge.message())
        }
        None => vault
            .host()
            .gate()
            .present_signing_key(call, times)
            .expect("owner key"),
    };
    (
        CallReq {
            call,
            verb,
            input: proofs_host::openings::plain(&ONE).encode(),
            presented,
            for_whom: None,
            place: log_place(),
        },
        times,
    )
}

#[test]
fn pure_read_proof_served_by_read_handle_cannot_be_replayed_to_bind_key() {
    let mut vault = open();
    let member = vault.let_in("member", None);
    vault.give(
        Holder::person(member.person),
        None,
        &[ONE, PAIR],
        Reach::At(log_place()),
    );
    let ungranted = vault.let_in("ungranted", None);
    let handle = vault.host().gate().read_handle();

    let consumed = |vault: &mut Vault, req: &CallReq, times| {
        let err = vault
            .host()
            .gate()
            .bind_key(req.call, &req.presented, times)
            .expect_err("the proof was already consumed");
        assert_eq!(err.word, core_gate::words::CALL_ID_REUSED);
    };
    for (role, key) in [("owner", None), ("member", Some(&member.key))] {
        let tag = format!("{role}-read-handle");
        let (req, times) = request_as(&mut vault, key, tag.as_bytes(), ONE);
        let outcome = handle.try_call_pure_read(&req, times, None);
        assert!(
            matches!(outcome, PureReadOutcome::Done { .. }),
            "{tag}: {outcome:?}"
        );
        consumed(&mut vault, &req, times);

        let tag = format!("{role}-gate-call");
        let (req, times) = request_as(&mut vault, key, tag.as_bytes(), ONE);
        done(vault.host().call(req.clone()), &ONE);
        consumed(&mut vault, &req, times);
    }

    // A caller proved before the grant check spends its proof even if that check fails.
    let (req, times) = request_as(&mut vault, Some(&ungranted.key), b"post-proof-refused", ONE);
    let PureReadOutcome::Refused(reason) = handle.try_call_pure_read(&req, times, None) else {
        panic!("caller without power must be refused")
    };
    assert_eq!(reason.word, core_grant::words::MISSING_POWER);
    consumed(&mut vault, &req, times);
    let (valid, times) = request_as(&mut vault, Some(&member.key), b"pre-proof-refused", ONE);
    let bad = CallReq {
        presented: Presented::OneMachine,
        ..valid.clone()
    };
    assert!(matches!(
        handle.try_call_pure_read(&bad, times, None),
        PureReadOutcome::Refused(_)
    ));
    vault
        .host()
        .gate()
        .bind_key(valid.call, &valid.presented, times)
        .expect("a refusal before proof verification leaves it usable");
}

#[test]
fn agent_pure_read_with_due_grant_last_use_defers_to_gate_writer() {
    let mut vault = open();
    let handle = vault.host().gate().read_handle();
    let agent = vault.let_in_agent("bot", None);
    let grant = vault.give_of_kind(
        Holder::person(agent.person),
        None,
        &[ONE, PAIR],
        Reach::At(log_place()),
        GrantKind::Ordinary,
    );
    vault.put_setting(
        grant_keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
        SettingValue::Int((2 * DAY_MS) as i64),
    );
    let last_use = |vault: &mut Vault| {
        core_grant::access::last_use_of(&vault.host().gate().store_snapshot(), &grant)
            .expect("grant has an initial last use")
    };
    let serve = |vault: &mut Vault, verb: Name, day, writer_due: bool| {
        let tag = format!("agent-day-{day}-writer-{writer_due}");
        let (req, times) = request_as(vault, Some(&agent.key), tag.as_bytes(), verb.clone());
        let before = last_use(vault);
        let result = handle.try_call_pure_read(&req, times, None);
        assert_eq!(last_use(vault), before);
        if writer_due {
            assert!(
                matches!(result, PureReadOutcome::NeedsGateThread),
                "{tag}, {verb}: {result:?}"
            );
            done(vault.host().call(req), &verb);
            assert_eq!(last_use(vault), times.recording);
        } else {
            assert!(
                matches!(result, PureReadOutcome::Done { .. }),
                "{tag}, {verb}: {result:?}"
            );
        }
    };
    for verb in [ONE, PAIR] {
        serve(&mut vault, verb, 0, false);
    }
    for day in 1..=3 {
        let before = last_use(&mut vault);
        vault.tick_after(DAY_MS);
        assert_eq!(last_use(&mut vault), before);
        serve(&mut vault, ONE, day, true);
        serve(&mut vault, ONE, day, false);
        if day == 1 {
            // The inner pack's own Grant is still due after the direct read.
            serve(&mut vault, PAIR, day, true);
            serve(&mut vault, PAIR, day, false);
        }
    }
}

#[test]
fn gate_registers_lineage_by_source_index_on_open() {
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use core_memory::lineage::LINEAGE_BY_SOURCE;
    use core_memory::shapes::KIND_RECORD;
    use core_rows::memory::Source;
    use core_rows::scope::level;
    use core_rows::store::{RowKey, View};
    use proofs_host::Build;

    let mut vault = Vault::open(Build::default());
    let place = log_place();
    let source = vault.keep_record("source record", place);
    let put = PutRecordInput {
        kind: KIND_RECORD,
        text: "derived record".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: vec![source.clone()],
        origin: b"gate-lineage-index-derived".to_vec(),
        occurred: None,
    };
    let frame = proofs_host::openings::at(place, &put);
    let derived: RowKey = decode(&done(vault.owner_frame(PUT_RECORD, frame, place), &PUT_RECORD).0);

    let snapshot = vault.host().gate().store_snapshot();
    let indexed = snapshot
        .indexed(&LINEAGE_BY_SOURCE, &core_memory::lineage_key(&source).key)
        .expect("Gate::new must register LINEAGE_BY_SOURCE on open");
    let expected = core_memory::lineage_key(&derived).key;
    assert!(
        indexed.iter().any(|(k, _)| *k == expected),
        "LINEAGE_BY_SOURCE must contain the derived row under its source key"
    );
}

fn create_note(v: &mut Vault, kind: &str, title: &str, text: &str) -> pack_notes::forms::Created {
    let args = pack_notes::forms::CreateArgs {
        kind: kind.into(),
        title: title.into(),
        text: text.into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Default::default(),
        source: Some(core_rows::memory::Source::UserStated),
        written_from: Vec::new(),
        origin: None,
    };
    v.owner(pack_notes::verbs::CREATE, &args, log_place())
}

mod read_view_settings {
    use super::*;
    use core_decls::setting::PlaceKind;
    use core_gate::call::read_view::PureReadOutcome as OffLoop;
    use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
    use core_pack_api::Answer;
    use core_rows::scope::Place;
    use core_rows::store::RowKey;
    use pack_notes::forms::{KindArgs, KindNamed, KindSeen, ListArgs, NoteSeen};
    use pack_notes::note_kinds::{Extraction, Level, Retention};
    use pack_notes::{keys, kinds, verbs};
    use proofs_host::Build;

    fn register(v: &mut Vault) {
        let kind = KindArgs {
            kind: "memo".into(),
            name: "Memo".into(),
            extraction: Extraction::Allowed,
            level: Level::Vault,
            retention: Retention::Durable,
            archive_after_days: None,
        };
        let _: KindNamed = v.owner(verbs::KIND_REGISTER, &kind, log_place());
    }

    fn same(v: &mut Vault, verb: Name, args: Vec<u8>) -> Vec<u8> {
        let (mut request, times) = request_as(v, None, b"off-loop", verb.clone());
        request.input = frame(args.clone());
        let view = v.host().gate().read_view();
        let got = view.eval_pure_read(request, times, times);
        let OffLoop::Done(CallAnswer::Done { output, .. }) = got else {
            panic!("{verb} did not finish on the snapshot: {got:?}");
        };
        let (mut request, _) = request_as(v, None, b"inline", verb.clone());
        request.input = frame(args);
        assert_eq!(output, done(v.host().call(request), &verb).0);
        output
    }

    #[test]
    fn registered_kind_settings_run_on_the_read_view() {
        let decl = pack_notes::declaration();
        let mut v = Vault::open(Build::default().with_pack(decl.clone(), pack_notes::body()));
        v.install(&decl);
        register(&mut v);
        let listed: Vec<KindSeen> = v.owner(verbs::KINDS, &(), log_place());
        let row = listed
            .into_iter()
            .find(|k| k.kind == "memo")
            .unwrap()
            .key
            .unwrap();
        let slot = RowSlotValue {
            at: RowSlot {
                key: keys::KIND_ARCHIVE_AFTER,
                kind: kinds::KIND,
                row,
                person: None,
            },
            value: SettingValue::Int(17),
        };
        let answer = v.owner_answer(SET_AT_ROW, &slot, log_place());
        v.done_or_confirmed(answer, &SET_AT_ROW);
        let made = create_note(&mut v, "memo", "Depth", "two metres");
        let args = postcard::to_allocvec(&ListArgs::default()).unwrap();
        let notes: Vec<NoteSeen> = decode(&same(&mut v, verbs::LIST, args));
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].note, made.note);
        let kinds: Vec<KindSeen> = decode(&same(&mut v, verbs::KINDS, vec![]));
        assert!(
            kinds
                .iter()
                .any(|k| k.kind == "memo" && k.archive_after_days == Some(17))
        );
    }

    #[test]
    fn refusals_match_for_row_place_person_and_origin() {
        let mut decl = pack_notes::declaration();
        // Exercise the person-at-row guard, not just rejection of an unsupported slot.
        let level = decl
            .keys
            .iter_mut()
            .find(|k| k.name == keys::KIND_LEVEL)
            .unwrap();
        level.places.push(PlaceKind::PersonAtRow);
        // Return the refusals as data so both adapters must answer, not retry a refused verb.
        let probe = proofs_host::openings::overlaid(
            &decl,
            pack_notes::body(),
            |_, verb, _, view, _, core| {
                if *verb != verbs::KINDS {
                    return None;
                }
                let (key, _) = view.scan(&kinds::KIND, b"").pop().unwrap();
                let row = RowKey::new(kinds::KIND, key);
                let other = CallId::of(&[b"someone else"]).0;
                let words = [
                    core.setting_at_row(&keys::KIND_LEVEL, &kinds::KIND, &row, Some(other))
                        .unwrap_err()
                        .word,
                    core.setting_at(&keys::KIND_LEVEL, &Place::whole_world(other))
                        .unwrap_err()
                        .word,
                    core.setting_of_person(&keys::LIST_COUNT_DEFAULT, other)
                        .unwrap_err()
                        .word,
                    core.setting_origin(&ONE).err().unwrap().word,
                    core.setting_origin_for_machine(&keys::KIND_LEVEL, other)
                        .err()
                        .unwrap()
                        .word,
                ];
                Some(Ok(Answer {
                    output: postcard::to_allocvec(&words).unwrap(),
                    ..Answer::default()
                }))
            },
        );
        let mut v = Vault::open(Build::default().with_pack(decl.clone(), probe));
        v.install(&decl);
        register(&mut v);
        let words: [Name; 5] = decode(&same(&mut v, verbs::KINDS, Vec::new()));
        assert_eq!(
            words,
            [
                core_gate::core_body::part_a::words::OUTSIDE_THE_PLACE,
                core_setting::words::OUTSIDE_THE_JUDGED_PLACE,
                core_setting::words::ANOTHER_PERSONS_VALUE,
                core_setting::words::UNKNOWN_KEY,
                core_setting::words::PLACE_NOT_ADMITTED,
            ]
        );
    }
}

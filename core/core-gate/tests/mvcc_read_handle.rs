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
    receipts.input = frame(
        postcard::to_allocvec(&ReceiptsAsk {
            from: Moment(0),
            to: Moment(u64::MAX),
            after: None,
        })
        .unwrap(),
    );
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
    target: Name,
) -> (CallReq, Times) {
    let at = Moment(vault.now());
    let times = Times {
        recording: at,
        authority: at,
    };
    let call = CallId::of(&[verb.as_str().as_bytes(), target.as_str().as_bytes(), tag]);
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
            input: frame(postcard::to_allocvec(&target).unwrap()),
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

    // 1. Owner pure read served via read_handle cannot be replayed to bind_key (matching Gate::call).
    let (owner_req, owner_times) = request_as(&mut vault, None, b"owner-read-handle", ONE, ONE);
    assert!(matches!(
        handle.try_call_pure_read(&owner_req, owner_times, None),
        PureReadOutcome::Done { .. }
    ));
    let err = vault
        .host()
        .gate()
        .bind_key(owner_req.call, &owner_req.presented, owner_times)
        .expect_err("owner pure-read proof served by read_handle must not bind a key");
    assert_eq!(err.word, core_gate::words::CALL_ID_REUSED);

    let (owner_gate_req, owner_gate_times) =
        request_as(&mut vault, None, b"owner-gate-call", ONE, ONE);
    done(vault.host().call(owner_gate_req.clone()), &ONE);
    let gate_err = vault
        .host()
        .gate()
        .bind_key(
            owner_gate_req.call,
            &owner_gate_req.presented,
            owner_gate_times,
        )
        .expect_err("owner pure-read proof served by Gate::call must not bind a key");
    assert_eq!(gate_err.word, core_gate::words::CALL_ID_REUSED);

    // 2. Non-Owner pure read served via read_handle cannot be replayed to bind_key (matching Gate::call).
    let (member_req, member_times) = request_as(
        &mut vault,
        Some(&member.key),
        b"member-read-handle",
        ONE,
        ONE,
    );
    assert!(matches!(
        handle.try_call_pure_read(&member_req, member_times, None),
        PureReadOutcome::Done { .. }
    ));
    let err = vault
        .host()
        .gate()
        .bind_key(member_req.call, &member_req.presented, member_times)
        .expect_err("non-owner pure-read proof served by read_handle must not bind a key");
    assert_eq!(err.word, core_gate::words::CALL_ID_REUSED);

    let (member_gate_req, member_gate_times) =
        request_as(&mut vault, Some(&member.key), b"member-gate-call", ONE, ONE);
    done(vault.host().call(member_gate_req.clone()), &ONE);
    let gate_err = vault
        .host()
        .gate()
        .bind_key(
            member_gate_req.call,
            &member_gate_req.presented,
            member_gate_times,
        )
        .expect_err("non-owner pure-read proof served by Gate::call must not bind a key");
    assert_eq!(gate_err.word, core_gate::words::CALL_ID_REUSED);

    // 3. Post-proof Refused on read_handle also records the call id so its proof cannot replay.
    let (refused_req, refused_times) = request_as(
        &mut vault,
        Some(&ungranted.key),
        b"post-proof-refused",
        ONE,
        ONE,
    );
    let PureReadOutcome::Refused(reason) =
        handle.try_call_pure_read(&refused_req, refused_times, None)
    else {
        panic!("caller without power must be refused");
    };
    assert_eq!(reason.word, core_grant::words::MISSING_POWER);
    let err = vault
        .host()
        .gate()
        .bind_key(refused_req.call, &refused_req.presented, refused_times)
        .expect_err("post-proof refused read must not bind a key");
    assert_eq!(err.word, core_gate::words::CALL_ID_REUSED);

    // 4. Pre-proof Refused must not pollute reads_answered: a valid handshake for the same call id still binds.
    let (valid_req, pre_times) = request_as(
        &mut vault,
        Some(&member.key),
        b"pre-proof-refused",
        ONE,
        ONE,
    );
    let mut bad_req = valid_req.clone();
    bad_req.presented = Presented::OneMachine;
    assert!(matches!(
        handle.try_call_pure_read(&bad_req, pre_times, None),
        PureReadOutcome::Refused(_)
    ));
    vault
        .host()
        .gate()
        .bind_key(valid_req.call, &valid_req.presented, pre_times)
        .expect("pre-proof refusal must not pollute reads_answered");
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
    let initial_use =
        core_grant::access::last_use_of(&vault.host().gate().store_snapshot(), &grant)
            .expect("give records initial last use");

    // Same day as give: pure reads (direct and nested) run on the read handle.
    let (day0_req, day0_times) = request_as(&mut vault, Some(&agent.key), b"agent-day0", ONE, ONE);
    assert!(matches!(
        handle.try_call_pure_read(&day0_req, day0_times, None),
        PureReadOutcome::Done { .. }
    ));
    let (pair0_req, pair0_times) =
        request_as(&mut vault, Some(&agent.key), b"agent-pair-day0", PAIR, ONE);
    assert!(matches!(
        handle.try_call_pure_read(&pair0_req, pair0_times, None),
        PureReadOutcome::Done { .. }
    ));

    // Day 1 (>= 1 day since give): pure read defers to Gate writer, which records last_uses.
    vault.tick_after(DAY_MS);
    let (day1_req, day1_times) = request_as(&mut vault, Some(&agent.key), b"agent-day1", ONE, ONE);
    assert!(matches!(
        handle.try_call_pure_read(&day1_req, day1_times, None),
        PureReadOutcome::NeedsGateThread
    ));
    assert_eq!(
        core_grant::access::last_use_of(&vault.host().gate().store_snapshot(), &grant),
        Some(initial_use)
    );
    done(vault.host().call(day1_req), &ONE);
    assert_eq!(
        core_grant::access::last_use_of(&vault.host().gate().store_snapshot(), &grant),
        Some(day1_times.recording)
    );

    // Subsequent pure reads on the same day succeed on the read handle.
    let (day1_again, day1_again_times) =
        request_as(&mut vault, Some(&agent.key), b"agent-day1-again", ONE, ONE);
    assert!(matches!(
        handle.try_call_pure_read(&day1_again, day1_again_times, None),
        PureReadOutcome::Done { .. }
    ));

    // Nested pure read whose pack Grant last-use is also >= 1 day old defers via nested run,
    // then succeeds on the read handle once served by Gate::call.
    let (pair1_req, pair1_times) =
        request_as(&mut vault, Some(&agent.key), b"agent-pair-day1", PAIR, ONE);
    assert!(matches!(
        handle.try_call_pure_read(&pair1_req, pair1_times, None),
        PureReadOutcome::NeedsGateThread
    ));
    done(vault.host().call(pair1_req), &PAIR);
    let (pair1_again, pair1_again_times) = request_as(
        &mut vault,
        Some(&agent.key),
        b"agent-pair-day1-again",
        PAIR,
        ONE,
    );
    assert!(matches!(
        handle.try_call_pure_read(&pair1_again, pair1_again_times, None),
        PureReadOutcome::Done { .. }
    ));

    // Continuing daily reads past the 2-day pause window never triggers grant.paused.
    vault.tick_after(DAY_MS);
    let (day2_req, day2_times) = request_as(&mut vault, Some(&agent.key), b"agent-day2", ONE, ONE);
    assert!(matches!(
        handle.try_call_pure_read(&day2_req, day2_times, None),
        PureReadOutcome::NeedsGateThread
    ));
    done(vault.host().call(day2_req), &ONE);
    assert_eq!(
        core_grant::access::last_use_of(&vault.host().gate().store_snapshot(), &grant),
        Some(day2_times.recording)
    );

    vault.tick_after(DAY_MS);
    let (day3_req, day3_times) = request_as(&mut vault, Some(&agent.key), b"agent-day3", ONE, ONE);
    assert!(matches!(
        handle.try_call_pure_read(&day3_req, day3_times, None),
        PureReadOutcome::NeedsGateThread
    ));
    done(vault.host().call(day3_req), &ONE);
    assert_eq!(
        core_grant::access::last_use_of(&vault.host().gate().store_snapshot(), &grant),
        Some(day3_times.recording)
    );
    let (day3_again, day3_again_times) =
        request_as(&mut vault, Some(&agent.key), b"agent-day3-again", ONE, ONE);
    assert!(matches!(
        handle.try_call_pure_read(&day3_again, day3_again_times, None),
        PureReadOutcome::Done { .. }
    ));
}

#[test]
fn gate_registers_lineage_by_source_index_on_open() {
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use core_memory::lineage::LINEAGE_BY_SOURCE;
    use core_memory::shapes::KIND_RECORD;
    use core_pack_api::ActInput;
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
    let frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&put).expect("encode PutRecordInput"),
        ..ActInput::default()
    };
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

mod read_view_settings {
    use super::*;
    use core_decls::setting::PlaceKind;
    use core_gate::call::read_view::PureReadOutcome as OffLoop;
    use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
    use core_pack_api::Answer;
    use core_rows::memory::Source;
    use core_rows::scope::Place;
    use core_rows::store::RowKey;
    use pack_notes::forms::{
        CreateArgs, Created, KindArgs, KindNamed, KindSeen, ListArgs, NoteSeen,
    };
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
        let (mut request, times) = request_as(v, None, b"off-loop", verb.clone(), ONE);
        request.input = frame(args.clone());
        let view = v.host().gate().read_view();
        let got = view.eval_pure_read(request, times, times);
        let OffLoop::Done(CallAnswer::Done { output, .. }) = got else {
            panic!("{verb} did not finish on the snapshot: {got:?}");
        };
        let (mut request, _) = request_as(v, None, b"inline", verb.clone(), ONE);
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
        let note = CreateArgs {
            kind: "memo".into(),
            title: "Depth".into(),
            text: "two metres".into(),
            tags: Vec::new(),
            about: Vec::new(),
            overrides: Default::default(),
            source: Source::UserStated,
            written_from: Vec::new(),
            origin: None,
        };
        let made: Created = v.owner(verbs::CREATE, &note, log_place());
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

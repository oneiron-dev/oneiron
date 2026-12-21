//! Unit tests for `pack-agent-dispatch`: declaration validity, form walking, body pin agreement,
//! wire form compatibility, and child id determinism.

use crate::forms::*;
use crate::{PACK, body, child_id, declaration, forms, ports, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{Callers, CompiledBody, FormNames, PlaceFrom};

#[test]
fn declaration_validates_and_matches_body_pin() {
    let decl = declaration();
    assert_eq!(decl.name, PACK);
    assert!(core_pack::validate(&decl).is_ok());
    assert_eq!(decl.pin(), body().pin());
    assert_eq!(decl.content_hash(), declaration().content_hash());

    let spawn = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::SPAWN)
        .expect("dispatch.spawn declared");
    assert!(spawn.is_write());
    assert_eq!(spawn.place, PlaceFrom::Call);
    assert_eq!(spawn.callers, Callers::HoldersOfPower);

    let step = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::STEP)
        .expect("dispatch.step declared");
    assert!(step.is_write());
    assert_eq!(step.callers, Callers::CoreOnly);

    let seat_port = decl
        .ports_offered
        .iter()
        .find(|p| p.name == ports::SEAT)
        .expect("dispatch.seat offered");
    assert!(seat_port.operation(&ports::SEAT_DESCRIBE).is_some());
    assert!(seat_port.operation(&ports::SEAT_RUN).is_some());
    assert!(seat_port.operation(&ports::SEAT_NOTE).is_some());

    // Requests only its own work entry power and the `agentdef` / `memory.read` setup powers —
    // never `memory.write` or any power over the targets a child forwards.
    let expected_powers: std::collections::BTreeSet<Name> = [
        verbs::STEP,
        verbs::CURSOR_MOVE,
        crate::outside::AGENTDEF_GET,
        crate::outside::AGENTDEF_SEAT_OF,
        crate::outside::TASKS_GET,
        crate::outside::MODEL_GENERATE_UNKEPT,
        crate::outside::MODEL_BIND,
        crate::outside::MODEL_ATTEMPT_FREE_UNKEPT,
        crate::outside::BOARD_FRAME_PEEK,
        crate::outside::RECALL_ASK,
        core_pack_api::decls::grant::powers::READ,
    ]
    .into_iter()
    .collect();
    assert_eq!(decl.grant_asked.powers, expected_powers);
    assert!(
        !decl
            .grant_asked
            .powers
            .contains(&core_pack_api::decls::grant::powers::WORK)
    );
}

#[test]
fn every_form_the_declaration_names_is_walked_once() {
    let mut walked = FormNames::default();
    forms(&mut walked);
    let against = walked.against(&declaration());
    assert!(against.is_ok(), "{against:?}");
}

#[test]
fn wire_forms_match_agent_loop_seat_bytes() {
    let p = Purpose::new("dispatch.tests");
    let asker = Id::of(p, &[b"asker"]);
    let child = child_id(&asker, &Id::of(p, &[b"key"]));
    let agent = Id::of(p, &[b"agent"]);
    let def = Id::of(p, &[b"def"]);
    let place = Place::whole_world(Id::of(p, &[b"world"]));
    let prompt = RowKey::by_id(Name::new("memory.record"), Id::of(p, &[b"prompt"]));

    let ours = SeatRun {
        run: RunRef::Child { asker, child },
        id: child,
        agent,
        landed: 2,
        wakes: Vec::new(),
        line: None,
        recipe: None,
        wrap_at: None,
        child: Some(ChildStart {
            definition: def,
            version: 1,
            need: Name::new("dispatch.test_need"),
            prompt: prompt.clone(),
            narrowing: Some(Narrowing {
                verbs: vec![Name::new("notes.create")],
                places: vec![place],
            }),
            parent: Some(Id::of(p, &[b"parent"])),
        }),
        left: Some(b"state".to_vec()),
    };
    let bytes = postcard::to_allocvec(&ours).expect("encodes");
    let loop_run: pack_agent_loop::forms::SeatRun =
        postcard::from_bytes(&bytes).expect("decodes as pack_agent_loop::forms::SeatRun");
    assert_eq!(loop_run.id, child);
    assert_eq!(loop_run.agent, agent);
    assert_eq!(loop_run.landed, 2);
    assert_eq!(loop_run.left.as_deref(), Some(b"state".as_slice()));

    let loop_ended = pack_agent_loop::forms::SeatEnded {
        end: pack_agent_loop::forms::SeatEnd::Parked {
            after_ms: 0,
            left: b"next".to_vec(),
        },
        undone: Vec::new(),
        streams: Vec::new(),
    };
    let ended_bytes = postcard::to_allocvec(&loop_ended).expect("encodes");
    let decoded: SeatEnded = postcard::from_bytes(&ended_bytes).expect("decodes as SeatEnded");
    assert_eq!(
        decoded.end,
        SeatEnd::Parked {
            after_ms: 0,
            left: b"next".to_vec(),
        }
    );
}

#[test]
fn wake_and_advance_forms_and_ids_match_contract() {
    let p = Purpose::new("dispatch.tests");
    let agent = Id::of(p, &[b"agent"]);
    let task = Id::of(p, &[b"task"]);
    let fact = Id::of(p, &[b"fact"]);
    let attempt = Id::of(p, &[b"attempt"]);
    let place = Place::whole_world(Id::of(p, &[b"world"]));
    let cause = Cause {
        kind: crate::outside::TASKS_FACT,
        row: RowKey::new(
            crate::outside::TASKS_FACT,
            [task.to_stored().as_slice(), b"/", fact.to_stored().as_slice()].concat(),
        ),
    };

    assert_eq!(crate::wake_id(&agent, &cause), crate::wake_id(&agent, &cause));
    assert_ne!(
        crate::wake_id(&agent, &cause),
        crate::wake_id(&Id::of(p, &[b"other-agent"]), &cause)
    );
    assert_eq!(
        crate::holder_run_id(&agent, &place, &attempt),
        crate::holder_run_id(&agent, &place, &attempt)
    );
    assert_ne!(
        crate::holder_run_id(&agent, &place, &attempt),
        crate::holder_run_id(&agent, &place, &Id::of(p, &[b"attempt-2"]))
    );

    let wake_args = WakeArgs {
        agent,
        cause: cause.clone(),
        line: None,
        class: None,
        job: None,
        from: None,
    };
    let wake_bytes = postcard::to_allocvec(&wake_args).expect("encodes");
    let decoded_wake: WakeArgs = postcard::from_bytes(&wake_bytes).expect("decodes");
    assert_eq!(decoded_wake, wake_args);

    let woken = Woken {
        wake: crate::wake_id(&agent, &cause),
    };
    let woken_bytes = postcard::to_allocvec(&woken).expect("encodes");
    assert_eq!(
        postcard::from_bytes::<Woken>(&woken_bytes).expect("decodes"),
        woken
    );

    let adv = Advance {
        cause: cause.clone(),
        expected: 0,
    };
    let adv_bytes = postcard::to_allocvec(&adv).expect("encodes");
    assert_eq!(
        postcard::from_bytes::<Advance>(&adv_bytes).expect("decodes"),
        adv
    );

    let out = Advanced {
        run: crate::holder_run_id(&agent, &place, &attempt),
        landed: 1,
        seat: SeatEnded {
            end: SeatEnd::Parked {
                after_ms: 250,
                left: vec![1, 2, 3],
            },
            undone: Vec::new(),
            streams: Vec::new(),
        },
    };
    let out_bytes = postcard::to_allocvec(&out).expect("encodes");
    assert_eq!(
        postcard::from_bytes::<Advanced>(&out_bytes).expect("decodes"),
        out
    );
}

#[test]
fn cursor_state_machine_enforces_single_use_fence_due_and_unknown() {
    use crate::body::advance::{
        PrepareParams, prepare_cursor, settle_cursor_ended, settle_cursor_failed,
        settle_cursor_unknown,
    };
    use core_pack_api::rows::scope::Moment;

    let p = Purpose::new("dispatch.tests.sm");
    let agent = Id::of(p, &[b"agent"]);
    let place = Place::whole_world(Id::of(p, &[b"world"]));
    let task = Id::of(p, &[b"task"]);
    let fact = Id::of(p, &[b"fact"]);
    let attempt = Id::of(p, &[b"attempt"]);
    let cause = Cause {
        kind: crate::outside::TASKS_FACT,
        row: RowKey::new(
            crate::outside::TASKS_FACT,
            [task.to_stored().as_slice(), b"/", fact.to_stored().as_slice()].concat(),
        ),
    };
    let wake = crate::wake_id(&agent, &cause);
    let run = crate::holder_run_id(&agent, &place, &attempt);
    let act1 = Id::of(p, &[b"act1"]);
    let act2 = Id::of(p, &[b"act2"]);
    let act3 = Id::of(p, &[b"act3"]);

    let params = |expected: u64, owner_act: Id| PrepareParams {
        run,
        agent,
        place,
        wake,
        cause: cause.clone(),
        task,
        attempt,
        expected,
        owner_act,
    };

    // First visit must expect 0.
    assert_eq!(
        prepare_cursor(None, &params(1, act1), Moment(100))
            .unwrap_err()
            .word,
        crate::words::EXPECTED_MISMATCH
    );
    let reserved0 = prepare_cursor(None, &params(0, act1), Moment(100)).expect("reserves try 0");
    assert_eq!(reserved0.generation, 1);
    assert_eq!(reserved0.landed, 0);
    assert_eq!(reserved0.sequence_fence, 1);

    // Concurrent or replayed caller while reserved is refused.
    assert_eq!(
        prepare_cursor(Some(&reserved0), &params(0, act2), Moment(100))
            .unwrap_err()
            .word,
        crate::words::RUN_BUSY
    );

    // Wrong generation or wrong owner_act cannot settle.
    assert_eq!(
        settle_cursor_ended(&reserved0, 99, act1, SeatEnd::Ended, Moment(100))
            .unwrap_err()
            .word,
        crate::words::RUN_BUSY
    );
    assert_eq!(
        settle_cursor_ended(&reserved0, 1, act2, SeatEnd::Ended, Moment(100))
            .unwrap_err()
            .word,
        crate::words::RUN_BUSY
    );

    // Park with wait 250ms advances landed to 1 and fence stays at 1.
    let idle1 = settle_cursor_ended(
        &reserved0,
        1,
        act1,
        SeatEnd::Parked {
            after_ms: 250,
            left: vec![7],
        },
        Moment(100),
    )
    .expect("settles park");
    assert_eq!(idle1.generation, 2);
    assert_eq!(idle1.landed, 1);
    assert_eq!(idle1.sequence_fence, 1);

    // Replay of expected 0 is refused; before due moment (350) is refused.
    assert_eq!(
        prepare_cursor(Some(&idle1), &params(0, act2), Moment(400))
            .unwrap_err()
            .word,
        crate::words::EXPECTED_MISMATCH
    );
    assert_eq!(
        prepare_cursor(Some(&idle1), &params(1, act2), Moment(349))
            .unwrap_err()
            .word,
        crate::words::NOT_DUE
    );

    // At due moment 350, expected 1 reserves and bumps sequence_fence to 2.
    let reserved1 =
        prepare_cursor(Some(&idle1), &params(1, act2), Moment(350)).expect("reserves try 1");
    assert_eq!(reserved1.generation, 3);
    assert_eq!(reserved1.landed, 1);
    assert_eq!(reserved1.sequence_fence, 2);

    // Unknown outcome permanently blocks auto-resend.
    let unknown = settle_cursor_unknown(&reserved1, 3, act2).expect("settles unknown");
    assert_eq!(unknown.phase, RunPhase::Unknown);
    assert_eq!(
        prepare_cursor(Some(&unknown), &params(1, act3), Moment(1000))
            .unwrap_err()
            .word,
        crate::words::OUTCOME_UNKNOWN
    );

    // Failed outcome permanently ends the run.
    let failed =
        settle_cursor_failed(&reserved1, 3, act2, crate::words::SEAT_GAVE_BACK).expect("failed");
    assert_eq!(
        prepare_cursor(Some(&failed), &params(1, act3), Moment(1000))
            .unwrap_err()
            .word,
        crate::words::RUN_ENDED
    );
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 33b0d2f1790fd3dad74f3c5c544df68cbc194a0b7452a3eb5391ee040324ba73",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;

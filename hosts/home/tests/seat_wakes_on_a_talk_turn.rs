//! End-to-end proof for `seat-wakes-on-a-talk-turn`:
//! - `dispatch.advance` accepts `wake: { Room: { room, turn } }` for the reader's shown, complete
//!   Talk HEAD at start (rejecting unknown caller fields such as words/history, old branches,
//!   incomplete turns, non-members, wrong places, and non-zero `expected` on a fresh wake).
//! - Proves room, active HEAD, ordered multipart messages, place, and branch via `talk.read.room`,
//!   `talk.read.turn`, and `talk.read.span` with zero writes to Talk.
//! - Binds the run to `(actor, place, room, turn)`; subsequent tries stay anchored to the accepted
//!   wake even after unrelated later posts move Talk HEAD forward, survive real Hold + host close
//!   + reopen reconciliation, and refuse a different cause as a continuation.
//! - Keeps all source keys (`memory.turn` and every `memory.message` row) on `dispatch.cursor`,
//!   `loop.step`, and `loop.window`'s `NewTurn` part; sends the exact multipart task words once at
//!   the free scripted model slot with no IDs and no change of message order.
//! - Supports kept `memory.message` causes via their containing turn (not just a single fragment),
//!   refuses hidden/withdrawn causes with zero new model calls, and respects `FromNow` room history.

mod seat_window_support;

use core_memory::{Lineage, lineage_of};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{FormNames, named_by};
use host_node::forms::Forms;
use pack_agent_dispatch::forms::{Advance, AdvanceRequest, AdvanceWake, Advanced, Cause, SeatEnd};
use pack_agent_dispatch::{kinds as dispatch_kinds, room_run_id, verbs as dispatch_verbs};
use pack_agent_loop::forms::{
    Cause as LoopCause, MessageClass as LoopMessageClass, RunRef as LoopRunRef,
    SeatRun as LoopSeatRun, StepEnd, StepPart, StepRow, WakeCarried as LoopWakeCarried, Window,
    WindowAsked, WindowPartName,
};
use pack_agent_loop::{kinds as loop_kinds, verbs as loop_verbs};
use pack_model_routing::forms::Role as ModelRole;
use pack_talk::forms::{End as TalkEnd, PartArgs, PostArgs, Posted, TurnPlacing};
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use seat_window_support::{
    AgentSeat, CliReply, DoorSession, SeatWindowVault, count_table, linked, scan_table, test_id,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::thread;
use std::time::{Duration, Instant};

const PART_1: &str = "Amber-part-one-";
const PART_2: &str = "cobalt-part-two-";
const PART_3: &str = "vermilion-part-three-8419.";
const ROOT_SENTINEL: &str = "root-branch-anchor-1101";
const EARLIER_SENTINEL: &str = "earlier-main-turn-2202";
const OLD_BRANCH_SENTINEL: &str = "old-fork-sibling-3303";
const THREAD_SENTINEL: &str = "unrelated-thread-reply-4404";
const INCOMPLETE_SENTINEL: &str = "incomplete-interrupted-5505";
const LATER_SENTINEL: &str = "unrelated-later-post-9999";
const HIDDEN_SENTINEL: &str = "hidden-before-join-6606";
const VISIBLE_PRED_SENTINEL: &str = "visible-after-join-7707";
const VISIBLE_WAKE_SENTINEL: &str = "visible-head-after-join-8808";

fn cli_advance_json(
    door: &DoorSession<'_>,
    agent: &AgentSeat,
    place: Place,
    body: &Value,
    call_name: Option<&str>,
) -> CliReply {
    let place_json = serde_json::to_string(&place).expect("place json");
    let stdin_json = serde_json::to_vec(body).expect("json encodes");
    let mut cli_args = vec![
        "call",
        "dispatch.advance",
        "--place",
        &place_json,
        "--args-stdin",
    ];
    if let Some(name) = call_name {
        cli_args.push("--call");
        cli_args.push(name);
    }
    door.cli_as_agent(agent, &cli_args, &stdin_json)
}

fn cli_advance_room(
    door: &DoorSession<'_>,
    agent: &AgentSeat,
    place: Place,
    room: Id,
    turn: Id,
    expected: u64,
    call_name: Option<&str>,
) -> CliReply {
    let body = json!({
        "wake": { "Room": { "room": room, "turn": turn } },
        "expected": expected,
    });
    cli_advance_json(door, agent, place, &body, call_name)
}

fn approve_and_finish_room_advance(
    door: &DoorSession<'_>,
    agent: &AgentSeat,
    place: Place,
    room: Id,
    turn: Id,
    expected: u64,
    call_name: &str,
) -> CliReply {
    let start = Instant::now();
    loop {
        door.approve_all_open_asks();
        let _ = door.owner_rpc("status", json!({}));
        let reply = cli_advance_room(door, agent, place, room, turn, expected, Some(call_name));
        if !reply.is_held() {
            return reply;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "held room dispatch.advance did not settle: {reply:?}"
        );
        thread::sleep(Duration::from_millis(70));
    }
}

fn owner_post_parts(
    door: &DoorSession<'_>,
    place: Place,
    room: Id,
    head: Option<Id>,
    thread: Option<Id>,
    end: TalkEnd,
    parts: &[&str],
) -> Posted {
    let args = PostArgs {
        placing: TurnPlacing {
            room,
            thread,
            head,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: parts
            .iter()
            .map(|text| PartArgs {
                text: (*text).to_owned(),
                quote: None,
            })
            .collect(),
        end,
        level: None,
    };
    let out = door.owner_call_done(
        "talk.turn.post",
        Some(place),
        serde_json::to_value(&args).expect("PostArgs json"),
    );
    serde_json::from_value(out["output"].clone()).expect("Posted decodes")
}

fn make_room(door: &DoorSession<'_>, place: Place) -> Id {
    let out = door.owner_call_done("scope.make_room", Some(place), Value::Null);
    serde_json::from_value(out["output"].clone()).expect("room id")
}

fn add_to_room(door: &DoorSession<'_>, place: Place, room: Id, who: Id, history: &str) {
    door.owner_call_done(
        "scope.add_to_room",
        Some(place),
        json!({
            "room": room,
            "who": who,
            "history": history,
            "role": null,
        }),
    );
}

fn verify_forms_and_declarations() {
    let home = linked::linked();
    let core_decl = core_gate::tables::core_decl().expect("core decl");
    let forms = Forms::of(&core_decl, &home.compiled, &home.forms);

    let dispatch_decl = pack_agent_dispatch::declaration();
    let mut dispatch_names = FormNames::default();
    pack_agent_dispatch::forms(&mut dispatch_names);
    assert!(
        dispatch_names.against(&dispatch_decl).is_ok(),
        "dispatch forms mismatch"
    );

    let adv_schema = forms
        .schema(&pack_agent_dispatch::forms::names::ADVANCE)
        .expect("dispatch.form.advance schema");
    let schema_text = adv_schema.to_string();
    assert!(
        schema_text.contains("\"Room\"") && schema_text.contains("\"wake\""),
        "advance schema must expose wake.Room variant: {schema_text}"
    );

    // Ensure Talk, Loop, and Board schemas did not conflict.
    let talk_decl = pack_talk::declaration();
    let talk_only = Forms::walked(&[pack_talk::forms]);
    for name in named_by(&talk_decl) {
        assert_eq!(forms.schema(&name), talk_only.schema(&name));
    }

    // Verify JSON round-trip and rejection of unknown caller fields on AdvanceRequest.
    let room = test_id("schema-room");
    let turn = test_id("schema-turn");
    let room_json = json!({
        "wake": { "Room": { "room": room, "turn": turn } },
        "expected": 0,
    });
    let parsed_room: AdvanceRequest =
        serde_json::from_value(room_json.clone()).expect("Room AdvanceRequest decodes from JSON");
    assert_eq!(
        parsed_room,
        AdvanceRequest {
            wake: AdvanceWake::Room { room, turn },
            expected: 0,
        }
    );
    assert_eq!(serde_json::to_value(&parsed_room).unwrap(), room_json);

    let legacy_adv = Advance {
        cause: Cause {
            kind: Name::new("tasks.fact"),
            row: RowKey::by_id(Name::new("tasks.fact"), test_id("fact-legacy")),
        },
        expected: 2,
    };
    let legacy_json = serde_json::to_value(&legacy_adv).unwrap();
    let parsed_legacy: AdvanceRequest =
        serde_json::from_value(legacy_json).expect("legacy Advance JSON still decodes");
    assert_eq!(parsed_legacy, AdvanceRequest::from(legacy_adv));

    // Caller words / history / conflicting cause+wake must be rejected.
    assert!(
        serde_json::from_value::<AdvanceRequest>(json!({
            "wake": { "Room": { "room": room, "turn": turn } },
            "expected": 0,
            "words": "injected",
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<AdvanceRequest>(json!({
            "wake": { "Room": { "room": room, "turn": turn } },
            "expected": 0,
            "history": ["spoofed"],
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<AdvanceRequest>(json!({
            "expected": 0,
        }))
        .is_err()
    );

    // The seat reads the wake and posts its speech. No other Talk power is requested.
    let talk_powers = [
        Name::new("talk.read.room"),
        Name::new("talk.read.turn"),
        Name::new("talk.read.span"),
        Name::new("talk.turn.post"),
    ];
    let loop_decl = pack_agent_loop::declaration();
    for decl in [&dispatch_decl, &loop_decl] {
        for power in &talk_powers {
            assert!(
                decl.grant_asked.powers.contains(power),
                "{} missing {power}",
                decl.name
            );
        }
        for power in &decl.grant_asked.powers {
            if power.as_str().starts_with("talk.") {
                assert!(
                    talk_powers.contains(power),
                    "{} must not ask unexpected talk power {power}",
                    decl.name
                );
            }
        }
    }
}

fn lineage_sources(host: &proofs_host::Host, key: &RowKey) -> BTreeSet<RowKey> {
    let snap = host.gate().store_snapshot();
    let lin: Lineage = lineage_of(&snap, key).expect("expected lineage row");
    lin.written_from
}

#[test]
fn room_wake_reads_the_committed_turn() {
    verify_forms_and_declarations();

    let vault = SeatWindowVault::new("world-room-wake-seat", 200_000);
    let place = vault.place;
    let other_place = Place::whole_world(test_id("other-world-place"));

    let mut host = vault.open();

    // 1. Install packs, configure free scripted model slot, enrol room member and outsider, create
    //    room and post a real multi-turn Talk DAG (root -> earlier -> incomplete -> multipart HEAD,
    //    plus an old sibling fork and an unrelated thread reply).
    let (seat, outsider, room, t_root, t_old_branch, t_thread, t_inc, t_wake) =
        vault.serve(&mut host, |door| {
            door.install_objective_28_packs();
            door.configure_scripted_model(place);

            let seat = door.enrol_agent(
                "room-seat",
                place,
                &[
                    dispatch_verbs::WAKE,
                    dispatch_verbs::ADVANCE,
                    loop_verbs::WINDOW,
                ],
            );
            let outsider = door.enrol_agent(
                "room-outsider",
                place,
                &[dispatch_verbs::WAKE, dispatch_verbs::ADVANCE],
            );

            let room = make_room(door, place);
            add_to_room(door, place, room, seat.person, "Full");

            let t_root = owner_post_parts(
                door,
                place,
                room,
                None,
                None,
                TalkEnd::Complete,
                &[ROOT_SENTINEL],
            );
            let t_earlier = owner_post_parts(
                door,
                place,
                room,
                Some(t_root.turn),
                None,
                TalkEnd::Complete,
                &[EARLIER_SENTINEL],
            );
            // Fork off `t_root` after `t_earlier` already moved HEAD: lands as an old branch!
            let t_old_branch = owner_post_parts(
                door,
                place,
                room,
                Some(t_root.turn),
                None,
                TalkEnd::Complete,
                &[OLD_BRANCH_SENTINEL],
            );
            assert!(
                !t_old_branch.head_moved,
                "sibling fork must not move Talk HEAD"
            );
            // Unrelated thread reply off `t_root`: does not move trunk HEAD.
            let t_thread = owner_post_parts(
                door,
                place,
                room,
                Some(t_root.turn),
                Some(t_root.turn),
                TalkEnd::Complete,
                &[THREAD_SENTINEL],
            );
            assert!(
                !t_thread.head_moved,
                "thread reply must not move trunk HEAD"
            );
            // Incomplete turn moving HEAD -> must be refused as a room wake!
            let t_inc = owner_post_parts(
                door,
                place,
                room,
                Some(t_earlier.turn),
                None,
                TalkEnd::Incomplete,
                &[INCOMPLETE_SENTINEL],
            );
            assert_eq!(t_inc.head, Some(t_inc.turn));
            let inc_refused = cli_advance_room(
                door,
                &seat,
                place,
                room,
                t_inc.turn,
                0,
                Some("refuse-incomplete-head"),
            );
            assert!(
                inc_refused.is_refused(),
                "incomplete HEAD must be refused: {inc_refused:?}"
            );

            // Real multipart complete HEAD turn following `t_inc` on the trunk!
            let t_wake = owner_post_parts(
                door,
                place,
                room,
                Some(t_inc.turn),
                None,
                TalkEnd::Complete,
                &[PART_1, PART_2, PART_3],
            );
            assert_eq!(t_wake.head, Some(t_wake.turn));
            assert_eq!(t_wake.messages.len(), 3, "expected 3 ordered message rows");

            (
                seat,
                outsider,
                room,
                t_root,
                t_old_branch,
                t_thread,
                t_inc,
                t_wake,
            )
        });

    assert_eq!(count_table(&host, &dispatch_kinds::CURSOR), 0);
    assert_eq!(count_table(&host, &loop_kinds::STEP), 0);

    let turns_before_try0 = count_table(&host, &TABLE_TURN);
    let msgs_before_try0 = count_table(&host, &TABLE_MESSAGE);
    let expected_run = room_run_id(&seat.person, &place, &room, &t_wake.turn);
    let wake_turn_key = turn_row_key(room, t_wake.turn);
    let expected_sources: BTreeSet<RowKey> = std::iter::once(wake_turn_key.clone())
        .chain(
            t_wake
                .messages
                .iter()
                .map(|m| message_row_key(room, t_wake.turn, *m)),
        )
        .collect();
    assert_eq!(expected_sources.len(), 4);

    // 2. Refusal matrix before Try 0: old branch, earlier trunk turn, thread turn, non-member,
    //    caller-injected words/history, wrong place, and non-zero expected on fresh start.
    vault.serve(&mut host, |door| {
        for (label, turn_id) in [
            ("old-branch", t_old_branch.turn),
            ("earlier-root", t_root.turn),
            ("unrelated-thread", t_thread.turn),
            ("incomplete-turn", t_inc.turn),
        ] {
            let reply = cli_advance_room(door, &seat, place, room, turn_id, 0, Some(label));
            assert!(
                reply.is_refused(),
                "{label} must not be selectable as a fresh HEAD: {reply:?}"
            );
        }

        // Outsider (not in room) refused.
        let outsider_reply = cli_advance_room(
            door,
            &outsider,
            place,
            room,
            t_wake.turn,
            0,
            Some("outsider-room"),
        );
        assert!(
            outsider_reply.is_refused(),
            "non-member must be refused: {outsider_reply:?}"
        );

        // Caller words / history rejected at the form boundary.
        let injected_words = cli_advance_json(
            door,
            &seat,
            place,
            &json!({
                "wake": { "Room": { "room": room, "turn": t_wake.turn } },
                "expected": 0,
                "words": "caller-injected-words",
            }),
            Some("injected-words"),
        );
        assert!(
            injected_words.is_refused() || injected_words.status_code != Some(0),
            "caller words must be rejected: {injected_words:?}"
        );
        let injected_history = cli_advance_json(
            door,
            &seat,
            place,
            &json!({
                "wake": { "Room": { "room": room, "turn": t_wake.turn } },
                "expected": 0,
                "history": ["caller-injected-history"],
            }),
            Some("injected-history"),
        );
        assert!(
            injected_history.is_refused() || injected_history.status_code != Some(0),
            "caller history must be rejected: {injected_history:?}"
        );

        // Wrong place rejected.
        let wrong_place = cli_advance_room(
            door,
            &seat,
            other_place,
            room,
            t_wake.turn,
            0,
            Some("wrong-place"),
        );
        assert!(
            wrong_place.is_refused(),
            "wrong place must be refused: {wrong_place:?}"
        );

        // Fresh start with expected != 0 rejected.
        let nonzero_start = cli_advance_room(
            door,
            &seat,
            place,
            room,
            t_wake.turn,
            1,
            Some("nonzero-start"),
        );
        assert!(
            nonzero_start.is_refused(),
            "expected == 1 on fresh room run must be refused: {nonzero_start:?}"
        );
    });

    assert_eq!(count_table(&host, &dispatch_kinds::CURSOR), 0);
    assert_eq!(count_table(&host, &loop_kinds::STEP), 0);
    assert_eq!(vault.slot.call_count(), 0);

    // 3. Try 0 (`expected: 0`) via real `oneiron --args-stdin`: opens step 0, calls NO model,
    //    writes NOTHING to Talk, persists content-free `dispatch.cursor` and `loop.step` with ALL
    //    source keys (`memory.turn` + all 3 `memory.message` rows).
    vault.serve(&mut host, |door| {
        let adv0 = cli_advance_room(door, &seat, place, room, t_wake.turn, 0, Some("room-try-0"));
        assert!(adv0.is_done(), "room try 0 failed: {adv0:?}");
        let out0: Advanced = adv0.decode_output();
        assert_eq!(out0.run, expected_run);
        assert_eq!(out0.landed, 1);
        assert!(
            matches!(out0.seat.end, SeatEnd::Parked { after_ms: 0, .. }),
            "room try 0 must park immediately: {:?}",
            out0.seat
        );
        assert_eq!(
            vault.slot.call_count(),
            0,
            "try 0 must open step 0 and call no model"
        );

        // Replay of expected 0 refused.
        let replay0 = cli_advance_room(
            door,
            &seat,
            place,
            room,
            t_wake.turn,
            0,
            Some("room-try-0-replay"),
        );
        assert!(
            replay0.is_refused(),
            "replay of expected 0 must be refused: {replay0:?}"
        );
    });

    // Zero Talk writes on Try 0.
    assert_eq!(count_table(&host, &TABLE_TURN), turns_before_try0);
    assert_eq!(count_table(&host, &TABLE_MESSAGE), msgs_before_try0);

    // Verify `dispatch.cursor` is content-free and carries all 4 source keys in lineage.
    let cursors = scan_table(&host, &dispatch_kinds::CURSOR);
    assert_eq!(cursors.len(), 1);
    for (key, row) in &cursors {
        let body_str = String::from_utf8_lossy(&row.body);
        assert!(
            !body_str.contains(PART_1) && !body_str.contains(PART_2) && !body_str.contains(PART_3),
            "dispatch.cursor must be content-free"
        );
        let cursor_key = RowKey::new(dispatch_kinds::CURSOR, key.clone());
        assert_eq!(
            lineage_sources(&host, &cursor_key),
            expected_sources,
            "dispatch.cursor must keep turn + all message rows as sources"
        );
    }

    // Verify Opened `loop.step` row carries all 4 source keys in lineage.
    let steps_open = scan_table(&host, &loop_kinds::STEP);
    assert_eq!(steps_open.len(), 1);
    let opened_step_key = RowKey::new(loop_kinds::STEP, steps_open[0].0.clone());
    let opened_step: StepRow = steps_open[0].1.read_in_form().expect("StepRow decodes");
    assert_eq!(opened_step.run, expected_run);
    assert!(matches!(opened_step.part, StepPart::Opened(_)));
    assert_eq!(
        lineage_sources(&host, &opened_step_key),
        expected_sources,
        "Opened loop.step must keep turn + all message rows as sources"
    );

    // 4. Unrelated later post moves Talk HEAD AFTER Try 0:
    //    - Trying to continue with the new turn (`expected: 1`) MUST be refused (different cause
    //      is NOT a continuation of this run).
    //    - Try 1 (`expected: 1`) on the accepted wake `t_wake` MUST stay anchored to `t_wake`,
    //      survive Hold + host close + reopen, and send exact multipart words of `t_wake` ONCE!
    let t_later = vault.serve(&mut host, |door| {
        let later = owner_post_parts(
            door,
            place,
            room,
            Some(t_wake.turn),
            None,
            TalkEnd::Complete,
            &[LATER_SENTINEL],
        );
        assert_eq!(later.head, Some(later.turn));

        let wrong_continuation = cli_advance_room(
            door,
            &seat,
            place,
            room,
            later.turn,
            1,
            Some("different-cause-continuation"),
        );
        assert!(
            wrong_continuation.is_refused(),
            "a different cause must not continue this run: {wrong_continuation:?}"
        );
        later
    });
    assert_ne!(t_later.turn, t_wake.turn);

    let turns_before_try1 = count_table(&host, &TABLE_TURN);
    let msgs_before_try1 = count_table(&host, &TABLE_MESSAGE);

    vault.slot.push_text_reply("```");
    let send_call_name = "room-try-1-send";
    vault.serve(&mut host, |door| {
        door.owner_call_done(
            "checkin.write_mode_row",
            None,
            json!({
                "Put": {
                    "id": test_id("hold-room-model-request"),
                    "about": {"Effect": "model.request_sent"},
                    "at": "Vault",
                    "whom": "Everyone",
                    "mode": "AlwaysAsk",
                    "author": {"PolicyHolder": vault.owner_person}
                }
            }),
        );

        let held = cli_advance_room(
            door,
            &seat,
            place,
            room,
            t_wake.turn,
            1,
            Some(send_call_name),
        );
        assert!(
            held.is_held(),
            "room try 1 should hold on model.request_sent: {held:?}"
        );
        assert_eq!(vault.slot.call_count(), 0);
    });

    // Close and reopen the real vault before approving the held model ask.
    host.close();
    let mut host = vault.open();

    vault.serve(&mut host, |door| {
        let done = approve_and_finish_room_advance(
            door,
            &seat,
            place,
            room,
            t_wake.turn,
            1,
            send_call_name,
        );
        assert!(done.is_done(), "room try 1 did not settle: {done:?}");
        let out1: Advanced = done.decode_output();
        assert_eq!(out1.run, expected_run);
        assert_eq!(out1.landed, 2);
        assert!(
            matches!(out1.seat.end, SeatEnd::Parked { after_ms, .. } if after_ms > 0),
            "expected Parked after Unreadable reply: {:?}",
            out1.seat
        );

        // Replay of expected 1 refused.
        let replay1 = cli_advance_room(
            door,
            &seat,
            place,
            room,
            t_wake.turn,
            1,
            Some("room-try-1-replay"),
        );
        assert!(
            replay1.is_refused(),
            "replay of expected 1 must be refused: {replay1:?}"
        );
    });

    // Zero Talk writes on Try 1.
    assert_eq!(count_table(&host, &TABLE_TURN), turns_before_try1);
    assert_eq!(count_table(&host, &TABLE_MESSAGE), msgs_before_try1);

    // Verify exact multipart words sent ONCE to the free scripted slot, with NO IDs, NO unrelated
    // later post, NO sibling/thread/earlier turn leakage, and unchanged message ordering.
    let expected_words = format!("{PART_1}{PART_2}{PART_3}");
    let captured = vault.slot.captured();
    assert_eq!(
        captured.len(),
        1,
        "free scripted model slot must be called exactly once"
    );
    let roles = captured[0].ordered_roles();
    assert_eq!(
        roles,
        vec![
            ModelRole::System,
            ModelRole::User,
            ModelRole::User,
            ModelRole::User,
        ],
        "window message order must match existing assemble_request"
    );
    let task_text = captured[0].messages[1].text_joined();
    assert_eq!(
        task_text,
        format!("Task:\n{expected_words}"),
        "model slot did not receive exact multipart task words"
    );
    let opener_text = captured[0].messages[3].text_joined();
    assert_eq!(
        opener_text, "<turn wake=\"room\" response=\"optional\"/>",
        "expected room opener as final user message"
    );
    let all_text = captured[0].all_text();
    for forbidden in [
        LATER_SENTINEL,
        OLD_BRANCH_SENTINEL,
        THREAD_SENTINEL,
        INCOMPLETE_SENTINEL,
        ROOT_SENTINEL,
        EARLIER_SENTINEL,
    ] {
        assert!(
            !all_text.contains(forbidden),
            "model slot must not receive {forbidden}: {all_text}"
        );
    }
    assert!(
        !all_text.contains(&room.to_hex()) && !all_text.contains(&t_wake.turn.to_hex()),
        "model slot must not receive raw room or turn IDs: {all_text}"
    );
    for msg_id in &t_wake.messages {
        assert!(
            !all_text.contains(&msg_id.to_hex()),
            "model slot must not receive raw message IDs: {all_text}"
        );
    }

    // Verify Closed `loop.step` row ALSO keeps all 4 source keys in lineage.
    let steps_closed = scan_table(&host, &loop_kinds::STEP);
    assert_eq!(steps_closed.len(), 2);
    let mut found_closed = false;
    for (key, row) in &steps_closed {
        let step_row: StepRow = row.read_in_form().expect("StepRow decodes");
        let step_key = RowKey::new(loop_kinds::STEP, key.clone());
        assert_eq!(
            lineage_sources(&host, &step_key),
            expected_sources,
            "every loop.step part must keep turn + all message source keys"
        );
        if matches!(
            &step_row.part,
            StepPart::Closed(closed) if closed.end == StepEnd::Unreadable
        ) {
            found_closed = true;
        }
    }
    assert!(found_closed, "expected Closed Unreadable step row");

    // 5. Kept `memory.message` cause (last fragment) via `loop.window` resolves the FULL
    //    containing turn (all 3 parts) and reports all 4 source keys on `NewTurn`.
    vault.serve(&mut host, |door| {
        let last_msg_key = message_row_key(room, t_wake.turn, *t_wake.messages.last().unwrap());
        let win_run = LoopSeatRun {
            run: LoopRunRef::OfAgent {
                agent: seat.person,
                n: 0,
            },
            id: test_id("window-msg-cause-run"),
            agent: seat.person,
            landed: 0,
            wakes: vec![LoopWakeCarried {
                wake: test_id("window-msg-cause-wake"),
                cause: LoopCause {
                    kind: TABLE_MESSAGE,
                    row: last_msg_key,
                },
                class: LoopMessageClass::FollowUp,
                caused_by: vault.owner_person,
            }],
            line: None,
            recipe: None,
            wrap_at: None,
            child: None,
            left: None,
        };
        let win_reply = door.cli_call_raw(
            &seat,
            loop_verbs::WINDOW.as_str(),
            place,
            &WindowAsked { run: win_run },
        );
        assert!(
            win_reply.is_done(),
            "loop.window on memory.message cause failed: {win_reply:?}"
        );
        let window: Window = win_reply.decode_output();
        let new_turn_part = window
            .parts
            .iter()
            .find(|p| p.part == WindowPartName::NewTurn)
            .expect("NewTurn part present");
        let got_rows: BTreeSet<RowKey> = new_turn_part.rows.iter().cloned().collect();
        assert_eq!(
            got_rows, expected_sources,
            "NewTurn must carry turn + all message rows for a memory.message cause"
        );
        let joined_window: String = window
            .messages
            .iter()
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match p {
                pack_agent_loop::forms::Part::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            joined_window.contains(&expected_words),
            "memory.message cause must derive full containing turn, not just last fragment: {joined_window}"
        );
    });

    // 6. Withdrawn/erased cause between Try 0 and Try 1 refuses Try 1 with ZERO new model calls.
    vault.serve(&mut host, |door| {
        // Restore automatic model approval so any accidental send would immediately hit slot.
        door.owner_call_done(
            "checkin.write_mode_row",
            None,
            json!({ "Clear": test_id("hold-room-model-request") }),
        );

        let place2 = Place {
            relationship: Axis::One(test_id("withdraw-room")),
            ..place
        };
        let room2 = make_room(door, place2);
        add_to_room(door, place2, room2, seat.person, "Full");
        let t_withdraw = owner_post_parts(
            door,
            place2,
            room2,
            None,
            None,
            TalkEnd::Complete,
            &["withdraw-part-A-", "withdraw-part-B"],
        );
        let w0 = cli_advance_room(
            door,
            &seat,
            place2,
            room2,
            t_withdraw.turn,
            0,
            Some("withdraw-try-0"),
        );
        assert!(w0.is_done(), "withdraw try 0 failed: {w0:?}");
        assert_eq!(vault.slot.call_count(), 1);

        // Erase one message of the waking turn -> withdrawn / missing body!
        let erased_msg_key = message_row_key(room2, t_withdraw.turn, t_withdraw.messages[1]);
        door.owner_call_done(
            "memory.erase",
            Some(place2),
            serde_json::to_value(&erased_msg_key).expect("RowKey json"),
        );

        let w1 = cli_advance_room(
            door,
            &seat,
            place2,
            room2,
            t_withdraw.turn,
            1,
            Some("withdraw-try-1"),
        );
        assert!(
            w1.is_refused(),
            "try 1 on withdrawn/erased cause must be refused: {w1:?}"
        );
        assert_eq!(
            vault.slot.call_count(),
            1,
            "withdrawn cause must make zero new model calls"
        );
    });

    // 7. Hidden pre-join history (`FromNow`): hidden turn refused, visible HEAD after hidden
    //    turn succeeds across both tries and leaks zero hidden words.
    vault.slot.push_text_reply("```");
    vault.serve(&mut host, |door| {
        let place3 = Place {
            relationship: Axis::One(test_id("from-now-room")),
            ..place
        };
        let room3 = make_room(door, place3);
        let t_hidden = owner_post_parts(
            door,
            place3,
            room3,
            None,
            None,
            TalkEnd::Complete,
            &[HIDDEN_SENTINEL],
        );
        door.advance_time_ms(1_000);
        add_to_room(door, place3, room3, seat.person, "FromNow");
        door.advance_time_ms(1_000);
        let t_vis_pred = owner_post_parts(
            door,
            place3,
            room3,
            None,
            None,
            TalkEnd::Complete,
            &[VISIBLE_PRED_SENTINEL],
        );
        let t_vis_head = owner_post_parts(
            door,
            place3,
            room3,
            Some(t_vis_pred.turn),
            None,
            TalkEnd::Complete,
            &[VISIBLE_WAKE_SENTINEL],
        );

        // Hidden turn cannot be woken on.
        let hidden_refused = cli_advance_room(
            door,
            &seat,
            place3,
            room3,
            t_hidden.turn,
            0,
            Some("hidden-pre-join"),
        );
        assert!(
            hidden_refused.is_refused(),
            "hidden pre-join turn must be refused: {hidden_refused:?}"
        );

        // Visible HEAD succeeds through Try 0 + Try 1 without leaking hidden turn.
        let v0 = cli_advance_room(
            door,
            &seat,
            place3,
            room3,
            t_vis_head.turn,
            0,
            Some("from-now-try-0"),
        );
        assert!(v0.is_done(), "from-now try 0 failed: {v0:?}");
        let v1 = cli_advance_room(
            door,
            &seat,
            place3,
            room3,
            t_vis_head.turn,
            1,
            Some("from-now-try-1"),
        );
        assert!(v1.is_done(), "from-now try 1 failed: {v1:?}");
    });

    let captured_final = vault.slot.captured();
    assert_eq!(captured_final.len(), 2);
    let second_text = captured_final[1].all_text();
    assert!(second_text.contains(VISIBLE_WAKE_SENTINEL));
    assert!(!second_text.contains(HIDDEN_SENTINEL));
    assert!(!second_text.contains(VISIBLE_PRED_SENTINEL));
}

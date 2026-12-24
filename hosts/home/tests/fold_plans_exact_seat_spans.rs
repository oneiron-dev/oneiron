//! End-to-end proof for `fold-plans-exact-seat-spans`:
//! - `fold` declares `hears` of `loop.step`, keeps `Window` as exact postcard wire prefix, and
//!   publishes `WindowWithPlan { window: Window, plan: SeatPlan }` registered under `fold.form.window`.
//! - On a real issued run (`dispatch.wake` + `dispatch.advance` + real `loop` seat + scripted
//!   `model.slot`, no fabricated step results), exercises repair calls, a real unreplied close,
//!   and a healed program reply; marks, stubs (with omitted output position), unfolds, and reads
//!   `WindowWithPlan` back under direct Owner controls and caller-visible projections.
//! - Verifies standing-evidence intersection across stubs and unfolds (including by-kind overlap,
//!   shorter/reordered views, open-step rejection, and away-reader invisibility with zero denied
//!   keys/counts or placeholders).
//! - Posts real multi-message PUBLIC Talk history, constructs the mixed Talk + closed-step vector,
//!   folds the PUBLIC leading interval through the real `fold.write` work, writer checks/retry, and
//!   scripted `model.slot` (never sending any fraction of a private `loop.step`, stamping actual
//!   maximum band, including turn headers + constituent messages in lineage/binds/stale checks
//!   while keeping `StubRow::sources` positional), and verifies escaped keyframe document vs
//!   summary-free in-log reference, single stored document copy, and erase raw-hole recovery.

mod seat_window_support;

use core_gate::tick::TickBudget;
use core_memory::lineage_of;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY};
use core_pack_api::rows::scope::{Axis, Place, level};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{FormNames, named_by};
use host_node::Host;
use host_node::forms::Forms;
use pack_agent_dispatch::forms::{Advance, Advanced, Cause, SeatEnd, WakeArgs, Woken};
use pack_agent_dispatch::verbs as dispatch_verbs;
use pack_agent_loop::forms::{StepEnd, StepPart, StepRow};
use pack_agent_loop::kinds as loop_kinds;
use pack_agent_loop::outside as loop_outside;
use pack_agent_loop::steps::{Half, step_key};
use pack_context_folding::forms::{
    ClosedStepEnd, CompactArgs, CompactAsked, FoldKind, FoldRef, FoldedTurn, KeyframeBody,
    MarkArgs, Marked, Mode, PrefixCutKind, RawItem, StubArgs, StubPut, UnfoldArgs, Unfolded,
    Window, WindowArgs, WindowWithPlan,
};
use pack_context_folding::{keys as fold_keys, kinds as fold_kinds, verbs as fold_verbs};
use pack_model_routing::forms::{Role as ModelRole, Season};
use pack_talk::forms::{End as TalkEnd, PartArgs, PostArgs, Posted as TalkPosted, TurnPlacing};
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use pack_tasks::forms::ReviseArgs;
use seat_window_support::{
    DoorSession, SCRIPTED_OFFER, SeatWindowVault, accepted_fact_key, linked, scan_table, test_id,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const BRIEF_SENTINEL: &str = "cobalt-compass-brief-8421";
const TASK_TITLE: &str = "Inspect cobalt compass calibration";

fn verify_fold_declaration_and_forms() {
    let fold_decl = pack_context_folding::declaration();
    assert!(
        fold_decl.hears.contains(&loop_kinds::STEP),
        "fold declaration must hear loop.step: {:?}",
        fold_decl.hears
    );

    let mut fold_names = FormNames::default();
    pack_context_folding::forms(&mut fold_names);
    assert!(
        fold_names.against(&fold_decl).is_ok(),
        "fold FormNames::against failed: {:?}",
        fold_names.against(&fold_decl)
    );

    let home = linked::linked();
    let core_decl = core_gate::tables::core_decl().expect("core decl");
    let forms = Forms::of(&core_decl, &home.compiled, &home.forms);
    let win_schema = forms
        .schema(&pack_context_folding::forms::names::WINDOW)
        .expect("fold.form.window schema registered");
    let props = win_schema["properties"]
        .as_object()
        .expect("fold.form.window schema object properties");
    assert!(
        props.contains_key("window") && props.contains_key("plan"),
        "fold.form.window schema must publish WindowWithPlan {{window, plan}}: {win_schema}"
    );

    let board_decl = pack_context_board::declaration();
    let board_only = Forms::walked(&[pack_context_board::forms]);
    for name in named_by(&board_decl) {
        assert_eq!(
            forms.schema(&name),
            board_only.schema(&name),
            "board form schema conflicted with fold: {name}"
        );
    }
}

fn configure_scripted_chat_and_compaction(door: &DoorSession<'_>, place: Place) {
    door.configure_scripted_model(place);
    // Route both `loop`'s `chat` role and `fold`'s `compaction` writer role to the real scripted slot.
    let season = Season {
        name: "latest".to_owned(),
        roles: BTreeMap::from([
            (
                loop_outside::MODEL_ROLE.to_owned(),
                vec![SCRIPTED_OFFER.to_owned()],
            ),
            ("compaction".to_owned(), vec![SCRIPTED_OFFER.to_owned()]),
        ]),
        replaced: None,
    };
    door.owner_call_done(
        pack_model_routing::verbs::SEASON_PUT.as_str(),
        Some(place),
        json!(season),
    );
    door.owner_call_done(
        pack_model_routing::verbs::HERE_REPORT.as_str(),
        Some(place),
        Value::Null,
    );
    // Enrolled seat agents hold `roles::MEMBER`, placing them on Rung 0 (`Holders`) for
    // pack-initiated `model.generate.unkept` calls. Everyone on that rung is an agent, and an
    // agent rung waits as a person rung does (`checkin.rung_wait_ms`, 24 hours by default)
    // unless `checkin.agent_rung_wait_ms` is set: set it short so simulated clock ticks climb
    // cleanly to the Owner rung for approval.
    door.owner_call_done(
        "setting.set",
        None,
        json!({
            "key": "checkin.agent_rung_wait_ms",
            "place": "Vault",
            "value": SettingValue::Int(60_000),
        }),
    );
}

fn assert_owner_refused(reply: &Value, expected_word: &str, context: &str) {
    assert_eq!(
        reply["error"]["data"]["receipt"]["end"], "Refused",
        "{context}: expected Refused JSON-RPC error, got {reply}"
    );
    assert_eq!(
        reply["error"]["data"]["word"], expected_word,
        "{context}: expected word {expected_word}, got {reply}"
    );
}

fn owner_window_with_plan(
    door: &DoorSession<'_>,
    place: Place,
    args: &WindowArgs,
) -> WindowWithPlan {
    let reply = door.owner_call_done(fold_verbs::WINDOW.as_str(), Some(place), json!(args));
    let raw_hex = reply["output_raw"]
        .as_str()
        .expect("fold.window reply carries output_raw");
    let raw_bytes = hex::decode_vec(raw_hex).expect("valid hex output_raw");
    // Legacy postcard byte readers decode `Window` directly from the exact prefix.
    let legacy: Window = postcard::from_bytes(&raw_bytes).expect("legacy Window prefix decodes");
    let full: WindowWithPlan =
        postcard::from_bytes(&raw_bytes).expect("WindowWithPlan postcard decodes");
    assert_eq!(
        legacy, full.window,
        "WindowWithPlan must preserve Window as exact postcard prefix"
    );
    let from_json: WindowWithPlan = serde_json::from_value(reply["output"].clone())
        .expect("registered door JSON form decodes WindowWithPlan");
    assert_eq!(
        from_json, full,
        "door JSON form and postcard bytes must agree"
    );
    full
}

fn drive_ticks_approving(vault: &SeatWindowVault, host: &mut Host, max_rounds: usize) {
    for _ in 0..max_rounds {
        let report = host.tick(TickBudget::default());
        let approved = vault.serve(host, |door| door.approve_all_open_asks());
        if report.receipts.is_empty() && approved == 0 {
            // Advance simulated time past pack-work retry back-off and agent-rung waits, then tick
            // once more to confirm truly idle.
            vault.machine.later(3_600_000);
            let again = host.tick(TickBudget::default());
            let approved_again = vault.serve(host, |door| door.approve_all_open_asks());
            if again.receipts.is_empty() && approved_again == 0 {
                break;
            }
        }
    }
}

fn make_room(door: &DoorSession<'_>, place: Place, label: &str) -> (Id, Place) {
    let room_place = Place {
        relationship: Axis::One(test_id(label)),
        ..place
    };
    let room: Id = serde_json::from_value(
        door.owner_call_done("scope.make_room", Some(room_place), Value::Null)["output"].clone(),
    )
    .expect("room id");
    door.owner_call_done(
        "scope.add_to_room",
        Some(room_place),
        json!({
            "room": room,
            "who": pack_holder(&pack_context_folding::PACK).id,
            "history": "Full",
            "role": null,
        }),
    );
    (room, room_place)
}

fn post_talk_turn(
    door: &DoorSession<'_>,
    place: Place,
    room: Id,
    head: Option<Id>,
    parts: &[&str],
    band: u8,
) -> (RowKey, Vec<RowKey>, Id) {
    let args = PostArgs {
        placing: TurnPlacing {
            room,
            thread: None,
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
        end: TalkEnd::Complete,
        level: Some(band),
    };
    let done = door.owner_call_done("talk.turn.post", Some(place), json!(args));
    let posted: TalkPosted =
        serde_json::from_value(done["output"].clone()).expect("TalkPosted decodes");
    let tkey = turn_row_key(room, posted.turn);
    let mkeys: Vec<RowKey> = posted
        .messages
        .iter()
        .map(|msg_id| message_row_key(room, posted.turn, *msg_id))
        .collect();
    (tkey, mkeys, posted.turn)
}

fn tables_holding_bytes(host: &Host, needle: &[u8]) -> Vec<String> {
    let snap = host.gate().store_snapshot();
    let mut found = Vec::new();
    for table in [
        "memory.document",
        "memory.entity",
        "memory.record",
        "memory.turn",
        "memory.message",
        "fold.stub",
        "fold.pending",
        "fold.run_state",
        "loop.step",
        "run.work",
    ] {
        let tname = Name::new(table);
        for (_, row) in snap.scan(&tname, &[]) {
            if row.body.windows(needle.len()).any(|w| w == needle) {
                found.push(format!("{} ({})", table, row.kind));
                break;
            }
        }
    }
    found
}

#[test]
fn plan_matches_the_sent_runs_sources() {
    verify_fold_declaration_and_forms();

    let vault = SeatWindowVault::new("world-fold-seat-spans", 200_000);
    let place = vault.place;
    let other_place = Place::whole_world(test_id("world-away-reader"));
    let mut host = vault.open();

    // 1. Install real Objective 28 packs, configure scripted model.slot for chat + compaction,
    //    enrol holder at `place` and an away reader at `other_place`, take a real held task.
    let (holder, away_reader, task_id, attempt1) = vault.serve(&mut host, |door| {
        door.install_objective_28_packs();
        configure_scripted_chat_and_compaction(door, place);

        let holder = door.enrol_agent(
            "seat-holder",
            place,
            &[
                dispatch_verbs::WAKE,
                dispatch_verbs::ADVANCE,
                fold_verbs::WINDOW,
                fold_verbs::LIST,
                fold_verbs::DESCRIBE,
                fold_verbs::MARK,
            ],
        );
        let away = door.enrol_agent(
            "away-reader",
            other_place,
            &[fold_verbs::WINDOW, fold_verbs::LIST],
        );

        let task = door.create_and_assign_task(place, TASK_TITLE, BRIEF_SENTINEL, holder.person);
        let taken = door.agent_take_task(&holder, place, task);
        let attempt = taken.attempt.expect("tasks.take opens attempt 1");
        (holder, away, task, attempt)
    });

    let task_entity_key = RowKey::by_id(TABLE_ENTITY, task_id);
    let fact_key1 = accepted_fact_key(&host, task_id, attempt1);
    let cause1 = Cause {
        kind: Name::new("tasks.fact"),
        row: fact_key1,
    };

    // 2. Drive the REAL issued run through `dispatch.wake` + `dispatch.advance` (no fabrication!):
    //    - Step 0: repair call (`StepEnd::Unreadable`, replied with heal refusal feedback)
    //    - Step 1: real unreplied close (`StepEnd::Waits { on: loop.request_changed }`, replied: None)
    //    - Step 2: real healed program + speech (`StepEnd::NotCarried`, replied: Some)
    let expected_run = vault.serve(&mut host, |door| {
        let woken = door.cli_wake_raw(
            &holder,
            place,
            &WakeArgs {
                agent: holder.person,
                cause: cause1.clone(),
                line: None,
                class: None,
                job: None,
                from: None,
            },
        );
        assert!(woken.is_done(), "dispatch.wake failed: {woken:?}");
        let _: Woken = woken.decode_output();
        pack_agent_dispatch::holder_run_id(&holder.person, &place, &attempt1)
    });

    // Step 0 open (expected 0) & send with unreadable repair reply (expected 1).
    vault.slot.push_text_reply("```");
    let wait0 = vault.serve(&mut host, |door| {
        let adv0 = door.cli_advance_stdin(
            &holder,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 0,
            },
            Some("seat-adv-0"),
        );
        assert!(adv0.is_done(), "step 0 open failed: {adv0:?}");
        let out0: Advanced = adv0.decode_output();
        assert_eq!(out0.run, expected_run);

        let adv1 = door.approve_and_finish_advance(
            &holder,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 1,
            },
            "seat-adv-1",
        );
        assert!(adv1.is_done(), "step 0 send failed: {adv1:?}");
        let out1: Advanced = adv1.decode_output();
        match out1.seat.end {
            SeatEnd::Parked { after_ms, .. } => after_ms,
            other => panic!("expected Parked after Unreadable step 0, got {other:?}"),
        }
    });

    // Step 1 open (expected 2), then revise the task line so step 1 closes UNREPLIED (`Waits { on: loop.request_changed }`).
    vault.serve(&mut host, |door| {
        door.advance_time_ms(wait0);
        let adv2 = door.cli_advance_stdin(
            &holder,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 2,
            },
            Some("seat-adv-2"),
        );
        assert!(adv2.is_done(), "step 1 open failed: {adv2:?}");

        // Mutate the task line between step 1 open and step 1 send to produce a genuine unreplied close.
        door.owner_call_done(
            "tasks.revise",
            Some(place),
            json!(ReviseArgs {
                task: task_id,
                line: Some("Inspect cobalt compass calibration (revised)".to_owned()),
                objective: None,
                intent: None,
                limits: None,
                read_first: None,
                done_means: None,
                ask_when: None,
                priority: None,
                expected: None,
                waits_on: None,
                open_to_take: None,
            }),
        );

        let adv3 = door.approve_and_finish_advance(
            &holder,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 3,
            },
            "seat-adv-3",
        );
        assert!(adv3.is_done(), "step 1 unreplied close failed: {adv3:?}");
        let out3: Advanced = adv3.decode_output();
        assert!(
            matches!(out3.seat.end, SeatEnd::Parked { after_ms: 0, .. }),
            "expected Parked after_ms=0 on request_changed, got {:?}",
            out3.seat
        );
    });

    // Step 2 open (expected 4) & send with a fenced program + trailing speech (expected 5 -> healed NotCarried).
    vault
        .slot
        .push_text_reply("```ts\nconst reading = 42;\n```\nCobalt compass verified.");
    vault.serve(&mut host, |door| {
        let adv4 = door.cli_advance_stdin(
            &holder,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 4,
            },
            Some("seat-adv-4"),
        );
        assert!(adv4.is_done(), "step 2 open failed: {adv4:?}");

        let adv5 = door.approve_and_finish_advance(
            &holder,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 5,
            },
            "seat-adv-5",
        );
        assert!(adv5.is_done(), "step 2 send failed: {adv5:?}");
        let out5: Advanced = adv5.decode_output();
        assert!(
            matches!(out5.seat.end, SeatEnd::Parked { after_ms: 0, .. }),
            "expected Parked after_ms=0 to report healed NotCarried without fabrication, got {:?}",
            out5.seat
        );
    });

    // Verify all 3 real closed-half step rows stand in `loop.step`.
    let step_rows: Vec<StepRow> = scan_table(&host, &loop_kinds::STEP)
        .into_iter()
        .map(|(_, r)| r.read_in_form::<StepRow>().expect("StepRow decodes"))
        .collect();
    assert!(
        step_rows
            .iter()
            .any(|s| s.step == 0 && matches!(&s.part, StepPart::Closed(c) if c.end == StepEnd::Unreadable && c.replied.is_some())),
        "missing closed step 0 Unreadable: {step_rows:?}"
    );
    assert!(
        step_rows
            .iter()
            .any(|s| s.step == 1 && matches!(&s.part, StepPart::Closed(c) if c.replied.is_none() && matches!(&c.end, StepEnd::Waits { .. }))),
        "missing closed step 1 unreplied Waits: {step_rows:?}"
    );
    assert!(
        step_rows
            .iter()
            .any(|s| s.step == 2 && matches!(&s.part, StepPart::Closed(c) if c.end == StepEnd::NotCarried && c.replied.as_ref().and_then(|r| r.program.as_deref()) == Some("const reading = 42;"))),
        "missing closed step 2 NotCarried with healed program: {step_rows:?}"
    );

    let s0 = step_key(&expected_run, 0, Half::Closed);
    let s1 = step_key(&expected_run, 1, Half::Closed);
    let s2 = step_key(&expected_run, 2, Half::Closed);
    let s0_open = step_key(&expected_run, 0, Half::Opened);
    let step_vec = vec![s0.clone(), s1.clone(), s2.clone()];

    // 3. Exercise open-step rejection, shipped `member` `fold.power.mark` vs revoked power refusal,
    //    and direct Owner mark/stub/unfold on the real closed-half keys, then verify `WindowWithPlan`.
    let member_mark_args = MarkArgs {
        run: expected_run,
        turns: step_vec.clone(),
        from: 0,
        through: 2,
        kind: Some(FoldKind::ReplOutput),
        note: Some("not owner".to_owned()),
        step: 2,
    };
    vault.serve(&mut host, |door| {
        // Open step key is never accepted in the fold vector.
        let open_win = door.owner_call_raw(
            fold_verbs::WINDOW.as_str(),
            Some(place),
            json!(WindowArgs {
                run: expected_run,
                turns: vec![s0.clone(), s0_open.clone()],
                step: 2,
                used_tokens: 100,
                window_tokens: 1000,
            }),
        );
        assert_owner_refused(
            &open_win,
            "fold.input_unreadable",
            "open step in fold.window",
        );

        let open_mark = door.owner_call_raw(
            fold_verbs::MARK.as_str(),
            Some(place),
            json!(MarkArgs {
                run: expected_run,
                turns: vec![s0.clone(), s0_open.clone()],
                from: 0,
                through: 1,
                kind: Some(FoldKind::ReplOutput),
                note: None,
                step: 1,
            }),
        );
        assert_owner_refused(
            &open_mark,
            "fold.input_unreadable",
            "open step in fold.mark",
        );

        // Under landed Objective 46 (`d5f74465b`), `fold.power.mark` ships open on `member`:
        // a member holding the shipped act power marks directly; unmark it cleanly before checking
        // the refusal path without `fold.power.mark`.
        let member_mark =
            door.cli_call_raw(&holder, fold_verbs::MARK.as_str(), place, &member_mark_args);
        assert!(
            member_mark.is_done(),
            "member holding shipped fold.power.mark must apply: {member_mark:?}"
        );
        let member_marked: Marked = member_mark.decode_output();
        assert_eq!((member_marked.from, member_marked.through), (0, 2));
        door.owner_call_done(
            fold_verbs::UNMARK.as_str(),
            Some(place),
            json!(FoldRef {
                run: expected_run,
                fold: member_marked.fold,
            }),
        );

        // Take `fold.power.mark` off `member` via `grant.set_power` (as `fold/owed.rs` does) so
        // `holder` holds only ordinary `fold.mark` and no `fold.power.mark`.
        let who_may = door.owner_call_done(
            "grant.who_may",
            None,
            json!({ "verb": fold_verbs::MARK.as_str() }),
        );
        let member_switch = who_may["output"]["acts"]
            .as_array()
            .expect("grant.who_may acts")
            .iter()
            .find(|a| a["verb"] == fold_verbs::MARK.as_str())
            .and_then(|a| a["roles"].as_array())
            .and_then(|roles| roles.iter().find(|r| r["role"] == "member"))
            .map(|r| r["switch"].clone())
            .expect("shipped member role holds fold.power.mark");
        let switched_off = door.owner_call_done(
            "grant.set_power",
            None,
            json!({
                "verb": fold_verbs::MARK.as_str(),
                "target": member_switch["target"],
                "reach": member_switch["reach"],
                "desired": "Off",
                "observed": [member_switch["source_ref"]],
            }),
        );
        assert_eq!(
            switched_off["output"]["effective"], false,
            "fold.power.mark must be off for member: {switched_off}"
        );

        // Without `fold.power.mark`, the first call holds in Check-in for `fold.power.mark`
        // (writing nothing), and Owner denies the ask.
        let held_mark =
            door.cli_call_raw(&holder, fold_verbs::MARK.as_str(), place, &member_mark_args);
        assert!(
            held_mark.is_held(),
            "member without fold.power.mark must hold in Check-in: {held_mark:?}"
        );
        let ask = door
            .open_asks()
            .into_iter()
            .find(|a| {
                a["verb"] == fold_verbs::MARK.as_str() && a["opening"]["key"] == "fold.power.mark"
            })
            .expect("open missing-power ask for fold.power.mark");
        assert_eq!(
            ask["risky"], true,
            "missing-power ask for fold.power.mark must be marked risky: {ask}"
        );
        let deny_choice = ask["opening"]["choices"]
            .as_array()
            .expect("opening choices")
            .iter()
            .find(|c| c["choice"] == "Deny" && c["proof"] == "HolderKey")
            .or_else(|| {
                ask["opening"]["choices"]
                    .as_array()
                    .and_then(|cs| cs.iter().find(|c| c["choice"] == "Deny"))
            })
            .expect("offered Deny choice on fold.power.mark ask");
        let deny_reply = door.owner_call_named(
            "checkin.answer",
            Some(place),
            json!({
                "ask": ask["ask"],
                "effect": ask["effect"],
                "reply": "Deny",
                "proof": deny_choice["proof"],
            }),
            deny_choice["call_name"].as_str().expect("deny call_name"),
        );
        assert_eq!(
            deny_reply["result"]["answer"], "done",
            "Owner Deny of fold.power.mark ask must apply: {deny_reply}"
        );
    });

    for _ in 0..4 {
        let _ = host.tick(TickBudget::default());
    }
    assert!(
        scan_table(&host, &fold_kinds::PENDING).is_empty(),
        "denied fold.mark must write zero fold.pending rows"
    );

    // A repeated `fold.mark` without `fold.power.mark` during denial cooldown is refused with a
    // non-zero CLI status, `checkin.opening_asked_too_soon`, and zero `fold.pending` rows written.
    vault.serve(&mut host, |door| {
        assert!(
            door.open_asks().is_empty(),
            "denied fold.power.mark ask must be settled"
        );
        let refused_mark = door.cli_call_raw(
            &holder,
            fold_verbs::MARK.as_str(),
            place,
            &member_mark_args,
        );
        assert!(
            refused_mark.is_refused(),
            "fold.mark without fold.power.mark after denial must be refused: {refused_mark:?}"
        );
        assert_eq!(
            refused_mark
                .json
                .as_ref()
                .and_then(|v| v.pointer("/data/word"))
                .and_then(Value::as_str),
            Some("checkin.opening_asked_too_soon"),
            "fold.mark refusal must carry landed word checkin.opening_asked_too_soon: {refused_mark:?}"
        );
        assert_eq!(
            refused_mark
                .json
                .as_ref()
                .and_then(|v| v.pointer("/data/receipt/end"))
                .and_then(Value::as_str),
            Some("Refused"),
            "fold.mark refusal receipt must end Refused: {refused_mark:?}"
        );
    });
    assert!(
        scan_table(&host, &fold_kinds::PENDING).is_empty(),
        "refused fold.mark must write zero fold.pending rows"
    );

    let (f1, f2, f1_stub_key, f2_stub_key) = vault.serve(&mut host, |door| {
        // Direct Owner mark + stub_put (omitting position 1 in outputs!) + second kind + unfolds.
        let m1: Marked = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::MARK.as_str(),
                Some(place),
                json!(MarkArgs {
                    run: expected_run,
                    turns: step_vec.clone(),
                    from: 0,
                    through: 2,
                    kind: Some(FoldKind::ReplOutput),
                    note: Some("repair consoles".to_owned()),
                    step: 2,
                }),
            )["output"]
                .clone(),
        )
        .expect("Marked f1");
        let put1: StubPut = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::STUB_PUT.as_str(),
                Some(place),
                json!(StubArgs {
                    run: expected_run,
                    fold: m1.fold,
                    turns: step_vec.clone(),
                    // Deliberately omit position 1: SeatPlan must NEVER infer a replacement for absent output!
                    outputs: vec![
                        FoldedTurn {
                            turn: 2,
                            handles: vec!["output:step2-h".to_owned()],
                            ids: vec!["id-step2".to_owned()],
                        },
                        FoldedTurn {
                            turn: 0,
                            handles: vec!["output:step0-h".to_owned()],
                            ids: vec!["id-step0".to_owned()],
                        },
                    ],
                }),
            )["output"]
                .clone(),
        )
        .expect("StubPut f1");

        let m2: Marked = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::MARK.as_str(),
                Some(place),
                json!(MarkArgs {
                    run: expected_run,
                    turns: step_vec.clone(),
                    from: 0,
                    through: 0,
                    kind: Some(FoldKind::Program),
                    note: Some("first program".to_owned()),
                    step: 2,
                }),
            )["output"]
                .clone(),
        )
        .expect("Marked f2");
        let put2: StubPut = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::STUB_PUT.as_str(),
                Some(place),
                json!(StubArgs {
                    run: expected_run,
                    fold: m2.fold,
                    turns: step_vec.clone(),
                    outputs: vec![FoldedTurn {
                        turn: 0,
                        handles: vec!["prog:step0".to_owned()],
                        ids: vec!["id-prog0".to_owned()],
                    }],
                }),
            )["output"]
                .clone(),
        )
        .expect("StubPut f2");

        // Unfold f1 at step 2 (at=3) and f2 at step 1 (at=2) to verify insertion-point-then-handle order.
        let u1: Unfolded = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::UNFOLD.as_str(),
                Some(place),
                json!(UnfoldArgs {
                    run: expected_run,
                    fold: m1.fold,
                    step: 2,
                }),
            )["output"]
                .clone(),
        )
        .expect("Unfolded f1");
        assert_eq!((u1.fold, u1.from, u1.through, u1.at), (m1.fold, 0, 2, 3));

        let u2: Unfolded = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::UNFOLD.as_str(),
                Some(place),
                json!(UnfoldArgs {
                    run: expected_run,
                    fold: m2.fold,
                    step: 1,
                }),
            )["output"]
                .clone(),
        )
        .expect("Unfolded f2");
        assert_eq!((u2.fold, u2.from, u2.through, u2.at), (m2.fold, 0, 0, 2));

        (m1.fold, m2.fold, put1.key, put2.key)
    });

    // Read `WindowWithPlan` back as Owner, as `holder`, and as `away_reader`, plus shorter & reordered vectors.
    vault.serve(&mut host, |door| {
        let args = WindowArgs {
            run: expected_run,
            turns: step_vec.clone(),
            step: 3,
            used_tokens: 100,
            window_tokens: 1000,
        };
        let owner_plan = owner_window_with_plan(door, place, &args);

        // Legacy view: handle order [f1, f2], full stub text preserved, unfolded in (at, fold) order [(f2, 2), (f1, 3)].
        assert_eq!(
            owner_plan
                .window
                .stubs
                .iter()
                .map(|s| s.fold)
                .collect::<Vec<_>>(),
            vec![f1, f2]
        );
        assert!(
            owner_plan.window.stubs[0]
                .text
                .as_deref()
                .is_some_and(|t| t.contains("output:step0-h") && t.contains("output:step2-h"))
        );
        assert_eq!(owner_plan.window.unfolded, vec![(f2, 2), (f1, 3)]);
        assert_eq!(owner_plan.window.raw, vec![0, 1, 2]);

        // Plan spans: position then handle order, head carried once, per-position replacements ONLY for 0 and 2!
        assert_eq!(owner_plan.plan.spans.len(), 2);
        let span1 = &owner_plan.plan.spans[0];
        assert_eq!(
            (span1.fold, span1.from, span1.through, span1.kind),
            (f1, 0, 2, Some(FoldKind::ReplOutput))
        );
        assert_eq!(span1.row_key, f1_stub_key);
        assert_eq!(span1.source_keys, step_vec);
        assert!(
            span1.head.contains("repl_output") && span1.head.contains("2 steps folded"),
            "kind_head carried once: {}",
            span1.head
        );
        assert_eq!(
            span1
                .replacements
                .iter()
                .map(|r| (r.position, r.key.clone(), r.handles.clone(), r.ids.clone()))
                .collect::<Vec<_>>(),
            vec![
                (
                    0,
                    s0.clone(),
                    vec!["output:step0-h".to_owned()],
                    vec!["id-step0".to_owned()]
                ),
                (
                    2,
                    s2.clone(),
                    vec!["output:step2-h".to_owned()],
                    vec!["id-step2".to_owned()]
                ),
            ],
            "replacements sorted by position and NEVER inferred for absent position 1"
        );

        let span2 = &owner_plan.plan.spans[1];
        assert_eq!(
            (span2.fold, span2.from, span2.through, span2.kind),
            (f2, 0, 0, Some(FoldKind::Program))
        );
        assert_eq!(span2.row_key, f2_stub_key);
        assert_eq!(span2.replacements.len(), 1);
        assert_eq!(span2.replacements[0].position, 0);
        assert!(span2.replacements[0].text.contains("program folded"));

        // Dated append events: insertion point then handle order: (2, f2), then (3, f1).
        assert_eq!(
            owner_plan
                .plan
                .append_events
                .iter()
                .map(|e| (e.at, e.fold, e.from, e.through))
                .collect::<Vec<_>>(),
            vec![(2, f2, 0, 0), (3, f1, 0, 2)]
        );
        assert_eq!(owner_plan.plan.append_events[0].stub_key, f2_stub_key);
        assert_eq!(owner_plan.plan.append_events[1].stub_key, f1_stub_key);

        // Caller-visible closed-step projections: step numbers separate from positions, unreplied close consumes pos 1!
        assert_eq!(owner_plan.plan.raw.len(), 3);
        match &owner_plan.plan.raw[0].item {
            RawItem::ClosedStep(st) => {
                assert_eq!(st.step, 0);
                assert_eq!(st.end, ClosedStepEnd::Unreadable);
                let reply = st.reply.as_ref().expect("step 0 replied (unreadable heal)");
                assert!(reply.program.is_none());
                assert!(reply.feedback.is_some());
            }
            other => panic!("expected ClosedStep at pos 0, got {other:?}"),
        }
        match &owner_plan.plan.raw[1].item {
            RawItem::ClosedStep(st) => {
                assert_eq!(st.step, 1);
                assert!(
                    st.reply.is_none(),
                    "unreplied close must emit no reply: {st:?}"
                );
                assert!(matches!(&st.end, ClosedStepEnd::Waits { .. }));
            }
            other => panic!("expected ClosedStep at pos 1, got {other:?}"),
        }
        match &owner_plan.plan.raw[2].item {
            RawItem::ClosedStep(st) => {
                assert_eq!(st.step, 2);
                assert_eq!(st.end, ClosedStepEnd::NotCarried);
                let reply = st.reply.as_ref().expect("step 2 replied");
                assert_eq!(reply.program.as_deref(), Some("const reading = 42;"));
                assert_eq!(reply.speech.as_deref(), Some("Cobalt compass verified."));
                assert!(reply.feedback.is_none());
            }
            other => panic!("expected ClosedStep at pos 2, got {other:?}"),
        }

        // Visibility-checked source identities include steps, task entity source, and stub rows.
        let src_keys: Vec<&RowKey> = owner_plan.plan.sources.iter().map(|s| &s.key).collect();
        for expected in [&s0, &s1, &s2, &task_entity_key, &f1_stub_key, &f2_stub_key] {
            assert!(
                src_keys.contains(&expected),
                "missing expected source identity {expected:?} in {src_keys:?}"
            );
        }

        // Holder agent at `place` (authorized reader of task -> loop.step via `hears` + `ReadersOfSources`) sees the same plan!
        let holder_reply = door.cli_call_raw(&holder, fold_verbs::WINDOW.as_str(), place, &args);
        assert!(
            holder_reply.is_done(),
            "holder fold.window failed: {holder_reply:?}"
        );
        let holder_plan: WindowWithPlan = holder_reply.decode_output();
        assert_eq!(holder_plan, owner_plan);

        // Away reader at `other_place` sees ZERO stubs, ZERO unfolds, ZERO raw, ZERO sources (no placeholders!).
        let away_reply = door.cli_call_raw(
            &away_reader,
            fold_verbs::WINDOW.as_str(),
            other_place,
            &args,
        );
        assert!(
            away_reply.is_done(),
            "away fold.window failed: {away_reply:?}"
        );
        let away_plan: WindowWithPlan = away_reply.decode_output();
        assert!(away_plan.window.stubs.is_empty() && away_plan.window.unfolded.is_empty());
        assert!(away_plan.window.raw.is_empty() && away_plan.plan.raw.is_empty());
        assert!(away_plan.plan.spans.is_empty() && away_plan.plan.append_events.is_empty());
        assert!(
            away_plan.plan.sources.is_empty() && away_plan.plan.eligible_prefix_ends.is_empty()
        );

        // Shorter view `[s0, s1]` invalidates f1 (0..=2) and its unfold while keeping f2 (0..=0) and its unfold.
        let shorter = owner_window_with_plan(
            door,
            place,
            &WindowArgs {
                run: expected_run,
                turns: vec![s0.clone(), s1.clone()],
                step: 2,
                used_tokens: 100,
                window_tokens: 1000,
            },
        );
        assert_eq!(
            shorter
                .window
                .stubs
                .iter()
                .map(|s| s.fold)
                .collect::<Vec<_>>(),
            vec![f2]
        );
        assert_eq!(shorter.window.unfolded, vec![(f2, 2)]);
        assert_eq!(
            shorter
                .plan
                .spans
                .iter()
                .map(|s| s.fold)
                .collect::<Vec<_>>(),
            vec![f2]
        );
        assert_eq!(
            shorter
                .plan
                .append_events
                .iter()
                .map(|e| (e.at, e.fold))
                .collect::<Vec<_>>(),
            vec![(2, f2)]
        );

        // Reordered view `[s1, s0, s2]` invalidates BOTH f1 and f2: never transfers a stub to the new occupant!
        let reordered = owner_window_with_plan(
            door,
            place,
            &WindowArgs {
                run: expected_run,
                turns: vec![s1.clone(), s0.clone(), s2.clone()],
                step: 3,
                used_tokens: 100,
                window_tokens: 1000,
            },
        );
        assert!(reordered.window.stubs.is_empty() && reordered.window.unfolded.is_empty());
        assert!(reordered.plan.spans.is_empty() && reordered.plan.append_events.is_empty());
        assert_eq!(reordered.window.raw, vec![0, 1, 2]);
    });

    // Pure `loop.step`-only `fold.compact` must NEVER cast `loop.step` to a record or call the writer:
    // it is not PUBLIC, so `fold.write` refuses `fold.route_not_proved` with 0 writer calls.
    let calls_before_step_compact = vault.slot.call_count();
    vault.serve(&mut host, |door| {
        door.owner_call_done(
            fold_verbs::COMPACT.as_str(),
            Some(place),
            json!(CompactArgs {
                run: expected_run,
                turns: step_vec.clone(),
                note: None,
            }),
        );
    });
    drive_ticks_approving(&vault, &mut host, 8);
    assert_eq!(
        vault.slot.call_count(),
        calls_before_step_compact,
        "pure loop.step fold.compact must never call the writer (not PUBLIC)"
    );

    // 4. Post real multi-message PUBLIC Talk history, build the mixed vector `[Talk..., s0, s1, s2]`,
    //    check eligible complete prefix ends (never mid-turn!), mark a by-kind stub on `5..=7`,
    //    and fold the PUBLIC leading interval through the real `fold.write` work + writer retry + scripted slot!
    let (room_id, t1_key, t2_key, t3_key, m_keys) = vault.serve(&mut host, |door| {
        // Under pack-talk TALK-N6, a room's first turn (no head/roster read) lands at stated
        // `level::PUBLIC`; create three fresh rooms so all three multi-part Talk turns are PUBLIC.
        let (room1, place1) = make_room(door, place, "seat-talk-r1");
        let (room2, place2) = make_room(door, place, "seat-talk-r2");
        let (room3, place3) = make_room(door, place, "seat-talk-r3");
        for (room, rplace) in [(room1, place1), (room2, place2), (room3, place3)] {
            door.owner_call_done(
                "scope.add_to_room",
                Some(rplace),
                json!({
                    "room": room,
                    "who": holder.person,
                    "history": "Full",
                    "role": null,
                }),
            );
        }

        let (t1, m1, _h1) = post_talk_turn(
            door,
            place1,
            room1,
            None,
            &[
                "Public room message 1a: calibrated the cobalt compass needle against the observatory true-north reference marker and documented zero-offset stability across repeated swings.",
                "Public room message 1b: logged magnetic declination readings across all four compass quadrants and verified repeatability within half a degree under ambient room temperature.",
            ],
            level::PUBLIC,
        );
        let (t2, m2, _h2) = post_talk_turn(
            door,
            place2,
            room2,
            None,
            &[
                "Public room message 2a: verified brass housing alignment, optical sight parity, and gimbal bearing clearance across full pitch and roll sweeps without mechanical binding.",
                "Public room message 2b: recorded thermal drift measurements for the public archive over three steady-state intervals and confirmed damping fluid viscosity remained nominal.",
            ],
            level::PUBLIC,
        );
        let (t3, m3, _h3) = post_talk_turn(
            door,
            place3,
            room3,
            None,
            &["Public room message 3a: prepared the final public inspection checklist, signed the open calibration summary table, and queued private seat execution with all reference notes intact."],
            level::PUBLIC,
        );
        let mut all_msgs = Vec::new();
        all_msgs.extend(m1);
        all_msgs.extend(m2);
        all_msgs.extend(m3);
        (room1, t1, t2, t3, all_msgs)
    });
    assert_eq!(m_keys.len(), 5, "3 Talk turns with 2+2+1 = 5 messages");
    let _ = room_id;

    // Mixed log vector: positions 0..=4 = complete Talk message groups; positions 5..=7 = closed steps 0, 1, 2.
    let mut mixed_turns = m_keys.clone();
    mixed_turns.extend([s0.clone(), s1.clone(), s2.clone()]);
    assert_eq!(mixed_turns.len(), 8);

    // Mark & stub `5..=7` (`ReplOutput`) on `mixed_turns` and add two unfolds (at=4 covered by 0..=4, at=7 after it).
    let (f3, f3_stub_key) = vault.serve(&mut host, |door| {
        // First confirm f1/f2 from earlier `[s0, s1, s2]` vector do NOT transfer to offsets 0..=2 of `mixed_turns`!
        let pre = owner_window_with_plan(
            door,
            place,
            &WindowArgs {
                run: expected_run,
                turns: mixed_turns.clone(),
                step: 8,
                used_tokens: 500,
                window_tokens: 1000,
            },
        );
        assert!(
            pre.window.stubs.is_empty() && pre.plan.spans.is_empty(),
            "old stubs on [s0,s1,s2] must NOT transfer to Talk messages occupying offsets 0..=2"
        );
        assert_eq!((pre.plan.hot_steps, pre.plan.hot_from, pre.plan.max_cold_end), (2, 6, Some(5)));
        assert_eq!(
            pre.plan
                .eligible_prefix_ends
                .iter()
                .map(|e| (e.end, e.cut_kind))
                .collect::<Vec<_>>(),
            vec![
                (1, PrefixCutKind::GeneratedSummary),
                (3, PrefixCutKind::GeneratedSummary),
                (4, PrefixCutKind::GeneratedSummary),
                (5, PrefixCutKind::ReferenceOnly),
            ],
            "eligible prefix ends must never split a Talk turn (0, 2 omitted) and must mark loop.step as ReferenceOnly"
        );

        // Verify Talk message ordinals and step numbers stay distinct from vector positions in `plan.raw`.
        assert_eq!(pre.plan.raw.len(), 8);
        let msg_orders: Vec<(u64, u32, bool)> = pre.plan.raw[..5]
            .iter()
            .map(|r| match &r.item {
                RawItem::TalkMessage(m) => (r.position, m.order, m.turn_complete),
                other => panic!("expected TalkMessage, got {other:?}"),
            })
            .collect();
        assert_eq!(
            msg_orders,
            vec![(0, 0, true), (1, 1, true), (2, 0, true), (3, 1, true), (4, 0, true)]
        );
        let step_nums: Vec<(u64, u64)> = pre.plan.raw[5..]
            .iter()
            .map(|r| match &r.item {
                RawItem::ClosedStep(s) => (r.position, s.step),
                other => panic!("expected ClosedStep, got {other:?}"),
            })
            .collect();
        assert_eq!(step_nums, vec![(5, 0), (6, 1), (7, 2)]);

        // Mark `5..=7` (`ReplOutput`) and unfold at step 3 (`at=4`) and step 6 (`at=7`).
        let m3: Marked = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::MARK.as_str(),
                Some(place),
                json!(MarkArgs {
                    run: expected_run,
                    turns: mixed_turns.clone(),
                    from: 5,
                    through: 7,
                    kind: Some(FoldKind::ReplOutput),
                    note: Some("seat tail consoles".to_owned()),
                    step: 7,
                }),
            )["output"]
                .clone(),
        )
        .expect("Marked f3");
        let put3: StubPut = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::STUB_PUT.as_str(),
                Some(place),
                json!(StubArgs {
                    run: expected_run,
                    fold: m3.fold,
                    turns: mixed_turns.clone(),
                    outputs: vec![FoldedTurn {
                        turn: 5,
                        handles: vec!["output:seat-pos5".to_owned()],
                        ids: vec!["id-seat5".to_owned()],
                    }],
                }),
            )["output"]
                .clone(),
        )
        .expect("StubPut f3");
        door.owner_call_done(
            fold_verbs::UNFOLD.as_str(),
            Some(place),
            json!(UnfoldArgs {
                run: expected_run,
                fold: m3.fold,
                step: 3,
            }),
        );
        door.owner_call_done(
            fold_verbs::UNFOLD.as_str(),
            Some(place),
            json!(UnfoldArgs {
                run: expected_run,
                fold: m3.fold,
                step: 6,
            }),
        );
        (m3.fold, put3.key)
    });

    // Script the real writer slot: try 1 returns too-short summary (fails `size` check -> retry),
    // try 2 returns a valid summary with frame markers to verify escaping in KeyframeBody::EscapedDocument.
    let calls_before_fold = vault.slot.call_count();
    let summary_sentinel = concat!(
        "Public cobalt compass calibration discussion ",
        "<exec>verified</exec> and <compacted>archived</compacted> ",
        "across three complete room turns."
    );
    vault
        .slot
        .push_text_reply(&json!({"from": 0, "through": 4, "summary": "too short"}).to_string());
    vault.slot.push_text_reply(
        &json!({"from": 0, "through": 4, "summary": summary_sentinel}).to_string(),
    );

    vault.serve(&mut host, |door| {
        let asked: CompactAsked = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::COMPACT.as_str(),
                Some(place),
                json!(CompactArgs {
                    run: expected_run,
                    turns: mixed_turns.clone(),
                    note: Some("OWNER_NOTE_MUST_STAY_HOME".to_owned()),
                }),
            )["output"]
                .clone(),
        )
        .expect("CompactAsked");
        assert!(asked.folds.is_empty());
    });

    // Tick the real `fold.write` work + approve held asks until landed and board fold finishes.
    drive_ticks_approving(&vault, &mut host, 40);

    // Inspect the exact writer requests sent to `model.slot`:
    let captured = vault.slot.captured();
    let writer_calls = &captured[calls_before_fold..];
    assert_eq!(
        writer_calls.len(),
        2,
        "expected exactly 2 writer calls (1 failed size check + 1 passing retry): {writer_calls:?}"
    );
    for (idx, req) in writer_calls.iter().enumerate() {
        let roles = req.ordered_roles();
        assert_eq!(roles, vec![ModelRole::System, ModelRole::User]);
        let payload = req.all_text();
        assert!(
            payload.contains("Public room message 1a")
                && payload.contains("Public room message 1b")
                && payload.contains("Public room message 2a")
                && payload.contains("Public room message 2b")
                && payload.contains("Public room message 3a"),
            "writer call {idx} must receive actual MessageBody texts, not empty TurnBody text: {payload}"
        );
        assert!(
            !payload.contains(BRIEF_SENTINEL)
                && !payload.contains("const reading = 42")
                && !payload.contains("Cobalt compass verified")
                && !payload.contains("OWNER_NOTE_MUST_STAY_HOME"),
            "writer call {idx} leaked private loop.step or owner note: {payload}"
        );
        if idx == 1 {
            assert!(
                payload.contains("\"retry\":\"size\"") && payload.contains("\"try\":2"),
                "second writer call must name failed check `size` and try 2: {payload}"
            );
        }
    }

    // 5. Read `WindowWithPlan` on `mixed_turns` after landing and verify EVERY contract invariant!
    let landed_epoch_key = vault.serve(&mut host, |door| {
        let post = owner_window_with_plan(
            door,
            place,
            &WindowArgs {
                run: expected_run,
                turns: mixed_turns.clone(),
                step: 8,
                used_tokens: 300,
                window_tokens: 1000,
            },
        );

        let ep = post
            .window
            .epoch
            .as_ref()
            .expect("PUBLIC Talk leading interval must land as standing epoch");
        assert_eq!((ep.number, ep.from, ep.through), (1, 0, 4));
        assert_eq!(post.window.raw_from, 5);
        assert_eq!(post.window.raw, vec![5, 6, 7]);

        // Selected keyframe distinguishes escaped document from summary-free in-log reference.
        let kf = post
            .plan
            .keyframe
            .as_ref()
            .expect("StandingKeyframe must be present");
        assert_eq!(&kf.epoch, ep);
        match &kf.body {
            KeyframeBody::EscapedDocument(doc) => {
                assert!(
                    doc.contains(r"<\exec>verified<\/exec>")
                        && doc.contains(r"<\compacted>archived<\/compacted>"),
                    "keyframe body must escape frame markers: {doc}"
                );
            }
            other => panic!("expected KeyframeBody::EscapedDocument, got {other:?}"),
        }
        assert!(
            !kf.in_log_ref.text.contains("cobalt compass")
                && !kf.in_log_ref.text.contains("archived")
                && kf.in_log_ref.text.contains("epoch 1")
                && kf.in_log_ref.text.contains("t0–t4"),
            "in_log_ref must be summary-free: {:?}",
            kf.in_log_ref
        );
        assert!(post.plan.earlier_keyframes.is_empty());
        assert_eq!(post.plan.epochs, vec![ep.clone()]);

        // Ordering check:
        // - legacy `window.stubs`: handle order (`f3` made before epoch stub `kf.fold`, so [f3, kf.fold]);
        // - `plan.spans`: position then handle order (`from: 0` epoch stub BEFORE `from: 5` `f3`!).
        assert_eq!(
            post.window.stubs.iter().map(|s| s.fold).collect::<Vec<_>>(),
            vec![f3, kf.fold],
            "legacy window.stubs must stay in handle order"
        );
        assert!(
            post.window.stubs[1]
                .text
                .as_deref()
                .is_some_and(|t| t.contains("cobalt compass calibration discussion")),
            "legacy window.stubs preserves full stub text"
        );
        assert_eq!(
            post.plan
                .spans
                .iter()
                .map(|s| (s.from, s.fold))
                .collect::<Vec<_>>(),
            vec![(0, kf.fold), (5, f3)],
            "plan.spans must be in position then handle order"
        );
        assert!(
            !post.plan.spans[0].head.contains("cobalt compass"),
            "whole-span ActiveStub.head must be summary-free: {}",
            post.plan.spans[0].head
        );

        // Append events: at=4 is covered by keyframe `0..=4`; at=7 is NOT covered yet.
        assert_eq!(
            post.plan
                .append_events
                .iter()
                .map(|e| (e.at, e.fold))
                .collect::<Vec<_>>(),
            vec![(4, f3), (7, f3)]
        );
        let latest = post
            .plan
            .latest_append_covered
            .as_ref()
            .expect("at=4 append event is covered by epoch 0..=4");
        assert_eq!(
            (latest.at, latest.fold, &latest.stub_key),
            (4, f3, &f3_stub_key)
        );

        // Eligible prefix ends past raw_from=5 up to max_cold_end=5: ONLY pos 5 (`ReferenceOnly`).
        assert_eq!(
            post.plan
                .eligible_prefix_ends
                .iter()
                .map(|e| (
                    e.end,
                    e.cut_kind,
                    e.latest_append_covered.as_ref().map(|a| a.at)
                ))
                .collect::<Vec<_>>(),
            vec![(5, PrefixCutKind::ReferenceOnly, Some(4))]
        );

        // Raw positions are ONLY the 3 closed steps at 5, 6, 7.
        assert_eq!(
            post.plan.raw.iter().map(|r| r.position).collect::<Vec<_>>(),
            vec![5, 6, 7]
        );

        // Visibility-checked `plan.sources` holds epoch, stubs, all 5 Talk messages, all 3 turn headers, steps, and task entity.
        let src_keys: Vec<&RowKey> = post.plan.sources.iter().map(|s| &s.key).collect();
        for expected in [
            &ep.key,
            &kf.stub_key,
            &f3_stub_key,
            &t1_key,
            &t2_key,
            &t3_key,
            &s0,
            &s1,
            &s2,
            &task_entity_key,
        ]
        .into_iter()
        .chain(m_keys.iter())
        {
            assert!(
                src_keys.contains(&expected),
                "missing visibility-checked source {expected:?}"
            );
        }

        // Verify no-epoch modes (`fold.mode = off` and `fold.mode = harness`) keep raw behavior.
        for (mode_text, expected_mode) in [("off", Mode::Off), ("harness", Mode::Harness)] {
            door.owner_call_done(
                "setting.set",
                None,
                json!({
                    "key": fold_keys::MODE,
                    "place": "Vault",
                    "value": SettingValue::Text(mode_text.to_owned()),
                }),
            );
            let no_epoch = owner_window_with_plan(
                door,
                place,
                &WindowArgs {
                    run: expected_run,
                    turns: mixed_turns.clone(),
                    step: 8,
                    used_tokens: 300,
                    window_tokens: 1000,
                },
            );
            assert_eq!(no_epoch.window.mode, expected_mode);
            assert!(no_epoch.window.epoch.is_none() && no_epoch.window.stubs.is_empty());
            assert_eq!(no_epoch.window.raw, vec![0, 1, 2, 3, 4, 5, 6, 7]);
            assert!(
                no_epoch.plan.keyframe.is_none()
                    && no_epoch.plan.spans.is_empty()
                    && no_epoch.plan.append_events.is_empty()
                    && no_epoch.plan.eligible_prefix_ends.is_empty()
            );
            assert_eq!(no_epoch.plan.raw.len(), 8);
        }

        (ep.key.clone(), kf.stub_key.clone())
    });

    // 6. Inspect stored rows directly:
    //    - Epoch level is PUBLIC (actual maximum);
    //    - Summary prose lives ONLY in `memory.document` (no second stored copy);
    //    - Both epoch and stub lineage include all 5 Talk messages AND all 3 turn headers;
    //    - `StubRow::sources` stays strictly positional (only the 5 message keys!).
    let (epoch_key, epoch_stub_key) = landed_epoch_key;
    let snap = host.gate().store_snapshot();
    let epoch_row = snap.get(&epoch_key).expect("epoch entity stands");
    let epoch_body: EntityBody = epoch_row
        .read_in_form()
        .ok()
        .or_else(|| epoch_row.read())
        .expect("EntityBody decodes");
    assert_eq!(
        epoch_body.level,
        level::PUBLIC,
        "PUBLIC Talk epoch must be stamped level::PUBLIC"
    );

    let epoch_lineage = lineage_of(&snap, &epoch_key).expect("epoch lineage stands");
    let stub_lineage = lineage_of(&snap, &epoch_stub_key).expect("stub lineage stands");
    for required in [&t1_key, &t2_key, &t3_key].into_iter().chain(m_keys.iter()) {
        assert!(
            epoch_lineage.written_from.contains(required),
            "epoch lineage missing {required:?}: {:?}",
            epoch_lineage.written_from
        );
        assert!(
            stub_lineage.written_from.contains(required),
            "stub lineage missing {required:?}: {:?}",
            stub_lineage.written_from
        );
    }
    assert!(
        !epoch_lineage.written_from.contains(&s0)
            && !epoch_lineage.written_from.contains(&task_entity_key),
        "epoch lineage must not contain private step keys"
    );

    // Check `fold.describe` reports ONLY the 5 positional message keys (distinct from supplemental turn headers).
    vault.serve(&mut host, |door| {
        let listed: pack_context_folding::forms::FoldList = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::LIST.as_str(),
                Some(place),
                json!(pack_context_folding::forms::ListArgs { run: expected_run }),
            )["output"]
                .clone(),
        )
        .expect("FoldList");
        let epoch_line = listed
            .folds
            .iter()
            .find(|l| l.stub.as_ref() == Some(&epoch_stub_key))
            .expect("epoch stub in fold.list");
        let desc: pack_context_folding::forms::FoldDescription = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::DESCRIBE.as_str(),
                Some(place),
                json!(pack_context_folding::forms::FoldRef {
                    run: expected_run,
                    fold: epoch_line.fold,
                }),
            )["output"]
                .clone(),
        )
        .expect("FoldDescription");
        assert_eq!(
            desc.sources, m_keys,
            "StubRow::sources must stay strictly positional (distinct from supplemental turn headers)"
        );
    });

    // No second stored copy of the summary words anywhere outside `memory.document`.
    let holding = tables_holding_bytes(&host, b"Public cobalt compass calibration discussion");
    assert_eq!(
        holding,
        vec!["memory.document (memory.document_edit)".to_owned()],
        "summary words must have a single stored copy in memory.document: {holding:?}"
    );

    host.close();
}

#[test]
fn private_requests_stay_refused_half_turns_never_compact_and_erased_epoch_exposes_raw_holes() {
    let vault = SeatWindowVault::new("world-fold-negative-guards", 300_000);
    let place = vault.place;
    let mut host = vault.open();

    let (room, t_pub1, m_pub1, t_priv2, m_priv2, _t_pub3, m_pub3, m_pub4, m_pub5) =
        vault.serve(&mut host, |door| {
            door.install_objective_28_packs();
            configure_scripted_chat_and_compaction(door, place);
            let (r_pub1, p_pub1) = make_room(door, place, "neg-pub1");
            let (r_priv2, p_priv2) = make_room(door, place, "neg-priv2");
            let (r_pub3, p_pub3) = make_room(door, place, "neg-pub3");
            let (r_pub4, p_pub4) = make_room(door, place, "neg-pub4");
            let (r_pub5, p_pub5) = make_room(door, place, "neg-pub5");
            let (t1, m1, _h1) = post_talk_turn(
                door,
                p_pub1,
                r_pub1,
                None,
                &[
                    "Public first turn part A: baseline observations for the negative test suite.",
                    "Public first turn part B: second message of the multi-part Talk turn.",
                ],
                level::PUBLIC,
            );
            let (t2, m2, _h2) = post_talk_turn(
                door,
                p_priv2,
                r_priv2,
                None,
                &["Private second turn: confidential details that must never reach the writer."],
                level::PRIVATE,
            );
            let (t3, m3, _h3) = post_talk_turn(
                door,
                p_pub3,
                r_pub3,
                None,
                &["Public third turn: more room context after the private turn."],
                level::PUBLIC,
            );
            let (_t4, m4, _h4) = post_talk_turn(
                door,
                p_pub4,
                r_pub4,
                None,
                &["Public fourth turn: hot tail turn one."],
                level::PUBLIC,
            );
            let (_t5, m5, _h5) = post_talk_turn(
                door,
                p_pub5,
                r_pub5,
                None,
                &["Public fifth turn: hot tail turn two."],
                level::PUBLIC,
            );
            (r_pub1, t1, m1, t2, m2, t3, m3, m4, m5)
        });
    let _ = (t_pub1, t_priv2);

    // 1. Ordinary Talk request containing a PRIVATE Talk turn must be REFUSED at the writer
    //    (`fold.route_not_proved`), NEVER rewritten as a public-only request, with 0 writer calls!
    let run_private = test_id("run-private-talk");
    let mut mixed_band_talk = Vec::new();
    mixed_band_talk.extend(m_pub1.clone());
    mixed_band_talk.extend(m_priv2.clone());
    mixed_band_talk.extend(m_pub3.clone());
    mixed_band_talk.extend(m_pub4.clone());
    mixed_band_talk.extend(m_pub5.clone());

    vault.serve(&mut host, |door| {
        door.owner_call_done(
            fold_verbs::COMPACT.as_str(),
            Some(place),
            json!(CompactArgs {
                run: run_private,
                turns: mixed_band_talk.clone(),
                note: None,
            }),
        );
    });
    drive_ticks_approving(&vault, &mut host, 10);
    assert_eq!(
        vault.slot.call_count(),
        0,
        "ordinary Talk request with a PRIVATE turn must never call the writer"
    );
    let refused_tables = tables_holding_bytes(
        &host,
        pack_context_folding::words::ROUTE_NOT_PROVED
            .as_str()
            .as_bytes(),
    );
    assert!(
        refused_tables.iter().any(|t| t.starts_with("run.work")),
        "ordinary PRIVATE Talk request must end fold.route_not_proved in run.work: {refused_tables:?}"
    );
    vault.serve(&mut host, |door| {
        let win = owner_window_with_plan(
            door,
            place,
            &WindowArgs {
                run: run_private,
                turns: mixed_band_talk.clone(),
                step: 6,
                used_tokens: 100,
                window_tokens: 1000,
            },
        );
        assert!(win.window.epoch.is_none() && win.plan.keyframe.is_none());
        // Eligible prefix ends mark 1 (m_pub1) as GeneratedSummary and 2..=3 (crossing m_priv2) as ReferenceOnly.
        assert_eq!(
            win.plan
                .eligible_prefix_ends
                .iter()
                .map(|e| (e.end, e.cut_kind))
                .collect::<Vec<_>>(),
            vec![
                (1, PrefixCutKind::GeneratedSummary),
                (2, PrefixCutKind::ReferenceOnly),
                (3, PrefixCutKind::ReferenceOnly),
            ]
        );
    });

    // 2. Half a Talk turn (`[m_pub1[0]]` omitted `m_pub1[1]`) must be refused on `fold.mark` and `fold.compact`,
    //    and a hot-policy boundary cutting mid-turn (`[m_pub1[0], m_pub1[1], m_pub3[0]]`, hot_steps=2 -> last=0)
    //    must compact nothing rather than half a turn!
    let run_half = test_id("run-half-talk");
    vault.serve(&mut host, |door| {
        let half_mark = door.owner_call_raw(
            fold_verbs::MARK.as_str(),
            Some(place),
            json!(MarkArgs {
                run: run_half,
                turns: vec![m_pub1[0].clone(), m_pub3[0].clone()],
                from: 0,
                through: 0,
                kind: Some(FoldKind::ReplOutput),
                note: None,
                step: 1,
            }),
        );
        assert_owner_refused(
            &half_mark,
            "fold.input_unreadable",
            "half Talk turn in fold.mark",
        );

        let half_compact = door.owner_call_raw(
            fold_verbs::COMPACT.as_str(),
            Some(place),
            json!(CompactArgs {
                run: run_half,
                turns: vec![
                    m_pub1[0].clone(),
                    m_pub3[0].clone(),
                    m_pub4[0].clone(),
                    m_pub5[0].clone(),
                ],
                note: None,
            }),
        );
        assert_owner_refused(
            &half_compact,
            "fold.input_unreadable",
            "half Talk turn in fold.compact",
        );

        // Complete turn `[m_pub1[0], m_pub1[1]]` + 1 hot turn `m_pub3[0]` with hot_steps=2 -> max_cold=0 (mid-turn):
        // eligible_prefix_ends is empty and compact owes nothing!
        let mid_cut_turns = vec![m_pub1[0].clone(), m_pub1[1].clone(), m_pub3[0].clone()];
        let mid_win = owner_window_with_plan(
            door,
            place,
            &WindowArgs {
                run: run_half,
                turns: mid_cut_turns.clone(),
                step: 3,
                used_tokens: 100,
                window_tokens: 1000,
            },
        );
        assert!(
            mid_win.plan.eligible_prefix_ends.is_empty(),
            "hot cut landing mid-Talk-turn must yield no eligible prefix end"
        );
        door.owner_call_done(
            fold_verbs::COMPACT.as_str(),
            Some(place),
            json!(CompactArgs {
                run: run_half,
                turns: mid_cut_turns,
                note: None,
            }),
        );
    });
    drive_ticks_approving(&vault, &mut host, 6);
    assert_eq!(
        vault.slot.call_count(),
        0,
        "mid-Talk-turn hot cut must never invoke writer"
    );

    // 3. Two standing PUBLIC Talk epochs + by-kind overlap check + erase of earlier epoch exposing raw hole!
    let (pub_turns, first_msg_to_erase, pa, pb) = vault.serve(&mut host, |door| {
        let (ra, pa) = make_room(door, place, "ep-ra");
        let (rb, pb) = make_room(door, place, "ep-rb");
        let (rc, pc) = make_room(door, place, "ep-rc");
        let (rd, pd) = make_room(door, place, "ep-rd");
        let (_, a, _h1) = post_talk_turn(
            door,
            pa,
            ra,
            None,
            &[
                "Public epoch-1 turn A part 1 with ample detailed public archive notes establishing a comfortable twenty-five percent summary compression budget for the first epoch folding pass.",
                "Public epoch-1 turn A part 2 with additional detailed public archive measurements, instrumentation logs, and calibration checkpoints supporting the first epoch folding pass.",
            ],
            level::PUBLIC,
        );
        let (_, b, _h2) = post_talk_turn(
            door,
            pb,
            rb,
            None,
            &[
                "Public epoch-2 turn B part 1 with ample detailed public archive notes establishing a comfortable twenty-five percent summary compression budget for the second epoch folding pass.",
                "Public epoch-2 turn B part 2 with additional detailed public archive measurements, instrumentation logs, and calibration checkpoints supporting the second epoch folding pass.",
            ],
            level::PUBLIC,
        );
        let (_, c, _h3) = post_talk_turn(
            door,
            pc,
            rc,
            None,
            &["Public tail turn C one."],
            level::PUBLIC,
        );
        let (_, d, _h4) = post_talk_turn(
            door,
            pd,
            rd,
            None,
            &["Public tail turn D two."],
            level::PUBLIC,
        );
        let first_msg = a[0].clone();
        (vec![a, b, c, d], first_msg, pa, pb)
    });
    let _ = room;

    let run_two = test_id("run-two-talk-epochs");
    // Step 1: fold first 2 messages (`a` = 0..=1) beside hot tail (`c, d` = 2..=3).
    let mut vec1 = Vec::new();
    vec1.extend(pub_turns[0].clone()); // 0..=1
    vec1.extend(pub_turns[2].clone()); // 2 (temp hot)
    vec1.extend(pub_turns[3].clone()); // 3 (temp hot)
    vault.slot.push_text_reply(
        &json!({
            "from": 0,
            "through": 1,
            "summary": "Summary of public epoch one covering turn A messages zero and one cleanly."
        })
        .to_string(),
    );
    vault.serve(&mut host, |door| {
        door.owner_call_done(
            fold_verbs::COMPACT.as_str(),
            Some(place),
            json!(CompactArgs {
                run: run_two,
                turns: vec1.clone(),
                note: None,
            }),
        );
    });
    drive_ticks_approving(&vault, &mut host, 12);

    // Step 2: fold next 2 messages (`b` = 2..=3) with `[a(0..=1), b(2..=3), c(4), d(5)]`!
    let mut vec2 = Vec::new();
    vec2.extend(pub_turns[0].clone()); // 0..=1 (epoch 1)
    vec2.extend(pub_turns[1].clone()); // 2..=3 (epoch 2)
    vec2.extend(pub_turns[2].clone()); // 4 (hot)
    vec2.extend(pub_turns[3].clone()); // 5 (hot)
    vault.slot.push_text_reply(
        &json!({
            "from": 2,
            "through": 3,
            "summary": "Summary of public epoch two covering turn B messages two and three cleanly."
        })
        .to_string(),
    );
    vault.serve(&mut host, |door| {
        door.owner_call_done(
            fold_verbs::COMPACT.as_str(),
            Some(place),
            json!(CompactArgs {
                run: run_two,
                turns: vec2.clone(),
                note: None,
            }),
        );
    });
    drive_ticks_approving(&vault, &mut host, 12);

    // Confirm BOTH epochs stand, then add two overlapping by-kind (`ReplOutput`) stubs on `4..=5` and `5..=5`
    // to verify no-overlap-twice applies to by-kind stubs too!
    let (bk1, bk2) = vault.serve(&mut host, |door| {
        let both = owner_window_with_plan(
            door,
            place,
            &WindowArgs {
                run: run_two,
                turns: vec2.clone(),
                step: 6,
                used_tokens: 100,
                window_tokens: 1000,
            },
        );
        assert_eq!(both.plan.epochs.len(), 2);
        assert_eq!(both.plan.earlier_keyframes.len(), 1);
        assert_eq!(both.plan.keyframe.as_ref().expect("epoch 2").epoch.number, 2);
        assert_eq!(both.window.raw, vec![4, 5]);

        let bm1: Marked = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::MARK.as_str(),
                Some(place),
                json!(MarkArgs {
                    run: run_two,
                    turns: vec2.clone(),
                    from: 4,
                    through: 5,
                    kind: Some(FoldKind::ReplOutput),
                    note: None,
                    step: 5,
                }),
            )["output"]
                .clone(),
        )
        .expect("bm1");
        door.owner_call_done(
            fold_verbs::STUB_PUT.as_str(),
            Some(place),
            json!(StubArgs {
                run: run_two,
                fold: bm1.fold,
                turns: vec2.clone(),
                outputs: vec![FoldedTurn {
                    turn: 4,
                    handles: vec!["output:bk1".to_owned()],
                    ids: Vec::new(),
                }],
            }),
        );

        let bm2: Marked = serde_json::from_value(
            door.owner_call_done(
                fold_verbs::MARK.as_str(),
                Some(place),
                json!(MarkArgs {
                    run: run_two,
                    turns: vec2.clone(),
                    from: 5,
                    through: 5,
                    kind: Some(FoldKind::ReplOutput),
                    note: None,
                    step: 5,
                }),
            )["output"]
                .clone(),
        )
        .expect("bm2");
        door.owner_call_done(
            fold_verbs::STUB_PUT.as_str(),
            Some(place),
            json!(StubArgs {
                run: run_two,
                fold: bm2.fold,
                turns: vec2.clone(),
                outputs: vec![FoldedTurn {
                    turn: 5,
                    handles: vec!["output:bk2".to_owned()],
                    ids: Vec::new(),
                }],
            }),
        );

        let with_bk = owner_window_with_plan(
            door,
            place,
            &WindowArgs {
                run: run_two,
                turns: vec2.clone(),
                step: 6,
                used_tokens: 100,
                window_tokens: 1000,
            },
        );
        let standing_bk: Vec<u64> = with_bk
            .plan
            .spans
            .iter()
            .filter(|s| s.kind == Some(FoldKind::ReplOutput))
            .map(|s| s.fold)
            .collect();
        assert_eq!(
            standing_bk,
            vec![bm1.fold],
            "overlapping second ReplOutput stub must not stand beside first (no overlap twice for by-kind)"
        );

        // Erase `first_msg_to_erase` (pos 0 of Epoch 1): takes Epoch 1 & its stub, leaving pos 1 as a raw hole
        // BEFORE standing Epoch 2 (`2..=3`)!
        door.owner_call_done("memory.erase", Some(pa), json!(first_msg_to_erase));
        (bm1.fold, bm2.fold)
    });
    let _ = (bk1, bk2);
    drive_ticks_approving(&vault, &mut host, 12);

    vault.serve(&mut host, |door| {
        let after_erase = owner_window_with_plan(
            door,
            place,
            &WindowArgs {
                run: run_two,
                turns: vec2.clone(),
                step: 6,
                used_tokens: 100,
                window_tokens: 1000,
            },
        );
        assert_eq!(
            after_erase
                .plan
                .epochs
                .iter()
                .map(|e| (e.number, e.from, e.through))
                .collect::<Vec<_>>(),
            vec![(2, 2, 3)],
            "only Epoch 2 stands after erasing Epoch 1's message"
        );
        assert!(after_erase.plan.earlier_keyframes.is_empty());
        assert_eq!(
            after_erase.window.raw,
            vec![1, 4, 5],
            "surviving message at pos 1 must be exposed as a raw hole before standing Epoch 2"
        );
        assert_eq!(
            after_erase
                .plan
                .raw
                .iter()
                .map(|r| r.position)
                .collect::<Vec<_>>(),
            vec![1, 4, 5]
        );
    });
    // Epoch 1's summary words are completely gone from every table.
    assert!(
        tables_holding_bytes(&host, b"Summary of public epoch one").is_empty(),
        "erased Talk message must remove Epoch 1's summary from all tables"
    );

    // 4. Erase the SECOND (final, `End::Complete`-carrying) message of Epoch 2's 2-message Talk turn `b`:
    //    even though `b`'s turn header recorded `End::Complete`, `b[0]` alone (with `kept.end == None`)
    //    must NOT be treated as a complete Talk turn, must have `turn_complete == false`, must NOT be
    //    eligible as a prefix end, and must be refused on `fold.mark` and `fold.compact`!
    let second_msg_of_b = pub_turns[1][1].clone();
    vault.serve(&mut host, |door| {
        door.owner_call_done("memory.erase", Some(pb), json!(second_msg_of_b));
    });
    drive_ticks_approving(&vault, &mut host, 12);

    let run_trunc = test_id("run-truncated-second-msg");
    let trunc_vec = vec![
        pub_turns[1][0].clone(),
        pub_turns[2][0].clone(),
        pub_turns[3][0].clone(),
    ];
    vault.serve(&mut host, |door| {
        let win = owner_window_with_plan(
            door,
            place,
            &WindowArgs {
                run: run_trunc,
                turns: trunc_vec.clone(),
                step: 3,
                used_tokens: 100,
                window_tokens: 1000,
            },
        );
        assert!(
            win.plan.eligible_prefix_ends.is_empty(),
            "erasing final message of a 2-message turn must make pos 0 ineligible: {:?}",
            win.plan.eligible_prefix_ends
        );
        match &win.plan.raw[0].item {
            RawItem::TalkMessage(m) => {
                assert_eq!(m.order, 0);
                assert!(
                    !m.turn_complete,
                    "surviving first message of an erased-tail turn must have turn_complete == false"
                );
            }
            other => panic!("expected TalkMessage at pos 0, got {other:?}"),
        }
        let mark_res = door.owner_call_raw(
            fold_verbs::MARK.as_str(),
            Some(place),
            json!(MarkArgs {
                run: run_trunc,
                turns: trunc_vec.clone(),
                from: 0,
                through: 0,
                kind: None,
                note: None,
                step: 3,
            }),
        );
        assert_owner_refused(&mark_res, "fold.input_unreadable", "truncated turn in fold.mark");

        let compact_res = door.owner_call_raw(
            fold_verbs::COMPACT.as_str(),
            Some(place),
            json!(CompactArgs {
                run: run_trunc,
                turns: trunc_vec.clone(),
                note: None,
            }),
        );
        assert_owner_refused(
            &compact_res,
            "fold.input_unreadable",
            "truncated turn in fold.compact",
        );
    });

    host.close();
}

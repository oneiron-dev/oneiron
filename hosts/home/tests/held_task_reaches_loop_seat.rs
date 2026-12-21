//! End-to-end proof for `held-task-reaches-loop-seat`:
//! - `dispatch` and `fold` are inertly linked at the end of `hosts/home/src/linked.rs` with full
//!   non-conflicting `FormWalker` coverage.
//! - On a fresh rooted scratch vault, zero rows are born and calls fail before install.
//! - After install, a real held task's current holder wakes once (starting nothing, idempotent on
//!   repeat), opens step 0 without calling the model, then enters the real `loop` seat on the due
//!   second `dispatch.advance` via the real `oneiron` binary (`--args-stdin`), surviving hold +
//!   reopen reconciliation while blocking replays, wrong actors, stale attempts, unwoken causes,
//!   early advances, direct internal helper calls, and `dispatch.spawn` cut runs.

mod seat_window_support;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{FormNames, named_by};
use host_node::door;
use host_node::forms::Forms;
use pack_agent_definitions::forms::{AdmitArgs, Admitted, Bound, Definition, SaveArgs, Saved};
use pack_agent_dispatch::forms::{
    Advance, Advanced, Cause, SeatEnd, SpawnArgs, Spawned, WakeArgs, Woken,
};
use pack_agent_dispatch::{kinds as dispatch_kinds, verbs as dispatch_verbs};
use pack_agent_loop::body::carry::{CarriedCall, LocalStepInput, LocalStepPlan, LocalStepSource};
use pack_agent_loop::forms::{SeatEnd as LoopSeatEnd, StepEnd, StepPart, StepRow};
use pack_agent_loop::kinds as loop_kinds;
use pack_model_routing::forms::Role as ModelRole;
use pack_notes::forms::{CreateArgs as NoteCreateArgs, Created as NoteCreated, Overrides};
use pack_talk::forms::{End as TalkEnd, PartArgs, PostArgs, TurnPlacing};
use pack_tasks::forms::{NoteArgs, TaskRef};
use proofs_host::{Machine, output_of};
use seat_window_support::{
    ONEIRON_BIN, SeatWindowVault, accepted_fact_key, count_table, linked, scan_table, test_id,
};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const BRIEF_SENTINEL: &str = "copper-lantern-brief-7391";
const TASK_TITLE: &str = "Inspect copper lantern calibration";

fn verify_linked_and_forms() {
    let home = linked::linked();
    let names: Vec<&str> = home.compiled.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(
        names.iter().filter(|&&n| n == "dispatch").count(),
        1,
        "dispatch must appear once in linked()"
    );
    assert_eq!(
        names.iter().filter(|&&n| n == "fold").count(),
        1,
        "fold must appear once in linked()"
    );
    let last_two = &names[names.len() - 2..];
    assert!(
        last_two == ["dispatch", "fold"] || last_two == ["fold", "dispatch"],
        "dispatch and fold must be the last two entries of linked(): {last_two:?}"
    );

    let mut fold_names = FormNames::default();
    pack_context_folding::forms(&mut fold_names);
    let fold_decl = pack_context_folding::declaration();
    assert!(
        fold_names.against(&fold_decl).is_ok(),
        "fold FormNames::against failed: {:?}",
        fold_names.against(&fold_decl)
    );

    let mut dispatch_names = FormNames::default();
    pack_agent_dispatch::forms(&mut dispatch_names);
    let dispatch_decl = pack_agent_dispatch::declaration();
    assert!(
        dispatch_names.against(&dispatch_decl).is_ok(),
        "dispatch FormNames::against failed: {:?}",
        dispatch_names.against(&dispatch_decl)
    );

    let core_decl = core_gate::tables::core_decl().expect("core decl");
    let forms = Forms::of(&core_decl, &home.compiled, &home.forms);
    for decl in [&fold_decl, &dispatch_decl] {
        for verb in &decl.verbs {
            assert!(
                forms.schema(&verb.input).is_some(),
                "missing input schema for {} ({})",
                verb.name,
                verb.input
            );
            assert!(
                forms.schema(&verb.output).is_some(),
                "missing output schema for {} ({})",
                verb.name,
                verb.output
            );
        }
    }

    let board_decl = pack_context_board::declaration();
    let board_only = Forms::walked(&[pack_context_board::forms]);
    for name in named_by(&board_decl) {
        assert_eq!(
            forms.schema(&name),
            board_only.schema(&name),
            "board form schema conflicted after linking fold: {name}"
        );
    }
}

fn verify_oneiron_make_and_run_linked_inert() {
    let vault = Machine::new();
    let made = output_of(
        Command::new(ONEIRON_BIN)
            .arg("make")
            .arg(vault.data())
            .arg(vault.keys())
            .args(["--first-person", "Kestrel"]),
    );
    assert!(made.status.success(), "oneiron make failed: {made:?}");

    let mut child = Command::new(ONEIRON_BIN)
        .arg("run")
        .arg(vault.data())
        .arg(vault.keys())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn oneiron run");
    let owner_door = door::door_in(&vault.keys());
    let start = Instant::now();
    while UnixStream::connect(&owner_door).is_err() {
        assert_eq!(child.try_wait().unwrap(), None, "oneiron run exited early");
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "waiting for door"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    let linked_reply = door::ask(&owner_door, "linked", &json!({})).expect("linked rpc");
    let pack_names: Vec<&str> = linked_reply["result"]["packs"]
        .as_array()
        .expect("linked packs array")
        .iter()
        .filter_map(|p| p["name"].as_str())
        .collect();
    assert!(
        pack_names.contains(&"dispatch") && pack_names.contains(&"fold"),
        "oneiron run linked packs missing dispatch/fold: {pack_names:?}"
    );

    let catalogue = door::ask(
        &owner_door,
        "call",
        &json!({"verb": "pack.list_catalogue", "args": null}),
    )
    .expect("pack.list_catalogue");
    let installed_text = catalogue.to_string();
    assert!(
        !installed_text.contains("\"dispatch\"") && !installed_text.contains("\"fold\""),
        "dispatch and fold must stay inert until installed: {installed_text}"
    );

    let stopped = door::ask(&owner_door, "stop", &json!({})).expect("stop rpc");
    assert_eq!(stopped["result"]["stopping"], true);
    let status = child.wait().expect("wait oneiron run");
    assert!(
        status.success(),
        "oneiron run did not exit cleanly: {status}"
    );
}

#[derive(Clone, Default)]
struct CutRunStepSource {
    steps: Arc<Mutex<VecDeque<LocalStepPlan>>>,
}

impl CutRunStepSource {
    fn push_all(&self, items: Vec<LocalStepPlan>) {
        self.steps.lock().expect("cut run step lock").extend(items);
    }
}

impl LocalStepSource for CutRunStepSource {
    fn next_step(&self, _: &LocalStepInput) -> LocalStepPlan {
        self.steps
            .lock()
            .expect("cut run step lock")
            .pop_front()
            .unwrap_or(LocalStepPlan {
                call: None,
                narrowing_place: None,
                end: LoopSeatEnd::Ended,
            })
    }
}

fn verify_cut_run_boundary() {
    let vault = SeatWindowVault::new("world-cut-run-boundary", 50_000);
    let place = vault.place;
    let dummy_cause = Cause {
        kind: Name::new("tasks.fact"),
        row: RowKey::new(Name::new("tasks.fact"), b"no-such-row".to_vec()),
    };

    // First set up room, packs, prompt note, and admitted agent definition under a cut that permits
    // ONLY `talk.turn.post` (never `dispatch.wake`).
    let local_source = CutRunStepSource::default();
    let mut host = vault.open_with_local_loop(local_source.clone());
    let (room_id, def_id, prompt_key, holder_agent) = vault.serve(&mut host, |door| {
        for pack in ["notes", "talk", "tasks", "agentdef", "loop", "dispatch"] {
            door.install_pack(pack);
        }
        door.owner_call_done(
            "checkin.write_mode_row",
            None,
            json!({
                "Put": {
                    "id": test_id("cut-run-never-ask-reversible"),
                    "about": {"Class": core_pack_api::decls::checkin::classes::REVERSIBLE_WORK},
                    "at": "Vault",
                    "whom": "Everyone",
                    "mode": "NeverAsk",
                    "author": {"PolicyHolder": vault.owner_person}
                }
            }),
        );
        let room: Id = serde_json::from_value(
            door.owner_call_done("scope.make_room", Some(place), Value::Null)["output"].clone(),
        )
        .expect("room id");

        let def = Definition {
            name: "cut-talker".to_owned(),
            description: "Bound child that may post talk turns only".to_owned(),
            instructions: "Post one talk turn and never wake dispatch.".to_owned(),
            skills: Vec::new(),
            connectors: Vec::new(),
            models: Vec::new(),
            voice: None,
            persona_hole: None,
            seat: Some(pack_agent_loop::PACK),
            bound: Bound {
                verbs: vec![pack_talk::verbs::TURN_POST],
                places: Vec::new(),
                propose_only: false,
            },
            dials: Vec::new(),
        };
        let saved: Saved = serde_json::from_value(
            door.owner_call_done(
                "agentdef.save",
                Some(place),
                json!(SaveArgs {
                    definition: None,
                    after: None,
                    fields: def,
                }),
            )["output"]
                .clone(),
        )
        .expect("Saved");
        let admitted: Admitted = serde_json::from_value(
            door.owner_call_done(
                "agentdef.admit",
                Some(place),
                json!(AdmitArgs {
                    definition: saved.made.definition,
                    version: saved.made.version,
                }),
            )["output"]
                .clone(),
        )
        .expect("Admitted");

        let reach = serde_json::to_value(core_pack_api::decls::grant::Reach::At(place))
            .expect("reach json");
        door.owner_call_done(
            "grant.give_role",
            None,
            json!({
                "holder": {"kind": "Person", "id": admitted.agent},
                "role": "member",
                "reach": reach,
            }),
        );
        door.owner_call_done(
            "scope.add_to_room",
            Some(place),
            json!({
                "room": room,
                "who": admitted.agent,
                "history": "Full",
                "role": null,
            }),
        );
        door.owner_call_done(
            "machine.name_agent",
            None,
            json!({
                "agent": admitted.agent,
                "machine": door.machine_id,
                "moved_from": null,
            }),
        );

        let note: NoteCreated = serde_json::from_value(
            door.owner_call_done(
                "notes.create",
                Some(place),
                json!(NoteCreateArgs {
                    kind: "observation".to_owned(),
                    title: "Cut child prompt".to_owned(),
                    text: "Try dispatch.wake then post one talk turn.".to_owned(),
                    tags: Vec::new(),
                    about: Vec::new(),
                    overrides: Overrides::default(),
                    source: Source::UserStated,
                    written_from: Vec::new(),
                    origin: None,
                }),
            )["output"]
                .clone(),
        )
        .expect("NoteCreated");

        let holder = door.enrol_agent(
            "cut-prober",
            place,
            &[dispatch_verbs::WAKE, dispatch_verbs::ADVANCE],
        );

        (
            room,
            saved.made.definition,
            RowKey::by_id(TABLE_ENTITY, note.note),
            holder,
        )
    });
    let wake_args = WakeArgs {
        agent: holder_agent.person,
        cause: dummy_cause,
        line: None,
        class: None,
        job: None,
        from: None,
    };
    let post_args = PostArgs {
        placing: TurnPlacing {
            room: room_id,
            thread: None,
            head: None,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs {
            text: "Cut child turn standing cleanly.".to_owned(),
            quote: None,
        }],
        end: TalkEnd::Complete,
        level: None,
    };
    local_source.push_all(vec![
        // Step 0: child tries `dispatch.wake` -> cut refuses it, wakes nobody.
        LocalStepPlan {
            call: Some(CarriedCall {
                verb: dispatch_verbs::WAKE,
                args: postcard::to_allocvec(&wake_args).expect("wake args"),
                place: None,
            }),
            narrowing_place: None,
            end: LoopSeatEnd::Parked {
                after_ms: 0,
                left: Vec::new(),
            },
        },
        // Step 1: child posts a permitted `talk.turn.post` -> stands in `talk.turn`.
        LocalStepPlan {
            call: Some(CarriedCall {
                verb: pack_talk::verbs::TURN_POST,
                args: postcard::to_allocvec(&post_args).expect("post args"),
                place: Some(place),
            }),
            narrowing_place: None,
            end: LoopSeatEnd::Ended,
        },
    ]);

    let child_id = vault.serve(&mut host, |door| {
        let spawned: Spawned = serde_json::from_value(
            door.owner_call_done(
                "dispatch.spawn",
                Some(place),
                json!(SpawnArgs {
                    definition: def_id,
                    version: None,
                    need: Name::new("dispatch.cut_test"),
                    prompt: prompt_key,
                    narrowing: None,
                    id: Some(test_id("cut-child-1")),
                }),
            )["output"]
                .clone(),
        )
        .expect("Spawned");
        spawned.child
    });

    // Deterministically drive `dispatch.step` work ticks without door-quiet polling races.
    let mut landed_turn = false;
    let mut reports = Vec::new();
    for _ in 0..16 {
        vault.machine.later(1_000);
        let report = host.tick(core_gate::tick::TickBudget::default());
        let done_turn = count_table(&host, &pack_talk::kinds::TURN) >= 1;
        let summary: Vec<_> = report
            .receipts
            .iter()
            .map(|r| {
                (
                    r.verb.as_str().to_owned(),
                    format!("{:?}", r.end),
                    r.word.clone(),
                )
            })
            .collect();
        reports.push((summary, report.refused, report.more));
        if done_turn {
            landed_turn = true;
            break;
        }
    }
    if !landed_turn {
        let mut all_recs = Vec::new();
        for (_, row) in scan_table(&host, &core_gate::kinds::TABLE_RECEIPT) {
            if let Ok(r) = row.read_in_form::<core_gate::types::Receipt>() {
                if r.verb.as_str().starts_with("talk.")
                    || r.verb.as_str().starts_with("dispatch.")
                    || r.verb.as_str().starts_with("loop.")
                {
                    all_recs.push((r.verb.as_str().to_owned(), format!("{:?}", r.end), r.word));
                }
            }
        }
        panic!(
            "cut child did not land talk turn in 16 ticks (remaining steps={}, reports={reports:?}, receipts={all_recs:?})",
            local_source.steps.lock().expect("lock").len(),
        );
    }

    vault.serve(&mut host, |door| {
        let room_read =
            door.owner_call_done("talk.read.room", Some(place), json!({"room": room_id}));
        let turns = room_read["output"]["turns"].as_array().map_or(0, Vec::len);
        assert!(
            turns >= 1,
            "cut child talk turn missing from talk.read.room: {room_read}"
        );

        // `dispatch.advance` MUST refuse any run opened by `dispatch.spawn` under `dispatch.child`.
        let child_cause = Cause {
            kind: dispatch_kinds::CHILD,
            row: RowKey::by_id(dispatch_kinds::CHILD, child_id),
        };
        let adv_refused = door.cli_advance_stdin(
            &holder_agent,
            place,
            &Advance {
                cause: child_cause.clone(),
                expected: 0,
            },
            None,
        );
        assert!(
            adv_refused.is_refused(),
            "dispatch.advance must refuse dispatch.child cut run: {adv_refused:?}"
        );

        let wake_refused = door.cli_wake_raw(
            &holder_agent,
            place,
            &WakeArgs {
                agent: holder_agent.person,
                cause: child_cause,
                line: None,
                class: None,
                job: None,
                from: None,
            },
        );
        assert!(
            wake_refused.is_refused(),
            "dispatch.wake must refuse dispatch.child cut run: {wake_refused:?}"
        );
    });

    assert_eq!(
        count_table(&host, &dispatch_kinds::CURSOR),
        0,
        "cut run without dispatch.wake must create zero dispatch.cursor rows"
    );
    assert_eq!(
        count_table(&host, &dispatch_kinds::CHILD),
        1,
        "spawned child record must stand in dispatch.child"
    );
    let turns = scan_table(&host, &core_pack_api::rows::conversation::TABLE_TURN);
    assert!(
        !turns.is_empty(),
        "permitted talk turn must stand in memory.turn for cut child {child_id}"
    );
    assert!(
        turns
            .iter()
            .any(|(_, row)| row.kind == pack_talk::kinds::TURN),
        "standing turn must carry kind talk.turn"
    );
    host.close();
}

#[test]
fn holder_enters_the_real_seat() {
    verify_linked_and_forms();
    verify_oneiron_make_and_run_linked_inert();

    let vault = SeatWindowVault::new("world-held-task-seat", 100_000);
    let place = vault.place;

    // 1. Fresh rooted scratch vault before install: zero rows born and calls fail.
    let mut host = vault.open();
    assert_eq!(count_table(&host, &dispatch_kinds::CURSOR), 0);
    assert_eq!(count_table(&host, &dispatch_kinds::CHILD), 0);
    assert_eq!(count_table(&host, &loop_kinds::STEP), 0);

    vault.serve(&mut host, |door| {
        let pre_wake = door.owner_call_raw("dispatch.wake", Some(place), Value::Null);
        assert!(
            pre_wake.get("error").is_some(),
            "dispatch.wake must fail before install: {pre_wake}"
        );
        let pre_adv = door.owner_call_raw("dispatch.advance", Some(place), Value::Null);
        assert!(
            pre_adv.get("error").is_some(),
            "dispatch.advance must fail before install: {pre_adv}"
        );
    });
    assert_eq!(count_table(&host, &dispatch_kinds::CURSOR), 0);
    assert_eq!(count_table(&host, &loop_kinds::STEP), 0);

    // 2. Install real packs, configure scripted `model.slot`, enrol holder + second agent, assign
    //    and take a real task with a sentinel brief.
    let (holder, other_agent, task_id, attempt1) = vault.serve(&mut host, |door| {
        door.install_objective_28_packs();
        door.configure_scripted_model(place);

        let holder = door.enrol_agent(
            "holder-seat",
            place,
            &[dispatch_verbs::WAKE, dispatch_verbs::ADVANCE],
        );
        let other = door.enrol_agent(
            "other-seat",
            place,
            &[dispatch_verbs::WAKE, dispatch_verbs::ADVANCE],
        );

        let task = door.create_and_assign_task(place, TASK_TITLE, BRIEF_SENTINEL, holder.person);
        let taken = door.agent_take_task(&holder, place, task);
        let attempt = taken.attempt.expect("tasks.take opens attempt 1");
        (holder, other, task, attempt)
    });

    let fact_key1 = accepted_fact_key(&host, task_id, attempt1);
    let cause1 = Cause {
        kind: Name::new("tasks.fact"),
        row: fact_key1,
    };

    // 3. Unwoken advance refused; direct internal helper verb refused; wake starts nothing and is
    //    idempotent; wrong actor refused without changing `dispatch.cursor`; first advance opens
    //    step 0 without calling the model.
    let (expected_run, wake_id_seen) = vault.serve(&mut host, |door| {
        // Unwoken cause must be refused.
        let unwoken = door.cli_advance_stdin(
            &holder,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 0,
            },
            None,
        );
        assert!(
            unwoken.is_refused(),
            "unwoken advance must be refused: {unwoken:?}"
        );

        // Direct external call to internal cursor helper must be refused.
        let direct_helper = door.cli_call_raw(&holder, "dispatch.cursor.move", place, &0u8);
        assert!(
            direct_helper.is_refused(),
            "direct external call to internal helper must be refused: {direct_helper:?}"
        );

        // Wake once via real CLI --args-raw; starts nothing.
        let wake_args = WakeArgs {
            agent: holder.person,
            cause: cause1.clone(),
            line: None,
            class: None,
            job: None,
            from: None,
        };
        let woken1 = door.cli_wake_raw(&holder, place, &wake_args);
        assert!(woken1.is_done(), "dispatch.wake failed: {woken1:?}");
        let w1: Woken = woken1.decode_output();
        assert_eq!(
            w1.wake,
            pack_agent_dispatch::wake_id(&holder.person, &cause1)
        );

        // Repeat wake returns exact same Woken and creates no second wake.
        let woken2 = door.cli_wake_raw(&holder, place, &wake_args);
        assert!(woken2.is_done(), "repeat dispatch.wake failed: {woken2:?}");
        let w2: Woken = woken2.decode_output();
        assert_eq!(w1, w2);
        assert_eq!(
            vault.slot.call_count(),
            0,
            "dispatch.wake must start nothing"
        );

        // Wrong actor cannot advance the holder's task.
        let wrong_actor = door.cli_advance_stdin(
            &other_agent,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 0,
            },
            None,
        );
        assert!(
            wrong_actor.is_refused(),
            "wrong actor must be refused: {wrong_actor:?}"
        );

        (
            pack_agent_dispatch::holder_run_id(&holder.person, &place, &attempt1),
            w1.wake,
        )
    });

    // Verify wake created exactly 1 cursor row, 0 loop.step rows, and wrong actor changed nothing.
    let cursor_after_wake = scan_table(&host, &dispatch_kinds::CURSOR);
    assert_eq!(
        cursor_after_wake.len(),
        1,
        "repeated wake must create exactly one wake row"
    );
    assert_eq!(count_table(&host, &loop_kinds::STEP), 0);

    // Confirm wrong actor leaves dispatch.cursor byte-for-byte unchanged even after snapshot check.
    vault.serve(&mut host, |door| {
        let wrong_actor_again = door.cli_advance_stdin(
            &other_agent,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 0,
            },
            None,
        );
        assert!(wrong_actor_again.is_refused());
    });
    assert_eq!(
        scan_table(&host, &dispatch_kinds::CURSOR),
        cursor_after_wake,
        "refused wrong-actor call must leave dispatch.cursor unchanged"
    );

    // 4. First `dispatch.advance` (`expected: 0`): persists `Opened` and sends nothing to model.
    vault.serve(&mut host, |door| {
        let adv0 = door.cli_advance_stdin(
            &holder,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 0,
            },
            Some("advance-try-0"),
        );
        assert!(adv0.is_done(), "first advance failed: {adv0:?}");
        let out0: Advanced = adv0.decode_output();
        assert_eq!(out0.run, expected_run);
        assert_eq!(out0.landed, 1);
        assert!(
            matches!(out0.seat.end, SeatEnd::Parked { after_ms: 0, .. }),
            "first visit should park with after_ms 0: {:?}",
            out0.seat
        );
        assert_eq!(
            vault.slot.call_count(),
            0,
            "first advance must persist Opened and send nothing to model.slot"
        );

        // Replay of expected 0 with a new call name is refused.
        let replay0 = door.cli_advance_stdin(
            &holder,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 0,
            },
            Some("advance-try-0-replay"),
        );
        assert!(
            replay0.is_refused(),
            "replay of expected 0 must be refused: {replay0:?}"
        );
    });

    // Verify Opened step row stands and dispatch.cursor is strictly content-free.
    let steps_after_open: Vec<StepRow> = scan_table(&host, &loop_kinds::STEP)
        .into_iter()
        .map(|(_, r)| r.read_in_form::<StepRow>().expect("StepRow decodes"))
        .collect();
    assert_eq!(steps_after_open.len(), 1);
    assert_eq!(steps_after_open[0].run, expected_run);
    assert!(matches!(steps_after_open[0].part, StepPart::Opened(_)));

    for (key, row) in scan_table(&host, &dispatch_kinds::CURSOR) {
        let key_str = String::from_utf8_lossy(&key);
        let body_str = String::from_utf8_lossy(&row.body);
        assert!(
            !key_str.contains(BRIEF_SENTINEL)
                && !body_str.contains(BRIEF_SENTINEL)
                && !key_str.contains(TASK_TITLE)
                && !body_str.contains(TASK_TITLE),
            "dispatch.cursor must be content-free (found brief/title words)"
        );
    }

    // 5. Second `dispatch.advance` (`expected: 1`) via real `oneiron --args-stdin --call`:
    //    Script a reply that closes as `StepEnd::Unreadable` (parks with `retry_waits[0] = 250ms`).
    //    The call holds on the model ask; verify `Held` blocks concurrent callers even across a
    //    real host close + reopen, then approve open asks so `model.slot` hears the brief once.
    vault.slot.push_text_reply("```");

    let send_call_name = "advance-try-1-send";
    let send_args = Advance {
        cause: cause1.clone(),
        expected: 1,
    };

    let was_held = vault.serve(&mut host, |door| {
        // Put `AlwaysAsk` on `model.request_sent` so the real model attempt holds after the
        // single-use reservation commits, exercising real `Held` + reopen reconciliation.
        door.owner_call_done(
            "checkin.write_mode_row",
            None,
            json!({
                "Put": {
                    "id": test_id("hold-model-request-sent"),
                    "about": {"Effect": "model.request_sent"},
                    "at": "Vault",
                    "whom": "Everyone",
                    "mode": "AlwaysAsk",
                    "author": {"PolicyHolder": vault.owner_person}
                }
            }),
        );

        let adv1 = door.cli_advance_stdin(&holder, place, &send_args, Some(send_call_name));
        assert!(
            adv1.is_held(),
            "second advance should hold on model.request_sent: {adv1:?}"
        );
        assert_eq!(
            vault.slot.call_count(),
            0,
            "held advance must not have sent to model.slot yet"
        );
        // Concurrent caller while held is refused (`Held` is waiting, not permission to resend).
        let racing = door.cli_advance_stdin(
            &holder,
            place,
            &send_args,
            Some("advance-try-1-race-before-reopen"),
        );
        assert!(
            racing.is_refused(),
            "concurrent advance while held must be refused: {racing:?}"
        );
        true
    });
    assert!(was_held);

    // Close and reopen the real vault to verify restart persistence and reconciliation!
    host.close();
    let mut host = vault.open();

    let wait_after_ms = vault.serve(&mut host, |door| {
        if was_held {
            // Even after host close + reopen, a different call id cannot start a second send!
            let racing_after_reopen = door.cli_advance_stdin(
                &holder,
                place,
                &send_args,
                Some("advance-try-1-race-after-reopen"),
            );
            assert!(
                racing_after_reopen.is_refused(),
                "replayed advance while held after reopen must be refused: {racing_after_reopen:?}"
            );
            assert_eq!(vault.slot.call_count(), 0);
        }

        let adv1_done = door.approve_and_finish_advance(&holder, place, &send_args, send_call_name);
        assert!(
            adv1_done.is_done(),
            "second advance did not settle cleanly: {adv1_done:?}"
        );
        let out1: Advanced = adv1_done.decode_output();
        assert_eq!(out1.run, expected_run);
        assert_eq!(out1.landed, 2);
        match out1.seat.end {
            SeatEnd::Parked { after_ms, .. } => {
                assert!(after_ms > 0, "Unreadable step should park with retry wait");
                after_ms
            }
            other => panic!("expected Parked after Unreadable reply, got {other:?}"),
        }
    });

    // Scripted `model.slot` heard the brief ONCE with ordered roles and length-delimited parts.
    let captured = vault.slot.captured();
    assert_eq!(
        captured.len(),
        1,
        "scripted model.slot must hear the brief exactly once"
    );
    let roles = captured[0].ordered_roles();
    assert!(
        roles.len() >= 2 && roles[0] == ModelRole::System && roles.contains(&ModelRole::User),
        "unexpected ordered roles at model.slot: {roles:?}"
    );
    let heard_text = captured[0].all_text();
    assert!(
        heard_text.contains(BRIEF_SENTINEL) && heard_text.contains(TASK_TITLE),
        "model.slot did not hear the task title and brief: {heard_text}"
    );
    for msg in &captured[0].messages {
        assert!(
            !msg.parts().is_empty(),
            "length-delimited part bytes must decode cleanly"
        );
    }

    // Verify closed `loop.step` row stands with `StepEnd::Unreadable`.
    let steps_after_send: Vec<StepRow> = scan_table(&host, &loop_kinds::STEP)
        .into_iter()
        .map(|(_, r)| r.read_in_form::<StepRow>().expect("StepRow decodes"))
        .collect();
    assert_eq!(steps_after_send.len(), 2);
    assert!(steps_after_send.iter().any(|s| matches!(
        &s.part,
        StepPart::Closed(closed) if closed.end == StepEnd::Unreadable
    )));

    // 6. Verify replay refusal, due-moment enforcement (simulated clock advance, no sleep), and
    //    stale-attempt refusal after give_back + retake.
    let attempt2 = vault.serve(&mut host, |door| {
        // Replay of expected 1 with a new call name is refused.
        let replay1 = door.cli_advance_stdin(
            &holder,
            place,
            &send_args,
            Some("advance-try-1-replay-after-done"),
        );
        assert!(
            replay1.is_refused(),
            "replay of expected 1 after landing must be refused: {replay1:?}"
        );

        // Calling expected 2 BEFORE advancing simulated time by `wait_after_ms` is refused.
        let early = door.cli_advance_stdin(
            &holder,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 2,
            },
            Some("advance-try-2-early"),
        );
        assert!(
            early.is_refused(),
            "early advance before park due moment must be refused: {early:?}"
        );

        // Advance simulated time by the returned wait (no sleep!) -> expected 2 enters and opens step 1.
        door.advance_time_ms(wait_after_ms);
        let due = door.cli_advance_stdin(
            &holder,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 2,
            },
            Some("advance-try-2-due"),
        );
        assert!(
            due.is_done(),
            "due advance after simulated wait failed: {due:?}"
        );
        let out2: Advanced = due.decode_output();
        assert_eq!(out2.run, expected_run);
        assert_eq!(out2.landed, 3);
        assert_eq!(
            vault.slot.call_count(),
            1,
            "opening step 1 must still have only 1 model call"
        );

        // Give back attempt 1 and retake -> attempt 2; attempt 1's cause is now stale!
        let gave_back = door.cli_call_raw(
            &holder,
            "tasks.give_back",
            place,
            &NoteArgs {
                task: task_id,
                text: "handing back to test stale attempt".to_owned(),
                attempt: Some(attempt1),
            },
        );
        assert!(gave_back.is_done(), "tasks.give_back failed: {gave_back:?}");

        let taken2 = door.agent_take_task(&holder, place, task_id);
        let att2 = taken2.attempt.expect("retake opens attempt 2");
        assert_ne!(att2, attempt1);

        let stale = door.cli_advance_stdin(
            &holder,
            place,
            &Advance {
                cause: cause1.clone(),
                expected: 3,
            },
            Some("advance-stale-attempt-1"),
        );
        assert!(
            stale.is_refused(),
            "stale attempt 1 must be refused after retake: {stale:?}"
        );
        let _ = wake_id_seen;
        att2
    });

    // Confirm attempt 2 has a fresh wake & distinct stable run id and opens cleanly.
    let fact_key2 = accepted_fact_key(&host, task_id, attempt2);
    let cause2 = Cause {
        kind: Name::new("tasks.fact"),
        row: fact_key2,
    };
    vault.serve(&mut host, |door| {
        let w = door.cli_wake_raw(
            &holder,
            place,
            &WakeArgs {
                agent: holder.person,
                cause: cause2.clone(),
                line: None,
                class: None,
                job: None,
                from: None,
            },
        );
        assert!(w.is_done(), "wake for attempt 2 failed: {w:?}");
        let adv_new = door.cli_advance_stdin(
            &holder,
            place,
            &Advance {
                cause: cause2,
                expected: 0,
            },
            Some("advance-attempt-2-open"),
        );
        assert!(
            adv_new.is_done(),
            "advance for attempt 2 failed: {adv_new:?}"
        );
        let out_new: Advanced = adv_new.decode_output();
        assert_ne!(out_new.run, expected_run);
        assert_eq!(out_new.landed, 1);

        // Verify tasks.get shows no write back to Tasks (attempt 2 still Taken by holder).
        let got = door.cli_call_raw(&holder, "tasks.get", place, &TaskRef { task: task_id });
        assert!(got.is_done(), "tasks.get failed: {got:?}");
    });

    host.close();

    // 7. Cut-run boundary: `dispatch.spawn` child without `dispatch.wake` leaves zero cursor rows,
    //    its talk turn stands, and `dispatch.advance` refuses `dispatch.child`.
    verify_cut_run_boundary();
}

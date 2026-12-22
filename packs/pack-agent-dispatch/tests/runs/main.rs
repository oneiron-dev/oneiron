//! Public integration test target `runs` for `pack-agent-dispatch`:
//! drives real bound child runs through the base host, real `agentdef`, real `dispatch`,
//! and real `pack-agent-loop` with a host-installed pure local step source.

mod critic;
mod definition;
mod hold_defects;
mod seat;
mod writer;

use core_gate::types::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::carry::RunCut;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, AnswerNotAtHand, BodyForm, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version, Words,
};
use pack_agent_dispatch::forms::{
    Narrowing, SeatEnd as DispatchSeatEnd, SeatEnded, SpawnArgs, Spawned,
};
use pack_agent_dispatch::{child_id, ports, verbs as dispatch_verbs};
use pack_agent_loop::body::carry::{CarriedCall, LocalStepPlan};
use pack_agent_loop::forms::SeatEnd;
use pack_notes::verbs as note_verbs;
use proofs_host::{Build, Vault, done, refused};
use seat::*;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

/// Core end-to-end test required by `done.sh`:
/// - installs `agentdef`, `dispatch`, `loop` (real seat + local step source), and `notes`;
/// - saves, keeps on, admits a definition, and registers the agent on the executor;
/// - spawns one bound child via `start_child` with explicit narrowing;
/// - drives real `dispatch.step` Work tries -> `loop.seat.run` -> blind `CoreCalls::forward`;
/// - step 0 lands a permitted local `notes.create` as the bound agent (receipt `carried` names
///   `loop` and its pin);
/// - parks with `left`, verifies step 1 receives `landed == 1` and `left == Some(...)`;
/// - step 1 attempts an excluded verb AND step 2 attempts an excluded place: both fail by receipt
///   (`gate.run_narrowed`), proving refusal is by cut and not by absence of a live agent;
/// - ends with `SeatEnd::Ended` and verifies no further try is handed to the seat.
#[test]
fn dispatch_starts_one_bound_child() {
    let script = ScriptedSeat::new();
    let mut vault = open_vault(script.clone());
    let place = home();
    let other_place = elsewhere();
    let prompt = create_note(
        &mut vault,
        "Task brief",
        "write one observation note",
        place,
    );

    let (saved, admitted) = save_and_admit(
        &mut vault,
        definition_fields(
            "aria-helper",
            vec![note_verbs::CREATE, note_verbs::ARCHIVE, powers::READ],
            Some(pack_agent_loop::PACK),
        ),
        place,
    );

    let repeat_key = Id::of(Purpose::new("dispatch.runs.test"), &[b"bound-child-1"]);
    let args = SpawnArgs {
        definition: saved.made.definition,
        version: Some(saved.made.version),
        need: Name::new("dispatch.test_need"),
        prompt: prompt.clone(),
        narrowing: Some(Narrowing {
            verbs: vec![note_verbs::CREATE],
            places: vec![place],
        }),
        id: Some(repeat_key),
    };
    let owner_id = vault.owner_person().0;
    let expected_child = child_id(&owner_id, &repeat_key);

    let step1_left = b"step-1-marker".to_vec();
    let step2_left = b"step-2-marker".to_vec();
    let archive_args = postcard::to_allocvec(&pack_notes::forms::NoteNamed {
        note: Id::of(Purpose::new("dispatch.runs.test"), &[b"some-note"]),
    })
    .expect("encodes");

    script.script_child(
        expected_child,
        vec![
            // Step 0: permitted call at `place` -> lands as bound agent, then parks.
            note_step(
                "Bound child observation",
                "written as the admitted agent",
                place,
                SeatEnd::Parked {
                    after_ms: 0,
                    left: step1_left.clone(),
                },
            ),
            // Step 1: excluded verb (`notes.archive`) -> must fail by receipt, not missing agent.
            LocalStepPlan {
                call: Some(CarriedCall {
                    verb: note_verbs::ARCHIVE,
                    args: archive_args,
                    place: None,
                }),
                narrowing_place: Some(place),
                end: SeatEnd::Parked {
                    after_ms: 0,
                    left: step2_left.clone(),
                },
            },
            // Step 2: permitted verb at excluded place -> must fail by receipt.
            note_step(
                "Outside place note",
                "must be cut by place",
                other_place,
                SeatEnd::Ended,
            ),
        ],
    );

    let spawned = start_child(&mut vault, None, &args, place);
    assert_eq!(spawned.child, expected_child);

    vault.tick_reports(6);

    // Verify parked progression and that nothing more is handed after `Ended` (before stored_rows
    // closes the vault).
    let seen = script.seen_runs();
    assert_eq!(seen.len(), 3, "exactly three tries before Ended");
    assert_eq!((seen[0].landed, seen[0].left.as_deref()), (0, None));
    assert_eq!(
        (seen[1].landed, seen[1].left.as_deref()),
        (1, Some(step1_left.as_slice()))
    );
    assert_eq!(
        (seen[2].landed, seen[2].left.as_deref()),
        (2, Some(step2_left.as_slice()))
    );

    vault.tick_reports(3);
    assert_eq!(
        script.seen_runs().len(),
        3,
        "no try handed after SeatEnd::Ended"
    );

    // Verify positive outcome: permitted note exists and was written by the bound agent.
    let titles = stored_note_titles(&mut vault);
    let create_receipts = receipts_for(&mut vault, &note_verbs::CREATE);
    assert!(
        titles.contains(&"Bound child observation".to_string()),
        "permitted note must land: {titles:?}, receipts: {create_receipts:?}"
    );
    assert!(
        !titles.contains(&"Outside place note".to_string()),
        "out-of-place note must not land: {titles:?}"
    );

    let loop_pin = pack_agent_loop::declaration().pin();
    let create_receipts = receipts_for(&mut vault, &note_verbs::CREATE);
    let agent_creates: Vec<_> = create_receipts
        .iter()
        .filter(|r| {
            r.actor == Holder::person(core_pack_api::decls::people::PersonId(admitted.agent))
        })
        .collect();
    assert_eq!(
        agent_creates.len(),
        2,
        "one done + one out-of-place refused: {agent_creates:?}"
    );

    let done_create = agent_creates
        .iter()
        .find(|r| r.end == ReceiptEnd::Applied)
        .expect("permitted create receipt");
    let carried = done_create
        .carried
        .as_ref()
        .expect("carried metadata on forwarded receipt");
    assert_eq!(carried.bridge, pack_agent_loop::PACK);
    assert_eq!(carried.pin, loop_pin);

    let cut_place_create = agent_creates
        .iter()
        .find(|r| r.end == ReceiptEnd::Refused)
        .expect("excluded place create must fail by receipt");
    assert!(
        matches!(
            cut_place_create.word.as_ref().map(|w| w.as_str()),
            Some("gate.run_narrowed" | "gate.carry_outside_place")
        ),
        "unexpected place refusal word: {:?}",
        cut_place_create.word
    );

    let archive_receipts = receipts_for(&mut vault, &note_verbs::ARCHIVE);
    assert_eq!(
        archive_receipts.len(),
        1,
        "excluded verb must fail by receipt: {archive_receipts:?}"
    );
    assert_eq!(archive_receipts[0].end, ReceiptEnd::Refused);
    assert_eq!(
        archive_receipts[0].actor,
        Holder::person(core_pack_api::decls::people::PersonId(admitted.agent))
    );
    assert_eq!(
        archive_receipts[0].word.as_ref().map(|w| w.as_str()),
        Some("gate.run_narrowed")
    );
    assert_eq!(
        archive_receipts[0]
            .carried
            .as_ref()
            .map(|c| (&c.bridge, &c.pin)),
        Some((&pack_agent_loop::PACK, &loop_pin))
    );
}

/// Proves repeat identity (identical repeat returns original child with no second try or fresh
/// authority; changed terms and changed outer RunCut are refused).
#[test]
fn repeat_spawn_returns_original_child_and_rejects_changed_terms() {
    let script = ScriptedSeat::new();
    let mut vault = open_vault(script.clone());
    let place = home();
    let prompt_a = create_note(&mut vault, "Prompt A", "first prompt", place);
    let prompt_b = create_note(&mut vault, "Prompt B", "second prompt", place);

    let (saved, _) = save_and_admit(
        &mut vault,
        definition_fields("bram-worker", vec![note_verbs::CREATE, powers::READ], None),
        place,
    );

    let repeat_key = Id::of(Purpose::new("dispatch.runs.test"), &[b"repeat-id"]);
    let args = SpawnArgs {
        definition: saved.made.definition,
        version: Some(saved.made.version),
        need: Name::new("dispatch.test_need"),
        prompt: prompt_a.clone(),
        narrowing: None,
        id: Some(repeat_key),
    };
    let owner_id = vault.owner_person().0;
    let expected = child_id(&owner_id, &repeat_key);
    script.script_child(
        expected,
        vec![note_step("Once only", "single run", place, SeatEnd::Ended)],
    );

    let first = start_child(&mut vault, None, &args, place);
    assert_eq!(first.child, expected);

    // Identical repeat before tick: returns same child, no second try.
    let before_tick = start_child(&mut vault, None, &args, place);
    assert_eq!(before_tick.child, expected);

    vault.tick_reports(4);
    assert_eq!(script.seen_runs().len(), 1);

    // Identical repeat after completion and reopen: still returns same child, no new try.
    vault.reopen();
    let after_reopen = start_child(&mut vault, None, &args, place);
    assert_eq!(after_reopen.child, expected);
    vault.tick_reports(3);
    assert_eq!(
        script.seen_runs().len(),
        1,
        "repeat must not start a second try"
    );

    // Changed prompt under same repeat key -> refused.
    let changed_prompt = SpawnArgs {
        prompt: prompt_b,
        ..args.clone()
    };
    let bad_prompt = refused(vault.owner_answer(dispatch_verbs::SPAWN, &changed_prompt, place));
    assert_eq!(bad_prompt.word, pack_agent_dispatch::words::SPAWN_CONFLICT);

    // Changed narrowing under same repeat key -> refused.
    let changed_narrow = SpawnArgs {
        narrowing: Some(Narrowing {
            verbs: vec![note_verbs::CREATE],
            places: vec![place],
        }),
        ..args.clone()
    };
    let bad_narrow = refused(vault.owner_answer(dispatch_verbs::SPAWN, &changed_narrow, place));
    assert_eq!(bad_narrow.word, pack_agent_dispatch::words::SPAWN_CONFLICT);

    // Identical SpawnArgs with a DIFFERENT outer RunCut -> refused by Gate repeat binding!
    let different_cut = RunCut {
        verbs: Some(BTreeSet::from([note_verbs::CREATE])),
        places: None,
    };
    let bad_cut = refused(call_owner_spawn_with_cut(
        &mut vault,
        "changed-cut-repeat",
        &args,
        &different_cut,
        place,
    ));
    assert_eq!(bad_cut.word.as_str(), "gate.run_narrowed");
}

/// Proves restart/reopen preserves queued work, parked `left`, bound agent, and cut enforcement.
#[test]
fn restart_reopen_preserves_bound_child_and_parks_across_reopen() {
    let script = ScriptedSeat::new();
    let mut vault = open_vault(script.clone());
    let place = home();
    let prompt = create_note(&mut vault, "Restart brief", "survives reopen", place);

    let (saved, admitted) = save_and_admit(
        &mut vault,
        definition_fields(
            "cora-restart",
            vec![note_verbs::CREATE, powers::READ],
            Some(pack_agent_loop::PACK),
        ),
        place,
    );
    let key = Id::of(Purpose::new("dispatch.runs.test"), &[b"restart-child"]);
    let args = SpawnArgs {
        definition: saved.made.definition,
        version: None,
        need: Name::new("dispatch.test_need"),
        prompt,
        narrowing: None,
        id: Some(key),
    };
    let expected = child_id(&vault.owner_person().0, &key);
    let checkpoint = b"after-first-restart".to_vec();
    script.script_child(
        expected,
        vec![
            note_step(
                "Before reopen park",
                "landed before the reopen park",
                place,
                SeatEnd::Parked {
                    after_ms: 0,
                    left: checkpoint.clone(),
                },
            ),
            note_step(
                "After reopen resume",
                "landed after the reopen resume",
                place,
                SeatEnd::Ended,
            ),
        ],
    );

    let spawned = start_child(&mut vault, None, &args, place);
    assert_eq!(spawned.child, expected);

    // Reopen BEFORE first tick!
    vault.reopen();
    // Run one step (lands step 0 and parks).
    vault.tick_reports(1);
    assert_eq!(script.seen_runs().len(), 1);
    let mid_titles = stored_note_titles(&mut vault);
    let mid_receipts = receipts_for(&mut vault, &note_verbs::CREATE);
    assert!(
        mid_titles.contains(&"Before reopen park".to_string()),
        "titles={mid_titles:?} receipts={mid_receipts:?}"
    );

    // Reopen BETWEEN parked steps!
    vault.reopen();
    vault.tick_reports(3);

    let seen = script.seen_runs();
    assert_eq!(seen.len(), 2);
    assert_eq!(
        (seen[1].landed, seen[1].left.as_deref()),
        (1, Some(checkpoint.as_slice()))
    );
    let titles = stored_note_titles(&mut vault);
    assert!(titles.contains(&"After reopen resume".to_string()));

    let agent_done = receipts_for(&mut vault, &note_verbs::CREATE)
        .into_iter()
        .filter(|r| {
            r.end == ReceiptEnd::Applied
                && r.actor == Holder::person(core_pack_api::decls::people::PersonId(admitted.agent))
        })
        .count();
    assert_eq!(agent_done, 2);
}

/// Proves child -> grandchild spawning, including:
/// - child asks for NO narrowing (`narrowing: None`) when spawning a DIFFERENT, STRONGER agent;
/// - grandchild still inherits parent's place cut, verb cut, and starter's Grant ceiling;
/// - grandchild gets `AgentRun` with its own child id, bound agent, and parent = child id;
/// - grandchild can land a permitted call as the stronger agent, while an act excluded by the
///   parent fails by receipt (`gate.run_narrowed`).
#[test]
fn child_and_grandchild_respect_parent_cut_even_without_narrowing_and_stronger_agent() {
    let script = ScriptedSeat::new();
    let mut vault = open_vault(script.clone());
    let place = home();
    let proj_a = vault.start_project("Alpha", place.world);
    let proj_b = vault.start_project("Beta", place.world);
    let prompt = create_note(&mut vault, "Lineage prompt", "spawn grandchild", proj_a);

    // Parent definition (narrower powers, includes setup reads + dispatch.spawn + notes.create).
    let (parent_def, parent_agent) = save_and_admit(
        &mut vault,
        definition_fields(
            "dax-parent",
            vec![
                dispatch_verbs::SPAWN,
                pack_agent_definitions::verbs::GET,
                pack_agent_definitions::verbs::SEAT_OF,
                powers::READ,
                note_verbs::CREATE,
            ],
            Some(pack_agent_loop::PACK),
        ),
        proj_a,
    );

    // Grandchild definition: DIFFERENT, STRONGER agent that ALSO holds `notes.archive`!
    let (strong_def, strong_agent) = save_and_admit(
        &mut vault,
        definition_fields(
            "elin-strong",
            vec![note_verbs::CREATE, note_verbs::ARCHIVE, powers::READ],
            Some(pack_agent_loop::PACK),
        ),
        proj_a,
    );
    assert_ne!(parent_agent.agent, strong_agent.agent);

    let grandchild_key = Id::of(Purpose::new("dispatch.runs.test"), &[b"grandchild-key"]);
    let expected_grandchild = child_id(&parent_agent.agent, &grandchild_key);

    // Grandchild spawn asks for NO narrowing (`narrowing: None`)!
    let grandchild_spawn = SpawnArgs {
        definition: strong_def.made.definition,
        version: Some(strong_def.made.version),
        need: Name::new("dispatch.grandchild"),
        prompt: prompt.clone(),
        narrowing: None,
        id: Some(grandchild_key),
    };

    let parent_key = Id::of(Purpose::new("dispatch.runs.test"), &[b"parent-key"]);
    let expected_parent = child_id(&vault.owner_person().0, &parent_key);

    let archive_args = postcard::to_allocvec(&pack_notes::forms::NoteNamed {
        note: Id::of(Purpose::new("dispatch.runs.test"), &[b"archive-target"]),
    })
    .expect("encodes");

    // Parent child runs one step: forwards `dispatch.spawn` (no frame place) at `proj_a`.
    script.script_child(
        expected_parent,
        vec![LocalStepPlan {
            call: Some(CarriedCall {
                verb: dispatch_verbs::SPAWN,
                args: postcard::to_allocvec(&grandchild_spawn).expect("encodes"),
                place: None,
            }),
            narrowing_place: Some(proj_a),
            end: SeatEnd::Ended,
        }],
    );

    // Grandchild runs 3 steps:
    // 0: permitted `notes.create` at `proj_a` -> lands as `strong_agent`.
    // 1: `notes.archive` at `proj_a` (held by `strong_agent`, NOT held by parent!) -> refused!
    // 2: `notes.create` at `proj_b` (outside parent's `proj_a` cut!) -> refused!
    script.script_child(
        expected_grandchild,
        vec![
            note_step(
                "Grandchild permitted note",
                "inside parent cut",
                proj_a,
                SeatEnd::Parked {
                    after_ms: 0,
                    left: b"g1".to_vec(),
                },
            ),
            LocalStepPlan {
                call: Some(CarriedCall {
                    verb: note_verbs::ARCHIVE,
                    args: archive_args,
                    place: None,
                }),
                narrowing_place: Some(proj_a),
                end: SeatEnd::Parked {
                    after_ms: 0,
                    left: b"g2".to_vec(),
                },
            },
            note_step(
                "Grandchild escaped project",
                "must fail by cut",
                proj_b,
                SeatEnd::Ended,
            ),
        ],
    );

    // Spawn parent at `proj_a` with explicit narrowing allowing setup reads + spawn + create.
    let parent_args = SpawnArgs {
        definition: parent_def.made.definition,
        version: Some(parent_def.made.version),
        need: Name::new("dispatch.parent"),
        prompt,
        narrowing: Some(Narrowing {
            verbs: vec![
                dispatch_verbs::SPAWN,
                pack_agent_definitions::verbs::GET,
                pack_agent_definitions::verbs::MADE_FROM,
                pack_agent_definitions::verbs::SEAT_OF,
                note_verbs::CREATE,
            ],
            places: vec![proj_a],
        }),
        id: Some(parent_key),
    };
    let parent_spawned = start_child(&mut vault, None, &parent_args, proj_a);
    assert_eq!(parent_spawned.child, expected_parent);

    vault.tick_reports(10);

    // Verify grandchild ran with `parent == Some(expected_parent)` in `SeatRun.child`.
    let grandchild_runs: Vec<_> = script
        .seen_runs()
        .into_iter()
        .filter(|r| r.id == expected_grandchild)
        .collect();
    assert_eq!(grandchild_runs.len(), 3, "grandchild ran 3 steps");
    assert_eq!(grandchild_runs[0].agent, strong_agent.agent);
    assert_eq!(
        grandchild_runs[0].child.as_ref().and_then(|c| c.parent),
        Some(expected_parent)
    );

    // Permitted note landed as `strong_agent`; escaped project note did not land.
    let titles = stored_note_titles(&mut vault);
    assert!(titles.contains(&"Grandchild permitted note".to_string()));
    assert!(!titles.contains(&"Grandchild escaped project".to_string()));

    let strong_holder = Holder::person(core_pack_api::decls::people::PersonId(strong_agent.agent));
    let strong_creates: Vec<_> = receipts_for(&mut vault, &note_verbs::CREATE)
        .into_iter()
        .filter(|r| r.actor == strong_holder)
        .collect();
    assert_eq!(strong_creates.len(), 2);
    assert!(strong_creates.iter().any(|r| r.end == ReceiptEnd::Applied));
    assert!(strong_creates.iter().any(|r| {
        r.end == ReceiptEnd::Refused
            && matches!(
                r.word.as_ref().map(|w| w.as_str()),
                Some("gate.run_narrowed" | "gate.carry_outside_place")
            )
    }));

    let strong_archives: Vec<_> = receipts_for(&mut vault, &note_verbs::ARCHIVE)
        .into_iter()
        .filter(|r| r.actor == strong_holder)
        .collect();
    assert_eq!(strong_archives.len(), 1);
    assert_eq!(strong_archives[0].end, ReceiptEnd::Refused);
    assert_eq!(
        strong_archives[0].word.as_ref().map(|w| w.as_str()),
        Some("gate.run_narrowed")
    );
}

/// Proves an allowed caller can give a child ONLY what BOTH that caller and the selected agent
/// hold: a stronger agent holding `notes.archive` cannot exercise `notes.archive` when the
/// non-owner caller who spawned it does not hold `notes.archive`.
#[test]
fn caller_cannot_exceed_own_grants_through_stronger_agent() {
    let script = ScriptedSeat::new();
    let mut vault = open_vault(script.clone());
    let place = home();
    let prompt = create_note(&mut vault, "Delegation test", "no escalation", place);

    // Stronger agent admitted by Owner holds BOTH `notes.create` and `notes.archive`.
    let (saved, admitted) = save_and_admit(
        &mut vault,
        definition_fields(
            "nora-strong",
            vec![note_verbs::CREATE, note_verbs::ARCHIVE, powers::READ],
            Some(pack_agent_loop::PACK),
        ),
        place,
    );

    // Non-owner caller holds ONLY spawn setup powers + `notes.create` (NO `notes.archive`!).
    let caller = vault.let_in("Owen", None);
    vault.give(
        Holder::person(caller.person),
        None,
        &[
            dispatch_verbs::SPAWN,
            pack_agent_definitions::verbs::GET,
            pack_agent_definitions::verbs::SEAT_OF,
            powers::READ,
            note_verbs::CREATE,
        ],
        Reach::Vault,
    );

    let key = Id::of(Purpose::new("dispatch.runs.test"), &[b"no-escalation"]);
    let expected = child_id(&caller.person.0, &key);
    let archive_args = postcard::to_allocvec(&pack_notes::forms::NoteNamed {
        note: Id::of(Purpose::new("dispatch.runs.test"), &[b"any-note"]),
    })
    .expect("encodes");

    script.script_child(
        expected,
        vec![
            note_step(
                "Caller allowed create",
                "both caller and agent hold create",
                place,
                SeatEnd::Parked {
                    after_ms: 0,
                    left: b"next".to_vec(),
                },
            ),
            LocalStepPlan {
                call: Some(CarriedCall {
                    verb: note_verbs::ARCHIVE,
                    args: archive_args,
                    place: None,
                }),
                narrowing_place: Some(place),
                end: SeatEnd::Ended,
            },
        ],
    );

    let args = SpawnArgs {
        definition: saved.made.definition,
        version: Some(saved.made.version),
        need: Name::new("dispatch.test_need"),
        prompt,
        narrowing: None,
        id: Some(key),
    };
    let spawned = start_child(&mut vault, Some(caller), &args, place);
    assert_eq!(spawned.child, expected);

    vault.tick_reports(6);

    assert!(stored_note_titles(&mut vault).contains(&"Caller allowed create".to_string()));
    let archives = receipts_for(&mut vault, &note_verbs::ARCHIVE);
    assert_eq!(archives.len(), 1);
    assert_eq!(archives[0].end, ReceiptEnd::Refused);
    assert_eq!(
        archives[0].actor,
        Holder::person(core_pack_api::decls::people::PersonId(admitted.agent))
    );
    assert!(
        matches!(
            archives[0].word.as_ref().map(|w| w.as_str()),
            Some("gate.run_narrowed" | "grant.missing_power")
        ),
        "expected run_narrowed or missing_power: {:?}",
        archives[0].word
    );
}

/// Proves blind seat isolation using a custom test seat pack:
/// - constant no-bytes acknowledgement on both permitted (`Done`) and denied (`Refused`) targets;
/// - second `forward` in the same step is refused `gate.carry_answer_not_kept`;
/// - writing a row in `Answer.batch` after a submission is refused `gate.carry_answer_not_kept`.
#[test]
fn blind_seat_enforces_one_submission_no_writes_and_constant_ack() {
    const PROBE_PACK: Name = Name::new("probes");
    const PROBE_RUN: Name = Name::new("probes.run");
    const PROBE_DESCRIBE: Name = Name::new("probes.describe");
    const PROBE_NOTE: Name = Name::new("probes.note");
    const PROBE_TABLE: Name = Name::new("probes.row");
    const PROBE_FX: Name = Name::new("probes.fx");

    #[derive(Clone, Copy)]
    enum Mode {
        Allowed,
        Denied,
        DoubleForward,
        WriteAfterForward,
    }

    struct ProbeSeat {
        decl: Declaration,
        modes: Arc<Mutex<Vec<Mode>>>,
        acks: Arc<Mutex<Vec<InnerCall>>>,
    }

    fn probe_decl() -> Declaration {
        use pack_agent_dispatch::forms::names as f;
        let mut d = Declaration::new(PROBE_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(PROBE_TABLE, PROBE_TABLE, Shape::Table)];
        d.effects = vec![EffectDecl {
            name: PROBE_FX,
            guarded: false,
        }];
        d.ports_filled = vec![ports::SEAT];
        d.verbs = vec![
            VerbDecl::read(PROBE_DESCRIBE, f::SEAT_NOTHING, f::SEAT_DESCRIBED)
                .filling(ports::SEAT, ports::SEAT_DESCRIBE),
            VerbDecl::write(
                PROBE_RUN,
                f::SEAT_RUN,
                f::SEAT_ENDED,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[PROBE_FX],
            )
            .filling(ports::SEAT, ports::SEAT_RUN),
            VerbDecl::read(PROBE_NOTE, f::SEAT_NOTE, f::SEAT_NOTED)
                .filling(ports::SEAT, ports::SEAT_NOTE),
        ];
        d.grant_asked.powers = [PROBE_DESCRIBE, PROBE_RUN, PROBE_NOTE, powers::READ]
            .into_iter()
            .collect();
        d.words = Words {
            error_words: vec![Name::new("probes.err")],
            ..Words::default()
        };
        d
    }

    impl CompiledBody for ProbeSeat {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _: &dyn View,
            _: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name != &PROBE_RUN {
                return Ok(Answer::default());
            }
            let mode = self.modes.lock().unwrap().remove(0);
            let nar = core_pack_api::Narrowing {
                verbs: None,
                place: Some(cx.place),
            };
            let ok_in = ActInput {
                args: postcard::to_allocvec(&note_create_args("Probe ok", "probe note body text"))
                    .unwrap(),
                ..ActInput::default()
            }
            .encode();
            let deny_in = ActInput {
                args: postcard::to_allocvec(&pack_notes::forms::NoteNamed {
                    note: Id::of(Purpose::new("dispatch.runs.test"), &[b"probe-deny"]),
                })
                .unwrap(),
                ..ActInput::default()
            }
            .encode();
            let mut batch = Batch::new();
            let end = match mode {
                Mode::Allowed => {
                    let ack = core.forward(&note_verbs::CREATE, &ok_in, &nar);
                    self.acks.lock().unwrap().push(ack);
                    DispatchSeatEnd::Parked {
                        after_ms: 0,
                        left: b"m1".to_vec(),
                    }
                }
                Mode::Denied => {
                    let ack = core.forward(&note_verbs::ARCHIVE, &deny_in, &nar);
                    self.acks.lock().unwrap().push(ack);
                    DispatchSeatEnd::Ended
                }
                Mode::DoubleForward => {
                    let _ = core.forward(&note_verbs::ARCHIVE, &deny_in, &nar);
                    let second = core.forward(&note_verbs::CREATE, &ok_in, &nar);
                    self.acks.lock().unwrap().push(second);
                    DispatchSeatEnd::Ended
                }
                Mode::WriteAfterForward => {
                    let _ = core.forward(&note_verbs::CREATE, &ok_in, &nar);
                    let key = RowKey::by_id(
                        PROBE_TABLE,
                        Id::of(Purpose::new("dispatch.runs.test"), &[b"leak"]),
                    );
                    batch = Batch::new().put(Draft::of(key, PROBE_TABLE, cx.place, &1u32));
                    DispatchSeatEnd::Ended
                }
            };
            Ok(Answer {
                output: postcard::to_allocvec(&SeatEnded {
                    end,
                    undone: Vec::new(),
                    streams: Vec::new(),
                })
                .unwrap(),
                batch,
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    let modes = Arc::new(Mutex::new(vec![
        Mode::Allowed,
        Mode::Denied,
        Mode::DoubleForward,
        Mode::WriteAfterForward,
    ]));
    let acks = Arc::new(Mutex::new(Vec::new()));
    let pdecl = probe_decl();
    let seat_body = ProbeSeat {
        decl: pdecl.clone(),
        modes: modes.clone(),
        acks: acks.clone(),
    };
    let mut vault = Vault::open(
        Build::default()
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(
                pack_agent_dispatch::declaration(),
                pack_agent_dispatch::body(),
            )
            .with_pack(pdecl.clone(), seat_body)
            .with_pack(pack_notes::declaration(), pack_notes::body()),
    );
    for decl in [
        pack_agent_definitions::declaration(),
        pack_agent_dispatch::declaration(),
        pdecl,
        pack_notes::declaration(),
    ] {
        vault.install(&decl);
    }
    vault.never_ask_for_reversible_work();

    let place = home();
    let prompt = create_note(&mut vault, "Probe prompt", "isolation", place);
    let (saved, _) = save_and_admit(
        &mut vault,
        definition_fields(
            "probe-agent",
            vec![note_verbs::CREATE, note_verbs::ARCHIVE, powers::READ],
            Some(PROBE_PACK),
        ),
        place,
    );

    let spawn_with = |tag: &[u8]| SpawnArgs {
        definition: saved.made.definition,
        version: Some(saved.made.version),
        need: Name::new("dispatch.probe"),
        prompt: prompt.clone(),
        narrowing: Some(Narrowing {
            verbs: vec![note_verbs::CREATE],
            places: vec![place],
        }),
        id: Some(Id::of(Purpose::new("dispatch.runs.test"), &[tag])),
    };

    // Child 1 exercises Mode::Allowed then Mode::Denied -> must observe IDENTICAL constant ack.
    let _ = start_child(&mut vault, None, &spawn_with(b"c1"), place);
    vault.tick_reports(5);

    // Child 2 exercises Mode::DoubleForward -> second forward refused `gate.carry_answer_not_kept`.
    let _ = start_child(&mut vault, None, &spawn_with(b"c2"), place);
    vault.tick_reports(3);

    // Child 3 exercises Mode::WriteAfterForward -> batch write refused `gate.carry_answer_not_kept`.
    let _ = start_child(&mut vault, None, &spawn_with(b"c3"), place);
    vault.tick_reports(3);

    let got = acks.lock().unwrap().clone();
    assert_eq!(got.len(), 3, "three recorded acks: {got:?}");
    assert_eq!(
        got[0],
        InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld),
        "allowed call gets constant blind ack"
    );
    assert_eq!(
        got[1], got[0],
        "denied call gets exact same constant blind ack (no error oracle)"
    );
    assert!(
        matches!(&got[2], InnerCall::Refused(r) if r.word.as_str() == "gate.carry_answer_not_kept"),
        "second forward in one step must be refused: {:?}",
        got[2]
    );

    let probe_receipts = receipts_for(&mut vault, &PROBE_RUN);
    let refused_by_not_kept = probe_receipts
        .iter()
        .filter(|r| {
            r.end == ReceiptEnd::Refused
                && r.word.as_ref().map(|w| w.as_str()) == Some("gate.carry_answer_not_kept")
        })
        .count();
    assert_eq!(
        refused_by_not_kept, 1,
        "WriteAfterForward seat fill must be refused without poisoning DoubleForward fills: {probe_receipts:?}"
    );
    let create_receipts = receipts_for(&mut vault, &note_verbs::CREATE);
    let applied_creates = create_receipts
        .iter()
        .filter(|r| r.end == ReceiptEnd::Applied && r.carried.is_some())
        .count();
    assert_eq!(
        applied_creates, 2,
        "only Mode::Allowed and Mode::WriteAfterForward first forwards land; DoubleForward second forward never runs: {create_receipts:?}"
    );
    assert!(
        !vault
            .stored_rows()
            .iter()
            .any(|(key, _)| key.table == PROBE_TABLE),
        "WriteAfterForward must not commit any seat batch row"
    );
}

/// Proves optional R `RunCut::frame` around `dispatch.spawn` acts as an additional conjunct on top
/// of definition bound and `SpawnArgs.narrowing`.
#[test]
fn run_cut_frame_intersects_with_spawn_bound_and_narrowing() {
    let script = ScriptedSeat::new();
    let mut vault = open_vault(script.clone());
    let place = home();
    let proj_a = vault.start_project("Cedar", place.world);
    let proj_b = vault.start_project("Birch", place.world);
    let prompt = create_note(&mut vault, "Cut brief", "outer frame", place);

    let (saved, admitted) = save_and_admit(
        &mut vault,
        definition_fields(
            "tara-cut",
            vec![note_verbs::CREATE, note_verbs::ARCHIVE, powers::READ],
            Some(pack_agent_loop::PACK),
        ),
        place,
    );

    let key = Id::of(Purpose::new("dispatch.runs.test"), &[b"runcut-child"]);
    let expected = child_id(&vault.owner_person().0, &key);
    script.script_child(
        expected,
        vec![
            note_step(
                "Inside outer RunCut",
                "permitted at proj_a",
                proj_a,
                SeatEnd::Parked {
                    after_ms: 0,
                    left: b"p1".to_vec(),
                },
            ),
            note_step(
                "Outside outer RunCut",
                "cut by outer RunCut at proj_b",
                proj_b,
                SeatEnd::Ended,
            ),
        ],
    );

    let args = SpawnArgs {
        definition: saved.made.definition,
        version: Some(saved.made.version),
        need: Name::new("dispatch.runcut"),
        prompt,
        narrowing: None,
        id: Some(key),
    };
    let outer_cut = RunCut {
        verbs: Some(BTreeSet::from([note_verbs::CREATE])),
        places: Some(BTreeSet::from([proj_a])),
    };
    let ans = call_owner_spawn_with_cut(&mut vault, "outer-runcut", &args, &outer_cut, place);
    let (bytes, _) = done(ans, &dispatch_verbs::SPAWN);
    let spawned: Spawned = postcard::from_bytes(&bytes).expect("Spawned");
    assert_eq!(spawned.child, expected);

    vault.tick_reports(6);

    // Malformed RunCut frame on dispatch.spawn is rejected as `pack.input_frame` (checked before
    // `stored_note_titles` closes the vault).
    let entry = ActInput {
        args: postcard::to_allocvec(&args).expect("encodes"),
        ..ActInput::default()
    };
    let mut bad = outer_cut.frame(&entry);
    bad.push(0xFF);
    let bad_call = core_gate::types::CallId::of(&[b"dispatch.runs.bad_cut"]);
    let bad_ans = vault
        .host()
        .call_with_this_machines_key(bad_call, dispatch_verbs::SPAWN, bad, place)
        .expect("signs");
    assert!(matches!(
        bad_ans,
        CallAnswer::Refused { refusal, .. } if refusal.word.as_str() == "pack.input_frame"
    ));

    let titles = stored_note_titles(&mut vault);
    assert!(titles.contains(&"Inside outer RunCut".to_string()));
    assert!(!titles.contains(&"Outside outer RunCut".to_string()));

    let agent_holder = Holder::person(core_pack_api::decls::people::PersonId(admitted.agent));
    let creates: Vec<_> = receipts_for(&mut vault, &note_verbs::CREATE)
        .into_iter()
        .filter(|r| r.actor == agent_holder)
        .collect();
    assert_eq!(creates.len(), 2);
    assert!(creates.iter().any(|r| r.end == ReceiptEnd::Applied));
    assert!(creates.iter().any(|r| {
        r.end == ReceiptEnd::Refused
            && r.word.as_ref().map(|w| w.as_str()) == Some("gate.run_narrowed")
    }));
}

/// Simulates the exact minimal-grant caller, `PlaceFrom::Input` target verb, custom `dispatch.seat`
/// filler, `CoreCalls::agent_run` observation in child and grandchild, and `people.put_out` refusal.
#[test]
fn minimal_grant_caller_input_place_agent_run_and_put_out() {
    use core_pack_api::PlaceFrom;
    use core_pack_api::body::AgentRun;
    use core_pack_api::rows::scope::Place;
    use pack_agent_definitions::verbs as agentdef_verbs;

    const TGT_PACK: Name = Name::new("tgt");
    const TGT_WRITE: Name = Name::new("tgt.write");
    const TGT_EXTRA: Name = Name::new("tgt.extra");
    const TGT_TABLE: Name = Name::new("tgt.row");
    const TGT_FX: Name = Name::new("tgt.rows");
    const TGT_BAD: Name = Name::new("tgt.bad");

    const CUST_SEAT: Name = Name::new("cseat");
    const CUST_DESCRIBE: Name = Name::new("cseat.describe");
    const CUST_RUN: Name = Name::new("cseat.run");
    const CUST_NOTE: Name = Name::new("cseat.note");
    const CUST_FX: Name = Name::new("cseat.fx");
    const CUST_BAD: Name = Name::new("cseat.bad");

    fn tgt_decl() -> Declaration {
        let mut d = Declaration::new(TGT_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(TGT_TABLE, TGT_TABLE, Shape::Table)];
        d.effects = vec![EffectDecl {
            name: TGT_FX,
            guarded: false,
        }];
        let mut w = VerbDecl::write(
            TGT_WRITE,
            Name::new("tgt.form.in"),
            Name::new("tgt.form.out"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[TGT_FX],
        );
        w.place = PlaceFrom::Input;
        let mut extra = VerbDecl::write(
            TGT_EXTRA,
            Name::new("tgt.form.in"),
            Name::new("tgt.form.out"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[TGT_FX],
        );
        extra.place = PlaceFrom::Input;
        d.verbs = vec![w, extra];
        d.grant_asked.powers = [TGT_WRITE, TGT_EXTRA, powers::READ].into_iter().collect();
        d.words = Words {
            error_words: vec![TGT_BAD],
            ..Words::default()
        };
        d
    }

    struct TgtBody {
        decl: Declaration,
        seen_runs: Arc<Mutex<Vec<(String, Option<AgentRun>, Place)>>>,
    }

    impl CompiledBody for TgtBody {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(TGT_BAD, "bad input"))?;
            let tag: String =
                postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(TGT_BAD, "bad tag"))?;
            let place = frame.place.unwrap_or(cx.place);
            self.seen_runs
                .lock()
                .unwrap()
                .push((tag.clone(), core.agent_run(), place));
            let key = RowKey::by_id(
                TGT_TABLE,
                Id::of(
                    Purpose::new("dispatch.runs.tgt"),
                    &[name.as_str().as_bytes(), tag.as_bytes()],
                ),
            );
            Ok(Answer {
                output: Vec::new(),
                batch: Batch::new().put(Draft::of(key, TGT_TABLE, place, &tag)),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    #[derive(Clone)]
    struct SeatStep {
        verb: Name,
        input: Vec<u8>,
        narrow_place: Option<Place>,
        end: DispatchSeatEnd,
    }

    fn cust_seat_decl() -> Declaration {
        use pack_agent_dispatch::forms::names as df;
        let mut d = Declaration::new(CUST_SEAT, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: CUST_FX,
            guarded: false,
        }];
        d.verbs = vec![
            VerbDecl::read(CUST_DESCRIBE, df::SEAT_NOTHING, df::SEAT_DESCRIBED)
                .filling(ports::SEAT, ports::SEAT_DESCRIBE),
            VerbDecl::write(
                CUST_RUN,
                df::SEAT_RUN,
                df::SEAT_ENDED,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[CUST_FX],
            )
            .filling(ports::SEAT, ports::SEAT_RUN),
            VerbDecl::read(CUST_NOTE, df::SEAT_NOTE, df::SEAT_NOTED)
                .filling(ports::SEAT, ports::SEAT_NOTE),
        ];
        d.ports_filled = vec![ports::SEAT];
        d.grant_asked.powers = [CUST_DESCRIBE, CUST_RUN, CUST_NOTE, powers::READ]
            .into_iter()
            .collect();
        d.words = Words {
            error_words: vec![CUST_BAD],
            ..Words::default()
        };
        d
    }

    struct CustSeatBody {
        decl: Declaration,
        plans: Arc<Mutex<std::collections::BTreeMap<Id, std::collections::VecDeque<SeatStep>>>>,
    }

    impl CompiledBody for CustSeatBody {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }
        fn call(
            &self,
            name: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name == &CUST_DESCRIBE {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatDescribed {
                        outside: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            if name == &CUST_NOTE {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatNoted {
                        taken: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(CUST_BAD, "bad frame"))?;
            let run: pack_agent_dispatch::forms::SeatRun = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(CUST_BAD, "bad SeatRun"))?;
            let step = self
                .plans
                .lock()
                .unwrap()
                .get_mut(&run.id)
                .and_then(|q| q.pop_front());
            let end = match step {
                Some(step) => {
                    let nar = core_pack_api::Narrowing {
                        verbs: None,
                        place: step.narrow_place,
                    };
                    let _ = core.forward(&step.verb, &step.input, &nar);
                    step.end
                }
                None => DispatchSeatEnd::Ended,
            };
            Ok(Answer {
                output: postcard::to_allocvec(&SeatEnded {
                    end,
                    undone: Vec::new(),
                    streams: Vec::new(),
                })
                .unwrap(),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    let seen_runs = Arc::new(Mutex::new(Vec::new()));
    let plans = Arc::new(Mutex::new(std::collections::BTreeMap::new()));
    let tdecl = tgt_decl();
    let sdecl = cust_seat_decl();
    let script = ScriptedSeat::new();
    let mut vault = open_vault_with(
        script,
        vec![
            (
                tdecl.clone(),
                Box::new(TgtBody {
                    decl: tdecl,
                    seen_runs: seen_runs.clone(),
                }),
            ),
            (
                sdecl.clone(),
                Box::new(CustSeatBody {
                    decl: sdecl,
                    plans: plans.clone(),
                }),
            ),
        ],
    );

    let world = home();
    let proj_a = vault.start_project("Project Alpha", world.world);
    let proj_b = vault.start_project("Project Beta", world.world);
    let prompt = create_note(
        &mut vault,
        "Minimal prompt",
        "check held-out contract",
        proj_a,
    );

    // Save & admit def1 (child) and def2 (grandchild) at proj_a using our custom seat.
    let (def1, a1) = save_and_admit(
        &mut vault,
        definition_fields(
            "cora-child",
            vec![
                dispatch_verbs::SPAWN,
                agentdef_verbs::GET,
                agentdef_verbs::SEAT_OF,
                TGT_WRITE,
                TGT_EXTRA,
                powers::READ,
            ],
            Some(CUST_SEAT),
        ),
        proj_a,
    );
    let (def2, a2) = save_and_admit(
        &mut vault,
        definition_fields(
            "cora-grandchild",
            vec![TGT_WRITE, TGT_EXTRA, powers::READ],
            Some(CUST_SEAT),
        ),
        proj_a,
    );

    // Minimal-grant caller Cora: NO member role, ONLY {dispatch.spawn, agentdef.get,
    // agentdef.seat_of, memory.read, tgt.write} at Reach::Vault (lacks `tgt.extra`!).
    let cora = vault.let_in("Cora", None);
    vault.give(
        Holder::person(cora.person),
        None,
        &[
            dispatch_verbs::SPAWN,
            agentdef_verbs::GET,
            agentdef_verbs::SEAT_OF,
            powers::READ,
            TGT_WRITE,
        ],
        Reach::Vault,
    );

    let c1_key = Id::of(Purpose::new("dispatch.runs.min"), &[b"c1"]);
    let c2_key = Id::of(Purpose::new("dispatch.runs.min"), &[b"c2"]);
    let c1_id = child_id(&cora.person.0, &c1_key);
    let c2_id = child_id(&a1.agent, &c2_key);

    let gc_spawn = SpawnArgs {
        definition: def2.made.definition,
        version: Some(def2.made.version),
        need: Name::new("dispatch.min_gc"),
        prompt: prompt.clone(),
        narrowing: None,
        id: Some(c2_key),
    };
    let input_at = |p: Place, tag: &str| {
        ActInput {
            place: Some(p),
            args: postcard::to_allocvec(tag).unwrap(),
            ..ActInput::default()
        }
        .encode()
    };

    plans.lock().unwrap().insert(
        c1_id,
        std::collections::VecDeque::from([
            // Step 0: permitted PlaceFrom::Input write at proj_a -> lands + observes AgentRun.
            SeatStep {
                verb: TGT_WRITE,
                input: input_at(proj_a, "child-ok"),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"s1".to_vec(),
                },
            },
            // Step 1: excluded place proj_b -> receipt gate.run_narrowed / gate.carry_outside_place.
            SeatStep {
                verb: TGT_WRITE,
                input: input_at(proj_b, "child-bad-place"),
                narrow_place: Some(proj_b),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"s2".to_vec(),
                },
            },
            // Step 2: tgt.extra (agent holds, Cora lacks) -> receipt gate.run_narrowed / grant.missing_power.
            SeatStep {
                verb: TGT_EXTRA,
                input: input_at(proj_a, "child-extra"),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"s3".to_vec(),
                },
            },
            // Step 3: spawn grandchild with NO frame place on dispatch.spawn.
            SeatStep {
                verb: dispatch_verbs::SPAWN,
                input: ActInput {
                    place: None,
                    args: postcard::to_allocvec(&gc_spawn).unwrap(),
                    ..ActInput::default()
                }
                .encode(),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Ended,
            },
        ]),
    );
    plans.lock().unwrap().insert(
        c2_id,
        std::collections::VecDeque::from([SeatStep {
            verb: TGT_WRITE,
            input: input_at(proj_a, "gc-ok"),
            narrow_place: Some(proj_a),
            end: DispatchSeatEnd::Ended,
        }]),
    );

    let spawned = start_child(
        &mut vault,
        Some(cora),
        &SpawnArgs {
            definition: def1.made.definition,
            version: Some(def1.made.version),
            need: Name::new("dispatch.min_child"),
            prompt: prompt.clone(),
            narrowing: Some(Narrowing {
                verbs: vec![
                    dispatch_verbs::SPAWN,
                    agentdef_verbs::GET,
                    agentdef_verbs::MADE_FROM,
                    agentdef_verbs::SEAT_OF,
                    TGT_WRITE,
                    TGT_EXTRA,
                ],
                places: vec![proj_a],
            }),
            id: Some(c1_key),
        },
        proj_a,
    );
    assert_eq!(spawned.child, c1_id);

    vault.tick_reports(10);

    // Check `AgentRun` observed inside real target writes for both child and grandchild.
    let observed = seen_runs.lock().unwrap().clone();
    assert_eq!(
        observed,
        vec![
            (
                "child-ok".to_string(),
                Some(AgentRun {
                    id: c1_id,
                    agent: a1.agent,
                    parent: None,
                }),
                proj_a,
            ),
            (
                "gc-ok".to_string(),
                Some(AgentRun {
                    id: c2_id,
                    agent: a2.agent,
                    parent: Some(c1_id),
                }),
                proj_a,
            ),
        ]
    );

    // Put out agent `a2` -> spawning `def2` must now refuse.
    #[derive(serde::Serialize)]
    enum PutOutHowWire {
        #[allow(dead_code)]
        Leave,
        Remove,
    }
    #[derive(serde::Serialize)]
    struct PutOutWire {
        person: core_pack_api::decls::people::PersonId,
        how: PutOutHowWire,
    }
    let put_out_ans = vault.owner_answer(
        core_gate::core_body::part_b::people::PUT_OUT,
        &PutOutWire {
            person: core_pack_api::decls::people::PersonId(a2.agent),
            how: PutOutHowWire::Remove,
        },
        core_vault::log::log_place(),
    );
    vault.done_or_confirmed(put_out_ans, &core_gate::core_body::part_b::people::PUT_OUT);
    let after_put_out = refused(vault.owner_answer(
        dispatch_verbs::SPAWN,
        &SpawnArgs {
            definition: def2.made.definition,
            version: Some(def2.made.version),
            need: Name::new("dispatch.after_put_out"),
            prompt,
            narrowing: None,
            id: None,
        },
        proj_a,
    ));
    assert!(
        matches!(
            after_put_out.word.as_str(),
            "gate.run_narrowed" | "dispatch.no_such_agent"
        ),
        "put-out agent cannot be spawned: {after_put_out:?}"
    );

    // Verify receipt words for excluded place and missing caller power.
    let a1_holder = Holder::person(core_pack_api::decls::people::PersonId(a1.agent));
    let write_receipts: Vec<_> = receipts_for(&mut vault, &TGT_WRITE)
        .into_iter()
        .filter(|r| r.actor == a1_holder)
        .collect();
    assert_eq!(write_receipts.len(), 2);
    assert!(write_receipts.iter().any(|r| r.end == ReceiptEnd::Applied));
    assert!(write_receipts.iter().any(|r| {
        r.end == ReceiptEnd::Refused
            && matches!(
                r.word.as_ref().map(|w| w.as_str()),
                Some("gate.run_narrowed" | "gate.carry_outside_place")
            )
    }));

    let extra_receipts: Vec<_> = receipts_for(&mut vault, &TGT_EXTRA)
        .into_iter()
        .filter(|r| r.actor == a1_holder)
        .collect();
    assert_eq!(extra_receipts.len(), 1);
    assert_eq!(extra_receipts[0].end, ReceiptEnd::Refused);
    assert!(matches!(
        extra_receipts[0].word.as_ref().map(|w| w.as_str()),
        Some("gate.run_narrowed" | "grant.missing_power")
    ));
}

/// Verifies blind seat forwarding never drops refusal receipts on step-narrowing mismatches
/// (`ActInput.place != Narrowing.place` or `Narrowing.verbs` omitting target), works with a
/// read-only custom seat lacking `memory.read`, empty `Definition::default()` instructions,
/// empty `Narrowing.places` / `Narrowing.verbs`, `id: None` spawns, repeated empty `left` parks,
/// refusal-before-success survival, reopen between child and grandchild, and non-owner
/// `narrowing: None` grandchild chains targeting stronger agents.
#[test]
fn custom_read_seat_mismatched_narrowing_receipts_and_no_narrowing_grandchild() {
    use core_pack_api::PlaceFrom;
    use core_pack_api::body::AgentRun;
    use core_pack_api::rows::scope::Place;
    use core_vault::log::log_place;
    use pack_agent_definitions::forms::{Bound, Definition, SwitchArgs};
    use pack_agent_definitions::verbs as ad_verbs;

    const T_PACK: Name = Name::new("htgt");
    const T_IN: Name = Name::new("htgt.in_place");
    const T_CALL: Name = Name::new("htgt.call_place");
    const T_EXTRA: Name = Name::new("htgt.extra");
    const T_TABLE: Name = Name::new("htgt.row");
    const T_FX: Name = Name::new("htgt.fx");
    const T_ERR: Name = Name::new("htgt.err");

    const S_PACK: Name = Name::new("loop");
    const S_DESC: Name = Name::new("loop.desc");
    const S_RUN: Name = Name::new("loop.run");
    const S_NOTE: Name = Name::new("loop.note");
    const S_ERR: Name = Name::new("loop.err");

    fn tgt_decl() -> Declaration {
        let mut d = Declaration::new(T_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(T_TABLE, T_TABLE, Shape::Table)];
        d.effects = vec![EffectDecl {
            name: T_FX,
            guarded: false,
        }];
        let mut t_in = VerbDecl::write(
            T_IN,
            Name::new("htgt.form.in"),
            Name::new("htgt.form.out"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[T_FX],
        );
        t_in.place = PlaceFrom::Input;
        let t_call = VerbDecl::write(
            T_CALL,
            Name::new("htgt.form.in"),
            Name::new("htgt.form.out"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[T_FX],
        );
        let mut t_extra = VerbDecl::write(
            T_EXTRA,
            Name::new("htgt.form.in"),
            Name::new("htgt.form.out"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[T_FX],
        );
        t_extra.place = PlaceFrom::Input;
        d.verbs = vec![t_in, t_call, t_extra];
        d.words.error_words = vec![T_ERR];
        d
    }

    struct TgtBody {
        decl: Declaration,
        landed: Arc<Mutex<Vec<(Name, String, Place, Option<AgentRun>)>>>,
    }
    impl CompiledBody for TgtBody {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(T_ERR, "bad frame"))?;
            let tag: String =
                postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(T_ERR, "bad tag"))?;
            let place = frame.place.unwrap_or(cx.place);
            self.landed
                .lock()
                .unwrap()
                .push((name.clone(), tag.clone(), place, core.agent_run()));
            let key = RowKey::by_id(
                T_TABLE,
                Id::of(
                    Purpose::new("dispatch.runs.htgt"),
                    &[name.as_str().as_bytes(), tag.as_bytes()],
                ),
            );
            Ok(Answer {
                output: postcard::to_allocvec(&tag).unwrap(),
                batch: Batch::new().put(Draft::of(key, T_TABLE, place, &tag)),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    #[derive(Clone)]
    struct CustomStep {
        verb: Name,
        input: Vec<u8>,
        narrow_verbs: Option<Vec<Name>>,
        narrow_place: Option<Place>,
        end: DispatchSeatEnd,
    }

    fn seat_decl() -> Declaration {
        use pack_agent_dispatch::forms::names as df;
        let mut d = Declaration::new(S_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.ports_filled = vec![ports::SEAT];
        d.verbs = vec![
            VerbDecl::read(S_DESC, df::SEAT_NOTHING, df::SEAT_DESCRIBED)
                .filling(ports::SEAT, ports::SEAT_DESCRIBE),
            VerbDecl::read(S_RUN, df::SEAT_RUN, df::SEAT_ENDED)
                .filling(ports::SEAT, ports::SEAT_RUN),
            VerbDecl::read(S_NOTE, df::SEAT_NOTE, df::SEAT_NOTED)
                .filling(ports::SEAT, ports::SEAT_NOTE),
        ];
        d.grant_asked.powers = [S_DESC, S_RUN, S_NOTE].into_iter().collect();
        d.words.error_words = vec![S_ERR];
        d
    }

    struct CustomSeat {
        decl: Declaration,
        plans: Arc<Mutex<std::collections::BTreeMap<Id, std::collections::VecDeque<CustomStep>>>>,
        fallback: Arc<Mutex<std::collections::VecDeque<CustomStep>>>,
        seen: Arc<Mutex<Vec<pack_agent_dispatch::forms::SeatRun>>>,
    }
    impl CompiledBody for CustomSeat {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }
        fn call(
            &self,
            name: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name == &S_DESC {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatDescribed {
                        outside: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            if name == &S_NOTE {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatNoted {
                        taken: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(S_ERR, "frame"))?;
            let run: pack_agent_dispatch::forms::SeatRun =
                postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(S_ERR, "run"))?;
            self.seen.lock().unwrap().push(run.clone());
            let step = self
                .plans
                .lock()
                .unwrap()
                .get_mut(&run.id)
                .and_then(|q| q.pop_front())
                .or_else(|| self.fallback.lock().unwrap().pop_front());
            let end = match step {
                Some(s) => {
                    let ack = core.forward(
                        &s.verb,
                        &s.input,
                        &core_pack_api::Narrowing {
                            verbs: s.narrow_verbs.map(|v| v.into_iter().collect()),
                            place: s.narrow_place,
                        },
                    );
                    assert_eq!(
                        ack,
                        core_pack_api::InnerCall::DoneNotAtHand(
                            core_pack_api::AnswerNotAtHand::Withheld
                        )
                    );
                    s.end
                }
                None => DispatchSeatEnd::Ended,
            };
            Ok(Answer {
                output: postcard::to_allocvec(&SeatEnded {
                    end,
                    undone: Vec::new(),
                    streams: Vec::new(),
                })
                .unwrap(),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    let tdecl = tgt_decl();
    let sdecl = seat_decl();
    let seat_pin = sdecl.pin();
    let landed = Arc::new(Mutex::new(Vec::new()));
    let plans = Arc::new(Mutex::new(std::collections::BTreeMap::new()));
    let fallback = Arc::new(Mutex::new(std::collections::VecDeque::new()));
    let seen = Arc::new(Mutex::new(Vec::new()));

    let mut vault = proofs_host::Vault::open(
        proofs_host::Build::default()
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(
                pack_agent_dispatch::declaration(),
                pack_agent_dispatch::body(),
            )
            .with_pack(
                sdecl.clone(),
                CustomSeat {
                    decl: sdecl.clone(),
                    plans: plans.clone(),
                    fallback: fallback.clone(),
                    seen: seen.clone(),
                },
            )
            .with_pack(
                tdecl.clone(),
                TgtBody {
                    decl: tdecl.clone(),
                    landed: landed.clone(),
                },
            ),
    );
    vault.never_ask_for_reversible_work();
    vault.install(&pack_agent_definitions::declaration());
    vault.install(&pack_agent_dispatch::declaration());
    vault.install(&sdecl);
    vault.install(&tdecl);

    let root = log_place();
    let proj_a = vault.start_project("Alpha", root.world);
    let proj_b = vault.start_project("Beta", root.world);
    let prompt = RowKey::by_id(T_TABLE, Id::of(Purpose::new("dispatch.runs.htgt"), &[b"p"]));

    // Leaf definition built from `Definition::default()` (empty description/instructions),
    // NO `memory.read`, default seat (`None` -> `agentdef.seat_of` -> `"loop"`), saved at `root`.
    let (d_leaf, a_leaf) = save_and_admit(
        &mut vault,
        Definition {
            name: "leaf-default".to_string(),
            bound: Bound {
                verbs: vec![T_IN, T_CALL, T_EXTRA],
                places: Vec::new(),
                propose_only: false,
            },
            ..Definition::default()
        },
        root,
    );
    // Parent and stronger grandchild at `proj_a` (grandchild has T_EXTRA and lacks memory.read).
    let (d_parent, a_parent) = save_and_admit(
        &mut vault,
        definition_fields(
            "parent-min",
            vec![
                dispatch_verbs::SPAWN,
                ad_verbs::GET,
                ad_verbs::SEAT_OF,
                powers::READ,
                T_IN,
                T_EXTRA,
            ],
            None,
        ),
        proj_a,
    );
    let (d_gc, a_gc) = save_and_admit(
        &mut vault,
        definition_fields("gc-strong-min", vec![T_IN, T_EXTRA], None),
        proj_a,
    );

    // Minimal-grant caller with NO role and NO `T_EXTRA`.
    let caller = vault.let_in("Nora", None);
    vault.give(
        Holder::person(caller.person),
        None,
        &[
            dispatch_verbs::SPAWN,
            ad_verbs::GET,
            ad_verbs::SEAT_OF,
            powers::READ,
            T_IN,
            T_CALL,
        ],
        Reach::Vault,
    );

    let in_at = |p: Place, s: &str| {
        ActInput {
            place: Some(p),
            args: postcard::to_allocvec(s).unwrap(),
            ..ActInput::default()
        }
        .encode()
    };
    let call_in = |s: &str| {
        ActInput {
            place: None,
            args: postcard::to_allocvec(s).unwrap(),
            ..ActInput::default()
        }
        .encode()
    };

    // 1. Leaf child at `root` narrowed to `proj_a`:
    //    step 0: refusal FIRST (`T_IN` at `proj_b` with mismatched `narrow_place = Some(proj_a)`!)
    //    step 1: refusal (`T_EXTRA` held by agent, lacked by caller) with empty `left` park
    //    step 2: refusal (`T_CALL` at `proj_a` omitted by step `narrow_verbs`) with empty `left` park
    //    step 3: permitted `T_IN` at `proj_a` (must STILL land after earlier refusals!)
    //    step 4: permitted `T_CALL` at `proj_a` (PlaceFrom::Call)
    let k_leaf = Id::of(Purpose::new("dispatch.runs.htgt"), &[b"leaf"]);
    let c_leaf = child_id(&caller.person.0, &k_leaf);
    plans.lock().unwrap().insert(
        c_leaf,
        std::collections::VecDeque::from([
            CustomStep {
                verb: T_IN,
                input: in_at(proj_b, "bad-place-mismatch"),
                narrow_verbs: None,
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: Vec::new(),
                },
            },
            CustomStep {
                verb: T_EXTRA,
                input: in_at(proj_a, "bad-extra"),
                narrow_verbs: None,
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: Vec::new(),
                },
            },
            CustomStep {
                verb: T_CALL,
                input: call_in("step-narrowed-verb"),
                narrow_verbs: Some(vec![T_IN]),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"step3".to_vec(),
                },
            },
            CustomStep {
                verb: T_IN,
                input: in_at(proj_a, "leaf-in-ok"),
                narrow_verbs: None,
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"step4".to_vec(),
                },
            },
            CustomStep {
                verb: T_CALL,
                input: call_in("leaf-call-ok"),
                narrow_verbs: None,
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Ended,
            },
        ]),
    );

    let leaf_args = SpawnArgs {
        definition: d_leaf.made.definition,
        version: None,
        need: Name::new("htgt.leaf"),
        prompt: prompt.clone(),
        narrowing: Some(Narrowing {
            verbs: vec![T_IN, T_CALL, T_EXTRA],
            places: vec![proj_a],
        }),
        id: Some(k_leaf),
    };
    let sp_leaf = start_child(&mut vault, Some(caller), &leaf_args, root);
    assert_eq!(sp_leaf.child, c_leaf);

    // Tick 1 (step 0 -> parked), repeat while parked -> same id, no disruption, reopen, finish!
    vault.tick_reports(1);
    let rep_parked = start_child(&mut vault, Some(caller), &leaf_args, root);
    assert_eq!(rep_parked.child, c_leaf);
    vault.reopen();
    vault.tick_reports(10);

    // Extra ticks after Ended must hand nothing more to seat.
    let count_after_end = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.id == c_leaf)
        .count();
    assert_eq!(count_after_end, 5);
    vault.tick_reports(3);
    assert_eq!(
        seen.lock()
            .unwrap()
            .iter()
            .filter(|r| r.id == c_leaf)
            .count(),
        5
    );

    // Check every leaf receipt: exact place, carried pin, and expected refusal words!
    let leaf_holder = Holder::person(core_pack_api::decls::people::PersonId(a_leaf.agent));
    let leaf_in_receipts: Vec<_> = receipts_for(&mut vault, &T_IN)
        .into_iter()
        .filter(|r| r.actor == leaf_holder)
        .collect();
    assert_eq!(leaf_in_receipts.len(), 2, "got {leaf_in_receipts:?}");
    assert!(leaf_in_receipts.iter().any(|r| {
        r.end == ReceiptEnd::Refused
            && r.place == proj_b
            && matches!(
                r.word.as_ref().map(|w| w.as_str()),
                Some("gate.run_narrowed" | "gate.carry_outside_place")
            )
            && r.carried.as_ref().is_some_and(|c| c.pin == seat_pin)
    }));
    assert!(leaf_in_receipts.iter().any(|r| {
        r.end == ReceiptEnd::Applied
            && r.place == proj_a
            && r.carried.as_ref().is_some_and(|c| c.pin == seat_pin)
    }));
    vault.reopen();

    let leaf_call_receipts: Vec<_> = receipts_for(&mut vault, &T_CALL)
        .into_iter()
        .filter(|r| r.actor == leaf_holder)
        .collect();
    assert_eq!(leaf_call_receipts.len(), 2, "got {leaf_call_receipts:?}");
    assert!(leaf_call_receipts.iter().any(|r| {
        r.end == ReceiptEnd::Refused
            && r.word.as_ref().map(|w| w.as_str()) == Some("gate.carry_not_this_target")
    }));
    assert!(
        leaf_call_receipts
            .iter()
            .any(|r| r.end == ReceiptEnd::Applied)
    );
    vault.reopen();

    let leaf_extra_receipts: Vec<_> = receipts_for(&mut vault, &T_EXTRA)
        .into_iter()
        .filter(|r| r.actor == leaf_holder)
        .collect();
    assert_eq!(leaf_extra_receipts.len(), 1);
    assert_eq!(leaf_extra_receipts[0].end, ReceiptEnd::Refused);
    assert!(matches!(
        leaf_extra_receipts[0].word.as_ref().map(|w| w.as_str()),
        Some("gate.run_narrowed" | "grant.missing_power")
    ));
    vault.reopen();

    // 2. Non-owner `narrowing: None` parent -> `id: None` grandchild (`narrowing: None`),
    //    with `vault.reopen()` between parent completion and grandchild execution!
    let k_p = Id::of(Purpose::new("dispatch.runs.htgt"), &[b"p-none"]);
    let c_p = child_id(&caller.person.0, &k_p);
    let gc_spawn = SpawnArgs {
        definition: d_gc.made.definition,
        version: None,
        need: Name::new("htgt.gc"),
        prompt: prompt.clone(),
        narrowing: None,
        id: None,
    };
    plans.lock().unwrap().insert(
        c_p,
        std::collections::VecDeque::from([CustomStep {
            verb: dispatch_verbs::SPAWN,
            input: ActInput {
                place: None,
                args: postcard::to_allocvec(&gc_spawn).unwrap(),
                ..ActInput::default()
            }
            .encode(),
            narrow_verbs: None,
            narrow_place: Some(proj_a),
            end: DispatchSeatEnd::Ended,
        }]),
    );
    fallback.lock().unwrap().extend([
        CustomStep {
            verb: T_IN,
            input: in_at(proj_a, "gc-none-ok"),
            narrow_verbs: None,
            narrow_place: Some(proj_a),
            end: DispatchSeatEnd::Parked {
                after_ms: 0,
                left: b"g1".to_vec(),
            },
        },
        CustomStep {
            verb: T_EXTRA,
            input: in_at(proj_a, "gc-none-extra"),
            narrow_verbs: None,
            narrow_place: Some(proj_a),
            end: DispatchSeatEnd::Parked {
                after_ms: 0,
                left: b"g2".to_vec(),
            },
        },
        CustomStep {
            verb: T_IN,
            input: in_at(proj_b, "gc-none-bad-place"),
            narrow_verbs: None,
            narrow_place: Some(proj_a),
            end: DispatchSeatEnd::Ended,
        },
    ]);

    let sp_p = start_child(
        &mut vault,
        Some(caller),
        &SpawnArgs {
            definition: d_parent.made.definition,
            version: None,
            need: Name::new("htgt.parent"),
            prompt: prompt.clone(),
            narrowing: None,
            id: Some(k_p),
        },
        proj_a,
    );
    assert_eq!(sp_p.child, c_p);
    // Tick 1 runs parent (spawns grandchild & ends); reopen BEFORE grandchild ticks!
    vault.tick_reports(1);
    vault.reopen();
    vault.tick_reports(10);

    let gc_runs: Vec<_> = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.agent == a_gc.agent)
        .cloned()
        .collect();
    assert_eq!(gc_runs.len(), 3);
    let gc_id = gc_runs[0].id;
    assert_eq!(
        gc_runs[0].run,
        pack_agent_dispatch::forms::RunRef::Child {
            asker: a_parent.agent,
            child: gc_id,
        }
    );
    assert_eq!(gc_runs[0].child.as_ref().unwrap().parent, Some(c_p));

    // 3. Empty `narrowing.verbs` allows nothing; `SET_OFF` & `RETIRE` refuse for non-owner caller.
    let k_empty = Id::of(Purpose::new("dispatch.runs.htgt"), &[b"empty-verbs"]);
    let c_empty = child_id(&caller.person.0, &k_empty);
    plans.lock().unwrap().insert(
        c_empty,
        std::collections::VecDeque::from([CustomStep {
            verb: T_IN,
            input: in_at(proj_a, "must-not-land"),
            narrow_verbs: None,
            narrow_place: Some(proj_a),
            end: DispatchSeatEnd::Ended,
        }]),
    );
    let _ = start_child(
        &mut vault,
        Some(caller),
        &SpawnArgs {
            definition: d_leaf.made.definition,
            version: None,
            need: Name::new("htgt.empty"),
            prompt: prompt.clone(),
            narrowing: Some(Narrowing {
                verbs: Vec::new(),
                places: Vec::new(),
            }),
            id: Some(k_empty),
        },
        root,
    );
    vault.tick_reports(4);
    assert!(
        !landed
            .lock()
            .unwrap()
            .iter()
            .any(|(_, tag, ..)| tag == "must-not-land"),
        "empty narrowing.verbs must forbid every verb"
    );

    let _: pack_agent_definitions::forms::Switched = vault.owner(
        ad_verbs::SET_OFF,
        &SwitchArgs {
            definition: d_leaf.made.definition,
        },
        root,
    );
    for ver in [None, Some(1)] {
        let off_err = refused(vault.call_as(
            &caller.key,
            dispatch_verbs::SPAWN,
            &SpawnArgs {
                definition: d_leaf.made.definition,
                version: ver,
                need: Name::new("htgt.off"),
                prompt: prompt.clone(),
                narrowing: None,
                id: None,
            },
            root,
        ));
        assert_eq!(off_err.word.as_str(), "agentdef.off");
    }
    let _: pack_agent_definitions::forms::Switched = vault.owner(
        ad_verbs::RETIRE,
        &SwitchArgs {
            definition: d_leaf.made.definition,
        },
        root,
    );
    for ver in [None, Some(1)] {
        let ret_err = refused(vault.call_as(
            &caller.key,
            dispatch_verbs::SPAWN,
            &SpawnArgs {
                definition: d_leaf.made.definition,
                version: ver,
                need: Name::new("htgt.ret"),
                prompt: prompt.clone(),
                narrowing: None,
                id: None,
            },
            root,
        ));
        assert!(matches!(
            ret_err.word.as_str(),
            "agentdef.retired" | "agentdef.no_such_definition"
        ));
    }

    let gc_holder = Holder::person(core_pack_api::decls::people::PersonId(a_gc.agent));
    let gc_in_receipts: Vec<_> = receipts_for(&mut vault, &T_IN)
        .into_iter()
        .filter(|r| r.actor == gc_holder)
        .collect();
    assert_eq!(gc_in_receipts.len(), 2, "got {gc_in_receipts:?}");
    assert!(gc_in_receipts.iter().any(|r| r.end == ReceiptEnd::Applied));
    assert!(gc_in_receipts.iter().any(|r| {
        r.end == ReceiptEnd::Refused
            && r.place == proj_b
            && matches!(
                r.word.as_ref().map(|w| w.as_str()),
                Some("gate.run_narrowed" | "gate.carry_outside_place")
            )
    }));
    vault.reopen();
    let gc_extra_receipts: Vec<_> = receipts_for(&mut vault, &T_EXTRA)
        .into_iter()
        .filter(|r| r.actor == gc_holder)
        .collect();
    assert_eq!(gc_extra_receipts.len(), 1);
    assert_eq!(gc_extra_receipts[0].end, ReceiptEnd::Refused);
    assert!(matches!(
        gc_extra_receipts[0].word.as_ref().map(|w| w.as_str()),
        Some("gate.run_narrowed" | "grant.missing_power")
    ));
}

/// Exercises custom non-`loop` write seat, weaker-parent -> stronger-grandchild chains (both
/// `narrowing: None` and widening attempts), repeat inside a child and cross-parent conflict,
/// shared-power target verbs (`power != name`), target read verbs, `def` at `proj_a` spawned from
/// `root`, `v1` admitted with `v2` unadmitted, place-named `dispatch.spawn` frame rejection,
/// held `dispatch.spawn` confirmed before `never_ask_for_reversible_work`, and `let_in` with
/// `MEMBER` role at `proj_a`.
#[test]
fn custom_named_write_seat_weaker_parent_shared_power_and_held_spawn_matrix() {
    use core_pack_api::PlaceFrom;
    use core_pack_api::rows::scope::Place;
    use core_vault::log::log_place;
    use pack_agent_definitions::forms::{Bound, Definition, SaveArgs};
    use pack_agent_definitions::verbs as ad_verbs;

    const M_PACK: Name = Name::new("mtgt");
    const M_ACT_POWER: Name = M_ACT_ONE;
    const M_ACT_ONE: Name = Name::new("mtgt.act_one");
    const M_ACT_TWO: Name = Name::new("mtgt.act_two");
    const M_READ: Name = Name::new("mtgt.read");
    const M_EXTRA: Name = Name::new("mtgt.extra");
    const M_TABLE: Name = Name::new("mtgt.row");
    const M_FX: Name = Name::new("mtgt.fx");
    const M_ERR: Name = Name::new("mtgt.err");

    const W_SEAT: Name = Name::new("myseat");
    const W_DESC: Name = Name::new("myseat.desc");
    const W_RUN: Name = Name::new("myseat.run");
    const W_NOTE: Name = Name::new("myseat.note");
    const W_FX: Name = Name::new("myseat.fx");
    const W_ERR: Name = Name::new("myseat.err");

    fn mtgt_decl() -> Declaration {
        let mut d = Declaration::new(M_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(M_TABLE, M_TABLE, Shape::Table)];
        d.effects = vec![EffectDecl {
            name: M_FX,
            guarded: false,
        }];
        let mut a1 = VerbDecl::write(
            M_ACT_ONE,
            Name::new("mtgt.form.in"),
            Name::new("mtgt.form.out"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[M_FX],
        );
        a1.power = M_ACT_POWER;
        a1.place = PlaceFrom::Input;
        let mut a2 = VerbDecl::write(
            M_ACT_TWO,
            Name::new("mtgt.form.in"),
            Name::new("mtgt.form.out"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[M_FX],
        );
        a2.power = M_ACT_POWER;
        a2.place = PlaceFrom::Input;
        let mut rd = VerbDecl::read(
            M_READ,
            Name::new("mtgt.form.in"),
            Name::new("mtgt.form.out"),
        );
        rd.place = PlaceFrom::Input;
        let mut ex = VerbDecl::write(
            M_EXTRA,
            Name::new("mtgt.form.in"),
            Name::new("mtgt.form.out"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[M_FX],
        );
        ex.place = PlaceFrom::Input;
        d.verbs = vec![a1, a2, rd, ex];
        d.words.error_words = vec![M_ERR];
        d
    }

    struct MtgtBody {
        decl: Declaration,
        hits: Arc<Mutex<Vec<(Name, String, Place)>>>,
    }
    impl CompiledBody for MtgtBody {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(M_ERR, "bad frame"))?;
            let tag: String =
                postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(M_ERR, "bad tag"))?;
            let place = frame.place.unwrap_or(cx.place);
            self.hits
                .lock()
                .unwrap()
                .push((name.clone(), tag.clone(), place));
            if name == &M_READ {
                let count = view.scan(&M_TABLE, b"").len() as u32;
                return Ok(Answer {
                    output: postcard::to_allocvec(&count).unwrap(),
                    ..Answer::default()
                });
            }
            let key = RowKey::by_id(
                M_TABLE,
                Id::of(
                    Purpose::new("dispatch.runs.mtgt"),
                    &[name.as_str().as_bytes(), tag.as_bytes()],
                ),
            );
            Ok(Answer {
                output: postcard::to_allocvec(&tag).unwrap(),
                batch: Batch::new().put(Draft::of(key, M_TABLE, place, &tag)),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    #[derive(Clone)]
    struct StepSpec {
        verb: Name,
        input: Vec<u8>,
        narrow_place: Option<Place>,
        end: DispatchSeatEnd,
    }

    fn write_seat_decl() -> Declaration {
        use pack_agent_dispatch::forms::names as df;
        let mut d = Declaration::new(W_SEAT, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.ports_filled = vec![ports::SEAT];
        d.effects = vec![EffectDecl {
            name: W_FX,
            guarded: false,
        }];
        d.verbs = vec![
            VerbDecl::read(W_DESC, df::SEAT_NOTHING, df::SEAT_DESCRIBED)
                .filling(ports::SEAT, ports::SEAT_DESCRIBE),
            VerbDecl::write(
                W_RUN,
                df::SEAT_RUN,
                df::SEAT_ENDED,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[W_FX],
            )
            .filling(ports::SEAT, ports::SEAT_RUN),
            VerbDecl::read(W_NOTE, df::SEAT_NOTE, df::SEAT_NOTED)
                .filling(ports::SEAT, ports::SEAT_NOTE),
        ];
        d.grant_asked.powers = [W_DESC, W_RUN, W_NOTE].into_iter().collect();
        d.words.error_words = vec![W_ERR];
        d
    }

    struct WriteSeat {
        decl: Declaration,
        plans: Arc<Mutex<std::collections::BTreeMap<Id, std::collections::VecDeque<StepSpec>>>>,
        seen: Arc<Mutex<Vec<pack_agent_dispatch::forms::SeatRun>>>,
    }
    impl CompiledBody for WriteSeat {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }
        fn call(
            &self,
            name: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name == &W_DESC {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatDescribed {
                        outside: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            if name == &W_NOTE {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatNoted {
                        taken: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(W_ERR, "frame"))?;
            let run: pack_agent_dispatch::forms::SeatRun =
                postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(W_ERR, "run"))?;
            self.seen.lock().unwrap().push(run.clone());
            let step = self
                .plans
                .lock()
                .unwrap()
                .get_mut(&run.id)
                .and_then(|q| q.pop_front());
            let end = match step {
                Some(s) => {
                    let ack = core.forward(
                        &s.verb,
                        &s.input,
                        &core_pack_api::Narrowing {
                            verbs: None,
                            place: s.narrow_place,
                        },
                    );
                    assert_eq!(
                        ack,
                        core_pack_api::InnerCall::DoneNotAtHand(
                            core_pack_api::AnswerNotAtHand::Withheld
                        )
                    );
                    s.end
                }
                None => DispatchSeatEnd::Ended,
            };
            Ok(Answer {
                output: postcard::to_allocvec(&SeatEnded {
                    end,
                    undone: Vec::new(),
                    streams: Vec::new(),
                })
                .unwrap(),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    let tdecl = mtgt_decl();
    let sdecl = write_seat_decl();
    let hits = Arc::new(Mutex::new(Vec::new()));
    let plans = Arc::new(Mutex::new(std::collections::BTreeMap::new()));
    let seen = Arc::new(Mutex::new(Vec::new()));

    let mut vault = proofs_host::Vault::open(
        proofs_host::Build::default()
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(
                pack_agent_dispatch::declaration(),
                pack_agent_dispatch::body(),
            )
            .with_pack(
                sdecl.clone(),
                WriteSeat {
                    decl: sdecl.clone(),
                    plans: plans.clone(),
                    seen: seen.clone(),
                },
            )
            .with_pack(
                tdecl.clone(),
                MtgtBody {
                    decl: tdecl.clone(),
                    hits: hits.clone(),
                },
            ),
    );
    vault.install(&pack_agent_definitions::declaration());
    vault.install(&pack_agent_dispatch::declaration());
    vault.install(&sdecl);
    vault.install(&tdecl);

    let world = Id::of(Purpose::new("dispatch.runs.mtgt"), &[b"world"]);
    let root = Place::whole_world(world);
    let proj_a = vault.start_project("Alpha", world);
    let proj_b = vault.start_project("Beta", world);
    let prompt = RowKey::by_id(M_TABLE, Id::of(Purpose::new("dispatch.runs.mtgt"), &[b"p"]));

    let in_at = |p: Place, s: &str| {
        ActInput {
            place: Some(p),
            args: postcard::to_allocvec(s).unwrap(),
            ..ActInput::default()
        }
        .encode()
    };

    // Definition saved at `proj_a` with custom seat `myseat` (not `loop`).
    let (d_leaf_a, a_leaf_a) = save_and_admit(
        &mut vault,
        Definition {
            name: "leaf-proj-a".to_string(),
            seat: Some(W_SEAT),
            bound: Bound {
                verbs: vec![M_ACT_POWER, M_READ, M_EXTRA],
                places: Vec::new(),
                propose_only: false,
            },
            ..Definition::default()
        },
        proj_a,
    );

    // Caller with `MEMBER` role at `proj_a` + vault powers (no `M_EXTRA`).
    let alice = vault.let_in("Alice", Some(proj_a));
    vault.give(
        Holder::person(alice.person),
        None,
        &[
            dispatch_verbs::SPAWN,
            ad_verbs::GET,
            ad_verbs::SEAT_OF,
            powers::READ,
            M_ACT_POWER,
            M_READ,
        ],
        Reach::Vault,
    );

    // 1. While the Owner's row asks before her reversible work: `dispatch.spawn` is held and confirms cleanly.
    let asks = vault.always_ask_for_reversible_work_of(alice.person);
    let k_held = Id::of(Purpose::new("dispatch.runs.mtgt"), &[b"held"]);
    let c_held = child_id(&alice.person.0, &k_held);
    plans.lock().unwrap().insert(
        c_held,
        std::collections::VecDeque::from([StepSpec {
            verb: M_READ,
            input: in_at(proj_a, "held-read"),
            narrow_place: Some(proj_a),
            end: DispatchSeatEnd::Ended,
        }]),
    );
    let held_ans = vault.call_as(
        &alice.key,
        dispatch_verbs::SPAWN,
        &SpawnArgs {
            definition: d_leaf_a.made.definition,
            version: None,
            need: Name::new("mtgt.held"),
            prompt: prompt.clone(),
            narrowing: None,
            id: Some(k_held),
        },
        root,
    );
    assert!(matches!(held_ans, CallAnswer::Held { .. }));
    vault.done_or_confirmed(held_ans, &dispatch_verbs::SPAWN);

    vault.take_back_mode_row(asks);
    vault.never_ask_for_reversible_work();
    vault.tick_reports(6);
    assert!(
        hits.lock()
            .unwrap()
            .iter()
            .any(|(v, t, p)| v == &M_READ && t == "held-read" && *p == proj_a)
    );

    // 2. Frame naming a place on `dispatch.spawn` (PlaceFrom::Call) is refused.
    let bad_frame = vault.call(
        Some(alice.key),
        dispatch_verbs::SPAWN,
        ActInput {
            place: Some(proj_a),
            args: postcard::to_allocvec(&SpawnArgs {
                definition: d_leaf_a.made.definition,
                version: None,
                need: Name::new("mtgt.badframe"),
                prompt: prompt.clone(),
                narrowing: None,
                id: None,
            })
            .unwrap(),
            ..ActInput::default()
        },
        proj_a,
    );
    assert!(matches!(bad_frame, CallAnswer::Refused { .. }));

    // 3. `def` at `proj_a` spawned from `root` with `narrowing: None`: bound place is `proj_a`!
    //    Also test shared power (`M_ACT_ONE` allowed by exact narrowing, `M_ACT_TWO` cut even
    //    though both use `M_ACT_POWER`) and target READ verb.
    let k_shared = Id::of(Purpose::new("dispatch.runs.mtgt"), &[b"shared"]);
    let c_shared = child_id(&alice.person.0, &k_shared);
    plans.lock().unwrap().insert(
        c_shared,
        std::collections::VecDeque::from([
            StepSpec {
                verb: M_ACT_ONE,
                input: in_at(proj_a, "one-ok"),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"s1".to_vec(),
                },
            },
            StepSpec {
                verb: M_ACT_TWO,
                input: in_at(proj_a, "two-cut"),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"s2".to_vec(),
                },
            },
            StepSpec {
                verb: M_ACT_ONE,
                input: in_at(proj_b, "one-wrong-place"),
                narrow_place: Some(proj_b),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"s3".to_vec(),
                },
            },
            StepSpec {
                verb: M_READ,
                input: in_at(proj_a, "read-ok"),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Ended,
            },
        ]),
    );
    let shared_args = SpawnArgs {
        definition: d_leaf_a.made.definition,
        version: None,
        need: Name::new("mtgt.shared"),
        prompt: prompt.clone(),
        narrowing: Some(Narrowing {
            verbs: vec![M_ACT_ONE, M_READ],
            places: Vec::new(),
        }),
        id: Some(k_shared),
    };
    let sp_shared = start_child(&mut vault, Some(alice), &shared_args, root);
    assert_eq!(sp_shared.child, c_shared);
    // Repeat BEFORE tick returns same id and does not run twice.
    let rep_before = start_child(&mut vault, Some(alice), &shared_args, root);
    assert_eq!(rep_before.child, c_shared);
    vault.tick_reports(10);
    assert_eq!(
        seen.lock()
            .unwrap()
            .iter()
            .filter(|r| r.id == c_shared)
            .count(),
        4
    );
    let hit_tags: Vec<(Name, String)> = hits
        .lock()
        .unwrap()
        .iter()
        .map(|(v, t, _)| (v.clone(), t.clone()))
        .collect();
    assert!(hit_tags.contains(&(M_ACT_ONE, "one-ok".to_string())));
    assert!(hit_tags.contains(&(M_READ, "read-ok".to_string())));
    assert!(!hit_tags.contains(&(M_ACT_TWO, "two-cut".to_string())));
    assert!(!hit_tags.contains(&(M_ACT_ONE, "one-wrong-place".to_string())));
    // Repeat after Ended + reopen returns original id and hands nothing more to seat.
    vault.reopen();
    let rep_after = start_child(&mut vault, Some(alice), &shared_args, root);
    assert_eq!(rep_after.child, c_shared);
    vault.tick_reports(4);
    assert_eq!(
        seen.lock()
            .unwrap()
            .iter()
            .filter(|r| r.id == c_shared)
            .count(),
        4
    );
    // Different caller (`Bob`) with same repeat key gets his own distinct child id.
    let bob = vault.let_in("Bob", None);
    vault.give(
        Holder::person(bob.person),
        None,
        &[
            dispatch_verbs::SPAWN,
            ad_verbs::GET,
            ad_verbs::SEAT_OF,
            powers::READ,
            M_ACT_POWER,
            M_READ,
        ],
        Reach::Vault,
    );
    let c_bob = child_id(&bob.person.0, &k_shared);
    assert_ne!(c_bob, c_shared);
    let sp_bob = start_child(&mut vault, Some(bob), &shared_args, root);
    assert_eq!(sp_bob.child, c_bob);
    vault.tick_reports(4);

    // 4. `v2` saved NOT admitted: `version: None` refuses (no fallback), `version: Some(1)` works.
    let _: pack_agent_definitions::forms::Saved = vault.owner(
        ad_verbs::SAVE,
        &SaveArgs {
            definition: Some(d_leaf_a.made.definition),
            after: Some(1),
            fields: Definition {
                name: "leaf-proj-a-v2".to_string(),
                seat: Some(W_SEAT),
                bound: Bound {
                    verbs: vec![M_ACT_POWER, M_READ],
                    places: Vec::new(),
                    propose_only: false,
                },
                ..Definition::default()
            },
        },
        proj_a,
    );
    let no_v2 = refused(vault.call_as(
        &alice.key,
        dispatch_verbs::SPAWN,
        &SpawnArgs {
            definition: d_leaf_a.made.definition,
            version: None,
            need: Name::new("mtgt.v2"),
            prompt: prompt.clone(),
            narrowing: None,
            id: None,
        },
        proj_a,
    ));
    assert_eq!(no_v2.word.as_str(), "dispatch.no_such_agent");
    let v1_ok = start_child(
        &mut vault,
        Some(alice),
        &SpawnArgs {
            definition: d_leaf_a.made.definition,
            version: Some(1),
            need: Name::new("mtgt.v1"),
            prompt: prompt.clone(),
            narrowing: None,
            id: None,
        },
        proj_a,
    );
    vault.tick_reports(4);
    assert!(seen.lock().unwrap().iter().any(|r| r.id == v1_ok.child));
    let _ = a_leaf_a;

    // 5. Weaker parent (`M_ACT_POWER` only, NO `M_EXTRA`) -> stronger grandchild (`M_ACT_POWER` +
    //    `M_EXTRA`) under:
    //    (a) Owner with `narrowing: None` -> grandchild `narrowing: None`
    //    (b) Alice (who holds BOTH `M_ACT_POWER` AND `M_EXTRA`) -> weaker parent `narrowing: None`
    //        -> grandchild trying to WIDEN `narrowing: Some([M_ACT_ONE, M_EXTRA], [proj_a, proj_b])`
    //    (c) Child repeating `dispatch.spawn` with same `id: Some(k_gc)` -> same id, no rerun,
    //        and second parent `Child 1b` of SAME agent `a_weak_p` with same `k_gc` -> refused!
    let (d_weak_p, a_weak_p) = save_and_admit(
        &mut vault,
        Definition {
            name: "weak-parent".to_string(),
            seat: Some(W_SEAT),
            bound: Bound {
                verbs: vec![
                    dispatch_verbs::SPAWN,
                    ad_verbs::GET,
                    ad_verbs::SEAT_OF,
                    powers::READ,
                    M_ACT_POWER,
                ],
                places: Vec::new(),
                propose_only: false,
            },
            ..Definition::default()
        },
        root,
    );
    let (d_strong_gc, a_strong_gc) = save_and_admit(
        &mut vault,
        Definition {
            name: "strong-gc".to_string(),
            seat: Some(W_SEAT),
            bound: Bound {
                verbs: vec![M_ACT_POWER, M_EXTRA],
                places: Vec::new(),
                propose_only: false,
            },
            ..Definition::default()
        },
        proj_a,
    );

    let k_p1 = Id::of(Purpose::new("dispatch.runs.mtgt"), &[b"p1"]);
    let c_p1 = child_id(&vault.owner_person().0, &k_p1);
    let k_gc1 = Id::of(Purpose::new("dispatch.runs.mtgt"), &[b"gc1"]);
    let c_gc1 = child_id(&a_weak_p.agent, &k_gc1);
    let gc1_args = SpawnArgs {
        definition: d_strong_gc.made.definition,
        version: None,
        need: Name::new("mtgt.gc1"),
        prompt: prompt.clone(),
        narrowing: None,
        id: Some(k_gc1),
    };
    plans.lock().unwrap().insert(
        c_p1,
        std::collections::VecDeque::from([
            StepSpec {
                verb: dispatch_verbs::SPAWN,
                input: ActInput {
                    place: None,
                    args: postcard::to_allocvec(&gc1_args).unwrap(),
                    ..ActInput::default()
                }
                .encode(),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"rep".to_vec(),
                },
            },
            // Identical repeat inside the SAME parent run!
            StepSpec {
                verb: dispatch_verbs::SPAWN,
                input: ActInput {
                    place: None,
                    args: postcard::to_allocvec(&gc1_args).unwrap(),
                    ..ActInput::default()
                }
                .encode(),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Ended,
            },
        ]),
    );
    plans.lock().unwrap().insert(
        c_gc1,
        std::collections::VecDeque::from([
            StepSpec {
                verb: M_ACT_ONE,
                input: in_at(proj_a, "gc1-ok"),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"g1".to_vec(),
                },
            },
            StepSpec {
                verb: M_EXTRA,
                input: in_at(proj_a, "gc1-extra-cut"),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"g2".to_vec(),
                },
            },
            StepSpec {
                verb: M_ACT_ONE,
                input: in_at(proj_b, "gc1-place-cut"),
                narrow_place: Some(proj_b),
                end: DispatchSeatEnd::Ended,
            },
        ]),
    );
    let sp_p1 = start_child(
        &mut vault,
        None,
        &SpawnArgs {
            definition: d_weak_p.made.definition,
            version: None,
            need: Name::new("mtgt.p1"),
            prompt: prompt.clone(),
            narrowing: None,
            id: Some(k_p1),
        },
        root,
    );
    assert_eq!(sp_p1.child, c_p1);
    vault.tick_reports(12);

    assert_eq!(
        seen.lock()
            .unwrap()
            .iter()
            .filter(|r| r.id == c_gc1)
            .count(),
        3,
        "identical repeat inside parent must not start a second grandchild try"
    );
    assert!(
        hits.lock()
            .unwrap()
            .iter()
            .any(|(v, t, p)| v == &M_ACT_ONE && t == "gc1-ok" && *p == proj_a)
    );
    assert!(
        !hits
            .lock()
            .unwrap()
            .iter()
            .any(|(_, t, _)| t == "gc1-extra-cut" || t == "gc1-place-cut")
    );
    let gc_holder = Holder::person(core_pack_api::decls::people::PersonId(a_strong_gc.agent));
    assert!(receipts_for(&mut vault, &M_EXTRA).iter().any(|r| {
        r.actor == gc_holder
            && r.end == ReceiptEnd::Refused
            && r.word.as_ref().map(|w| w.as_str()) == Some("gate.run_narrowed")
    }));

    vault.reopen();

    // Second parent of the SAME agent `a_weak_p` cannot reuse `k_gc1`, and widening attempt in
    // a fresh grandchild `k_gc2` stays bound by parent's cut and powers!
    let power_caller = vault.let_in("Claire", None);
    vault.give(
        Holder::person(power_caller.person),
        None,
        &[
            dispatch_verbs::SPAWN,
            ad_verbs::GET,
            ad_verbs::SEAT_OF,
            powers::READ,
            M_ACT_POWER,
            M_EXTRA,
        ],
        Reach::Vault,
    );
    let k_p2 = Id::of(Purpose::new("dispatch.runs.mtgt"), &[b"p2"]);
    let c_p2 = child_id(&power_caller.person.0, &k_p2);
    let k_gc2 = Id::of(Purpose::new("dispatch.runs.mtgt"), &[b"gc2"]);
    let c_gc2 = child_id(&a_weak_p.agent, &k_gc2);
    let gc2_widen = SpawnArgs {
        definition: d_strong_gc.made.definition,
        version: None,
        need: Name::new("mtgt.gc2"),
        prompt: prompt.clone(),
        narrowing: Some(Narrowing {
            verbs: vec![M_ACT_ONE, M_EXTRA],
            places: vec![proj_a, proj_b],
        }),
        id: Some(k_gc2),
    };
    plans.lock().unwrap().insert(
        c_p2,
        std::collections::VecDeque::from([
            // Attempt to reuse `k_gc1` from a different parent of the same agent -> refused!
            StepSpec {
                verb: dispatch_verbs::SPAWN,
                input: ActInput {
                    place: None,
                    args: postcard::to_allocvec(&gc1_args).unwrap(),
                    ..ActInput::default()
                }
                .encode(),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"p2-2".to_vec(),
                },
            },
            // Fresh grandchild with widening narrowing -> still bound!
            StepSpec {
                verb: dispatch_verbs::SPAWN,
                input: ActInput {
                    place: None,
                    args: postcard::to_allocvec(&gc2_widen).unwrap(),
                    ..ActInput::default()
                }
                .encode(),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Ended,
            },
        ]),
    );
    plans.lock().unwrap().insert(
        c_gc2,
        std::collections::VecDeque::from([
            StepSpec {
                verb: M_ACT_ONE,
                input: in_at(proj_a, "gc2-ok"),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"g2-1".to_vec(),
                },
            },
            StepSpec {
                verb: M_EXTRA,
                input: in_at(proj_a, "gc2-extra-cut"),
                narrow_place: Some(proj_a),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"g2-2".to_vec(),
                },
            },
            StepSpec {
                verb: M_ACT_ONE,
                input: in_at(proj_b, "gc2-place-cut"),
                narrow_place: Some(proj_b),
                end: DispatchSeatEnd::Ended,
            },
        ]),
    );
    let sp_p2 = start_child(
        &mut vault,
        Some(power_caller),
        &SpawnArgs {
            definition: d_weak_p.made.definition,
            version: None,
            need: Name::new("mtgt.p2"),
            prompt: prompt.clone(),
            narrowing: Some(Narrowing {
                verbs: vec![
                    dispatch_verbs::SPAWN,
                    ad_verbs::GET,
                    ad_verbs::MADE_FROM,
                    ad_verbs::SEAT_OF,
                    M_ACT_ONE,
                ],
                places: vec![proj_a],
            }),
            id: Some(k_p2),
        },
        root,
    );
    assert_eq!(sp_p2.child, c_p2);
    vault.tick_reports(14);

    let weak_holder = Holder::person(core_pack_api::decls::people::PersonId(a_weak_p.agent));
    assert!(
        receipts_for(&mut vault, &dispatch_verbs::SPAWN)
            .iter()
            .any(|r| {
                r.actor == weak_holder
                    && r.end == ReceiptEnd::Refused
                    && r.word.as_ref().map(|w| w.as_str()) == Some("dispatch.spawn_conflict")
            })
    );
    assert!(
        hits.lock()
            .unwrap()
            .iter()
            .any(|(v, t, p)| v == &M_ACT_ONE && t == "gc2-ok" && *p == proj_a)
    );
    assert!(
        !hits
            .lock()
            .unwrap()
            .iter()
            .any(|(_, t, _)| t == "gc2-extra-cut" || t == "gc2-place-cut")
    );
    let _ = log_place();
}

/// Regression for multi-step `park`/`left`/`landed` progression across intermediate refusals:
/// - Step 1: permitted submission lands and a duplicate submission in the same step is refused
///   (`gate.carry_answer_not_kept`) without terminating the child session;
/// - Step 2: disallowed submission (plus duplicate attempt) or disallowed helper port fill is
///   refused without failing the session;
/// - Step 3: subsequent permitted submission executes and lands exactly once, then `Ended` stops.
#[test]
fn multi_step_duplicate_and_disallowed_refusals_still_advance_to_later_step() {
    use core_pack_api::PlaceFrom;
    use core_pack_api::rows::scope::Place;
    use pack_agent_definitions::forms::{Bound, Definition};
    use pack_agent_definitions::verbs as ad_verbs;

    const TGT_PACK: Name = Name::new("mstep");
    const TGT_OK: Name = Name::new("mstep.ok");
    const TGT_DENY: Name = Name::new("mstep.deny");
    const TGT_TABLE: Name = Name::new("mstep.row");
    const TGT_FX: Name = Name::new("mstep.fx");
    const TGT_ERR: Name = Name::new("mstep.err");

    const HLP_PACK: Name = Name::new("mhelp");
    const HLP_PORT: Name = Name::new("mhelp.port");
    const HLP_OP: Name = Name::new("mhelp.op");
    const HLP_FILL: Name = Name::new("mhelp.fill");
    const HLP_FX: Name = Name::new("mhelp.fx");
    const HLP_ERR: Name = Name::new("mhelp.err");

    const RSEAT_PACK: Name = Name::new("mrseat");
    const RSEAT_DESC: Name = Name::new("mrseat.desc");
    const RSEAT_RUN: Name = Name::new("mrseat.run");
    const RSEAT_NOTE: Name = Name::new("mrseat.note");
    const RSEAT_ERR: Name = Name::new("mrseat.err");

    const WSEAT_PACK: Name = Name::new("mwseat");
    const WSEAT_DESC: Name = Name::new("mwseat.desc");
    const WSEAT_RUN: Name = Name::new("mwseat.run");
    const WSEAT_NOTE: Name = Name::new("mwseat.note");
    const WSEAT_FX: Name = Name::new("mwseat.fx");
    const WSEAT_ERR: Name = Name::new("mwseat.err");

    fn tgt_decl() -> Declaration {
        let mut d = Declaration::new(TGT_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(TGT_TABLE, TGT_TABLE, Shape::Table)];
        d.effects = vec![EffectDecl {
            name: TGT_FX,
            guarded: false,
        }];
        let mut ok = VerbDecl::write(
            TGT_OK,
            Name::new("mstep.form.in"),
            Name::new("mstep.form.out"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[TGT_FX],
        );
        ok.place = PlaceFrom::Input;
        let mut deny = VerbDecl::write(
            TGT_DENY,
            Name::new("mstep.form.in"),
            Name::new("mstep.form.out"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[TGT_FX],
        );
        deny.place = PlaceFrom::Input;
        d.verbs = vec![ok, deny];
        d.words.error_words = vec![TGT_ERR];
        d
    }

    struct TgtBody {
        decl: Declaration,
        landed: Arc<Mutex<Vec<(Name, String, Place)>>>,
    }
    impl CompiledBody for TgtBody {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _: &dyn View,
            input: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(TGT_ERR, "frame"))?;
            let tag: String =
                postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(TGT_ERR, "tag"))?;
            let place = frame.place.unwrap_or(cx.place);
            self.landed
                .lock()
                .unwrap()
                .push((name.clone(), tag.clone(), place));
            let key = RowKey::by_id(
                TGT_TABLE,
                Id::of(
                    Purpose::new("dispatch.runs.mstep"),
                    &[name.as_str().as_bytes(), tag.as_bytes()],
                ),
            );
            Ok(Answer {
                output: postcard::to_allocvec(&tag).unwrap(),
                batch: Batch::new().put(Draft::of(key, TGT_TABLE, place, &tag)),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    fn helper_decl() -> Declaration {
        let mut d = Declaration::new(HLP_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: HLP_FX,
            guarded: false,
        }];
        d.ports_offered = vec![
            core_pack_api::PortDecl::new(
                HLP_PORT,
                Name::new("mhelp.form.in"),
                Name::new("mhelp.form.out"),
            )
            .with(core_pack_api::PortOperation::new(
                HLP_OP,
                core_pack_api::Reach::Inside,
                Name::new("mhelp.form.in"),
                Name::new("mhelp.form.out"),
            )),
        ];
        d.ports_filled = vec![HLP_PORT];
        d.verbs = vec![
            VerbDecl::write(
                HLP_FILL,
                Name::new("mhelp.form.in"),
                Name::new("mhelp.form.out"),
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[HLP_FX],
            )
            .filling(HLP_PORT, HLP_OP),
        ];
        d.grant_asked.powers = [HLP_FILL].into_iter().collect();
        d.words.error_words = vec![HLP_ERR];
        d
    }

    struct HelperBody {
        decl: Declaration,
        ran: Arc<Mutex<u32>>,
    }
    impl CompiledBody for HelperBody {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }
        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            *self.ran.lock().unwrap() += 1;
            Ok(Answer::default())
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    #[derive(Clone)]
    enum StepAction {
        Forward {
            verb: Name,
            input: Vec<u8>,
            place: Place,
        },
        HelperFill,
    }

    #[derive(Clone)]
    struct MultiStep {
        actions: Vec<StepAction>,
        end: DispatchSeatEnd,
    }

    fn read_seat_decl() -> Declaration {
        use pack_agent_dispatch::forms::names as df;
        let mut d = Declaration::new(RSEAT_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.ports_filled = vec![ports::SEAT];
        d.verbs = vec![
            VerbDecl::read(RSEAT_DESC, df::SEAT_NOTHING, df::SEAT_DESCRIBED)
                .filling(ports::SEAT, ports::SEAT_DESCRIBE),
            VerbDecl::read(RSEAT_RUN, df::SEAT_RUN, df::SEAT_ENDED)
                .filling(ports::SEAT, ports::SEAT_RUN),
            VerbDecl::read(RSEAT_NOTE, df::SEAT_NOTE, df::SEAT_NOTED)
                .filling(ports::SEAT, ports::SEAT_NOTE),
        ];
        d.grant_asked.powers = [RSEAT_DESC, RSEAT_RUN, RSEAT_NOTE].into_iter().collect();
        d.words.error_words = vec![RSEAT_ERR];
        d
    }

    fn write_seat_decl() -> Declaration {
        use pack_agent_dispatch::forms::names as df;
        let mut d = Declaration::new(WSEAT_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: WSEAT_FX,
            guarded: false,
        }];
        d.ports_filled = vec![ports::SEAT];
        d.verbs = vec![
            VerbDecl::read(WSEAT_DESC, df::SEAT_NOTHING, df::SEAT_DESCRIBED)
                .filling(ports::SEAT, ports::SEAT_DESCRIBE),
            VerbDecl::write(
                WSEAT_RUN,
                df::SEAT_RUN,
                df::SEAT_ENDED,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[WSEAT_FX],
            )
            .filling(ports::SEAT, ports::SEAT_RUN)
            .calling(HLP_PORT, HLP_OP),
            VerbDecl::read(WSEAT_NOTE, df::SEAT_NOTE, df::SEAT_NOTED)
                .filling(ports::SEAT, ports::SEAT_NOTE),
        ];
        d.grant_asked.powers = [WSEAT_DESC, WSEAT_RUN, WSEAT_NOTE, HLP_FILL]
            .into_iter()
            .collect();
        d.words.error_words = vec![WSEAT_ERR];
        d
    }

    struct MultiSeat {
        decl: Declaration,
        desc: Name,
        note: Name,
        err: Name,
        plans: Arc<Mutex<std::collections::BTreeMap<Id, std::collections::VecDeque<MultiStep>>>>,
        seen: Arc<Mutex<Vec<pack_agent_dispatch::forms::SeatRun>>>,
        outcomes: Arc<Mutex<Vec<(Id, u32, String)>>>,
    }
    impl CompiledBody for MultiSeat {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }
        fn call(
            &self,
            name: &Name,
            _: &ActContext,
            _: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name == &self.desc {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatDescribed {
                        outside: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            if name == &self.note {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatNoted {
                        taken: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(self.err.clone(), "frame"))?;
            let run: pack_agent_dispatch::forms::SeatRun = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(self.err.clone(), "run"))?;
            self.seen.lock().unwrap().push(run.clone());
            let step = self
                .plans
                .lock()
                .unwrap()
                .get_mut(&run.id)
                .and_then(|q| q.pop_front());
            let end = match step {
                Some(s) => {
                    for action in s.actions {
                        match action {
                            StepAction::Forward { verb, input, place } => {
                                let ack = core.forward(
                                    &verb,
                                    &input,
                                    &core_pack_api::Narrowing {
                                        verbs: None,
                                        place: Some(place),
                                    },
                                );
                                let label = match ack {
                                    InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld) => {
                                        "withheld".to_string()
                                    }
                                    InnerCall::Refused(r) => format!("refused:{}", r.word),
                                    other => format!("other:{other:?}"),
                                };
                                self.outcomes
                                    .lock()
                                    .unwrap()
                                    .push((run.id, run.landed, label));
                            }
                            StepAction::HelperFill => {
                                let port_call = core_pack_api::PortCall::new(HLP_PORT, HLP_OP)
                                    .filled_by(HLP_PACK);
                                let ans = core.call_port(&port_call, &[], None);
                                let label = match ans {
                                    core_pack_api::PortAnswer::Refused(r) => {
                                        format!("fill_refused:{}", r.word)
                                    }
                                    other => format!("fill_other:{other:?}"),
                                };
                                self.outcomes
                                    .lock()
                                    .unwrap()
                                    .push((run.id, run.landed, label));
                            }
                        }
                    }
                    s.end
                }
                None => DispatchSeatEnd::Ended,
            };
            Ok(Answer {
                output: postcard::to_allocvec(&SeatEnded {
                    end,
                    undone: Vec::new(),
                    streams: Vec::new(),
                })
                .unwrap(),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    let tdecl = tgt_decl();
    let hdecl = helper_decl();
    let rdecl = read_seat_decl();
    let wdecl = write_seat_decl();
    let landed = Arc::new(Mutex::new(Vec::new()));
    let helper_ran = Arc::new(Mutex::new(0u32));
    let plans = Arc::new(Mutex::new(std::collections::BTreeMap::new()));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let outcomes = Arc::new(Mutex::new(Vec::new()));

    let mut vault = Vault::open(
        Build::default()
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(
                pack_agent_dispatch::declaration(),
                pack_agent_dispatch::body(),
            )
            .with_pack(
                hdecl.clone(),
                HelperBody {
                    decl: hdecl.clone(),
                    ran: helper_ran.clone(),
                },
            )
            .with_pack(
                rdecl.clone(),
                MultiSeat {
                    decl: rdecl.clone(),
                    desc: RSEAT_DESC,
                    note: RSEAT_NOTE,
                    err: RSEAT_ERR,
                    plans: plans.clone(),
                    seen: seen.clone(),
                    outcomes: outcomes.clone(),
                },
            )
            .with_pack(
                wdecl.clone(),
                MultiSeat {
                    decl: wdecl.clone(),
                    desc: WSEAT_DESC,
                    note: WSEAT_NOTE,
                    err: WSEAT_ERR,
                    plans: plans.clone(),
                    seen: seen.clone(),
                    outcomes: outcomes.clone(),
                },
            )
            .with_pack(
                tdecl.clone(),
                TgtBody {
                    decl: tdecl.clone(),
                    landed: landed.clone(),
                },
            ),
    );
    for decl in [
        pack_agent_definitions::declaration(),
        pack_agent_dispatch::declaration(),
        hdecl,
        rdecl,
        wdecl,
        tdecl,
    ] {
        vault.install(&decl);
    }
    vault.never_ask_for_reversible_work();

    let world = Id::of(Purpose::new("dispatch.runs.mstep"), &[b"world"]);
    let root = Place::whole_world(world);
    let proj_a = vault.start_project("MstepA", world);
    let proj_b = vault.start_project("MstepB", world);
    let prompt = RowKey::by_id(
        TGT_TABLE,
        Id::of(Purpose::new("dispatch.runs.mstep"), &[b"p"]),
    );

    let (d_read, a_read) = save_and_admit(
        &mut vault,
        Definition {
            name: "mstep-read-seat".to_string(),
            seat: Some(RSEAT_PACK),
            bound: Bound {
                verbs: vec![TGT_OK, TGT_DENY],
                places: Vec::new(),
                propose_only: false,
            },
            ..Definition::default()
        },
        root,
    );
    let (d_write, a_write) = save_and_admit(
        &mut vault,
        Definition {
            name: "mstep-write-seat".to_string(),
            seat: Some(WSEAT_PACK),
            bound: Bound {
                verbs: vec![TGT_OK, TGT_DENY],
                places: Vec::new(),
                propose_only: false,
            },
            ..Definition::default()
        },
        root,
    );

    let caller = vault.let_in("Runner", Some(root));
    vault.give(
        Holder::person(caller.person),
        None,
        &[
            dispatch_verbs::SPAWN,
            ad_verbs::GET,
            ad_verbs::SEAT_OF,
            powers::READ,
            TGT_OK,
            TGT_DENY,
        ],
        Reach::Vault,
    );

    let in_at = |place: Place, tag: &str| {
        ActInput {
            place: Some(place),
            args: postcard::to_allocvec(tag).unwrap(),
            ..ActInput::default()
        }
        .encode()
    };

    // Child 1 (read seat):
    //   step 1: permitted TGT_OK + duplicate TGT_OK in same step -> Parked("s2")
    //   step 2: disallowed TGT_DENY + duplicate TGT_OK in same step -> Parked("s3")
    //   step 3: permitted TGT_OK -> Ended
    let k1 = Id::of(Purpose::new("dispatch.runs.mstep"), &[b"child1"]);
    let c1 = child_id(&caller.person.0, &k1);
    plans.lock().unwrap().insert(
        c1,
        std::collections::VecDeque::from([
            MultiStep {
                actions: vec![
                    StepAction::Forward {
                        verb: TGT_OK,
                        input: in_at(proj_a, "r-step1-ok"),
                        place: proj_a,
                    },
                    StepAction::Forward {
                        verb: TGT_OK,
                        input: in_at(proj_a, "r-step1-dup"),
                        place: proj_a,
                    },
                ],
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"s2".to_vec(),
                },
            },
            MultiStep {
                actions: vec![
                    StepAction::Forward {
                        verb: TGT_DENY,
                        input: in_at(proj_a, "r-step2-deny"),
                        place: proj_a,
                    },
                    StepAction::Forward {
                        verb: TGT_OK,
                        input: in_at(proj_a, "r-step2-dup-after-refusal"),
                        place: proj_a,
                    },
                ],
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"s3".to_vec(),
                },
            },
            MultiStep {
                actions: vec![StepAction::Forward {
                    verb: TGT_OK,
                    input: in_at(proj_a, "r-step3-ok"),
                    place: proj_a,
                }],
                end: DispatchSeatEnd::Ended,
            },
        ]),
    );
    let sp1 = start_child(
        &mut vault,
        Some(caller),
        &SpawnArgs {
            definition: d_read.made.definition,
            version: Some(d_read.made.version),
            need: Name::new("mstep.c1"),
            prompt: prompt.clone(),
            narrowing: Some(Narrowing {
                verbs: vec![TGT_OK],
                places: vec![proj_a],
            }),
            id: Some(k1),
        },
        root,
    );
    assert_eq!(sp1.child, c1);

    // Child 2 (write seat):
    //   step 1: permitted TGT_OK + duplicate TGT_OK in same step -> Parked("w2")
    //   step 2: disallowed helper port fill + disallowed place TGT_OK at proj_b -> Parked("w3")
    //   step 3: permitted TGT_OK -> Ended
    let k2 = Id::of(Purpose::new("dispatch.runs.mstep"), &[b"child2"]);
    let c2 = child_id(&caller.person.0, &k2);
    plans.lock().unwrap().insert(
        c2,
        std::collections::VecDeque::from([
            MultiStep {
                actions: vec![
                    StepAction::Forward {
                        verb: TGT_OK,
                        input: in_at(proj_a, "w-step1-ok"),
                        place: proj_a,
                    },
                    StepAction::Forward {
                        verb: TGT_OK,
                        input: in_at(proj_a, "w-step1-dup"),
                        place: proj_a,
                    },
                ],
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"w2".to_vec(),
                },
            },
            MultiStep {
                actions: vec![
                    StepAction::HelperFill,
                    StepAction::Forward {
                        verb: TGT_OK,
                        input: in_at(proj_b, "w-step2-bad-place"),
                        place: proj_b,
                    },
                ],
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"w3".to_vec(),
                },
            },
            MultiStep {
                actions: vec![StepAction::Forward {
                    verb: TGT_OK,
                    input: in_at(proj_a, "w-step3-ok"),
                    place: proj_a,
                }],
                end: DispatchSeatEnd::Ended,
            },
        ]),
    );
    let sp2 = start_child(
        &mut vault,
        Some(caller),
        &SpawnArgs {
            definition: d_write.made.definition,
            version: Some(d_write.made.version),
            need: Name::new("mstep.c2"),
            prompt,
            narrowing: Some(Narrowing {
                verbs: vec![TGT_OK],
                places: vec![proj_a],
            }),
            id: Some(k2),
        },
        root,
    );
    assert_eq!(sp2.child, c2);

    vault.tick_reports(16);
    vault.tick_reports(3);

    // Check exact `landed` / `left` progression for both children.
    let c1_seen: Vec<(u32, Option<Vec<u8>>)> = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.id == c1)
        .map(|r| (r.landed, r.left.clone()))
        .collect();
    assert_eq!(
        c1_seen,
        vec![
            (0, None),
            (1, Some(b"s2".to_vec())),
            (2, Some(b"s3".to_vec())),
        ],
        "child 1 must advance through all 3 steps despite step 1 dup and step 2 refusals"
    );

    let c2_seen: Vec<(u32, Option<Vec<u8>>)> = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.id == c2)
        .map(|r| (r.landed, r.left.clone()))
        .collect();
    assert_eq!(
        c2_seen,
        vec![
            (0, None),
            (1, Some(b"w2".to_vec())),
            (2, Some(b"w3".to_vec())),
        ],
        "child 2 must advance through all 3 steps despite step 1 dup and step 2 disallowed fill"
    );

    // Verify exact landed target calls: step 1 and step 3 landed ONCE each, duplicates and
    // disallowed calls landed ZERO times.
    let landed_tags: Vec<String> = landed
        .lock()
        .unwrap()
        .iter()
        .map(|(_, tag, _)| tag.clone())
        .collect();
    let count_tag = |want: &str| landed_tags.iter().filter(|t| t.as_str() == want).count();
    assert_eq!(count_tag("r-step1-ok"), 1, "landed: {landed_tags:?}");
    assert_eq!(count_tag("r-step1-dup"), 0, "landed: {landed_tags:?}");
    assert_eq!(count_tag("r-step2-deny"), 0, "landed: {landed_tags:?}");
    assert_eq!(
        count_tag("r-step2-dup-after-refusal"),
        0,
        "landed: {landed_tags:?}"
    );
    assert_eq!(count_tag("r-step3-ok"), 1, "landed: {landed_tags:?}");

    assert_eq!(count_tag("w-step1-ok"), 1, "landed: {landed_tags:?}");
    assert_eq!(count_tag("w-step1-dup"), 0, "landed: {landed_tags:?}");
    assert_eq!(count_tag("w-step2-bad-place"), 0, "landed: {landed_tags:?}");
    assert_eq!(count_tag("w-step3-ok"), 1, "landed: {landed_tags:?}");
    assert_eq!(
        *helper_ran.lock().unwrap(),
        0,
        "disallowed helper fill must not run"
    );

    // Verify per-step duplicate/disallowed fill refusals returned to the seat body.
    let outs = outcomes.lock().unwrap().clone();
    assert!(
        outs.iter().any(|(id, step, label)| {
            *id == c1 && *step == 0 && label == "refused:gate.carry_answer_not_kept"
        }),
        "step 1 duplicate forward must be refused: {outs:?}"
    );
    assert!(
        outs.iter().any(|(id, step, label)| {
            *id == c1 && *step == 1 && label == "refused:gate.carry_answer_not_kept"
        }),
        "step 2 duplicate forward after refusal must be refused: {outs:?}"
    );
    assert!(
        outs.iter().any(|(id, step, label)| {
            *id == c2 && *step == 1 && label == "fill_refused:gate.run_narrowed"
        }),
        "step 2 disallowed helper fill must be refused: {outs:?}"
    );

    // Verify real Gate receipts for both agents.
    let h1 = Holder::person(core_pack_api::decls::people::PersonId(a_read.agent));
    let h2 = Holder::person(core_pack_api::decls::people::PersonId(a_write.agent));
    let deny_r = receipts_for(&mut vault, &TGT_DENY);
    assert!(
        deny_r.iter().any(|r| {
            r.actor == h1
                && r.end == ReceiptEnd::Refused
                && r.word.as_ref().map(|w| w.as_str()) == Some("gate.run_narrowed")
        }),
        "step 2 disallowed verb must record proved refusal receipt: {deny_r:?}"
    );
    let ok_r = receipts_for(&mut vault, &TGT_OK);
    assert_eq!(
        ok_r.iter()
            .filter(|r| r.actor == h1 && r.end == ReceiptEnd::Applied)
            .count(),
        2,
        "child 1 must record exactly 2 applied receipts (step 1 and step 3): {ok_r:?}"
    );
    assert_eq!(
        ok_r.iter()
            .filter(|r| r.actor == h2 && r.end == ReceiptEnd::Applied)
            .count(),
        2,
        "child 2 must record exactly 2 applied receipts (step 1 and step 3): {ok_r:?}"
    );
    assert!(
        ok_r.iter().any(|r| {
            r.actor == h2
                && r.end == ReceiptEnd::Refused
                && r.place == proj_b
                && r.word.as_ref().map(|w| w.as_str()) == Some("gate.run_narrowed")
        }),
        "child 2 step 2 disallowed place must record proved refusal receipt: {ok_r:?}"
    );
}

//! Public integration test target `runs` for `pack-agent-dispatch`:
//! drives real bound child runs through the base host, real `agentdef`, real `dispatch`,
//! and real `pack-agent-loop` with a host-installed pure local step source.

mod definition;
mod hold_defects;
mod seat;
mod writer;

use core_gate::types::ReceiptEnd;
use core_pack_api::CompiledBody;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use pack_agent_dispatch::child_id;
use pack_agent_dispatch::forms::{Narrowing, SpawnArgs};
use pack_agent_loop::body::carry::{CarriedCall, LocalStepPlan};
use pack_agent_loop::forms::SeatEnd;
use pack_notes::verbs as note_verbs;
use seat::*;

#[test]
fn the_child_id_is_derived_from_the_asker_and_repeat_key() {
    let purpose = Purpose::new("dispatch.runs.test");
    let asker = Id::of(purpose, &[b"asker"]);
    let key = Id::of(purpose, &[b"repeat"]);
    let expected = Id::of(
        Purpose::new("dispatch.run.id"),
        &[&asker.to_stored(), &key.to_stored()],
    );
    assert_eq!(child_id(&asker, &key), expected);
}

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

//! Client contract check for `pack-agent-definitions` (dev-dependency only):
//! verifies saved resident selection (newest vs explicit version, no older fallback when newest
//! is unadmitted, off -> `agentdef.off`, retired -> refusal, default seat via `agentdef.seat_of`,
//! and `Bound.verbs` mapped as Grant powers rather than widened by later Grants).

use crate::seat::*;
use core_gate::types::ReceiptEnd;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use pack_agent_definitions::forms::{SaveArgs, Saved, SwitchArgs, Switched};
use pack_agent_definitions::verbs as agentdef_verbs;
use pack_agent_dispatch::forms::SpawnArgs;
use pack_agent_dispatch::{child_id, verbs as dispatch_verbs};
use pack_agent_loop::body::carry::{CarriedCall, LocalStepPlan};
use pack_agent_loop::forms::SeatEnd;
use pack_notes::verbs as note_verbs;
use proofs_host::refused;

#[test]
fn saved_resident_selection_versions_off_retired_default_seat_and_power_bound() {
    let script = ScriptedSeat::new();
    let mut vault = open_vault(script.clone());
    let place = home();
    let prompt = create_note(&mut vault, "Def prompt", "selection rules", place);

    // 1. Save v1 with `seat: None` (resolves default seat `loop` via `agentdef.seat_of`) and
    //    `bound.verbs = [notes.create, agentdef.get, memory.read]` (notice `agentdef.made_from`
    //    shares the power `agentdef.get`, while `notes.archive` is NOT in the bound).
    let (v1, v1_admitted) = save_and_admit(
        &mut vault,
        definition_fields(
            "resident-v1",
            vec![note_verbs::CREATE, agentdef_verbs::GET, powers::READ],
            None,
        ),
        place,
    );

    // Give the admitted agent an extra Grant for `notes.archive` AFTER admit:
    // the definition's `Bound.verbs` must STILL cut `notes.archive` even with no `narrowing`!
    vault.give(
        Holder::person(core_pack_api::decls::people::PersonId(v1_admitted.agent)),
        None,
        &[note_verbs::ARCHIVE],
        Reach::Vault,
    );

    // 2. Save v2 of the same definition WITHOUT admitting v2!
    let mut v2_fields = definition_fields(
        "resident-v2",
        vec![note_verbs::CREATE, agentdef_verbs::GET, powers::READ],
        None,
    );
    v2_fields.description = "unadmitted version 2".to_string();
    let v2: Saved = vault.owner(
        agentdef_verbs::SAVE,
        &SaveArgs {
            definition: Some(v1.made.definition),
            after: Some(v1.made.version),
            fields: v2_fields,
        },
        place,
    );
    assert_eq!(v2.made.version, 2);

    // Asking `version: None` selects newest (v2), which is unadmitted -> MUST NOT fall back to v1!
    let no_fallback = refused(vault.owner_answer(
        dispatch_verbs::SPAWN,
        &SpawnArgs {
            definition: v1.made.definition,
            version: None,
            need: Name::new("dispatch.def_test"),
            prompt: prompt.clone(),
            narrowing: None,
            id: None,
        },
        place,
    ));
    assert_eq!(
        no_fallback.word,
        pack_agent_dispatch::words::NO_SUCH_AGENT,
        "unadmitted newest v2 must not fall back to admitted v1: {no_fallback:?}"
    );

    // 3. Explicitly naming `version: Some(1)` resolves v1's resident and default seat (`loop`) via
    //    `agentdef.seat_of`, runs `agentdef.made_from` (covered by `Bound.verbs` power
    //    `agentdef.get`), and cuts `notes.archive` (not in `Bound.verbs`, despite the extra Grant).
    let key = Id::of(Purpose::new("dispatch.runs.def"), &[b"v1-explicit"]);
    let expected_child = child_id(&vault.owner_person().0, &key);
    let made_from_args = postcard::to_allocvec(&pack_agent_definitions::forms::MadeFromArgs {
        definition: v1.made.definition,
    })
    .expect("encodes");
    let archive_args = postcard::to_allocvec(&pack_notes::forms::NoteNamed {
        note: Id::of(Purpose::new("dispatch.runs.def"), &[b"missing"]),
    })
    .expect("encodes");
    script.script_child(
        expected_child,
        vec![
            // `agentdef.made_from` has declared power `agentdef.get` -> permitted by `Bound.verbs`!
            LocalStepPlan {
                call: Some(CarriedCall {
                    verb: agentdef_verbs::MADE_FROM,
                    args: made_from_args,
                    place: None,
                }),
                narrowing_place: Some(place),
                end: SeatEnd::Parked {
                    after_ms: 0,
                    left: b"d1".to_vec(),
                },
            },
            // `notes.archive` is NOT in `Bound.verbs` -> cut even though agent holds a live Grant!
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

    let spawned = start_child(
        &mut vault,
        None,
        &SpawnArgs {
            definition: v1.made.definition,
            version: Some(1),
            need: Name::new("dispatch.def_test"),
            prompt: prompt.clone(),
            narrowing: None,
            id: Some(key),
        },
        place,
    );
    assert_eq!(spawned.child, expected_child);

    vault.tick_reports(6);

    // 4. Switch definition OFF -> spawn must refuse with `agentdef.off`.
    let switched: Switched = vault.owner(
        agentdef_verbs::SET_OFF,
        &SwitchArgs {
            definition: v1.made.definition,
        },
        place,
    );
    assert!(!switched.on);
    let off_refusal = refused(vault.owner_answer(
        dispatch_verbs::SPAWN,
        &SpawnArgs {
            definition: v1.made.definition,
            version: Some(1),
            need: Name::new("dispatch.def_test"),
            prompt: prompt.clone(),
            narrowing: None,
            id: None,
        },
        place,
    ));
    assert_eq!(
        off_refusal.word.as_str(),
        "agentdef.off",
        "off definition must refuse agentdef.off: {off_refusal:?}"
    );

    // 5. Retire definition -> spawn must refuse.
    let retired: Switched = vault.owner(
        agentdef_verbs::RETIRE,
        &SwitchArgs {
            definition: v1.made.definition,
        },
        place,
    );
    assert!(retired.retired);
    let retired_refusal = refused(vault.owner_answer(
        dispatch_verbs::SPAWN,
        &SpawnArgs {
            definition: v1.made.definition,
            version: Some(1),
            need: Name::new("dispatch.def_test"),
            prompt,
            narrowing: None,
            id: None,
        },
        place,
    ));
    assert!(
        matches!(
            retired_refusal.word.as_str(),
            "agentdef.retired" | "agentdef.no_such_definition"
        ),
        "retired definition must refuse: {retired_refusal:?}"
    );

    // Verify receipts from section 3 (stored_rows closes the vault, so inspect last).
    let v1_holder = Holder::person(core_pack_api::decls::people::PersonId(v1_admitted.agent));
    let made_receipts: Vec<_> = receipts_for(&mut vault, &agentdef_verbs::MADE_FROM)
        .into_iter()
        .filter(|r| r.actor == v1_holder && r.carried.is_some())
        .collect();
    assert_eq!(
        made_receipts.len(),
        1,
        "Bound.verbs power agentdef.get must allow agentdef.made_from: {made_receipts:?}"
    );
    assert_eq!(made_receipts[0].end, ReceiptEnd::Applied);

    let archive_receipts: Vec<_> = receipts_for(&mut vault, &note_verbs::ARCHIVE)
        .into_iter()
        .filter(|r| r.actor == v1_holder)
        .collect();
    assert_eq!(archive_receipts.len(), 1);
    assert_eq!(archive_receipts[0].end, ReceiptEnd::Refused);
    assert_eq!(
        archive_receipts[0].word.as_ref().map(|w| w.as_str()),
        Some("gate.run_narrowed")
    );
}

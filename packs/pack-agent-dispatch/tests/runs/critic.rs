//! Client contract check for `pack-critic-review` (dev-dependency only):
//! verifies exact `SpawnArgs`/`Narrowing`/`Spawned` wire bytes and published `child_id`
//! determinism, and drives a critic-shaped spawn through real `dispatch` and `loop`.

use crate::seat::*;
use core_gate::types::ReceiptEnd;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use pack_agent_dispatch::forms::{Narrowing, SpawnArgs, Spawned};
use pack_agent_dispatch::{child_id, verbs as dispatch_verbs};
use pack_agent_loop::forms::SeatEnd;
use pack_critic_review::forms as critic_forms;
use pack_critic_review::rules::spawn_key;
use pack_notes::verbs as note_verbs;
use proofs_host::done;

#[test]
fn critic_spawn_args_bytes_and_child_id_match_dispatch() {
    let p = Purpose::new("dispatch.runs.critic");
    let review = Id::of(p, &[b"review-1"]);
    let def = Id::of(p, &[b"critic-def"]);
    let prompt = core_pack_api::rows::store::RowKey::by_id(Name::new("critic.review"), review);
    let critic = critic_forms::CriticAsked {
        definition: def,
        lens: "soundness".to_string(),
        hard_check: false,
    };
    let repeat_id = spawn_key(&review, &critic);

    let critic_args = critic_forms::SpawnArgs {
        definition: def,
        version: Some(1),
        need: Name::new("critic.finding"),
        prompt: prompt.clone(),
        narrowing: Some(critic_forms::Narrowing {
            verbs: vec![pack_critic_review::verbs::FINDING_ADD],
            places: Vec::new(),
        }),
        id: Some(repeat_id),
    };
    let dispatch_args = SpawnArgs {
        definition: def,
        version: Some(1),
        need: Name::new("critic.finding"),
        prompt,
        narrowing: Some(Narrowing {
            verbs: vec![pack_critic_review::verbs::FINDING_ADD],
            places: Vec::new(),
        }),
        id: Some(repeat_id),
    };

    let critic_bytes = postcard::to_allocvec(&critic_args).expect("critic SpawnArgs encodes");
    let dispatch_bytes = postcard::to_allocvec(&dispatch_args).expect("dispatch SpawnArgs encodes");
    assert_eq!(
        critic_bytes, dispatch_bytes,
        "SpawnArgs postcard bytes must match pack-critic-review byte for byte"
    );

    let asker = Id::of(p, &[b"asker"]);
    let child = child_id(&asker, &repeat_id);
    let expected = Id::of(
        Purpose::new("dispatch.run.id"),
        &[&asker.to_stored(), &repeat_id.to_stored()],
    );
    assert_eq!(child, expected);

    let spawned_bytes = postcard::to_allocvec(&Spawned { child }).expect("Spawned encodes");
    let critic_spawned: critic_forms::Spawned =
        postcard::from_bytes(&spawned_bytes).expect("decodes as critic Spawned");
    assert_eq!(critic_spawned.child, child);
}

#[test]
fn critic_wire_form_starts_bound_child_on_real_dispatcher_and_loop_seat() {
    let script = ScriptedSeat::new();
    let mut vault = open_vault(script.clone());
    let place = home();
    let prompt = create_note(&mut vault, "Draft subject", "subject text", place);

    let (saved, admitted) = save_and_admit(
        &mut vault,
        definition_fields(
            "critic-lens-agent",
            vec![note_verbs::CREATE, powers::READ],
            Some(pack_agent_loop::PACK),
        ),
        place,
    );

    let review_id = Id::of(Purpose::new("dispatch.runs.critic"), &[b"review-live"]);
    let critic_asked = critic_forms::CriticAsked {
        definition: saved.made.definition,
        lens: "clarity".to_string(),
        hard_check: false,
    };
    let key = spawn_key(&review_id, &critic_asked);
    let expected_child = child_id(&vault.owner_person().0, &key);

    script.script_child(
        expected_child,
        vec![note_step(
            "Critic wire check note",
            "landed from critic-encoded SpawnArgs",
            place,
            SeatEnd::Ended,
        )],
    );

    // Send `pack_critic_review::forms::SpawnArgs` directly over the wire to `dispatch.spawn`,
    // with empty `narrowing.places` (must resolve to the spawn place `place`).
    let wire_args = critic_forms::SpawnArgs {
        definition: saved.made.definition,
        version: None,
        need: Name::new("critic.finding"),
        prompt,
        narrowing: Some(critic_forms::Narrowing {
            verbs: vec![note_verbs::CREATE],
            places: Vec::new(),
        }),
        id: Some(key),
    };
    let ans = vault.owner_answer(dispatch_verbs::SPAWN, &wire_args, place);
    let (bytes, _) = done(ans, &dispatch_verbs::SPAWN);
    let spawned: critic_forms::Spawned =
        postcard::from_bytes(&bytes).expect("decodes as critic Spawned");
    assert_eq!(spawned.child, expected_child);

    vault.tick_reports(4);

    assert!(stored_note_titles(&mut vault).contains(&"Critic wire check note".to_string()));
    let agent_holder = Holder::person(core_pack_api::decls::people::PersonId(admitted.agent));
    let done_receipt = receipts_for(&mut vault, &note_verbs::CREATE)
        .into_iter()
        .find(|r| r.actor == agent_holder && r.end == ReceiptEnd::Applied)
        .expect("forwarded create receipt for critic-wire child");
    assert_eq!(
        done_receipt.carried.as_ref().map(|c| &c.bridge),
        Some(&pack_agent_loop::PACK)
    );
}

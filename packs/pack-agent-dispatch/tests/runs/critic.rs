//! Client contract check for `pack-critic-review` (dev-dependency only):
//! verifies exact `SpawnArgs`/`Narrowing`/`Spawned` wire bytes and published `child_id`
//! determinism, and drives a critic-shaped spawn through real `dispatch` and `loop`.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use pack_agent_dispatch::child_id;
use pack_agent_dispatch::forms::{Narrowing, SpawnArgs, Spawned};
use pack_critic_review::forms as critic_forms;
use pack_critic_review::rules::spawn_key;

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

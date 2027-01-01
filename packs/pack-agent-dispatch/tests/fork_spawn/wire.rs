//! The published input of `dispatch.spawn`: one object in JSON, two new byte forms, and the old one as it was.

use crate::bench::{NEED, Unnamed, anchored, id};
use crate::definitions::{Patch, bytes};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::definition::ContextPatch;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{Declaration, Version};
use host_node::forms::Forms;
use pack_agent_definitions::forms::VersionRef;
use pack_agent_definitions::rules::tree::{Edit, Entry};
use pack_agent_dispatch::fork_forms::{ForkArgs, SpawnInput};
use pack_agent_dispatch::forms::{
    CareEffort, ForkSpec, HarnessWant, Narrowing, SpawnArgs, names,
};
use pack_agent_dispatch::verbs::SPAWN;
use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;
use serde_json::{Value, json};
use std::sync::LazyLock;

fn ids() -> impl Strategy<Value = Id> {
    any::<u8>().prop_map(|n| id(&n.to_string()))
}

fn versions() -> impl Strategy<Value = VersionRef> {
    (ids(), any::<u32>()).prop_map(|(definition, version)| VersionRef {
        definition,
        version,
    })
}

fn verbs() -> impl Strategy<Value = Vec<Name>> {
    vec(prop_oneof![Just(SPAWN), Just(NEED)], 0..3)
}

fn places() -> impl Strategy<Value = Vec<Place>> {
    vec(ids().prop_map(Place::whole_world), 0..3)
}

fn edits() -> impl Strategy<Value = Edit> {
    let entry = (
        any::<String>(),
        option::of(any::<String>()),
        any::<String>(),
    );
    let entry = (
        entry,
        vec(any::<String>(), 0..3),
        option::of(any::<String>()),
    );
    prop_oneof![
        (any::<String>(), any::<String>()).prop_map(|(id, text)| Edit::Replace(id, text)),
        any::<String>().prop_map(Edit::Drop),
        entry.prop_map(|((id, parent, key), labels, text)| Edit::Add(Entry {
            id,
            parent,
            key,
            labels,
            text,
        })),
    ]
}

fn patches() -> impl Strategy<Value = Patch> {
    let names = || option::of(vec(any::<String>(), 0..3));
    let base = (option::of(versions()), any::<bool>(), vec(edits(), 0..3));
    let lists = (names(), names(), option::of(verbs()), option::of(places()));
    (base, lists).prop_map(
        |((base, pin, edits), (models, connectors, verbs, places))| Patch {
            base,
            pin,
            edits,
            models,
            connectors,
            verbs,
            places,
        },
    )
}

fn narrowings() -> impl Strategy<Value = Option<Narrowing>> {
    option::of((verbs(), places()).prop_map(|(verbs, places)| Narrowing { verbs, places }))
}

fn launches() -> impl Strategy<Value = Unnamed> {
    let choice = (any::<String>(), option::of(any::<String>()));
    let rest = (ids(), narrowings(), option::of(ids()));
    (choice, option::of(patches()), rest).prop_map(
        |((kind, template), change, (prompt, narrowing, key))| {
            let prompt = RowKey::by_id(TABLE_ENTITY, prompt);
            (2, kind, template, change, NEED, prompt, narrowing, key)
        },
    )
}

/// The door's own walk over the pack's forms.
static DOOR: LazyLock<Forms> = LazyLock::new(|| {
    let core = Declaration::new(Name::new("core"), Version::new(0, 0, 0));
    let own = pack_agent_dispatch::declaration();
    Forms::of(&core, &[own], &[pack_agent_dispatch::forms])
});

/// What the door makes of a call's JSON text: the bytes that reach the Gate, or that it is not the form.
fn at_the_door(text: &Value) -> Option<Vec<u8>> {
    let read = DOOR.args(&SPAWN, &text.to_string(), None);
    read.expect("the door walked dispatch.spawn").ok()
}

/// `launch` as its one object, with no word of the byte forms in it.
fn object(launch: &Unnamed) -> Value {
    let (_, kind, template, change, need, prompt, narrowing, key) = launch;
    json!({
        "kind": kind, "template": template, "one_shot": change, "need": need,
        "prompt": prompt, "narrowing": narrowing, "id": key,
    })
}

/// The object without the fields that say nothing.
fn spoken(mut object: Value) -> Value {
    let fields = object.as_object_mut().expect("an object");
    fields.retain(|_, value| !value.is_null());
    object
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// A fork, unnamed or from a named definition, is one object with ordinary fields and the published bytes. No list
    /// and an empty list stay two things.
    #[test]
    fn a_fork_is_one_object_and_the_published_bytes(
        launch in launches(),
        anchor in option::of((ids(), option::of(any::<u32>()))),
    ) {
        let mut text = object(&launch);
        let published = match anchor {
            None => bytes(&launch),
            Some((definition, version)) => {
                text["definition"] = json!(definition);
                text["version"] = json!(version);
                anchored((definition, version), &launch)
            }
        };
        for text in [text.clone(), spoken(text.clone())] {
            prop_assert_eq!(at_the_door(&text), Some(published.clone()));
        }
        let read: SpawnInput = postcard::from_bytes(&published).expect("the published bytes");
        let shown = serde_json::to_value(&read).expect("an object");
        prop_assert_eq!(spoken(shown), spoken(text));
    }

    /// A start with a spec of the fork has byte forms of its own, 6 and 7, and the same one object; without one it is
    /// the start it was.
    #[test]
    fn a_fork_with_a_spec_has_forms_of_its_own(
        launch in launches(),
        anchor in option::of((ids(), option::of(any::<u32>()))),
        in_context in any::<bool>(),
        (attempt, task, effort) in (ids(), option::of(ids()), any::<bool>()),
    ) {
        let (_, kind, template, one_shot, need, prompt, narrowing, key) = launch.clone();
        let want = HarnessWant {
            model: Some("muse-ember-1.1".into()),
            harness: None,
            effort: effort.then_some(CareEffort::Max),
        };
        let spec = Box::new(ForkSpec::shadow_clone(attempt, task, want));
        let args = ForkArgs { kind, template, one_shot, need, prompt, narrowing, id: key };
        let context = in_context.then(|| Box::new(ContextPatch::default()));
        let mut text = object(&launch);
        text["fork_spec"] = json!(spec);
        if let Some(context) = &context {
            text["context"] = json!(context);
        }
        if let Some((definition, version)) = anchor {
            text["definition"] = json!(definition);
            text["version"] = json!(version);
        }
        let input = SpawnInput::WithSpec { anchor, args, context, spec };
        let published = bytes(&input);
        prop_assert_eq!(published[0], if anchor.is_some() { 7 } else { 6 });
        prop_assert_eq!(at_the_door(&spoken(text.clone())), Some(published.clone()));
        let read: SpawnInput = postcard::from_bytes(&published).expect("the published bytes");
        prop_assert_eq!(&read, &input);
        prop_assert_eq!(spoken(serde_json::to_value(&read).expect("an object")), spoken(text));
    }

    /// The start of a named definition keeps every byte it had, and its object.
    #[test]
    fn a_named_start_is_what_it_was(
        version in option::of(any::<u32>()),
        (definition, prompt) in (ids(), ids()),
        narrowing in narrowings(),
        key in option::of(ids()),
    ) {
        let prompt = RowKey::by_id(TABLE_ENTITY, prompt);
        let named = SpawnArgs { definition, version, need: NEED, prompt, narrowing, id: key };
        let (before, text) = (bytes(&named), json!(named));
        prop_assert_eq!(at_the_door(&text), Some(before.clone()));
        let read: SpawnInput = postcard::from_bytes(&before).expect("the old bytes");
        prop_assert_eq!(&read, &SpawnInput::Legacy(named));
        prop_assert_eq!(serde_json::to_value(&read).expect("an object"), text);
    }
}

/// What the door asks for is the need and the prompt; the kind is `solo` where none is said. A version of no
/// definition and a field of no form are not read as something else.
#[test]
fn the_door_asks_for_a_need_and_a_prompt() {
    let prompt = RowKey::by_id(TABLE_ENTITY, id("prompt"));
    let least = json!({"need": NEED, "prompt": prompt});
    let solo: Unnamed = (2, "solo".into(), None, None, NEED, prompt, None, None);
    assert_eq!(at_the_door(&least), Some(bytes(&solo)));
    let schema = DOOR.schema(&names::SPAWN).expect("a walked form");
    assert_eq!(schema["required"], json!(["need", "prompt"]));
    for (field, value) in [("version", json!(1)), ("tag", json!(2))] {
        let mut more = least.clone();
        more[field] = value;
        assert_eq!(at_the_door(&more), None, "{field}");
    }
}

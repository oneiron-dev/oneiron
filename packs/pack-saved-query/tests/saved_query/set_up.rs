//! The calls every door makes: a vault with the pack installed, people put with the core's own verb, a query put.

use core_gate::CallAnswer;
use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput};
use core_memory::contact::KIND_CONTACT;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Place, level};
use core_pack_api::rows::store::RowKey;
use pack_saved_query::forms::{EvaluateAnswer, EvaluateArgs, Matcher, PutAnswer, PutArgs, SweepArgs, Verdict, VerdictsArgs};
use pack_saved_query::{body, declaration, verbs};
use proofs_host::{Build, Vault, decode};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("savedquery.door_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// One relationship of the home world: a place inside `home()`.
pub fn nook() -> Place {
    Place { relationship: Axis::One(Id::of(TEST, &[b"a nook"])), ..home() }
}

/// A vault with the pack installed by the core's verb and one tick: no step by hand.
pub fn opened() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

pub fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
    match answer {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the act was not applied: {other:?}"),
    }
}

pub fn owner<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    owner_at(vault, verb, args, home())
}

pub fn owner_at<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T, place: Place) -> O {
    done_as(vault.owner_answer(verb, args, place))
}

/// A person (a contact of the core's own kind) with one fact, `city`, put by the Owner with the core's verb at `place`.
pub fn person_at(vault: &mut Vault, origin: &str, city: &str, place: Place) -> Id {
    person_at_level(vault, origin, city, place, level::PRIVATE)
}

/// The same, at a sensitivity level of the test's choosing.
pub fn person_at_level(vault: &mut Vault, origin: &str, city: &str, place: Place, at_level: u8) -> Id {
    let new = PutEntityInput {
        kind: KIND_CONTACT,
        origin: origin.as_bytes().to_vec(),
        label: format!("person {origin}"),
        fields: [("city".to_string(), city.to_string())].into_iter().collect(),
        level: at_level,
        written_from: Vec::new(),
    };
    // The core's put of an entity reads its place from the frame.
    let frame = ActInput { place: Some(place), args: postcard::to_allocvec(&new).expect("plain data"), ..ActInput::default() };
    let key: RowKey = done_as(vault.owner_frame(PUT_ENTITY, frame, place));
    Id::from_stored(&key.key).expect("an entity's key is its id")
}

pub fn person(vault: &mut Vault, origin: &str, city: &str) -> Id {
    person_at(vault, origin, city, home())
}

/// "Lives in Berlin", with a hard matcher that asks for a city at all.
pub const IN_BERLIN: &str = r#"{"op":"field","name":"city","cmp":"eq","value":"Berlin"}"#;
pub const HAS_A_CITY: &str = r#"{"op":"field","name":"city","cmp":"exists"}"#;

pub fn put_args(query: Option<Id>, seen_version: u64, filter: &str) -> PutArgs {
    PutArgs {
        query,
        seen_version,
        label: "people in one city".into(),
        entity_kind: KIND_CONTACT,
        filter: filter.into(),
        matcher: Matcher::Hard { expression: HAS_A_CITY.into() },
    }
}

pub fn put_query(vault: &mut Vault, filter: &str) -> PutAnswer {
    owner(vault, verbs::PUT, &put_args(None, 0, filter))
}

pub fn evaluate(vault: &mut Vault, query: Id) -> EvaluateAnswer {
    owner(vault, verbs::EVALUATE, &EvaluateArgs { query, version: 0, entity: None, after: None })
}

pub fn sweep(vault: &mut Vault, query: Id) -> EvaluateAnswer {
    owner(vault, verbs::SWEEP, &SweepArgs { query, version: 0, after: None })
}

pub fn verdicts(vault: &mut Vault, query: Id) -> Vec<Verdict> {
    owner(vault, verbs::VERDICTS, &VerdictsArgs { query, after: None, limit: 0 })
}

/// Every stored verdict row, read after a close (the vault stays closed until `reopen`).
pub fn verdict_rows(vault: &mut Vault) -> Vec<(RowKey, core_pack_api::rows::store::Row)> {
    vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_saved_query::kinds::VERDICT).collect()
}

pub fn changes(vault: &mut Vault, query: Id) -> Vec<pack_saved_query::forms::Change> {
    owner(vault, verbs::CHANGES, &pack_saved_query::forms::ChangesArgs { query, entity: None, after: None, limit: 0 })
}

pub fn entity_key(id: Id) -> RowKey {
    RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, id)
}

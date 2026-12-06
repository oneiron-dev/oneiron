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

/// The predicate of the doors' claims.
pub const TIER: Name = Name::new("tier");
pub const IS_GOLD: &str = r#"{"op":"claim","predicate":"tier","cmp":"eq","value":"gold"}"#;

fn tier_claim(subject: Id, value: &str, origin: &str) -> core_gate::core_body::part_a::memory::StateClaimInput {
    use core_pack_api::rows::memory::{EntityId, Source, Stake};
    core_gate::core_body::part_a::memory::StateClaimInput {
        kind: core_memory::shapes::KIND_CLAIM,
        subject: EntityId(subject),
        predicate: TIER,
        value: value.to_string(),
        holds: core_pack_api::rows::scope::Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
    }
}

/// A verb of the core's that reads its place from the frame, called by the Owner at `home()`.
fn owner_framed<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
    done_as(vault.owner_frame(verb, frame, home()))
}

/// The Owner states a claim about a person with the core's own verb: "tier" is `value`. The claim's key.
pub fn state_tier(vault: &mut Vault, subject: Id, value: &str) -> RowKey {
    state_tier_at_level(vault, subject, value, level::PRIVATE)
}

/// The same, at a sensitivity level of the test's choosing.
pub fn state_tier_at_level(vault: &mut Vault, subject: Id, value: &str, at_level: u8) -> RowKey {
    let claim = core_gate::core_body::part_a::memory::StateClaimInput { level: at_level, ..tier_claim(subject, value, "the first statement") };
    owner_framed(vault, core_gate::core_body::part_a::memory::STATE_CLAIM, &claim)
}

/// Four people with a claim "tier" each (the first two gold, the others silver) and the query "tier is gold".
pub fn people_with_tiers() -> (Vault, Vec<Id>, Vec<RowKey>, Id) {
    let mut vault = opened();
    let people: Vec<Id> = (0..4).map(|n| person(&mut vault, &format!("p{n}"), "Berlin")).collect();
    let claims = people.iter().enumerate().map(|(n, p)| state_tier(&mut vault, *p, if n < 2 { "gold" } else { "silver" })).collect();
    let query = put_query(&mut vault, IS_GOLD).query;
    (vault, people, claims, query)
}

/// The Owner replaces the claim at `old` with a new value, with the core's own verb. The new claim's key.
pub fn replace_tier(vault: &mut Vault, old: &RowKey, subject: Id, value: &str) -> RowKey {
    replace_tier_at_level(vault, old, subject, value, level::PRIVATE)
}

/// The same, the new claim at a sensitivity level of the test's choosing.
pub fn replace_tier_at_level(vault: &mut Vault, old: &RowKey, subject: Id, value: &str, at_level: u8) -> RowKey {
    replace_tier_as(vault, old, subject, value, at_level, "the second statement")
}

/// The same, with the new claim's origin of the test's choosing (another origin is another claim).
pub fn replace_tier_as(vault: &mut Vault, old: &RowKey, subject: Id, value: &str, at_level: u8, origin: &str) -> RowKey {
    let (_, old) = core_pack_api::rows::memory::claim_of_key(old).expect("a claim's key");
    let claim = core_gate::core_body::part_a::memory::StateClaimInput { level: at_level, ..tier_claim(subject, value, origin) };
    let input = core_gate::core_body::part_a::memory::SupersedeClaimInput { old, claim };
    owner_framed(vault, core_gate::core_body::part_a::memory::SUPERSEDE_CLAIM, &input)
}

/// The Owner states a claim "tier" with every part of the test's choosing: its level, its origin (another origin is
/// another claim), its place, and the moment until which it holds (`None`: always).
pub fn state_tier_as(vault: &mut Vault, subject: Id, value: &str, at_level: u8, origin: &str, place: Place, until: Option<u64>) -> RowKey {
    use core_pack_api::rows::scope::{Moment, Window};
    let holds = Window { from: None, until: until.map(Moment) };
    let claim = core_gate::core_body::part_a::memory::StateClaimInput { level: at_level, holds, ..tier_claim(subject, value, origin) };
    let frame = ActInput { place: Some(place), args: postcard::to_allocvec(&claim).expect("plain data"), ..ActInput::default() };
    done_as(vault.owner_frame(core_gate::core_body::part_a::memory::STATE_CLAIM, frame, place))
}

/// The Owner deletes a person with the core's own verb (a delete, not an erase).
pub fn delete_person(vault: &mut Vault, person: Id) {
    delete_row(vault, &entity_key(person));
}

/// The Owner deletes a row of Memory's with the core's own verb (a delete, not an erase).
pub fn delete_row(vault: &mut Vault, row: &RowKey) {
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(row).expect("plain data"), ..ActInput::default() };
    match vault.owner_frame(core_gate::core_body::part_a::memory::DELETE, frame, home()) {
        CallAnswer::Done { .. } => {}
        other => panic!("the Owner's delete was not applied: {other:?}"),
    }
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

/// What a second reader is told of a query by her own calls: her changes, and her health's members and changes.
pub fn told(vault: &mut Vault, reader: &proofs_host::LetIn, query: Id) -> (Vec<pack_saved_query::forms::Change>, u32, u32) {
    let hers: Vec<pack_saved_query::forms::Change> = done_as(vault.call_as(&reader.key, verbs::CHANGES, &pack_saved_query::forms::ChangesArgs { query, entity: None, after: None, limit: 0 }, home()));
    let health: pack_saved_query::forms::Health = done_as(vault.call_as(&reader.key, verbs::HEALTH, &pack_saved_query::forms::QueryRef { query }, home()));
    (hers, health.members, health.changes)
}

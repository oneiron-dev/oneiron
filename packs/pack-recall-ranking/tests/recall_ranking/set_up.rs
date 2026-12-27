//! The calls every door makes: a vault with the pack installed, records put with the core's own verb, an ask.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::types::CallAnswer;
use core_pack_api::{ActInput, Answer};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::RowKey;
use core_secret::KeyHandle;
use pack_recall_ranking::forms::{AskArgs, Reply, Step, StepArgs, StoredVector};
use pack_recall_ranking::{body, declaration, verbs};
use proofs_host::{Build, Steered, Steps, Vault, decode, done};

const TEST: Purpose = Purpose::new("recall.door_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// A second world: the Owner reaches it, a member let in at `home()` does not.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// A vault with the pack installed by the core's verb and one tick: no step by hand.
pub fn opened() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// [`opened`] with the laboratory's pack of linked entities beside it (`proofs_host::linking_pack`).
pub fn opened_with_links() -> Vault {
    let (links, their_body) = proofs_host::linking_pack::linking();
    let build = Build::default().with_pack(declaration(), body());
    let mut vault = Vault::open(build.with_pack(links.clone(), their_body));
    vault.install(&declaration());
    vault.install(&links);
    vault
}

/// [`opened_with_links`] where a step of the test's may answer a call in place of either pack's body.
pub fn opened_with_links_behind(steps: &Steps) -> Vault {
    let (links, their_body) = proofs_host::linking_pack::linking();
    let build = Build::default()
        .with_pack(declaration(), Steered::new(body(), steps.clone()))
        .with_pack(links.clone(), Steered::new(their_body, steps.clone()));
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&links);
    vault
}

/// A record of Memory's own indexed kind, put by the Owner with the core's own verb at `place`, its id made from
/// `origin` (never from its text). Its key.
pub fn record_at(vault: &mut Vault, origin: &str, text: &str, place: Place) -> RowKey {
    put_record(vault, origin, text, place, None)
}

/// [`record`] that says when what it tells of occurred.
pub fn record_that_occurred(vault: &mut Vault, origin: &str, text: &str, at: Moment) -> RowKey {
    put_record(vault, origin, text, home(), Some(at))
}

fn put_record(
    vault: &mut Vault,
    origin: &str,
    text: &str,
    place: Place,
    occurred: Option<Moment>,
) -> RowKey {
    let new = PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
        occurred,
    };
    let frame = ActInput { place: Some(place), args: postcard::to_allocvec(&new).expect("plain data"), ..ActInput::default() };
    decode(&done(vault.call(None, PUT_RECORD, frame, place), &PUT_RECORD).0)
}

pub fn record(vault: &mut Vault, origin: &str, text: &str) -> RowKey {
    record_at(vault, origin, text, home())
}

/// `recall.ask` by the Owner (`None`) or a person on the device, at `home()`: the Gate's answer as it is.
pub fn ask_answer(vault: &mut Vault, who: Option<KeyHandle>, args: &AskArgs, place: Place) -> CallAnswer {
    let frame = ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
    vault.call(who, verbs::ASK, frame, place)
}

/// A `recall.ask` at `home()` that is done: decodes and returns [`Reply`] only (discards the receipt; use
/// [`ask_answer`] to check the receipt word).
pub fn ask_by(vault: &mut Vault, who: Option<KeyHandle>, args: &AskArgs) -> Reply {
    match ask_answer(vault, who, args, home()) {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the ask was not answered: {other:?}"),
    }
}

pub fn ask(vault: &mut Vault, args: &AskArgs) -> Reply {
    ask_by(vault, None, args)
}

/// A `recall.step` by the Owner at `home()` that is done: its reply.
pub fn step(vault: &mut Vault, handle: Option<Vec<u8>>, step: Step) -> Reply {
    let args = postcard::to_allocvec(&StepArgs { handle, step }).expect("plain data");
    let frame = ActInput {
        place: Some(home()),
        args,
        ..ActInput::default()
    };
    decode(&done(vault.call(None, verbs::STEP, frame, home()), &verbs::STEP).0)
}

/// A question at light effort, with no window (the effort adds its anchor of now).
pub fn light(question: &str) -> AskArgs {
    AskArgs { question: question.into(), effort: Some("light".into()), ..AskArgs::default() }
}

/// [`light`] by a plan of one round: this leg, and what it finds is the answer.
pub fn by_leg(question: &str, leg: serde_json::Value) -> AskArgs {
    let process = serde_json::json!({ "Fixed": { "operations": [], "next": "Return" } });
    let rounds = serde_json::json!([{ "gather": [leg], "process": process }]);
    let plan = serde_json::json!({ "Written": { "name": "mine", "rounds": rounds } });
    AskArgs {
        plan: Some(serde_json::from_value(plan).expect("a plan reads")),
        ..light(question)
    }
}

/// The step that opens the row at `key` whole.
pub fn expand(key: &RowKey) -> Step {
    let id = core_pack_api::base::hex::encode(&key.key);
    Step::Expand {
        reference: format!("{}/{id}", key.table),
    }
}

/// `vector` in the one space of the vectors here.
pub fn embedded(vector: [f32; 2]) -> StoredVector {
    StoredVector {
        vector: vector.to_vec(),
        space: Id::of(TEST, &[b"an embedder's space"]),
    }
}

/// A node of the laboratory's pack, put by the Owner (`None`) or a person on the device at this place and level, and with
/// it `kept` as the vector the vault keeps of its label: no embedder is bound here, so no tick makes one. Its key.
pub fn node_with_vector(
    vault: &mut Vault,
    steps: &Steps,
    who: Option<KeyHandle>,
    (origin, label): (&str, &str),
    (place, level): (Place, u8),
    kept: &StoredVector,
) -> RowKey {
    use core_memory::index::{self, IndexedRow, TABLE_VECTOR, VectorEntry};
    use core_pack_api::rows::memory::{NewEntity, TABLE_ENTITY, WriteContext};
    use proofs_host::linking_pack::{KIND_NODE, PUT, linking};
    let new = NewEntity {
        origin: origin.into(),
        place,
        label: label.into(),
        fields: Default::default(),
        level,
        document: None,
        source: Source::UserStated,
        written_from: Vec::new(),
    };
    let StoredVector { vector, space } = kept.clone();
    steps.next(PUT, move |call| {
        let memory = call.core.memory();
        let by = WriteContext {
            writer: memory.writer().expect("the act has a proved writer"),
            at: call.cx.at,
        };
        let mut kinds = linking().0.kinds.into_iter();
        let kind = kinds.find(|kind| kind.name == KIND_NODE).expect("the pack declares it");
        let text = index::text_fingerprint(&new.label);
        let (id, batch) = memory.put_entity(call.view, &kind, &by, new)?;
        let row = RowKey::by_id(TABLE_ENTITY, id.0);
        let of = IndexedRow {
            row: row.clone(),
            place,
            written: by.at,
            level,
            sources: Vec::new(),
        };
        let entry = VectorEntry {
            of,
            vector,
            text,
            space,
        };
        let key = index::vector_key(&index::encode_row_key(&row));
        let vector = core_memory::stored::draft(key, TABLE_VECTOR, place, &entry);
        Ok(Answer {
            output: postcard::to_allocvec(&row).expect("plain data"),
            batch: batch.put(vector),
            ..Answer::default()
        })
    });
    vault.done_by(who, PUT, &(), place)
}

/// A person (a contact of the core's own kind) put by the Owner with the core's own verb: its entity id.
pub fn person(vault: &mut Vault, origin: &str) -> Id {
    use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput};
    let new = PutEntityInput { kind: core_memory::contact::KIND_CONTACT, origin: origin.as_bytes().to_vec(), label: format!("person {origin}"), fields: Default::default(), level: level::PRIVATE, written_from: Vec::new() };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&new).expect("plain data"), ..ActInput::default() };
    let key: RowKey = decode(&done(vault.call(None, PUT_ENTITY, frame, home()), &PUT_ENTITY).0);
    Id::from_stored(&key.key).expect("an entity's key is its id")
}

/// A claim about `subject` that names no time it holds, stated by the Owner with the core's own verb: its key.
pub fn claim(vault: &mut Vault, subject: Id, predicate: &'static str, value: &str, origin: &str) -> RowKey {
    claim_that_holds(vault, subject, predicate, value, origin, Window::ALWAYS)
}

/// [`claim`] that says it holds in the window `holds`.
pub fn claim_that_holds(
    vault: &mut Vault,
    subject: Id,
    predicate: &'static str,
    value: &str,
    origin: &str,
    holds: Window,
) -> RowKey {
    claim_at(vault, home(), subject, predicate, value, origin, holds)
}

/// [`claim_that_holds`] stated at `place`.
pub fn claim_at(
    vault: &mut Vault,
    place: Place,
    subject: Id,
    predicate: &'static str,
    value: &str,
    origin: &str,
    holds: Window,
) -> RowKey {
    use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
    use core_pack_api::rows::memory::{EntityId, Stake};
    let new = StateClaimInput {
        kind: core_memory::shapes::KIND_CLAIM,
        subject: EntityId(subject),
        predicate: core_pack_api::base::register::Name::new(predicate),
        value: value.into(),
        holds,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
    };
    let args = postcard::to_allocvec(&new).expect("plain data");
    let frame = ActInput {
        place: Some(place),
        args,
        ..ActInput::default()
    };
    decode(&done(vault.call(None, STATE_CLAIM, frame, place), &STATE_CLAIM).0)
}

/// The claim at `old` replaced by a new one with the core's own verb: the new claim's key.
pub fn supersede(vault: &mut Vault, subject: Id, old: &RowKey, predicate: &'static str, value: &str, origin: &str) -> RowKey {
    use core_gate::core_body::part_a::memory::{SUPERSEDE_CLAIM, StateClaimInput, SupersedeClaimInput};
    use core_pack_api::rows::memory::{EntityId, Stake, claim_of_key};
    let (_, old) = claim_of_key(old).expect("a claim's key");
    let claim = StateClaimInput {
        kind: core_memory::shapes::KIND_CLAIM,
        subject: EntityId(subject),
        predicate: core_pack_api::base::register::Name::new(predicate),
        value: value.into(),
        holds: core_pack_api::rows::scope::Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
    };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&SupersedeClaimInput { old, claim }).expect("plain data"), ..ActInput::default() };
    decode(&done(vault.call(None, SUPERSEDE_CLAIM, frame, home()), &SUPERSEDE_CLAIM).0)
}

/// The claim at `key` withdrawn with the core's own verb.
pub fn withdraw(vault: &mut Vault, key: &RowKey) {
    use core_gate::core_body::part_a::memory::{ClaimRef, WITHDRAW_CLAIM};
    let (subject, id) = core_pack_api::rows::memory::claim_of_key(key).expect("a claim's key");
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&ClaimRef { subject, id }).expect("plain data"), ..ActInput::default() };
    done(vault.call(None, WITHDRAW_CLAIM, frame, home()), &WITHDRAW_CLAIM);
}

/// A record written from `source`, put by the Owner with the core's own verb: its key.
pub fn derived(vault: &mut Vault, origin: &str, text: &str, source: &RowKey) -> RowKey {
    let new = PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: Default::default(),
        source: Source::Inferred,
        level: level::PRIVATE,
        written_from: vec![source.clone()],
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&new).expect("plain data"), ..ActInput::default() };
    decode(&done(vault.call(None, PUT_RECORD, frame, home()), &PUT_RECORD).0)
}

/// `recall.capture.runs` set on by the Owner (it is off by default until `recall.prune` exists).
pub fn capture_runs(vault: &mut Vault) {
    proofs_host::done(vault.set(None, pack_recall_ranking::keys::CAPTURE_RUNS, core_pack_api::decls::setting::Value::Bool(true)), &core_gate::core_body::part_a::setting::SET);
}

use crate::memory::{claim_input, entity, record_input};
use core_gate::core_body::part_a::memory::{PUT_ENTITY, PUT_RECORD};
use core_gate::types::CallAnswer;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::rows::memory::{EntityId, Source};
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::RowKey;
use core_secret::KeyHandle;
use pack_recall_ranking::forms::{
    ArmAsked, AskArgs, Clock, Cut, CutWhy, OutcomePutArgs, PlanSaveArgs, PlanSaved, Reply,
    StatsArgs, Step, StepArgs, StoredVector, TimeWindow, VersionNamed,
};
use pack_recall_ranking::plan::{LegMade, Plan, PlanRan};
use pack_recall_ranking::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Steered, Steps, Vault, decode, done, openings::at};
use serde_json::{Value, json};

pub const TODAY: u64 = 1_797_984_000_000;
pub const DAY: u64 = 86_400_000;
const TEST: Purpose = Purpose::new("recall.door_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

pub fn recall_build() -> Build {
    Build::default().with_pack(declaration(), body())
}

pub fn installed(build: Build) -> Vault {
    let packs = build.compiled.clone();
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    vault
}

pub fn opened() -> Vault {
    installed(recall_build())
}

pub fn timed_vault() -> Vault {
    installed(recall_build().opening_with(|o| {
        o.ports.steady = Some(std::sync::Arc::new(proofs_host::MillisecondALook::default()));
    }))
}

pub fn opened_with_links() -> Vault {
    let (links, their_body) = proofs_host::linking_pack::linking();
    installed(recall_build().with_pack(links, their_body))
}

pub fn return_walk(steps: &Steps, found: &impl serde::Serialize) {
    let output = postcard::to_allocvec(found).unwrap();
    steps.next(proofs_host::linking_pack::WALK, move |_| {
        Ok(Answer {
            output,
            ..Answer::default()
        })
    });
}

pub fn node_path<const N: usize>(vault: &mut Vault, entries: [(&str, &str); N]) -> [RowKey; N] {
    use proofs_host::linking_pack::{link, node};
    let rows = entries.map(|(origin, label)| node(vault, origin, label, home()));
    for ends in rows.windows(2) {
        link(vault, &ends[0], &ends[1], home());
    }
    rows
}

pub fn opened_with_links_behind(steps: &Steps) -> Vault {
    let (links, their_body) = proofs_host::linking_pack::linking();
    let build = Build::default()
        .with_pack(declaration(), Steered::new(body(), steps.clone()))
        .with_pack(links, Steered::new(their_body, steps.clone()));
    installed(build)
}

// Fingerprint order fixes the tail positions. Every row needs real word postings.
pub fn indexed_records(
    vault: &mut Vault,
    count: u32,
    text: impl Fn(usize) -> &'static str,
) -> Vec<RowKey> {
    use core_memory::index::{IndexDoc, Upkeep};
    use core_memory::shapes::KIND_RECORD;
    use core_memory::{record_id, record_key};
    use core_pack_api::rows::memory::{RecordBody, Writer, WriterClass};
    use core_pack_api::rows::store::{Batch, Change, Draft, Indexed, Stamp};
    use proofs_host::models;
    let mut keys: Vec<_> = (0..count)
        .map(|i| record_key(record_id(&KIND_RECORD, &i.to_be_bytes())))
        .collect();
    keys.sort_unstable();
    let stamp = Stamp {
        who: vault.owner_person().0,
        when: Moment(vault.now()),
        ..models::stamp("recall scope")
    };
    let place = home();
    let indexed = Indexed {
        words: true,
        ..Default::default()
    };
    vault.close();
    {
        let (store, mut writer) = vault.machine.closed_store_with_writer();
        for start in (0..keys.len()).step_by(4096) {
            let view = store.snapshot();
            let mut index = Upkeep::new(&view);
            let mut batch = Batch::new();
            for (i, key) in keys.iter().enumerate().skip(start).take(4096) {
                let record = RecordBody {
                    text: text(i).into(),
                    fields: Default::default(),
                    writer: Writer {
                        id: stamp.who,
                        class: WriterClass::Human,
                    },
                    source: Source::UserStated,
                    level: level::PRIVATE,
                    occurred: None,
                };
                batch = batch.put(Draft::of(key.clone(), KIND_RECORD, place, &record));
                let mut doc = IndexDoc::new(key.clone(), place, stamp.when, record.level);
                doc.text = Some(record.text);
                index.index(&doc, &indexed);
            }
            writer
                .apply(Change::from_batch(batch.and(index.finish()), &stamp))
                .unwrap();
        }
    }
    vault.reopen();
    keys
}

pub fn record_at(vault: &mut Vault, origin: &str, text: &str, place: Place) -> RowKey {
    vault.owner_at(PUT_RECORD, &record_input(origin, text), place)
}

pub fn record_that_occurred(vault: &mut Vault, origin: &str, text: &str, at: Moment) -> RowKey {
    let mut input = record_input(origin, text);
    input.occurred = Some(at);
    vault.owner_at(PUT_RECORD, &input, home())
}

pub fn derived(vault: &mut Vault, origin: &str, text: &str, source: &RowKey) -> RowKey {
    let mut input = record_input(origin, text);
    input.source = Source::Inferred;
    input.written_from.push(source.clone());
    vault.owner_at(PUT_RECORD, &input, home())
}

pub fn record(vault: &mut Vault, origin: &str, text: &str) -> RowKey {
    record_at(vault, origin, text, home())
}

pub fn ask_answer(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    args: &AskArgs,
    place: Place,
) -> CallAnswer {
    vault.call(who, verbs::ASK, at(place, args), place)
}

pub fn at_home<T: serde::Serialize, O: serde::de::DeserializeOwned>(
    v: &mut Vault,
    who: Option<KeyHandle>,
    verb: Name,
    args: &T,
) -> O {
    let answer = v.call(who, verb.clone(), at(home(), args), home());
    decode(&done(answer, &verb).0)
}

pub fn ask_by(vault: &mut Vault, who: Option<KeyHandle>, args: &AskArgs) -> Reply {
    at_home(vault, who, verbs::ASK, args)
}

pub fn ask(vault: &mut Vault, args: &AskArgs) -> Reply {
    vault.owner_at(verbs::ASK, args, home())
}

pub fn step(vault: &mut Vault, handle: Option<Vec<u8>>, step: Step) -> Reply {
    vault.owner_at(verbs::STEP, &StepArgs { handle, step }, home())
}

pub fn light(question: &str) -> AskArgs {
    AskArgs {
        question: question.into(),
        effort: Some("light".into()),
        ..AskArgs::default()
    }
}

/// An ask with some field changed, the rest as the ask it starts from says.
pub trait Changed: Sized {
    fn with(mut self, change: impl FnOnce(&mut Self)) -> Self {
        change(&mut self);
        self
    }
}
impl Changed for AskArgs {}
impl Changed for ArmAsked {}
impl Changed for OutcomePutArgs {}
impl Changed for StatsArgs {}

pub fn by_leg(question: &str, leg: serde_json::Value) -> AskArgs {
    let rounds = once(json!([leg]), json!([]));
    by(question, rounds).with(|q| q.effort = Some("light".into()))
}

pub fn expand(key: &RowKey) -> Step {
    let id = core_pack_api::base::hex::encode(&key.key);
    Step::Expand {
        reference: format!("{}/{id}", key.table),
    }
}

pub fn embedded(vector: [f32; 2]) -> StoredVector {
    StoredVector {
        vector: vector.to_vec(),
        space: Id::of(TEST, &[b"an embedder's space"]),
    }
}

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
        let kind = kinds
            .find(|kind| kind.name == KIND_NODE)
            .expect("the pack declares it");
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

pub fn person(vault: &mut Vault, origin: &str) -> Id {
    let new = entity(
        core_memory::contact::KIND_CONTACT,
        origin,
        format!("person {origin}"),
    );
    let key: RowKey = vault.owner_at(PUT_ENTITY, &new, home());
    Id::from_stored(&key.key).expect("an entity's key is its id")
}

pub fn claim(
    vault: &mut Vault,
    subject: Id,
    predicate: &'static str,
    value: &str,
    origin: &str,
) -> RowKey {
    claim_that_holds(vault, subject, predicate, value, origin, Window::ALWAYS)
}

pub fn claim_that_holds(
    vault: &mut Vault,
    subject: Id,
    predicate: &'static str,
    value: &str,
    origin: &str,
    holds: Window,
) -> RowKey {
    use core_gate::core_body::part_a::memory::STATE_CLAIM;
    let mut input = claim_input(subject, predicate, value, origin);
    input.holds = holds;
    vault.owner_at(STATE_CLAIM, &input, home())
}

pub fn supersede(
    vault: &mut Vault,
    subject: Id,
    old: &RowKey,
    predicate: &'static str,
    value: &str,
    origin: &str,
) -> RowKey {
    use core_gate::core_body::part_a::memory::{SUPERSEDE_CLAIM, SupersedeClaimInput};
    let (_, old) = core_pack_api::rows::memory::claim_of_key(old).expect("a claim's key");
    let claim = claim_input(subject, predicate, value, origin);
    vault.owner_at(SUPERSEDE_CLAIM, &SupersedeClaimInput { old, claim }, home())
}

pub fn withdraw(vault: &mut Vault, key: &RowKey) {
    use core_gate::core_body::part_a::memory::{ClaimRef, WITHDRAW_CLAIM};
    let (subject, id) = core_pack_api::rows::memory::claim_of_key(key).expect("a claim's key");
    done(
        vault.call_at(None, WITHDRAW_CLAIM, &ClaimRef { subject, id }, home()),
        &WITHDRAW_CLAIM,
    );
}

pub fn set(vault: &mut Vault, key: Name, value: Setting) {
    use core_gate::core_body::part_a::setting::SET;
    done(vault.set(None, key, value), &SET);
}

pub fn capture_runs(vault: &mut Vault) {
    use core_pack_api::decls::setting::Value;
    set(
        vault,
        pack_recall_ranking::keys::CAPTURE_RUNS,
        Value::Bool(true),
    );
}

pub fn between(from_ms: Option<u64>, until_ms: Option<u64>, clock: Clock) -> TimeWindow {
    TimeWindow {
        from_ms,
        until_ms,
        clock,
    }
}

pub fn cut_of(key: RowKey, why: CutWhy) -> Cut {
    Cut { key, why }
}

pub fn served(reply: &Reply) -> Vec<&RowKey> {
    reply.rows.iter().map(|r| &r.key).collect()
}

pub fn made(round: u32, leg: &str, hits: u32) -> LegMade {
    LegMade {
        round,
        leg: leg.into(),
        hits,
    }
}

pub fn ran(reply: &Reply) -> &PlanRan {
    reply.plan.as_ref().expect("expected plan details")
}

pub fn effort_plan(effort: &str, entry: impl Into<String>) -> Setting {
    Setting::Map([(effort.into(), Setting::Text(entry.into()))].into())
}

// A saved plan or a measured question must stay out of every route into a result.
pub fn candidate_probes(question: &str, rows: u32, since: u64, kinds: Vec<Name>) -> [AskArgs; 3] {
    let mut plain = light(question);
    plain.rows = Some(rows);
    let mut by_time = plain.clone();
    by_time.window = Some(between(Some(since), Some(TODAY + DAY), Clock::Learned));
    let by_kind = plain.clone().with(|q| q.kinds = kinds);
    [plain, by_time, by_kind]
}

pub fn read_words() -> Value {
    json!({ "read": "recall.arm.words" })
}

pub fn words_plan(name: &str, rows: u32) -> Plan {
    let operation = json!({"Cut":{"rows":rows}});
    let rounds = once(json!([read_words()]), json!([operation]));
    serde_json::from_value(json!({"name":name,"rounds":rounds})).unwrap()
}

pub fn save_plan(
    v: &mut Vault,
    who: Option<LetIn>,
    id: Option<Id>,
    plan: Plan,
    at: Place,
) -> VersionNamed {
    let args = PlanSaveArgs { id, plan };
    let result = v.call_at(who, verbs::PLAN_SAVE, &args, at);
    decode::<PlanSaved>(&done(result, &verbs::PLAN_SAVE).0).saved
}

pub fn program_vault(build: Build) -> Vault {
    use host_node::{forms::Forms, program::fenced_runner_with_forms};
    installed(build.opening_with(|opening| {
        let core = core_gate::tables::core_decl().unwrap();
        let forms = Forms::of(
            &core,
            &opening.compiled,
            &[pack_recall_ranking::forms, pack_code_mode::forms],
        );
        opening.ports.runner = fenced_runner_with_forms(std::sync::Arc::new(forms));
    }))
}

pub fn put_turn(
    vault: &mut Vault,
    origin: impl AsRef<[u8]>,
    text: &str,
    fields: &[(&str, &str)],
    place: Place,
) -> RowKey {
    let mut input = record_input(origin, text);
    input.fields = fields.iter().map(|&(k, v)| (k.into(), v.into())).collect();
    vault.owner_at(PUT_RECORD, &input, place)
}

pub fn medium(question: &str) -> AskArgs {
    light(question).with(|q| q.effort = Some("medium".into()))
}

pub fn asked_by(question: &str, plan: Value) -> AskArgs {
    medium(question).with(|q| q.plan = Some(serde_json::from_value(plan).unwrap()))
}

pub fn by(question: &str, rounds: Value) -> AskArgs {
    asked_by(
        question,
        json!({"Written": {"name": "mine", "rounds": rounds}}),
    )
}

pub fn round(gather: Value, operations: Value, next: Value) -> Value {
    json!({"gather":gather,"process":{"Fixed":{"operations":operations,"next":next}}})
}

pub fn once(gather: Value, operations: Value) -> Value {
    json!([round(gather, operations, json!("Return"))])
}

pub fn single(question: &str, leg: Value, process: Value) -> AskArgs {
    by(question, json!([{"gather":[leg],"process":process}]))
}

pub fn task() -> (Vault, RowKey, EntityId) {
    let build = recall_build().with_pack(pack_tasks::declaration(), pack_tasks::body());
    let mut vault = installed(build);
    let task = entity(pack_tasks::kinds::TASK, "survey", "Survey");
    let key: RowKey = vault.owner_at(PUT_ENTITY, &task, home());
    let entity = EntityId(Id::from_stored(&key.key).unwrap());
    (vault, key, entity)
}

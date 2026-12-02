//! Sentence 8, the pack's half: the pack does not wait on a reading. Three rows with no saved tags, the second
//! reading held: the first row's candidates are answered, one ask stands, no third reading starts. A stand-in core
//! (the base host cannot hold the second of three readings alone); each call names the rows of its request.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{Filter, Found, MemoryCalls, NewRecord, Query, RecordBody, RecordId, Seen, Source, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, Stamp, View};
use core_pack_api::{ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall};
use pack_claim_extraction::forms::{CandidatesAsked, CandidatesFound, LeftOutWhy, SourceAt, UnreadWhy};
use pack_claim_extraction::verbs;
use pack_model_routing::forms::{CallAnswered, Finish, Locality, Part, ServedBy};
use std::cell::RefCell;
use std::collections::BTreeMap;

const WORDS: &str = "Ingrid moved the heron survey to Tuesday because the marsh flooded.";
const REPLY: &str = r#"{"candidates":[{"subject":"new:P1","predicate":"moved","value":"the heron survey","confidence":0.7,"evidence_refs":[{"source":"S1","quote":"Ingrid moved the heron survey"}],"prospective_queries":[]}],"persons":[{"id":"new:P1","name":"Ingrid","evidence_turn_refs":["S1"]}]}"#;

fn id(s: &str) -> Id {
    Id::of(Purpose::new("extract.test"), &[s.as_bytes()])
}

fn place() -> Place {
    super::gate::home()
}

/// Three notes an agent wrote, with no saved tags.
struct Notes(BTreeMap<RowKey, Row>);

impl View for Notes {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }
    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        Vec::new()
    }
    fn seq(&self) -> u64 {
        0
    }
}

struct NoMemory;

impl MemoryCalls for NoMemory {
    fn put_record(&self, _: &dyn View, _: &KindDecl, _: &WriteContext, _: NewRecord) -> Result<(RecordId, Batch), Refusal> {
        Err(Refusal::new(Name::new("extract.test"), "no Memory"))
    }
    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        Err(Refusal::new(Name::new("extract.test"), "no Memory"))
    }
    fn read_row(&self, _: &dyn View, _: &RowKey) -> Option<Row> {
        None
    }
    fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
        Vec::new()
    }
    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        Vec::new()
    }
}

/// The core as the model's verb meets it: the reading numbered `held_at` (from 1) is held (its ask stands), every
/// other one served with `reply`.
struct ModelStandIn {
    reply: &'static str,
    held_at: usize,
    readings: RefCell<Vec<Vec<RowKey>>>,
}

impl CoreCalls for ModelStandIn {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        if verb != &Name::new("model.generate.unkept") {
            return InnerCall::Refused(Refusal::new(Name::new("extract.test"), "not here"));
        }
        let frame: ActInput = postcard::from_bytes(input).expect("a frame");
        self.readings.borrow_mut().push(frame.binds);
        if self.readings.borrow().len() == self.held_at {
            return InnerCall::Held(HeldAct(id("the held reading")));
        }
        let served = ServedBy { offer: "offer".into(), model: "m".into(), locality: Locality::ThirdParty, passed_over: Vec::new(), cost: None, attempt: id("attempt"), model_answered: None };
        let answered = CallAnswered { parts: vec![Part::Text { text: self.reply.into(), signature: None }], finish: Finish::Stop, usage: None, served, partial: None };
        InnerCall::Done(postcard::to_allocvec(&answered).expect("plain"))
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        panic!("the pack calls no port")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        panic!("the pack stages no bytes")
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        panic!("the pack reads no bytes")
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &NoMemory
    }
}

fn notes(names: &[&str]) -> (Notes, Vec<SourceAt>) {
    let agent = Writer { id: id("scout"), class: WriterClass::Agent };
    let stamp = Stamp { who: agent.id, when: Moment(10), basis: id("act"), machine: id("machine") };
    let note = |n: &&str| {
        let body = RecordBody { text: WORDS.into(), fields: BTreeMap::new(), writer: agent, source: Source::Generated, level: 0 };
        (record_key(RecordId(id(n))), Row::new(Name::new("notes.note"), place(), stamp, postcard::to_allocvec(&body).expect("plain")))
    };
    let notes = Notes(names.iter().map(note).collect());
    let sources = names.iter().map(|n| record_key(RecordId(id(n)))).map(|key| SourceAt { version: notes.0[&key].version(), key }).collect();
    (notes, sources)
}

/// `extract.candidates` over `sources` as the Owner, through the pack's body and the stand-in core.
fn read(notes: &Notes, sources: &[SourceAt], core: &ModelStandIn) -> (core_pack_api::Answer, CandidatesFound) {
    let who = Holder::person(id("owner"));
    let cx = ActContext { actor: who, for_whom: who, place: place(), settings: Default::default(), at: Moment(100), act: id("act"), scope: ScopeValue::nothing(id("owner"), Moment(100)) };
    let input = ActInput { args: postcard::to_allocvec(&CandidatesAsked { sources: sources.to_vec() }).expect("plain"), ..ActInput::default() }.encode();
    let answer = pack_claim_extraction::body().call(&verbs::CANDIDATES, &cx, notes, &input, core).expect("answered");
    let found = postcard::from_bytes(&answer.output).expect("the answer's form");
    (answer, found)
}

#[test]
fn a_held_reading_stops_the_calls_readings_and_the_rows_read_before_it_keep_their_candidates() {
    let (notes, sources) = notes(&["n1", "n2", "n3"]);
    let core = ModelStandIn { reply: REPLY, held_at: 2, readings: RefCell::default() };
    let (answer, found) = read(&notes, &sources, &core);
    assert!(answer.waits_on.is_none(), "the act does not wait on the held reading");
    assert_eq!(found.candidates.iter().map(|c| c.source.key.clone()).collect::<Vec<_>>(), vec![sources[0].key.clone()], "the first row's candidate is answered: {found:?}");
    assert_eq!(found.unread.iter().map(|u| (u.source.key.clone(), u.why)).collect::<Vec<_>>(), vec![(sources[1].key.clone(), UnreadWhy::NotRead), (sources[2].key.clone(), UnreadWhy::NotRead)]);
    let readings = core.readings.borrow();
    assert_eq!(readings.len(), 2, "one reading served, one held (its ask stands), no third started");
    // Each call names the row whose words go into its request, and the hub's fill turn at the call's place (its
    // page, section 0a "A CALLER HELD FIRST"), so that one yes carries the walk below it.
    let fill_turn = RowKey::new(Name::new("model.fill"), postcard::to_allocvec(&place()).expect("plain"));
    assert_eq!(*readings, vec![vec![sources[0].key.clone(), fill_turn.clone()], vec![sources[1].key.clone(), fill_turn]], "each call names its rows");
}

/// A model's candidate with an empty predicate is left out with its reason, never dropped unsaid; the reply's other
/// candidate stands.
#[test]
fn a_models_candidate_with_an_empty_predicate_is_left_out_with_its_reason() {
    const EMPTY: &str = r#"{"candidates":[{"subject":"new:P1","predicate":" ","value":"the heron survey","confidence":0.7,"evidence_refs":[{"source":"S1","quote":"Ingrid moved the heron survey"}]},{"subject":"new:P1","predicate":"moved","value":"the heron survey","confidence":0.7,"evidence_refs":[{"source":"S1","quote":"Ingrid moved the heron survey"}]}],"persons":[{"id":"new:P1","name":"Ingrid","evidence_turn_refs":["S1"]}]}"#;
    let (notes, sources) = notes(&["n1"]);
    let core = ModelStandIn { reply: EMPTY, held_at: 0, readings: RefCell::default() };
    let (_, found) = read(&notes, &sources, &core);
    assert_eq!(found.candidates.iter().map(|c| c.predicate.as_str()).collect::<Vec<_>>(), vec!["moved"], "{found:?}");
    assert_eq!(found.left_out.iter().map(|l| l.why).collect::<Vec<_>>(), vec![LeftOutWhy::Unstated]);
}

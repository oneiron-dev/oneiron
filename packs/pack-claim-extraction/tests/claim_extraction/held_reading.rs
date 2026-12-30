//! Sentence 8, the pack's half: the pack does not wait on a reading. Of three untagged notes, the second
//! reading is held: the first note's candidate is returned, one ask stands and no third reading starts.
//! A stand-in core can hold just the second call and records the rows each call names. The single-note tests
//! check that an empty predicate is left out with a reason and that passing over an outside agent does not
//! invalidate the answer.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{Filter, Found, MemoryCalls, NewRecord, Query, RecordBody, RecordId, Seen, Source, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, Stamp, View};
use core_pack_api::{ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall};
use pack_claim_extraction::forms::{
    CandidatesAsked, CandidatesFound, LeftOutWhy, SourceAt, Unread, UnreadWhy,
};
use pack_claim_extraction::verbs;
use pack_model_routing::forms::{CallAnswered, Finish, Locality, Part, PassedOver, ServedBy, Unable};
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
/// other one served with `reply` after the offers of `passed_over`.
struct ModelStandIn {
    reply: &'static str,
    held_at: usize,
    readings: RefCell<Vec<Vec<RowKey>>>,
    passed_over: Vec<PassedOver>,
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
        let served = ServedBy {
            offer: "offer".into(),
            model: "m".into(),
            locality: Locality::ThirdParty,
            passed_over: self.passed_over.clone(),
            cost: None,
            attempt: id("attempt"),
            model_answered: None,
        };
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
        let body = RecordBody {
            text: WORDS.into(),
            fields: BTreeMap::new(),
            writer: agent,
            source: Source::Generated,
            level: 0,
            occurred: None,
        };
        (record_key(RecordId(id(n))), Row::new(Name::new("notes.note"), place(), stamp, postcard::to_allocvec(&body).expect("plain")))
    };
    let notes = Notes(names.iter().map(note).collect());
    let sources = names.iter().map(|n| record_key(RecordId(id(n)))).map(|key| SourceAt { version: notes.0[&key].version(), key }).collect();
    (notes, sources)
}

/// `extract.candidates` over `sources` as the Owner, through the pack's body and the stand-in core.
fn call_candidates(notes: &Notes, sources: &[SourceAt], core: &ModelStandIn) -> core_pack_api::Answer {
    let who = Holder::person(id("owner"));
    let cx = ActContext { actor: who, for_whom: who, place: place(), settings: Default::default(), at: Moment(100), act: id("act"), scope: ScopeValue::nothing(id("owner"), Moment(100)) };
    let input = ActInput { args: postcard::to_allocvec(&CandidatesAsked { sources: sources.to_vec() }).expect("plain"), ..ActInput::default() }.encode();
    pack_claim_extraction::body().call(&verbs::CANDIDATES, &cx, notes, &input, core).expect("answered")
}

fn read(notes: &Notes, sources: &[SourceAt], core: &ModelStandIn) -> (core_pack_api::Answer, CandidatesFound) {
    let answer = call_candidates(notes, sources, core);
    let found = postcard::from_bytes(&answer.output).expect("the answer's form");
    (answer, found)
}

#[test]
fn three_sources_second_held_answers_first_and_stops_third() {
    let (notes, sources) = notes(&["n1", "n2", "n3"]);
    let core = ModelStandIn {
        reply: REPLY,
        held_at: 2,
        readings: RefCell::default(),
        passed_over: Vec::new(),
    };
    let (answer, found) = read(&notes, &sources, &core);

    assert!(
        answer.waits_on.is_none(),
        "must not wait on a held reading after an earlier unkept reading completed"
    );
    assert_eq!(found.candidates.len(), 1, "{found:?}");
    assert_eq!(found.candidates[0].source, sources[0]);
    assert_eq!(found.candidates[0].predicate, "moved");
    assert_eq!(
        found.unread,
        [
            Unread {
                source: sources[1].clone(),
                why: UnreadWhy::NotRead,
            },
            Unread {
                source: sources[2].clone(),
                why: UnreadWhy::NotRead,
            },
        ]
    );
    assert_eq!(core.readings.borrow().len(), 2, "source 3 must not start after source 2 is held");
    assert!(core.readings.borrow()[0].contains(&sources[0].key));
    assert!(core.readings.borrow()[1].contains(&sources[1].key));
}

#[test]
fn single_source_held_waits_on_the_held_reading() {
    let (notes, sources) = notes(&["n1"]);
    let core = ModelStandIn {
        reply: REPLY,
        held_at: 1,
        readings: RefCell::default(),
        passed_over: Vec::new(),
    };
    let answer = call_candidates(&notes, &sources, &core);

    assert_eq!(
        answer.waits_on,
        Some(HeldAct(id("the held reading"))),
        "a single-source hold must wait on the held reading"
    );
    assert_eq!(core.readings.borrow().len(), 1);
    assert!(core.readings.borrow()[0].contains(&sources[0].key));
}

/// A model's candidate with an empty predicate is left out with its reason, never dropped unsaid; the reply's other
/// candidate stands.
#[test]
fn a_models_candidate_with_an_empty_predicate_is_left_out_with_its_reason() {
    const EMPTY: &str = r#"{"candidates":[{"subject":"new:P1","predicate":" ","value":"the heron survey","confidence":0.7,"evidence_refs":[{"source":"S1","quote":"Ingrid moved the heron survey"}]},{"subject":"new:P1","predicate":"moved","value":"the heron survey","confidence":0.7,"evidence_refs":[{"source":"S1","quote":"Ingrid moved the heron survey"}]}],"persons":[{"id":"new:P1","name":"Ingrid","evidence_turn_refs":["S1"]}]}"#;
    let (notes, sources) = notes(&["n1"]);
    let core = ModelStandIn {
        reply: EMPTY,
        held_at: 0,
        readings: RefCell::default(),
        passed_over: Vec::new(),
    };
    let (_, found) = read(&notes, &sources, &core);
    assert_eq!(found.candidates.iter().map(|c| c.predicate.as_str()).collect::<Vec<_>>(), vec!["moved"], "{found:?}");
    assert_eq!(found.left_out.iter().map(|l| l.why).collect::<Vec<_>>(), vec![LeftOutWhy::Unstated]);
}

/// The role also names an outside agent, which no walk hands a call to: the hub says so in the answer
/// (`Unable::OutsideAgent`, the last case of the form). The answer is read and its candidate stands.
#[test]
fn an_answer_that_passed_over_an_outside_agent_is_read() {
    let (notes, sources) = notes(&["n1"]);
    let passed_over = vec![PassedOver { offer: "outside".into(), why: Unable::OutsideAgent }];
    let core = ModelStandIn { reply: REPLY, held_at: 0, readings: RefCell::default(), passed_over };
    let (_, found) = read(&notes, &sources, &core);
    assert!(found.unread.is_empty(), "the answer was read: {found:?}");
    let predicates: Vec<_> = found.candidates.iter().map(|c| c.predicate.as_str()).collect();
    assert_eq!(predicates, ["moved"], "{found:?}");
}

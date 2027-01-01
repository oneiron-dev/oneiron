//! Meter reads, embedding calls and resource limits behind the pack's compiled verbs.
//! Visibility and grants are also exercised through the Gate in tests/recall_ranking.

use crate::forms::{
    ArmRows, AskArgs, Clock, CutWhy, Mark, Read, Reply, Signal, Step, StepArgs, TimeWindow, Why,
};
use crate::plan::{LegMade, PlanAsked, Process, shipped};
use crate::turn_fold::{MESSAGE, TURN};
use crate::{verbs, words};
use core_pack_api::CompiledBody;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::document::{DocumentId, DocumentRead, Version};
use core_pack_api::rows::memory::ByClocks;
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::memory::{
    EntityBody, EntityId, Filter, Found, Hit, MemoryCalls, NewRecord, Query, RecordId, Seen,
    SourcesOf, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, WordCorpusStats, WriteContext,
};
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, Stamp, View};
use core_pack_api::{
    ActContext, BoundEnvelope, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall,
};
use core_pack_api::{ActInput, ViewRead};
use proofs_host::{decode, models::Rows, openings::at};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

const TEST: Purpose = Purpose::new("recall.stand_in_test");
const NOW_MS: u64 = 1_000_000_000;

pub(super) fn id(of: &[u8]) -> Id {
    Id::of(TEST, &[of])
}

fn not_made() -> Refusal {
    Refusal::new(
        crate::words::INPUT_REFUSED,
        "the stand-in of the core makes no such move",
    )
}

pub(super) fn wire(
    verb: Name,
    ctx: &ActContext,
    core: &dyn CoreCalls,
    input: &impl serde::Serialize,
) -> Result<Vec<u8>, Refusal> {
    let frame = at(ctx.place, input).encode();
    let answer = crate::body().call(&verb, ctx, &Rows::default(), &frame, core)?;
    assert!(answer.waits_on.is_none());
    Ok(answer.output)
}

pub(super) fn read(
    verb: Name,
    cx: &ActContext,
    core: &dyn CoreCalls,
    input: &impl serde::Serialize,
) -> Result<Reply, Refusal> {
    wire(verb, cx, core, input).map(|out| decode(&out))
}

pub(super) fn ask(ctx: &ActContext, core: &dyn CoreCalls, args: &AskArgs) -> Reply {
    read(verbs::ASK, ctx, core, args).unwrap()
}

pub(super) fn step(
    ctx: &ActContext,
    core: &dyn CoreCalls,
    handle: Option<Vec<u8>>,
    step: Step,
) -> Reply {
    read(verbs::STEP, ctx, core, &StepArgs { handle, step }).unwrap()
}

fn keys(reply: &Reply) -> Vec<&RowKey> {
    reply.rows.iter().map(|r| &r.key).collect()
}

type ClockMicros = Box<dyn Fn(&Records) -> u64>;
#[derive(Default)]
pub(super) struct Records {
    hits: Vec<(RowKey, Row)>,
    pub(super) given: BTreeMap<RowKey, Row>,
    sources: BTreeMap<RowKey, Vec<RowKey>>,
    stats: Option<WordCorpusStats>,
    counted: RefCell<Vec<Vec<String>>>,
    document: Option<String>,
    clock: Option<ClockMicros>,
    memory_calls: Cell<u64>,
    embedded: Option<RefCell<Vec<String>>>,
    searches: RefCell<Vec<usize>>,
    reads: RefCell<Vec<usize>>,
    unmatched: Vec<(RowKey, Row)>,
    by_clocks: RefCell<Vec<usize>>,
    made_ready: Cell<usize>,
    handed_on: RefCell<Vec<Option<u64>>>,
    classes: BTreeMap<RowKey, WriterClass>,
    vectors_read: RefCell<Vec<RowKey>>,
}

pub(super) fn stamp(when: u64) -> Stamp {
    Stamp {
        who: id(b"member-a"),
        when: Moment(when),
        basis: id(b"an act"),
        machine: id(b"a machine"),
    }
}

pub(super) fn place() -> Place {
    Place::whole_world(id(b"a world"))
}

pub(super) fn document(text: String) -> DocumentRead {
    DocumentRead {
        text,
        version: Version::default(),
        places: Vec::new(),
        skipped: Vec::new(),
        waiting: Vec::new(),
    }
}

pub(super) fn read_limit(limit: usize) -> usize {
    if limit == 0 { usize::MAX } else { limit }
}

impl Records {
    fn of(records: usize) -> Records {
        let record = |n: usize| {
            (
                RowKey::new(TABLE_RECORD, (n as u64).to_be_bytes().to_vec()),
                Row::new(
                    Name::new("memory.record"),
                    place(),
                    stamp(NOW_MS - 1_000 - n as u64),
                    Vec::new(),
                ),
            )
        };
        Records::new((0..records).map(record).collect())
    }
    fn new(hits: Vec<(RowKey, Row)>) -> Self {
        Self {
            hits,
            ..Default::default()
        }
    }
    fn timed(mut self, start: u64, per_read: u64) -> Self {
        self.clock = Some(Box::new(move |v| {
            let reads = v.searches.borrow().len() + v.reads.borrow().len();
            start + reads as u64 * per_read
        }));
        self
    }
    fn ask(&self, args: &AskArgs) -> Reply {
        ask(&cx(), self, args)
    }
    fn search(&self, args: AskArgs) -> Reply {
        step(&cx(), self, None, Step::Search(args))
    }
    fn resume(&self, reply: Reply) -> Reply {
        step(&cx(), self, reply.handle, Step::Continue)
    }
    fn first(&self, limit: usize) -> impl Iterator<Item = (usize, &(RowKey, Row))> {
        self.hits.iter().enumerate().take(read_limit(limit))
    }
}

impl MemoryCalls for Records {
    fn put_record(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _new: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        Err(not_made())
    }
    fn archive(
        &self,
        _view: &dyn View,
        _cx: &WriteContext,
        _key: &RowKey,
    ) -> Result<Batch, Refusal> {
        Err(not_made())
    }
    fn read_row(&self, _view: &dyn View, key: &RowKey) -> Option<Row> {
        self.given.get(key).cloned()
    }
    fn stored_vector(&self, _view: &dyn View, key: &RowKey) -> Option<(Vec<f32>, Id)> {
        self.vectors_read.borrow_mut().push(key.clone());
        None
    }
    fn read_rows(
        &self,
        _view: &dyn View,
        table: &Name,
        _filter: &Filter,
        limit: usize,
    ) -> Vec<Seen> {
        if *table != TABLE_RECORD {
            return Vec::new();
        }
        self.reads.borrow_mut().push(limit);
        self.first(limit)
            .map(|(_, (key, row))| Seen {
                key: key.clone(),
                row: row.clone(),
            })
            .collect()
    }
    fn read_by_clocks(
        &self,
        view: &dyn View,
        table: &Name,
        filter: &Filter,
        by: &ByClocks,
        limit: usize,
    ) -> Vec<Seen> {
        let mut rows = self.read_rows(view, table, filter, 0);
        if *table == TABLE_RECORD {
            self.by_clocks.borrow_mut().push(limit);
            let seen = |(key, row): (RowKey, Row)| Seen { key, row };
            rows.extend(self.unmatched.iter().cloned().map(seen));
        }
        by.pick(table, rows, limit)
    }
    fn read_document(&self, _view: &dyn View, _entity: EntityId) -> Option<String> {
        self.document.clone()
    }
    fn read_at(
        &self,
        _view: &dyn View,
        _document: DocumentId,
        _at: Option<&Version>,
    ) -> Option<DocumentRead> {
        self.document.clone().map(document)
    }
    fn sources_of(&self, _view: &dyn View, row: &RowKey) -> Option<SourcesOf> {
        self.made_ready.set(self.made_ready.get() + 1);
        Some(SourcesOf {
            shown: self.sources.get(row).cloned().unwrap_or_default(),
            not_shown: 0,
        })
    }
    fn word_corpus_stats(
        &self,
        _: &dyn View,
        _: &[Name],
        _: &[Place],
        terms: &[String],
    ) -> Option<WordCorpusStats> {
        self.counted.borrow_mut().push(terms.to_vec());
        self.stats.clone()
    }
    fn plain_search(&self, _view: &dyn View, query: &Query) -> Vec<Found> {
        self.searches.borrow_mut().push(query.limit);
        let total = self.hits.len() as f32;
        self.first(query.limit)
            .map(|(n, (key, row))| Found {
                hit: Hit {
                    row: key.clone(),
                    score: 1.0 - n as f32 / (2.0 * total),
                },
                row: row.clone(),
            })
            .collect()
    }
}

impl CoreCalls for Records {
    fn call_verb(&self, _verb: &Name, _input: &[u8]) -> InnerCall {
        InnerCall::Held(HeldAct(id(b"a held act")))
    }
    fn stage_blob(&self, _bytes: &[u8]) -> Result<BlobHash, Refusal> {
        Err(not_made())
    }
    fn read_blob(
        &self,
        _view: &dyn View,
        _row: &RowKey,
        _hash: &BlobHash,
        _range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(not_made())
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(
        &self,
        _call: &PortCall,
        _request: &[u8],
        _bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        PortAnswer::Answered(Vec::new())
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self.memory_calls.set(self.memory_calls.get() + 1);
        self
    }
    fn question_vector(&self, question: &str, _: u64) -> Option<(Vec<f32>, Id)> {
        self.embedded
            .as_ref()?
            .borrow_mut()
            .push(question.to_owned());
        Some((vec![1.0], id(b"the embedder's space")))
    }
    fn row_writer_class(&self, _view: &dyn View, key: &RowKey) -> Option<WriterClass> {
        self.classes.get(key).copied()
    }
    fn act_spent_micros(&self) -> Result<u64, Refusal> {
        self.clock
            .as_ref()
            .map(|clock| clock(self))
            .ok_or_else(not_made)
    }
    fn reads_end_by(&self, deadline_ms: Option<u64>) -> Option<u64> {
        deadline_ms
    }
    fn read_as_viewer(&self, _verb: &Name, input: &[u8]) -> Result<ViewRead, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| not_made())?;
        self.handed_on.borrow_mut().push(frame.deadline_ms);
        let output = postcard::to_allocvec(&ArmRows::default()).map_err(|_| not_made())?;
        Ok(ViewRead {
            output,
            links: Vec::new(),
        })
    }
}

pub(super) fn cx() -> ActContext {
    let actor = Holder::person(id(b"member-a"));
    ActContext {
        actor,
        for_whom: actor,
        place: place(),
        settings: Default::default(),
        at: Moment(NOW_MS),
        act: id(b"this act"),
        scope: ScopeValue::nothing(actor.id, Moment(NOW_MS)),
    }
}

fn light(question: &str) -> AskArgs {
    AskArgs {
        question: question.into(),
        effort: Some("light".into()),
        ..AskArgs::default()
    }
}

fn rows_of(name: &str, count: u32, words: &str) -> Vec<(RowKey, Row)> {
    let row = |n: u32| {
        let key = id(format!("{name} {n}").as_bytes()).to_stored().to_vec();
        let key = RowKey::new(TABLE_ENTITY, key);
        (key, entity("memory.entity", words, &[]))
    };
    (0..count).map(row).collect()
}

fn words_and_act(budget: Option<u64>) -> (String, u64, ActContext) {
    let words = "a heron ".repeat(50);
    let cost = tokens(&words);
    let mut act = cx();
    let settings = &mut act.settings;
    settings.insert(crate::keys::PASSAGE_TOKENS, Value::Int(256));
    if let Some(rows) = budget {
        let tokens = Value::Int((rows * cost) as i64);
        let budget = Value::Map([("default".to_owned(), tokens)].into());
        settings.insert(crate::keys::READER_BUDGET, budget);
    }
    (words, cost, act)
}

pub(super) fn entity(kind: &'static str, label: &str, fields: &[(&str, String)]) -> Row {
    let mut body = EntityBody::new(Name::new(kind), label);
    body.fields = fields
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect();
    Row::new(
        Name::new(kind),
        place(),
        stamp(NOW_MS - 1_000),
        postcard::to_allocvec(&body).expect("an entity encodes"),
    )
}

fn learned_window() -> AskArgs {
    let window = TimeWindow {
        clock: Clock::Learned,
        ..Default::default()
    };
    AskArgs {
        window: Some(window),
        ..light("")
    }
}

fn plan(rounds: serde_json::Value) -> PlanAsked {
    serde_json::from_value(json!({"Written":{"name":"mine","rounds":rounds}})).unwrap()
}

fn once(leg: serde_json::Value) -> PlanAsked {
    plan(json!([round(json!([leg]), json!("Return"))]))
}

fn round(legs: serde_json::Value, next: serde_json::Value) -> serde_json::Value {
    json!({"gather":legs,"process":{"Fixed":{"operations":[],"next":next}}})
}

fn lexical(question: &str, controls: &[(&str, &str)]) -> AskArgs {
    let mut plan = shipped("scoped_lexical_v1").unwrap().clone();
    let Process::Block(block) = &mut plan.rounds[0].process else {
        unreachable!()
    };
    block
        .values
        .extend(controls.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())));
    AskArgs {
        plan: Some(PlanAsked::Written(plan)),
        ..light(question)
    }
}

#[test]
fn title_evidence_uses_the_full_visible_corpus_and_one_count_per_term() {
    let mut core = Records::new(rows_of("blank", 3, "blue"));
    core.hits[0].1 = entity("memory.entity", "blue", &[("title", "Cobalt".into())]);
    let question = "cobalt silver copper zinc nickel";
    assert_eq!(core.ask(&lexical(question, &[])).mark, Mark::Abstained);
    core.stats = Some(WordCorpusStats {
        documents: 100,
        term_df: [("cobalt".into(), 1)].into(),
    });
    let threshold = (99.5_f64 / 1.5).ln_1p();
    for (delta, mark) in [(-1e-8, Mark::Full), (1e-8, Mark::Abstained)] {
        let value = (threshold + delta).to_string();
        let query = lexical(question, &[("abstain_title_idf", &value)]);
        assert_eq!(core.ask(&query).mark, mark);
    }
    let two_rounds = AskArgs {
        plan: Some(PlanAsked::Shipped {
            name: "scoped_lexical_v2".into(),
        }),
        ..light(question)
    };
    let reply = core.ask(&two_rounds);
    assert!(reply.plan.unwrap().legs.iter().any(|leg| leg.round == 2));
    let five = vec!["cobalt", "copper", "nickel", "silver", "zinc"];
    assert_eq!(core.counted.take(), vec![five; 4]);
    core.ask(&lexical("ΦΩΣ zebra φως alpha zebra", &[]));
    core.ask(&lexical("the", &[]));
    core.ask(&lexical(" ", &[]));
    assert_eq!(
        core.counted.into_inner(),
        [vec!["alpha", "zebra", "φως"], vec![]]
    );
}

#[test]
fn source_coverage_requires_reciprocal_links_within_the_mate_cut() {
    let (a, b) = (key(b"a"), key(b"b"));
    let record = |text, title: &str| entity("memory.entity", text, &[("title", title.into())]);
    let mut core = Records::new(vec![
        (a.clone(), record("quartz", "quartz")),
        (b.clone(), record("silver and other copper", "metals")),
    ]);
    let query = |top| {
        lexical(
            "quartz silver copper zinc nickel",
            &[("title_weight", "4"), ("abstain_mate_top", top)],
        )
    };
    core.sources.insert(b.clone(), vec![a.clone()]);
    assert_eq!(core.ask(&query("5")).mark, Mark::Abstained);
    core.sources.insert(a, vec![b]);
    assert_eq!(core.ask(&query("5")).mark, Mark::Full);
    assert_eq!(core.ask(&query("1")).mark, Mark::Abstained);
}

#[test]
fn the_read_by_time_has_a_ceiling_and_a_window_past_it_says_so() {
    let core = Records::of(8_193);
    let reply = core.ask(&learned_window());
    assert_eq!(core.reads.into_inner(), [8_192]);
    assert!(reply.why.contains(&Why::ReadCeiling {
        read: Read::Time,
        at_most: 8_192
    }));
}

#[test]
fn the_rows_asked_have_a_ceiling_and_a_reply_that_meets_it_says_so() {
    let ceiling = Why::RowsCeiling { at_most: 1_000 };
    for (rows, reader_tokens) in [
        (Some(0), None),
        (Some(5_000), None),
        (None, Some(0)),
        (Some(0), Some(0)),
    ] {
        let core = Records::of(1_500);
        let reply = core.ask(&AskArgs {
            rows,
            reader_tokens,
            ..light("heron")
        });
        assert_eq!(core.searches.into_inner(), [1_000]);
        assert_eq!(reply.rows.len(), 1_000);
        assert!(reply.why.contains(&ceiling));
        if reader_tokens.is_some() {
            assert_eq!(reply.why, [ceiling.clone()]);
        }
    }
    let reply = Records::of(1_500).ask(&AskArgs {
        rows: Some(30),
        ..light("heron")
    });
    assert_eq!(reply.rows.len(), 30);
    assert!(
        !reply
            .why
            .iter()
            .any(|why| matches!(why, Why::RowsCeiling { .. }))
    );
}

#[test]
fn only_a_served_ceiling_is_reported() {
    let words = "a heron";
    let cost = tokens(words);
    for (args, fit, searches, scans) in [
        (light("heron"), 100, vec![80, 320], vec![]),
        (light("heron"), 1_500, vec![80, 320, 1_000], vec![]),
        (learned_window(), 1_500, vec![], vec![8_192]),
    ] {
        let core = Records::new(rows_of("hit", 1_500, words));
        let reply = core.ask(&AskArgs {
            reader_tokens: Some(fit * cost),
            ..args
        });
        assert_eq!(core.searches.into_inner(), searches);
        assert_eq!(core.reads.into_inner(), scans);
        assert_eq!(reply.rows.len(), fit.min(1_000) as usize);
        let why = if fit < 1_000 {
            vec![]
        } else {
            vec![Why::RowsCeiling { at_most: 1_000 }]
        };
        assert_eq!(reply.why, why);
        assert_eq!(
            reply.cut.iter().any(|c| c.why == CutWhy::ReaderBudget),
            fit < 1_000
        );
    }
}

fn tokens(text: &str) -> u64 {
    tiktoken_rs::o200k_base_singleton().count_ordinary(text) as u64
}

#[test]
fn an_ask_its_budget_cuts_reads_and_packs_no_further_than_fills_it() {
    for (fit, searches, made_ready) in [(40, vec![80], 41), (100, vec![80, 320], 80 + 101)] {
        for (rows, by_setting) in [
            (None, false),
            (None, true),
            (Some(0), false),
            (Some(0), true),
        ] {
            let (words, cost, act) = words_and_act(by_setting.then_some(fit));
            let core = Records::new(rows_of("a match", 1_500, &words));
            let asked = AskArgs {
                rows,
                reader_tokens: (!by_setting).then_some(fit * cost),
                ..light("heron")
            };
            let reply = ask(&act, &core, &asked);
            let found = (reply.rows.len() as u64, reply.why);
            assert_eq!(found, (fit, vec![]), "{rows:?} {by_setting}");
            let paid = (core.searches.into_inner(), core.made_ready.get());
            assert_eq!(
                paid,
                (searches.clone(), made_ready),
                "{rows:?} {by_setting}"
            );
        }
    }
}

#[test]
fn multi_round_reads_once_and_packs_only_through_the_budget() {
    let (words, cost, act) = words_and_act(None);
    let plan = serde_json::json!({ "Written": { "name": "mine", "rounds": [
        {
            "gather": [{ "read": "recall.arm.words" }],
            "process": { "Fixed": { "operations": [], "next": { "Again": {} } } }
        },
        { "process": { "Fixed": { "operations": [{ "Blend": {} }], "next": "Return" } } }
    ] } });
    let core = Records::new(rows_of("a match", 1_500, &words));
    let asked = AskArgs {
        rows: Some(0),
        reader_tokens: Some(40 * cost),
        plan: Some(serde_json::from_value(plan).expect("a plan reads")),
        ..light("heron")
    };
    let reply = ask(&act, &core, &asked);
    assert_eq!(*core.searches.borrow(), [1_000]);
    assert_eq!((reply.rows.len(), core.made_ready.get()), (40, 41));
}

#[test]
fn matches_leave_room_only_for_deeper_time_reads() {
    let long = "a heron ".repeat(200);
    let far_deeper = vec![320, 1_000];
    for (matches, words, by_clocks, served) in [
        (17, long.as_str(), vec![], 15),
        (17, "a heron", far_deeper.clone(), 1_000),
        (3, "a heron", far_deeper, 1_000),
    ] {
        let (_, _, act) = words_and_act(None);
        let core = Records {
            unmatched: rows_of("no match", 1_500, "a mill"),
            ..Records::new(rows_of("a match", matches, words))
        };
        let reply = ask(&act, &core, &light("heron"));
        let reads = core.by_clocks.into_inner();
        assert_eq!(
            (reads, reply.rows.len()),
            (by_clocks, served),
            "{matches} {words}"
        );
    }
}

fn key(name: &[u8]) -> RowKey {
    RowKey::new(TABLE_ENTITY, id(name).to_stored().to_vec())
}

fn message(turn: &RowKey, text: &str) -> Row {
    entity(
        MESSAGE,
        text,
        &[("turn", core_pack_api::base::hex::encode(&turn.key))],
    )
}

#[test]
fn a_message_folds_only_when_its_turn_is_eligible() {
    use WriterClass::{Agent, Human};
    let (turn, msg) = (key(b"turn"), key(b"message"));
    let room = Place {
        project: Axis::One(id(b"room")),
        ..place()
    };
    let mut hit = message(&turn, "a heron by the river");
    hit.place = room;
    let hits = vec![(msg.clone(), hit)];
    let turn_row = entity(TURN, "the turn of the heron", &[]);
    let seed = once(json!({"read":crate::arms::WORDS,"seeds":[turn]}));
    for (given, inside, by, expected) in [
        (true, vec![], None, &turn),
        (false, vec![], None, &msg),
        (true, vec![room], None, &msg),
        (true, vec![], Some(Human), &turn),
        (true, vec![], Some(Agent), &msg),
    ] {
        let mut core = Records::new(hits.clone());
        if given {
            core.given.insert(turn.clone(), turn_row.clone());
        }
        core.classes = [(msg.clone(), Agent), (turn.clone(), Human)].into();
        let args = AskArgs {
            inside,
            writer_classes: by.map(|c| vec![c]),
            ..light("heron")
        };
        let reply = core.ask(&args);
        assert_eq!(keys(&reply), [expected]);
        let matching = |r: &Reply| {
            r.rows[0]
                .parts
                .iter()
                .any(|p| p.signal == Signal::Words && p.value == 1.)
        };
        assert!(matching(&reply));
        let turns = core.ask(&AskArgs {
            kinds: vec![Name::new(TURN)],
            ..args.clone()
        });
        assert!(
            keys(&turns)
                .into_iter()
                .eq((expected == &turn).then_some(&turn))
        );
        if expected == &turn {
            assert!(matching(&turns));
        }
        if given {
            let seeded = core.ask(&AskArgs {
                plan: Some(seed.clone()),
                rows: Some(20),
                ..args
            });
            assert!(
                keys(&seeded)
                    .into_iter()
                    .eq((expected == &msg).then_some(&msg))
            );
        }
    }

    let note = key(b"note");
    let mut row = entity("memory.entity", "a heron", &[]);
    row.place = room;
    let mut core = Records {
        given: [(turn.clone(), turn_row)].into(),
        ..Records::new(hits)
    };
    core.hits.push((note.clone(), row));
    core.classes = [(turn, Human), (msg, Agent), (note.clone(), Human)].into();
    let args = AskArgs {
        plan: Some(once(json!({"read":crate::arms::WORDS,"rows":1}))),
        inside: vec![room],
        writer_classes: Some(vec![Human]),
        ..light("heron")
    };
    assert_eq!(keys(&core.ask(&args)), [&note]);
}

#[test]
fn messages_of_one_turn_do_not_fill_the_word_read() {
    let turn = key(b"turn");
    let mut hits: Vec<_> = (0..100_u32)
        .map(|n| (key(&n.to_be_bytes()), message(&turn, "a heron")))
        .collect();
    let record = Records::of(1).hits.pop().unwrap();
    hits.push(record.clone());
    let given = [(turn, entity(TURN, "the turn", &[]))].into();
    let core = Records {
        given,
        hits,
        ..Default::default()
    };
    let reply = core.ask(&light("heron"));
    assert_eq!(core.searches.into_inner(), [80, 160]);
    assert!(keys(&reply).contains(&&record.0));
}

#[test]
fn expiration_during_packing_defers_whole_rows_until_continue() {
    let text = "a heron by the river";
    let mut core = Records::new(rows_of("hit", 4, text));
    let checks = Cell::new(0);
    core.clock = Some(Box::new(move |v| {
        if v.made_ready.get() >= 4 && checks.replace(checks.get() + 1) > 0 {
            10_000
        } else {
            0
        }
    }));
    let mut reply = core.search(AskArgs {
        reader_tokens: Some(2 * tokens(text)),
        deadline_ms: Some(10),
        ..light("heron")
    });
    assert_eq!(
        (reply.mark, reply.rows.len(), reply.cut.len()),
        (Mark::Partial, 1, 3)
    );
    core.clock = None;
    let mut served = Vec::new();
    for n in [1, 2, 1] {
        assert_eq!(reply.rows.len(), n);
        served.extend(reply.rows.iter().map(|r| r.key.clone()));
        reply = core.resume(reply);
    }
    assert!(served.iter().eq(core.hits.iter().map(|(k, _)| k)));
    assert!(reply.rows.is_empty());
}

#[test]
fn the_reader_budget_keeps_the_critical_row_first() {
    let text = "the heron stood in the shallows of the river at dawn";
    let mut rows = rows_of("hit", 3, text);
    rows[1].1 = entity("memory.entity", text, &[("critical", "true".into())]);
    rows[2].1 = entity("memory.entity", "", &[]);
    let core = Records::new(rows);
    let first = core.search(AskArgs {
        reader_tokens: Some(tokens(text)),
        ..light("heron")
    });
    let keys_of = |n: usize| &core.hits[n].0;
    assert_eq!(keys(&first), [keys_of(1), keys_of(2)]);
    assert_eq!(first.cut.len(), 1);
    assert_eq!(
        (&first.cut[0].key, first.cut[0].why),
        (keys_of(0), CutWhy::ReaderBudget)
    );
    assert_eq!(keys(&core.resume(first)), [keys_of(0)]);
}

#[test]
fn a_claim_whose_body_does_not_decode_is_not_served_named_or_refused() {
    use crate::tests::reads_exactly;
    let unreadable = RowKey::new(TABLE_CLAIM, b"unreadable".to_vec());
    let row = Row::new(
        Name::new("memory.claim"),
        place(),
        stamp(NOW_MS - 1_000),
        Vec::new(),
    );
    let mut core = Records::of(1);
    core.given.insert(unreadable.clone(), row.clone());
    core.hits.insert(0, (unreadable.clone(), row));
    let reply = core.ask(&light("heron"));
    assert_eq!(keys(&reply), [&core.hits[1].0]);
    assert!(reply.cut.iter().all(|cut| cut.key != unreadable));
    assert!(reads_exactly(&reply));
    core.hits.remove(0);
    core.sources
        .insert(core.hits[0].0.clone(), vec![unreadable]);
    let first = core.search(light("heron"));
    let drill = step(
        &cx(),
        &core,
        first.handle,
        Step::Drill {
            row: first.rows[0].key.clone(),
        },
    );
    assert!(drill.rows.is_empty() && drill.cut.is_empty());
    assert!(reads_exactly(&drill));
}

#[test]
fn continue_skips_only_rows_too_long_for_the_entire_budget() {
    let mut rows = rows_of("hit", 3, "a heron");
    rows[0].1 = entity("memory.entity", &"heron ".repeat(40), &[]);
    let core = Records::new(rows);
    let first = core.search(AskArgs {
        rows: Some(2),
        reader_tokens: Some(10),
        ..light("heron")
    });
    assert_eq!(keys(&first), [&core.hits[1].0]);
    let long = &core.hits[0].0;
    assert!(
        first
            .cut
            .iter()
            .any(|c| &c.key == long && c.why == CutWhy::ReaderBudget)
    );
    let next = core.resume(first);
    assert_eq!(keys(&next), [&core.hits[2].0]);
    assert!(next.cut.iter().all(|c| &c.key != long));
}

proptest::proptest! {
    #[test]
    fn continue_serves_every_row_once_in_rank_order(
        count in 1u32..=40, per_page in 1usize..=12
    ) {
        let words = "heron by the river";
        let core = Records::new(rows_of("hit", count, words));
        let reader_tokens = Some(per_page as u64 * tokens(words));
        let mut reply = core.search(AskArgs { reader_tokens, ..light("heron") });
        for page in core.hits.chunks(per_page) {
            proptest::prop_assert!(crate::tests::reads_exactly(&reply));
            proptest::prop_assert!(keys(&reply).into_iter().eq(page.iter().map(|(k,_)|k)));
            reply = core.resume(reply);
        }
        proptest::prop_assert!(reply.rows.is_empty());
    }
}

#[test]
fn a_reply_whose_every_row_the_budget_cut_is_degraded_in_the_frozen_form() {
    let core = Records::new(vec![(
        RowKey::new(TABLE_ENTITY, id(b"heron").to_stored().to_vec()),
        entity("memory.entity", "the heron stood in the shallows", &[]),
    )]);
    let reply = core.ask(&AskArgs {
        reader_tokens: Some(1),
        ..light("heron")
    });
    assert!(
        reply.rows.is_empty()
            && reply.cut.iter().all(|cut| cut.why == CutWhy::ReaderBudget)
            && !reply.cut.is_empty(),
        "{:?}",
        reply.cut
    );
    assert_eq!(reply.mark, Mark::Degraded);
    let empty = reply.empty.as_ref().expect("an empty reply says why");
    assert_eq!(empty.reason, "filter_matched_none");
    assert!(
        empty.hint.starts_with("Raise recall.reader_budget"),
        "{empty:?}"
    );
    assert!(
        crate::tests::reads_exactly(&reply),
        "the frozen form reads it: {:?}",
        reply.why
    );
}

fn words_stopped_at(at_most: u32) -> Why {
    let read = Read::Words;
    Why::ReadCeiling { read, at_most }
}

fn by_rounds(rounds: serde_json::Value, deadline_ms: Option<u64>) -> crate::forms::Reply {
    let heron = |n: u32| {
        let speaker = [("speaker", "user".to_owned())];
        let fields = if n < 3 { &speaker[..] } else { &[] };
        let key = RowKey::new(TABLE_ENTITY, id(&n.to_be_bytes()).to_stored().to_vec());
        (key, entity("memory.entity", "a heron", fields))
    };
    let rows: Vec<(RowKey, Row)> = (0..330).map(heron).collect();
    let core = Records {
        given: rows.iter().cloned().collect(),
        hits: rows,
        ..Default::default()
    }
    .timed(0, 1_000);
    let asked = AskArgs {
        deadline_ms,
        plan: Some(plan(rounds)),
        ..light("heron")
    };
    core.ask(&asked)
}

fn finds(reply: &crate::forms::Reply) -> Vec<(&str, u32)> {
    let ran = reply.plan.as_ref().expect("the plan handed in");
    let finds = ran.legs.iter().map(|made| (made.leg.as_str(), made.hits));
    finds.collect()
}

#[test]
fn only_the_leg_that_retries_can_clear_its_read_ceiling() {
    let words = "recall.arm.words";
    let ranked = "recall.arm.ranked";
    let constrained = json!({"read": words, "fields": {"speaker": "user"}});
    let other = json!({"read": words});
    let single = |legs| json!([round(legs, json!("Return"))]);
    let named = json!([
        {"read": words, "rows": 5, "named": "a", "fields": {"speaker": "user"}},
        {"read": words, "named": "b"}
    ]);
    let across = json!([
        round(json!([constrained]), json!({"Again": {}})),
        round(json!([other]), json!("Return"))
    ]);
    let both = json!([{"read": ranked, "fields": {"speaker": "user"}}, other]);
    for (rounds, first, second) in [
        (single(named), "a", "b"),
        (across, words, words),
        (single(both), ranked, words),
    ] {
        let reply = by_rounds(rounds, None);
        assert_eq!(
            finds(&reply),
            [(first, 3), (second, 80), (second, 320), (second, 330)]
        );
        assert_eq!(
            (reply.mark, reply.why),
            (Mark::Degraded, vec![words_stopped_at(320)])
        );
    }
    let retried = json!({
        "read": ranked, "fields": {"speaker": "user"}, "with": {"tokens": "1"}
    });
    for leg in [constrained, retried] {
        let reply = by_rounds(single(json!([leg])), None);
        assert!(finds(&reply).len() > 1);
        assert_eq!((reply.mark, reply.why), (Mark::Full, vec![]));
    }
}

#[test]
fn a_leg_the_deadline_keeps_from_being_made_again_keeps_its_ceiling() {
    let legs = json!([
        { "read": "recall.arm.words", "named": "a" },
        { "read": "recall.arm.words", "named": "b", "fields": { "speaker": "user" } }
    ]);

    let reply = by_rounds(json!([round(legs, json!("Return"))]), Some(5));
    assert_eq!(finds(&reply), [("a", 80), ("b", 3), ("a", 320)]);
    let why = vec![words_stopped_at(320), Why::Deadline { deadline_ms: 5 }];
    assert_eq!((reply.mark, reply.why), (Mark::Partial, why));
}

#[test]
fn ceilings_are_named_once_in_their_order_and_where_the_reply_abstains_too() {
    let leg = |named: &str, rows: u32| {
        let fields = json!({ "speaker": "user" });
        json!({ "read": "recall.arm.words", "named": named, "rows": rows, "fields": fields })
    };
    let legs = json!([leg("c", 81), leg("a", 5), leg("b", 5)]);
    let (first, second) = (words_stopped_at(324), words_stopped_at(320));
    let named = vec![first.clone(), second.clone()];
    for (next, mark, why) in [
        ("Return", Mark::Degraded, named),
        (
            "Nothing",
            Mark::Abstained,
            vec![Why::NoEvidence, first, second],
        ),
    ] {
        let reply = by_rounds(json!([round(legs.clone(), json!(next))]), None);
        assert_eq!((reply.mark, reply.why), (mark, why));
    }
}

#[test]
fn a_continue_with_kinds_asked_reads_past_the_rows_it_passes_over() {
    let mut core = Records::of(300);
    for (i, (_, row)) in core.hits.iter_mut().enumerate() {
        row.kind = Name::new(if i < 80 && i % 5 != 0 {
            "x.other"
        } else {
            "x.kept"
        });
    }
    let first = core.search(AskArgs {
        rows: Some(10),
        kinds: vec![Name::new("x.kept")],
        reader_tokens: Some(0),
        ..light("heron")
    });
    assert_eq!(first.rows.len(), 10);
    let next = core.resume(first);
    assert_eq!(next.rows.len(), 10);
    assert!(keys(&next).contains(&&core.hits[80].0));
}

#[test]
fn a_plan_past_its_deadline_makes_no_more_reads_and_is_partial() {
    let args = AskArgs {
        vector: Some(vec![1., 0.]),
        window: learned_window().window,
        deadline_ms: Some(1),
        ..light("heron")
    };
    let deadline = Why::Deadline { deadline_ms: 1 };
    for (spent, reads) in [
        (5_000, vec![Read::Words]),
        (0, vec![Read::Words, Read::Vector, Read::Time]),
    ] {
        let reply = Records::of(3).timed(spent, 0).ask(&args);
        assert!(reply.reads.iter().map(|r| r.read).eq(reads));
        if spent != 0 {
            assert_eq!((reply.mark, reply.rows.len()), (Mark::Partial, 3));
            assert!(reply.why.contains(&deadline));
        } else {
            assert!(!reply.why.iter().any(|w| matches!(w, Why::Deadline { .. })));
        }
    }
}

#[test]
fn late_reads_never_retry_and_limit_passages_by_bytes() {
    let field = "Water stood in the lower field. ".repeat(60);
    let said = format!("{field}We saw a heron. {field}");
    let turn = key(b"turn");
    let hits = (0..100_u32)
        .map(|n| (key(&n.to_be_bytes()), message(&turn, &said)))
        .collect();
    let core = Records::new(hits).timed(5_000, 0);
    let mut act = cx();
    act.settings
        .insert(crate::keys::PASSAGE_TOKENS, Value::Int(64));
    let reply = ask(
        &act,
        &core,
        &AskArgs {
            deadline_ms: Some(1),
            ..light("heron")
        },
    );
    assert_eq!(core.searches.into_inner(), [80]);
    assert!(reply.mark == Mark::Partial && !reply.rows.is_empty());
    for row in reply.rows {
        assert!(row.text.len() <= 64 && row.text.contains("heron"));
    }
}

#[test]
fn another_packs_read_is_handed_what_is_left_of_a_named_deadline() {
    for (deadline_ms, left) in [(Some(10), Some(7)), (None, None)] {
        let core = Records::of(0).timed(3_000, 0);
        let plan = Some(once(json!({"read":"quotes.find"})));
        core.ask(&AskArgs {
            deadline_ms,
            plan,
            ..light("heron")
        });
        assert_eq!(core.handed_on.into_inner(), [left]);
    }
}

#[test]
fn late_and_unanswered_are_distinct_even_when_the_query_is_malformed() {
    let bad = "h".repeat(crate::evidence_floors::ANOMALOUS_REPEAT_RUN);
    let deadline = Why::Deadline { deadline_ms: 1 };
    for (spent, mark, why) in [
        (0, Mark::Abstained, Why::NoEvidence),
        (5_000, Mark::Partial, deadline),
    ] {
        let args = AskArgs {
            deadline_ms: Some(1),
            ..light(&bad)
        };
        let reply = Records::of(3).timed(spent, 0).ask(&args);
        assert_eq!((reply.mark, reply.why), (mark, vec![why]));
    }
}

#[test]
fn on_time_and_late_final_sends_preserve_the_same_ranked_rows() {
    for (effort, spent, per_read, deadline_ms, late) in [
        ("light", 4_000, 0, Some(8), true),
        ("light", 4_000, 0, Some(9), false),
        ("call", 0, 60_000, None, false),
        ("call", 0, 60_000, Some(100), true),
    ] {
        let args = AskArgs {
            effort: Some(effort.into()),
            deadline_ms,
            ..light("heron")
        };
        let core = Records::of(3).timed(spent, per_read);
        let reply = core.ask(&args);
        assert!(
            keys(&reply)
                .into_iter()
                .eq(core.hits.iter().map(|(k, _)| k))
        );
        assert!(
            reply
                .reads
                .iter()
                .map(|r| r.read)
                .eq([Read::Words, Read::Time])
        );
        if late {
            assert_eq!(reply.mark, Mark::Partial);
            assert_eq!(
                reply.why,
                [Why::Deadline {
                    deadline_ms: deadline_ms.unwrap()
                }]
            );
        } else {
            assert_eq!(reply.mark, Mark::Full);
            assert!(reply.why.is_empty());
        }
    }
}

#[test]
fn a_spread_reads_past_the_rows_of_a_day_that_fill_a_read_alone() {
    let row = |n: u32| {
        let when = if n < 100 {
            NOW_MS - 1_000
        } else {
            NOW_MS - 7 * 86_400_000
        };
        let key = RowKey::new(TABLE_RECORD, n.to_be_bytes().to_vec());
        (
            key,
            Row::new(Name::new("memory.record"), place(), stamp(when), Vec::new()),
        )
    };
    for (spread_stretches, limit) in [(None, 80), (Some(2), 160)] {
        let core = Records::new((0..101).map(row).collect());
        let asked = AskArgs {
            spread_stretches,
            rows: Some(2),
            ..light("heron")
        };
        let reply = core.ask(&asked);
        assert_eq!(*core.searches.borrow(), vec![limit]);
        let of_last_week = reply.rows.iter().any(|served| served.key == row(100).0);
        assert_eq!(
            of_last_week,
            spread_stretches.is_some(),
            "{:?}",
            reply.served_as
        );
    }
}

#[test]
fn an_entity_includes_its_document_and_a_passage_expands_whole() {
    use crate::forms::ServedText;
    let mut act = cx();
    act.settings
        .insert(crate::keys::PASSAGE_TOKENS, Value::Int(256));
    let row = (key(b"note"), entity("notes.note", "Morning brew", &[]));
    let mut core = Records {
        given: [row.clone()].into(),
        hits: vec![row],
        ..Default::default()
    };
    let short = "We switched to high mountain jasmine oolong.";
    core.document = Some(short.into());
    let reply = ask(&act, &core, &light("oolong"));
    assert_eq!(reply.rows.len(), 1);
    assert!(reply.served_as.is_none());
    assert_eq!(reply.rows[0].text, format!("Morning brew\n{short}"));
    let filler = " Water stood in the lower field and nothing was sown there.".repeat(40);
    let long = format!("{filler} We found the verdigris lantern.{filler}");
    core.document = Some(long.clone());
    let reply = ask(&act, &core, &light("verdigris lantern"));
    assert_eq!(reply.rows.len(), 1);
    assert!(reply.rows[0].text.contains("verdigris lantern"));
    let ServedText::Passage { whole } = &reply.served_as.unwrap().texts[0] else {
        panic!("no passage")
    };
    let expanded = step(
        &act,
        &core,
        None,
        Step::Expand {
            reference: whole.clone(),
        },
    );
    assert_eq!(expanded.rows.len(), 1);
    assert_eq!(expanded.rows[0].text, format!("Morning brew\n{long}"));
}

#[test]
fn the_rows_of_other_writers_never_fill_a_read() {
    for (mut args, limits) in [
        (light("heron"), vec![80, 160, 320, 640, 1_280]),
        (learned_window(), vec![]),
        (light(""), vec![]),
    ] {
        let mut core = Records::of(1_001);
        let last = &core.hits[1_000].0;
        core.classes.insert(last.clone(), WriterClass::Human);
        args.writer_classes = Some(vec![WriterClass::Human]);
        assert_eq!(keys(&core.ask(&args)), [last]);
        assert_eq!(core.searches.into_inner(), limits);
    }
}

#[test]
fn a_vector_is_read_of_each_row_served_and_of_no_other() {
    for include_vectors in [None, Some(false), Some(true)] {
        let core = Records::of(5);
        let asked = AskArgs {
            rows: Some(2),
            include_vectors,
            ..light("heron")
        };
        let reply = core.ask(&asked);
        let served: Vec<RowKey> = reply.rows.into_iter().map(|row| row.key).collect();
        let expected = match include_vectors {
            Some(true) => (served, Some(vec![None, None])),
            _ => (Vec::new(), None),
        };
        assert_eq!((core.vectors_read.into_inner(), reply.vectors), expected);
    }
}

fn run_plan(rounds: serde_json::Value, args: AskArgs) -> (Result<Reply, Refusal>, Records) {
    let mut core = Records::of(3);
    core.embedded = Some(RefCell::default());
    core.clock = Some(Box::new(|v| v.memory_calls.get() * 1_000));
    let args = AskArgs {
        question: "heron".into(),
        plan: Some(plan(rounds)),
        ..args
    };
    (read(verbs::ASK, &cx(), &core, &args), core)
}

#[test]
fn a_plan_that_does_not_hold_together_is_refused_with_its_round_and_its_reason_and_nothing_is_read()
{
    let words = || json!({ "read": "recall.arm.words" });
    let walk = |links: &str| json!({ "read": "recall.arm.walk", "with": { "links": links } });
    let (again, ends) = (|| json!({ "Again": {} }), || json!("Return"));
    let twice = [
        round(json!([words()]), again()),
        round(json!([words(), words()]), ends()),
    ];
    for (rounds, said) in [
        (json!(twice), "round 2: two legs are named recall.arm.words"),
        (
            json!([round(json!([words()]), again())]),
            "round 1: the last round goes again",
        ),
        (json!([]), "at least one round"),
        (
            json!([round(json!([walk("three")]), ends())]),
            "round 1: the leg recall.arm.walk: links",
        ),
    ] {
        let (answer, core) = run_plan(rounds, AskArgs::default());
        let refusal = answer.expect_err("the plan is refused");
        assert_eq!(refusal.word, words::PLAN_UNFIT, "{refusal:?}");
        assert!(refusal.why.contains(said), "{said}: {refusal:?}");
        assert_eq!(core.memory_calls.get(), 0, "{said}: nothing was read");
    }
}

#[test]
fn past_the_deadline_no_leg_and_no_program_starts_and_the_efforts_own_operations_answer() {
    let first = round(
        json!([{ "read": "recall.arm.words" }]),
        json!({ "Again": {} }),
    );
    let leg = round(
        json!([{ "read": "recall.arm.words", "named": "again" }]),
        json!("Return"),
    );
    let program = json!({ "process": { "Program": { "code": "finish(null)" } } });
    for second in [leg, program] {
        let past = AskArgs {
            deadline_ms: Some(1),
            ..AskArgs::default()
        };
        let reply = run_plan(json!([first, second]), past).0.expect("a reply");
        assert_eq!(
            (reply.mark, reply.rows.len()),
            (Mark::Partial, 3),
            "{reply:?}"
        );
        assert_eq!(reply.why, [Why::Deadline { deadline_ms: 1 }]);
        assert!(
            reply.rows[0]
                .parts
                .iter()
                .any(|part| part.signal == Signal::Fused),
            "{reply:?}"
        );
        let ran = reply.plan.expect("the plan the caller handed in");
        let made = LegMade {
            round: 1,
            leg: "recall.arm.words".into(),
            hits: 3,
        };
        assert_eq!((ran.legs, ran.not_run), (vec![made], vec![]));
    }
}

#[test]
fn a_leg_reads_by_the_vector_the_vaults_embedder_makes_of_its_words() {
    let leg = |named: &str, question: serde_json::Value| {
        let read = "recall.arm.vector";
        json!({ "read": read, "named": named, "question": question })
    };
    let legs = json!([
        leg("the ask's", json!(null)),
        leg("own", json!("otter")),
        leg("again", json!("otter"))
    ]);
    let given = AskArgs {
        vector: Some(vec![0.5]),
        ..AskArgs::default()
    };
    for (args, embedded, made) in [
        (
            AskArgs::default(),
            vec!["heron", "otter"],
            vec!["the ask's", "own", "again"],
        ),
        (given, vec![], vec!["the ask's"]),
    ] {
        let (reply, core) = run_plan(json!([round(legs.clone(), json!("Return"))]), args);
        let ran = reply.expect("a reply").plan.expect("the plan handed in");
        let legs: Vec<&str> = ran.legs.iter().map(|made| made.leg.as_str()).collect();
        assert_eq!(
            (core.embedded.unwrap().into_inner(), legs),
            (embedded.into_iter().map(String::from).collect(), made)
        );
    }
}

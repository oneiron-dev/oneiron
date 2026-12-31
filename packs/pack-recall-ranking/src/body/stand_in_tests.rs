//! The body against a stand-in of the core, for the ceilings of its reads: no test vault through the base host
//! holds the thousands of rows that meet them (a door there would loop hundreds of puts).

use super::ask::{TIME_READ_ROWS_AT_MOST, ask};
use crate::forms::ArmRows;
use crate::forms::{AskArgs, Clock, CutWhy, Mark, Read, Signal, Step, StepArgs, TimeWindow, Why};
use crate::plan::PlanAsked;
use crate::turn_fold::{MESSAGE, TURN};
use crate::time_score::MAX_SEARCH_LIMIT;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::document::{DocumentId, DocumentRead, Version};
use core_pack_api::rows::memory::ByClocks;
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::memory::{EntityBody, EntityId, Filter, Found, Hit, MemoryCalls, NewRecord, Query, RecordId, Seen, SourcesOf, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, WriteContext};
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, Stamp, View};
use core_pack_api::{ActContext, BoundEnvelope, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall};
use core_pack_api::{ActInput, ViewRead};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

const TEST: Purpose = Purpose::new("recall.stand_in_test");
const NOW_MS: u64 = 1_000_000_000;

pub(super) fn id(of: &[u8]) -> Id {
    Id::of(TEST, &[of])
}

fn not_made() -> Refusal {
    Refusal::new(crate::words::INPUT_REFUSED, "the stand-in of the core makes no such move")
}

pub(super) struct NoRows;

impl View for NoRows {
    fn get(&self, _key: &RowKey) -> Option<Row> {
        None
    }
    fn scan(&self, _table: &Name, _prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        Vec::new()
    }
    fn seq(&self) -> u64 {
        0
    }
}

/// A core whose Memory hands out `hits` in order (each a hit of any question, inside any window) and reads the
/// rows of `given` by key; it keeps the limit of every read it is asked. Every row has `sources` as its sources,
/// and every entity `document` as its document.
pub(super) struct Records {
    hits: Vec<(RowKey, Row)>,
    pub(super) given: BTreeMap<RowKey, Row>,
    sources: Vec<RowKey>,
    document: Option<String>,
    /// The time the act has spent, in microseconds; `None`: this core measures none.
    spent: Option<u64>,
    /// How much of it each read asked of this core takes.
    a_read_takes: u64,
    searches: RefCell<Vec<usize>>,
    reads: RefCell<Vec<usize>>,
    /// The rows of the table of records that no question matches, and the limit of each read of it by the clocks.
    unmatched: Vec<(RowKey, Row)>,
    by_clocks: RefCell<Vec<usize>>,
    /// How often a row's sources were asked for, as they are of each row made ready to serve.
    made_ready: Cell<usize>,
    /// The deadline in the frame of each read asked of another pack, which finds nothing.
    handed_on: RefCell<Vec<Option<u64>>>,
    /// The class of who wrote a row; of any other row this core tells none.
    classes: BTreeMap<RowKey, WriterClass>,
    /// Each row whose vector it was asked for. It keeps none.
    vectors_read: RefCell<Vec<RowKey>>,
}

fn stamp(when: u64) -> Stamp {
    Stamp { who: id(b"member-a"), when: Moment(when), basis: id(b"an act"), machine: id(b"a machine") }
}

pub(super) fn place() -> Place {
    Place::whole_world(id(b"a world"))
}

impl Records {
    fn of(records: usize) -> Records {
        let record = |n: usize| (RowKey::new(TABLE_RECORD, (n as u64).to_be_bytes().to_vec()), Row::new(Name::new("memory.record"), place(), stamp(NOW_MS - 1_000 - n as u64), Vec::new()));
        Records::handing(BTreeMap::new(), (0..records).map(record).collect())
    }
    pub(super) fn handing(given: BTreeMap<RowKey, Row>, hits: Vec<(RowKey, Row)>) -> Records {
        let (searches, reads) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
        let handed_on = RefCell::new(Vec::new());
        Records {
            hits,
            given,
            sources: Vec::new(),
            document: None,
            spent: None,
            a_read_takes: 0,
            searches,
            reads,
            unmatched: Vec::new(),
            by_clocks: RefCell::default(),
            made_ready: Cell::new(0),
            handed_on,
            classes: BTreeMap::new(),
            vectors_read: RefCell::default(),
        }
    }
    fn first(&self, limit: usize) -> impl Iterator<Item = (usize, &(RowKey, Row))> {
        self.hits.iter().enumerate().take(if limit == 0 { usize::MAX } else { limit })
    }
}

impl MemoryCalls for Records {
    fn put_record(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _new: NewRecord) -> Result<(RecordId, Batch), Refusal> {
        Err(not_made())
    }
    fn archive(&self, _view: &dyn View, _cx: &WriteContext, _key: &RowKey) -> Result<Batch, Refusal> {
        Err(not_made())
    }
    fn read_row(&self, _view: &dyn View, key: &RowKey) -> Option<Row> {
        self.given.get(key).cloned()
    }
    fn stored_vector(&self, _view: &dyn View, key: &RowKey) -> Option<(Vec<f32>, Id)> {
        self.vectors_read.borrow_mut().push(key.clone());
        None
    }
    fn read_rows(&self, _view: &dyn View, table: &Name, _filter: &Filter, limit: usize) -> Vec<Seen> {
        if *table != TABLE_RECORD {
            return Vec::new();
        }
        self.reads.borrow_mut().push(limit);
        self.first(limit).map(|(_, (key, row))| Seen { key: key.clone(), row: row.clone() }).collect()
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
        self.document.clone().map(|text| DocumentRead {
            text,
            version: Version::default(),
            places: Vec::new(),
            skipped: Vec::new(),
            waiting: Vec::new(),
        })
    }
    fn sources_of(&self, _view: &dyn View, _row: &RowKey) -> Option<SourcesOf> {
        self.made_ready.set(self.made_ready.get() + 1);
        Some(SourcesOf { shown: self.sources.clone(), not_shown: 0 })
    }
    fn plain_search(&self, _view: &dyn View, query: &Query) -> Vec<Found> {
        self.searches.borrow_mut().push(query.limit);
        let total = self.hits.len() as f32;
        self.first(query.limit).map(|(n, (key, row))| Found { hit: Hit { row: key.clone(), score: 1.0 - n as f32 / (2.0 * total) }, row: row.clone() }).collect()
    }
}

impl CoreCalls for Records {
    fn call_verb(&self, _verb: &Name, _input: &[u8]) -> InnerCall {
        InnerCall::Held(HeldAct(id(b"a held act")))
    }
    fn stage_blob(&self, _bytes: &[u8]) -> Result<BlobHash, Refusal> {
        Err(not_made())
    }
    fn read_blob(&self, _view: &dyn View, _row: &RowKey, _hash: &BlobHash, _range: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(not_made())
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, _call: &PortCall, _request: &[u8], _bound: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Answered(Vec::new())
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
    fn row_writer_class(&self, _view: &dyn View, key: &RowKey) -> Option<WriterClass> {
        self.classes.get(key).copied()
    }
    fn act_spent_micros(&self) -> Result<u64, Refusal> {
        let made = self.searches.borrow().len() + self.reads.borrow().len();
        self.spent.map(|spent| spent + made as u64 * self.a_read_takes).ok_or_else(not_made)
    }
    fn reads_end_by(&self, deadline_ms: Option<u64>) -> Option<u64> {
        deadline_ms
    }
    fn read_as_viewer(&self, _verb: &Name, input: &[u8]) -> Result<ViewRead, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| not_made())?;
        self.handed_on.borrow_mut().push(frame.deadline_ms);
        let output = postcard::to_allocvec(&ArmRows::default()).map_err(|_| not_made())?;
        Ok(ViewRead { output, links: Vec::new() })
    }
}

pub(super) fn cx() -> ActContext {
    let actor = Holder::person(id(b"member-a"));
    ActContext { actor, for_whom: actor, place: place(), settings: Default::default(), at: Moment(NOW_MS), act: id(b"this act"), scope: ScopeValue::nothing(actor.id, Moment(NOW_MS)) }
}

fn light(question: &str) -> AskArgs {
    AskArgs { question: question.into(), effort: Some("light".into()), ..AskArgs::default() }
}

/// The read by time takes at most `TIME_READ_ROWS_AT_MOST` rows of a table, never the whole window; a window that
/// holds more names the ceiling.
#[test]
fn the_read_by_time_has_a_ceiling_and_a_window_past_it_says_so() {
    let core = Records::of(TIME_READ_ROWS_AT_MOST + 1);
    let window = TimeWindow { from_ms: None, until_ms: None, clock: Clock::Learned };
    let reply = ask(&cx(), &NoRows, &core, &AskArgs { window: Some(window), ..light("") }, None).expect("answered");
    assert_eq!(*core.reads.borrow(), vec![TIME_READ_ROWS_AT_MOST], "one read of the records' table, cut at the ceiling");
    assert!(reply.why.contains(&Why::ReadCeiling { read: Read::Time, at_most: TIME_READ_ROWS_AT_MOST as u32 }), "{:?}", reply.why);
}

/// The caller's rows have the ceiling of the code: 0 (no cut) and a number past it read and serve at most
/// `MAX_SEARCH_LIMIT` rows, and the reply names the ceiling; a number under it is served as asked.
#[test]
fn the_rows_asked_have_a_ceiling_and_a_reply_that_meets_it_says_so() {
    for asked in [0, 5_000] {
        let core = Records::of(MAX_SEARCH_LIMIT + 500);
        let reply = ask(&cx(), &NoRows, &core, &AskArgs { rows: Some(asked), ..light("heron") }, None).expect("answered");
        assert_eq!(*core.searches.borrow(), vec![MAX_SEARCH_LIMIT], "the read is cut at the ceiling, asked {asked}");
        assert_eq!(reply.rows.len(), MAX_SEARCH_LIMIT);
        assert!(reply.why.contains(&Why::RowsCeiling { at_most: MAX_SEARCH_LIMIT as u32 }), "{:?}", reply.why);
    }
    let core = Records::of(MAX_SEARCH_LIMIT + 500);
    let reply = ask(&cx(), &NoRows, &core, &AskArgs { rows: Some(30), ..light("heron") }, None).expect("answered");
    assert_eq!(reply.rows.len(), 30);
    assert!(!reply.why.iter().any(|why| matches!(why, Why::RowsCeiling { .. })), "{:?}", reply.why);
}

/// With no number of rows said the reads go as deep as the reader's budget has room for, to the ceiling of the code and no
/// further; a window is read once however far its rows are served. The reply names the ceiling only when it served that many
/// rows: where the budget cut them it names the budget.
#[test]
fn a_reply_to_no_number_of_rows_names_the_ceiling_only_when_it_served_that_many() {
    let heron = |n: u32| {
        (
            RowKey::new(TABLE_ENTITY, id(&n.to_be_bytes()).to_stored().to_vec()),
            entity("memory.entity", "a heron", &[]),
        )
    };
    let cost = tiktoken_rs::o200k_base_singleton().count_ordinary("a heron") as u64;
    let asked = |rows_that_fit: u64, asked: AskArgs| {
        let core = Records::handing(BTreeMap::new(), (0..1_500).map(heron).collect());
        let asked = AskArgs {
            reader_tokens: Some(rows_that_fit * cost),
            ..asked
        };
        let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
        let by_budget = reply.cut.iter().any(|cut| cut.why == CutWhy::ReaderBudget);
        (
            core.searches.into_inner(),
            core.reads.into_inner(),
            reply.rows.len(),
            reply.why,
            by_budget,
        )
    };
    let ceiling = Why::RowsCeiling {
        at_most: MAX_SEARCH_LIMIT as u32,
    };
    assert_eq!(
        asked(100, light("heron")),
        (vec![80, 320], vec![], 100, vec![], true)
    );
    assert_eq!(
        asked(1_500, light("heron")),
        (
            vec![80, 320, MAX_SEARCH_LIMIT],
            vec![],
            MAX_SEARCH_LIMIT,
            vec![ceiling.clone()],
            false
        )
    );
    let window = Some(TimeWindow {
        from_ms: None,
        until_ms: None,
        clock: Clock::Learned,
    });
    let in_a_window = AskArgs {
        window,
        ..light("")
    };
    assert_eq!(
        asked(1_500, in_a_window),
        (
            vec![],
            vec![TIME_READ_ROWS_AT_MOST],
            MAX_SEARCH_LIMIT,
            vec![ceiling],
            false
        )
    );
}

/// So many rows of these words each, their keys told apart by `name`.
fn rows_of(name: &str, count: u32, words: &str) -> Vec<(RowKey, Row)> {
    let row = |n: u32| {
        let key = id(format!("{name} {n}").as_bytes()).to_stored().to_vec();
        let key = RowKey::new(TABLE_ENTITY, key);
        (key, entity("memory.entity", words, &[]))
    };
    (0..count).map(row).collect()
}

/// The words of a row shorter than a passage, and their tokens; and an act under which longer ones are served as passages
/// of 256, its Setting with a reader's budget for so many rows of these words, where one is named.
fn words_and_act(budget: Option<u64>) -> (String, u64, ActContext) {
    let words = "a heron ".repeat(50);
    let cost = tiktoken_rs::o200k_base_singleton().count_ordinary(&words) as u64;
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

/// An ask that the reader's budget cuts does not pay for the ceiling, whether nobody says a number of rows or its
/// caller says 0, and whether the caller names the budget or the Setting: it searches no step past the one that fills
/// it, and of the rows that step found it makes ready to serve one more than have room.
#[test]
fn an_ask_its_budget_cuts_reads_and_packs_no_further_than_fills_it() {
    for (fit, searches, made_ready) in [(40, vec![80], 41), (100, vec![80, 320], 80 + 101)] {
        for (rows, by_setting) in [(None, false), (None, true), (Some(0), false), (Some(0), true)] {
            let (words, cost, act) = words_and_act(by_setting.then_some(fit));
            let core = Records::handing(BTreeMap::new(), rows_of("a match", 1_500, &words));
            let asked = AskArgs {
                rows,
                reader_tokens: (!by_setting).then_some(fit * cost),
                ..light("heron")
            };
            let reply = ask(&act, &NoRows, &core, &asked, None).expect("answered");
            let found = (reply.rows.len() as u64, reply.why);
            assert_eq!(found, (fit, vec![]), "{rows:?} {by_setting}");
            let paid = (core.searches.into_inner(), core.made_ready.get());
            assert_eq!(paid, (searches.clone(), made_ready), "{rows:?} {by_setting}");
        }
    }
}

/// With no reader's budget to fill nothing is read twice: an ask that no number of rows cuts, 0 said or none, is read
/// once, to the ceiling, and names it.
#[test]
fn an_ask_with_no_budget_and_no_number_of_rows_is_read_to_the_ceiling_at_once() {
    for rows in [None, Some(0)] {
        let core = Records::of(MAX_SEARCH_LIMIT + 500);
        let asked = AskArgs { rows, reader_tokens: Some(0), ..light("heron") };
        let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
        assert_eq!(*core.searches.borrow(), [MAX_SEARCH_LIMIT], "{rows:?}");
        assert_eq!(reply.rows.len(), MAX_SEARCH_LIMIT);
        let at_most = MAX_SEARCH_LIMIT as u32;
        assert_eq!(reply.why, [Why::RowsCeiling { at_most }]);
    }
}

/// Where 0 is said of a plan of two rounds, a deeper step would make the legs of the last one alone again: each is made
/// once, for as many rows as the ceiling. What they found is still packed no further than fills the budget.
#[test]
fn a_plan_of_two_rounds_asked_for_0_rows_is_read_once_and_packed_no_further_than_fills_its_budget() {
    let (words, cost, act) = words_and_act(None);
    let plan = serde_json::json!({ "Written": { "name": "mine", "rounds": [
        {
            "gather": [{ "read": "recall.arm.words" }],
            "process": { "Fixed": { "operations": [], "next": { "Again": {} } } }
        },
        { "process": { "Fixed": { "operations": [{ "Blend": {} }], "next": "Return" } } }
    ] } });
    let core = Records::handing(BTreeMap::new(), rows_of("a match", 1_500, &words));
    let asked = AskArgs {
        rows: Some(0),
        reader_tokens: Some(40 * cost),
        plan: Some(serde_json::from_value(plan).expect("a plan reads")),
        ..light("heron")
    };
    let reply = ask(&act, &NoRows, &core, &asked, None).expect("answered");
    assert_eq!(*core.searches.borrow(), [MAX_SEARCH_LIMIT]);
    assert_eq!((reply.rows.len(), core.made_ready.get()), (40, 41));
}

/// The rows nearest now stand below every match, and to find them the core reads its tables to their ends. Matches that
/// fill the budget are served with no such read. Where they leave it room the read is made for as many rows as the step
/// deeper is for, and again only for more.
#[test]
fn the_rows_nearest_now_are_read_where_the_matches_leave_the_budget_room_and_not_twice_for_as_many() {
    let long = "a heron ".repeat(200);
    let far_deeper = vec![320, MAX_SEARCH_LIMIT];
    for (matches, words, by_clocks, served) in [
        (17, long.as_str(), vec![], 15),
        (17, "a heron", far_deeper.clone(), MAX_SEARCH_LIMIT),
        (3, "a heron", far_deeper, MAX_SEARCH_LIMIT),
    ] {
        let (_, _, act) = words_and_act(None);
        let core = Records {
            unmatched: rows_of("no match", 1_500, "a mill"),
            ..Records::handing(BTreeMap::new(), rows_of("a match", matches, words))
        };
        let reply = ask(&act, &NoRows, &core, &light("heron"), None).expect("answered");
        let reads = core.by_clocks.into_inner();
        assert_eq!((reads, reply.rows.len()), (by_clocks, served), "{matches} {words}");
    }
}

pub(super) fn entity(kind: &'static str, label: &str, fields: &[(&str, String)]) -> Row {
    let mut body = EntityBody::new(Name::new(kind), label);
    body.fields = fields.iter().map(|(name, value)| ((*name).to_owned(), value.clone())).collect();
    Row::new(Name::new(kind), place(), stamp(NOW_MS - 1_000), postcard::to_allocvec(&body).expect("an entity encodes"))
}

/// A message hit folds into its turn: the turn is served in its place, with the message's word score, and the
/// message is not served beside it; asked for turns only, the same. A reader not given the turn is served the
/// message itself, or, asked for turns only, nothing.
#[test]
fn a_message_hit_folds_into_its_turn() {
    let turn_key = RowKey::new(TABLE_ENTITY, id(b"a turn").to_stored().to_vec());
    let message_key = RowKey::new(TABLE_ENTITY, id(b"a message").to_stored().to_vec());
    let hex = core_pack_api::base::hex::encode(&turn_key.key);
    let message = (message_key.clone(), entity(MESSAGE, "a heron by the river", &[("turn", hex)]));
    let given = BTreeMap::from([(turn_key.clone(), entity(TURN, "the turn of the heron", &[]))]);
    let served = |reply: &crate::forms::Reply| reply.rows.iter().map(|row| row.key.clone()).collect::<Vec<_>>();
    for kinds in [Vec::new(), vec![Name::new(TURN)]] {
        let core = Records::handing(given.clone(), vec![message.clone()]);
        let reply = ask(&cx(), &NoRows, &core, &AskArgs { kinds, ..light("heron") }, None).expect("answered");
        assert_eq!(served(&reply), vec![turn_key.clone()], "the turn in the message's place");
        assert!(reply.rows[0].parts.iter().any(|part| part.signal == Signal::Words && part.value == 1.0), "with the message's word score: {:?}", reply.rows[0].parts);
    }
    let not_given = |kinds| ask(&cx(), &NoRows, &Records::handing(BTreeMap::new(), vec![message.clone()]), &AskArgs { kinds, ..light("heron") }, None).expect("answered");
    assert_eq!(served(&not_given(Vec::new())), vec![message_key], "a turn the reader is not given: the message itself");
    assert!(not_given(vec![Name::new(TURN)]).rows.is_empty(), "asked for turns only: nothing");
}

/// A turn that stands outside the places asked is not served for its message, which stands as itself, and so is answered
/// by a leg asked from that turn like any other row.
#[test]
fn a_message_whose_turn_stands_outside_the_places_asked_is_served_as_itself() {
    let key = |name: &[u8]| RowKey::new(TABLE_ENTITY, id(name).to_stored().to_vec());
    let room = Place {
        project: Axis::One(id(b"a room")),
        ..place()
    };
    let (turn, message) = (key(b"a turn"), key(b"a message"));
    let names_its_turn = [("turn", core_pack_api::base::hex::encode(&turn.key))];
    let mut said = entity(MESSAGE, "a heron by the river", &names_its_turn);
    said.place = room;
    let given = BTreeMap::from([(turn.clone(), entity(TURN, "the turn of the heron", &[]))]);
    let core = Records::handing(given, vec![(message.clone(), said)]);
    let served = |asked: AskArgs| -> Vec<RowKey> {
        let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
        reply.rows.into_iter().map(|row| row.key).collect()
    };
    let from_the_turn = json!([{ "read": "recall.arm.words", "seeds": [turn] }]);
    let rounds = json!([round(from_the_turn, json!("Return"))]);
    let plan = json!({ "Written": { "name": "mine", "rounds": rounds } });
    for (inside, by_the_ask, by_the_leg) in [
        (vec![], vec![turn], vec![]),
        (vec![room], vec![message.clone()], vec![message]),
    ] {
        let asked = AskArgs {
            inside,
            rows: Some(20),
            ..light("heron")
        };
        let from_the_turn = AskArgs {
            plan: Some(serde_json::from_value(plan.clone()).expect("a plan reads")),
            ..asked.clone()
        };
        assert_eq!(
            (served(asked), served(from_the_turn)),
            (by_the_ask, by_the_leg)
        );
    }
}

#[test]
fn whole_rows_stop_counting_tokens_when_the_deadline_arrives() {
    let words = "a heron by the river";
    let core = Records::handing(BTreeMap::new(), rows_of("heron", 4, words));
    let mut rows = ask(&cx(), &NoRows, &core, &light("heron"), None)
        .expect("answered")
        .rows;
    let cost = tiktoken_rs::o200k_base_singleton().count_ordinary(words) as u64;
    let tokens = 2 * cost;
    let mut left = tokens;
    let checks = Cell::new(0);
    let late = || checks.replace(checks.get() + 1) > 0;
    let room = (tokens, &mut left);
    let (cut, longer, _) = super::ask::serve_in_budget(
        &mut rows,
        room,
        0,
        "heron",
        Default::default(),
        &late,
    );
    // A second row fits in tokens but not in bytes. None is known to exceed the whole budget.
    assert_eq!((checks.get(), rows.len(), left), (2, 1, cost));
    assert_eq!(cut.len(), 3);
    assert!(longer.is_empty());
}

/// The cut to the reader's budget offers critical rows first: with room for one row, the critical one is kept
/// though an ordinary row ranks above it; a later, shorter row still fits what is left.
#[test]
fn the_reader_budget_keeps_the_critical_row_first() {
    use super::ask::cut_to_reader_budget;
    use crate::forms::{CutWhy, Served};
    let row = |name: &[u8], text: &str| Served {
        key: RowKey::new(TABLE_RECORD, name.to_vec()),
        version: id(name),
        kind: Name::new("memory.record"),
        place: place(),
        sources: Vec::new(),
        sources_not_shown: 0,
        score: 1.0,
        parts: Vec::new(),
        text: text.into(),
        occurred: None,
        learned: Moment(NOW_MS),
    };
    let words = "the heron stood in the shallows of the river at dawn";
    let tokens = tiktoken_rs::o200k_base_singleton().count_ordinary(words) as u64;
    let mut served = vec![row(b"ordinary", words), row(b"critical", words), row(b"empty", "")];
    let (cut, longer_than_budget) = cut_to_reader_budget(&mut served, tokens, &|row: &Served| row.key.key == b"critical");
    assert_eq!(served.iter().map(|row| row.key.key.as_slice()).collect::<Vec<_>>(), vec![b"critical".as_slice(), b"empty"], "the critical row, then a row that still fits");
    assert_eq!(cut.iter().map(|cut| (cut.key.key.as_slice(), cut.why)).collect::<Vec<_>>(), vec![(b"ordinary".as_slice(), CutWhy::ReaderBudget)]);
    assert!(longer_than_budget.is_empty(), "the ordinary row fits the whole budget; only the room was taken: {longer_than_budget:?}");
}

/// A claim whose body does not decode is out of the scope: it is not served and fails no read, and its key is named
/// nowhere (the old gate of `pipeline/filters.rs` 26 to 28 drops it, fail-closed); a drill to it as a source, the same.
#[test]
fn a_claim_whose_body_does_not_decode_is_not_served_named_or_refused() {
    let unreadable = (RowKey::new(TABLE_CLAIM, b"unreadable".to_vec()), Row::new(Name::new("memory.claim"), place(), stamp(NOW_MS - 1_000), Vec::new()));
    let record = Records::of(1).hits[0].clone();
    let core = Records::handing(BTreeMap::from([unreadable.clone()]), vec![unreadable.clone(), record.clone()]);
    let reply = ask(&cx(), &NoRows, &core, &light("heron"), None).expect("no read fails");
    assert_eq!(reply.rows.iter().map(|row| row.key.clone()).collect::<Vec<_>>(), vec![record.0.clone()], "the record alone is served");
    assert!(reply.cut.iter().all(|cut| cut.key != unreadable.0), "and the claim is named nowhere: {:?}", reply.cut);
    assert!(crate::tests::an_older_callers_copy_of_the_reply::reads_exactly(&reply), "and not counted in the frozen form");
    let core = Records { sources: vec![unreadable.0.clone()], ..Records::handing(BTreeMap::from([unreadable.clone()]), vec![record]) };
    let first = super::step::step(&cx(), &NoRows, &core, &StepArgs { handle: None, step: Step::Search(light("heron")) }).expect("a search");
    let drill = super::step::step(&cx(), &NoRows, &core, &StepArgs { handle: first.handle, step: Step::Drill { row: first.rows[0].key.clone() } }).expect("a drill fails no read");
    assert!(drill.rows.is_empty() && drill.cut.is_empty(), "a drill serves and names no unreadable source: {:?}", drill.cut);
    assert!(crate::tests::an_older_callers_copy_of_the_reply::reads_exactly(&drill));
}

/// A row longer than the reader's whole budget is cut and named once, then passed over for good: no Continue offers
/// it again without end, and the next step serves the row not yet served.
#[test]
fn a_continue_passes_over_for_good_a_row_longer_than_the_whole_reader_budget() {
    let long = (RowKey::new(TABLE_ENTITY, id(b"long").to_stored().to_vec()), entity("memory.entity", &"heron ".repeat(40), &[]));
    let short = |name: &[u8]| (RowKey::new(TABLE_ENTITY, id(name).to_stored().to_vec()), entity("memory.entity", "a heron", &[]));
    let (b, c) = (short(b"b"), short(b"c"));
    let core = Records::handing(BTreeMap::new(), vec![long.clone(), b.clone(), c.clone()]);
    let asked = AskArgs { rows: Some(2), reader_tokens: Some(10), ..light("heron") };
    let first = super::step::step(&cx(), &NoRows, &core, &StepArgs { handle: None, step: Step::Search(asked) }).expect("a search");
    assert_eq!(first.rows.iter().map(|row| row.key.clone()).collect::<Vec<_>>(), vec![b.0.clone()]);
    assert!(first.cut.iter().any(|cut| cut.key == long.0 && cut.why == CutWhy::ReaderBudget), "the long row is named as cut: {:?}", first.cut);
    let next = super::step::step(&cx(), &NoRows, &core, &StepArgs { handle: first.handle, step: Step::Continue }).expect("a continue");
    assert_eq!(next.rows.iter().map(|row| row.key.clone()).collect::<Vec<_>>(), vec![c.0.clone()], "the row not yet served");
    assert!(next.cut.iter().all(|cut| cut.key != long.0), "longer than the whole budget: passed over for good: {:?}", next.cut);
}

/// Rows that fit the reader's budget and were cut only because the rows ranked above them filled it are never passed
/// over: with the default rows (20) and a budget that holds 2 rows, the steps serve every row once, in rank order,
/// and drop none.
#[test]
fn continues_serve_once_in_rank_order_every_row_the_budget_cut_for_want_of_room() {
    let label = |n: usize| format!("heron number {}", ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty"][n]);
    let tokenizer = tiktoken_rs::o200k_base_singleton();
    let cost = |n: usize| tokenizer.count_ordinary(&label(n)) as u64;
    let rows: Vec<(RowKey, Row)> = (0..20).map(|n| (RowKey::new(TABLE_ENTITY, id(label(n).as_bytes()).to_stored().to_vec()), entity("memory.entity", &label(n), &[]))).collect();
    assert!((0..20).all(|n| cost(n) == cost(0)), "every row costs the same, so the budget holds exactly 2");
    let core = Records::handing(BTreeMap::new(), rows.clone());
    let asked = AskArgs { reader_tokens: Some(2 * cost(0)), ..light("heron") };
    let mut reply = super::step::step(&cx(), &NoRows, &core, &StepArgs { handle: None, step: Step::Search(asked) }).expect("a search");
    let mut served = Vec::new();
    for _ in 0..=10 {
        assert!(reply.rows.len() <= 2, "the budget holds 2 rows: {:?}", reply.rows.len());
        assert!(crate::tests::an_older_callers_copy_of_the_reply::reads_exactly(&reply), "a caller's copy of the frozen form reads every step's reply");
        served.extend(reply.rows.iter().map(|row| row.key.clone()));
        reply = super::step::step(&cx(), &NoRows, &core, &StepArgs { handle: reply.handle, step: Step::Continue }).expect("a continue");
    }
    assert_eq!(served, rows.iter().map(|row| row.0.clone()).collect::<Vec<_>>(), "every row once, in rank order, none dropped");
    assert!(reply.rows.is_empty(), "a step after the last serves nothing");
}

/// A reply whose every row the reader's budget cut does not say `full`: it is `degraded`, empty for
/// `filter_matched_none` with the ported hint for a budget cut, names each row in `cut`, and uses no Why value the
/// frozen reply form lacks: an eleven-field copy of the form reads it exactly.
#[test]
fn a_reply_whose_every_row_the_budget_cut_is_degraded_in_the_frozen_form() {
    let core = Records::handing(BTreeMap::new(), vec![(RowKey::new(TABLE_ENTITY, id(b"heron").to_stored().to_vec()), entity("memory.entity", "the heron stood in the shallows", &[]))]);
    let reply = ask(&cx(), &NoRows, &core, &AskArgs { reader_tokens: Some(1), ..light("heron") }, None).expect("answered");
    assert!(reply.rows.is_empty() && reply.cut.iter().all(|cut| cut.why == CutWhy::ReaderBudget) && !reply.cut.is_empty(), "{:?}", reply.cut);
    assert_eq!(reply.mark, Mark::Degraded);
    let empty = reply.empty.as_ref().expect("an empty reply says why");
    assert_eq!(empty.reason, "filter_matched_none");
    assert!(empty.hint.starts_with("Raise recall.reader_budget"), "{empty:?}");
    assert!(crate::tests::an_older_callers_copy_of_the_reply::reads_exactly(&reply), "the frozen form reads it: {:?}", reply.why);
}

/// The word read asks again, doubled, until it holds enough distinct RESULTS once its messages fold into their
/// turns (old `pipeline/execution/channels/text.rs` 501 to 505 and 555 to 566): message hits of one turn do not fill
/// it and keep later rows out.
#[test]
fn messages_of_one_turn_do_not_fill_the_word_read() {
    let turn_key = RowKey::new(TABLE_ENTITY, id(b"a turn").to_stored().to_vec());
    let hex = core_pack_api::base::hex::encode(&turn_key.key);
    let mut hits: Vec<(RowKey, Row)> = (0..100_u32).map(|n| (RowKey::new(TABLE_ENTITY, id(&n.to_be_bytes()).to_stored().to_vec()), entity(MESSAGE, "a heron", &[("turn", hex.clone())]))).collect();
    let record = Records::of(1).hits[0].clone();
    hits.push(record.clone());
    let core = Records::handing(BTreeMap::from([(turn_key.clone(), entity(TURN, "the turn", &[]))]), hits);
    let reply = ask(&cx(), &NoRows, &core, &light("heron"), None).expect("answered");
    assert_eq!(*core.searches.borrow(), vec![80, 160], "asked again: 80 hits held one result");
    assert!(reply.rows.iter().any(|row| row.key == record.0), "the later row is read and served: {:?}", reply.rows.iter().map(|row| &row.key).collect::<Vec<_>>());
}

/// The ceiling of a read of the words that stopped at so many rows.
fn words_stopped_at(at_most: u32) -> Why {
    let read = Read::Words;
    Why::ReadCeiling { read, at_most }
}

/// A round of these legs that does nothing with what they find and goes where `next` says.
fn round(legs: serde_json::Value, next: serde_json::Value) -> serde_json::Value {
    let fixed = json!({ "operations": [], "next": next });
    json!({ "gather": legs, "process": { "Fixed": fixed } })
}

/// The reply to an ask by the plan of these rounds that says no number of rows, over 330 rows any words find, each read a
/// millisecond of the act. The first three rows alone hold a `speaker`: a leg that asks for those meets its ceiling, at
/// 320 rows, when it is first made, and made again deeper it reads past the last row and meets none.
fn by_rounds(rounds: serde_json::Value, deadline_ms: Option<u64>) -> crate::forms::Reply {
    let heron = |n: u32| {
        let speaker = [("speaker", "user".to_owned())];
        let fields = if n < 3 { &speaker[..] } else { &[] };
        let key = RowKey::new(TABLE_ENTITY, id(&n.to_be_bytes()).to_stored().to_vec());
        (key, entity("memory.entity", "a heron", fields))
    };
    let rows: Vec<(RowKey, Row)> = (0..330).map(heron).collect();
    let core = Records {
        spent: Some(0),
        a_read_takes: 1_000,
        ..Records::handing(rows.iter().cloned().collect(), rows)
    };
    let plan = json!({ "Written": { "name": "mine", "rounds": rounds } });
    let asked = AskArgs {
        deadline_ms,
        plan: Some(serde_json::from_value(plan).expect("a plan reads")),
        ..light("heron")
    };
    ask(&cx(), &NoRows, &core, &asked, None).expect("answered")
}

/// How many rows each leg found, each time it was made.
fn finds(reply: &crate::forms::Reply) -> Vec<(&str, u32)> {
    let ran = reply.plan.as_ref().expect("the plan handed in");
    let finds = ran.legs.iter().map(|made| (made.leg.as_str(), made.hits));
    finds.collect()
}

/// A leg that says its own number of rows is not made again: the ceiling it met stays named, though the leg beside it that
/// reads the words too is made again and meets none.
#[test]
fn a_ceiling_stays_named_when_another_leg_of_its_round_goes_deeper() {
    let legs = json!([
        { "read": "recall.arm.words", "named": "a", "rows": 5, "fields": { "speaker": "user" } },
        { "read": "recall.arm.words", "named": "b" }
    ]);
    let reply = by_rounds(json!([round(legs, json!("Return"))]), None);
    assert_eq!(finds(&reply), [("a", 3), ("b", 80), ("b", 320), ("b", 330)]);
    assert_eq!(
        (reply.mark, reply.why),
        (Mark::Degraded, vec![words_stopped_at(320)])
    );
}

/// So does the ceiling a leg of the round before met, though the leg that is made again has its very name.
#[test]
fn a_ceiling_of_the_round_before_stays_named_when_a_leg_of_the_next_goes_deeper() {
    let words = "recall.arm.words";
    let of_the_user = json!([{ "read": words, "fields": { "speaker": "user" } }]);
    let rounds = json!([
        round(of_the_user, json!({ "Again": {} })),
        round(json!([{ "read": words }]), json!("Return"))
    ]);
    let reply = by_rounds(rounds, None);
    assert_eq!(
        finds(&reply),
        [(words, 3), (words, 80), (words, 320), (words, 330)]
    );
    assert_eq!(
        (reply.mark, reply.why),
        (Mark::Degraded, vec![words_stopped_at(320)])
    );
}

/// So does the ceiling a ranked leg's own search met, where that leg stopped at no limit and is not made again.
#[test]
fn a_ceiling_met_inside_a_ranked_leg_stays_named_when_the_words_beside_it_go_deeper() {
    let (ranked, words) = ("recall.arm.ranked", "recall.arm.words");
    let legs = json!([
        { "read": ranked, "fields": { "speaker": "user" } },
        { "read": words }
    ]);
    let reply = by_rounds(json!([round(legs, json!("Return"))]), None);
    assert_eq!(
        finds(&reply),
        [(ranked, 3), (words, 80), (words, 320), (words, 330)]
    );
    assert_eq!(
        (reply.mark, reply.why),
        (Mark::Degraded, vec![words_stopped_at(320)])
    );
}

/// A leg that is made again says its own ceiling anew, and past it names none: a read of the words, and a ranked search,
/// which stops here because a budget of one token has room for no row.
#[test]
fn a_leg_made_again_past_its_ceiling_names_it_no_more() {
    let user = json!({ "speaker": "user" });
    for leg in [
        json!({ "read": "recall.arm.words", "fields": user }),
        json!({ "read": "recall.arm.ranked", "fields": user, "with": { "tokens": "1" } }),
    ] {
        let reply = by_rounds(json!([round(json!([leg]), json!("Return"))]), None);
        assert!(finds(&reply).len() > 1, "it is made again: {leg}");
        assert_eq!((reply.mark, reply.why), (Mark::Full, vec![]), "{leg}");
    }
}

/// A leg that the deadline keeps from being made again met its ceiling all the same: the reply names both.
#[test]
fn a_leg_the_deadline_keeps_from_being_made_again_keeps_its_ceiling() {
    let legs = json!([
        { "read": "recall.arm.words", "named": "a" },
        { "read": "recall.arm.words", "named": "b", "fields": { "speaker": "user" } }
    ]);
    // Made once, the two legs take four reads. The fifth is the first leg's, made again.
    let reply = by_rounds(json!([round(legs, json!("Return"))]), Some(5));
    assert_eq!(finds(&reply), [("a", 80), ("b", 3), ("a", 320)]);
    let why = vec![words_stopped_at(320), Why::Deadline { deadline_ms: 5 }];
    assert_eq!((reply.mark, reply.why), (Mark::Partial, why));
}

/// The ceilings are named in the order the legs met them, each once, and by a reply that abstains too.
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

/// A Continue with kinds asked reads on until it holds the rows it passes over AND the rows asked: a first read that
/// holds the rows asked but not those too is asked again, so the step serves the rows asked while more stood.
#[test]
fn a_continue_with_kinds_asked_reads_past_the_rows_it_passes_over() {
    let kept = |n: u32, kind: &'static str| (RowKey::new(TABLE_RECORD, n.to_be_bytes().to_vec()), Row::new(Name::new(kind), place(), stamp(NOW_MS - 1_000), Vec::new()));
    let hits: Vec<(RowKey, Row)> = (0..300_u32).map(|n| kept(n, if n < 80 && n % 5 != 0 { "x.other" } else { "x.kept" })).collect();
    let core = Records::handing(BTreeMap::new(), hits);
    let asked = AskArgs { rows: Some(10), kinds: vec![Name::new("x.kept")], reader_tokens: Some(0), ..light("heron") };
    let first = super::step::step(&cx(), &NoRows, &core, &StepArgs { handle: None, step: Step::Search(asked) }).expect("a search");
    assert_eq!(first.rows.len(), 10);
    let next = super::step::step(&cx(), &NoRows, &core, &StepArgs { handle: first.handle, step: Step::Continue }).expect("a continue");
    assert_eq!(next.rows.len(), 10, "ten rows more, though the first read held 16 of the kind");
}

/// The plan is cut by the time the act has spent (`CoreCalls::act_spent_micros`): past the deadline, no read after
/// the first is made, and the reply is `partial`, naming the deadline, not an error; before it, every read is made.
#[test]
fn a_plan_past_its_deadline_makes_no_more_reads_and_is_partial() {
    let asked = AskArgs { vector: Some(vec![1.0, 0.0]), window: Some(TimeWindow { from_ms: None, until_ms: None, clock: Clock::Learned }), deadline_ms: Some(1), ..light("heron") };
    let core = Records { spent: Some(5_000), ..Records::of(3) };
    let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("not an error");
    assert_eq!(reply.mark, Mark::Partial);
    assert!(reply.why.contains(&Why::Deadline { deadline_ms: 1 }), "{:?}", reply.why);
    assert_eq!(reply.reads.iter().map(|made| made.read).collect::<Vec<_>>(), vec![Read::Words], "the first read only");
    assert_eq!(reply.rows.len(), 3, "the rows ranked by then are served");
    let core = Records { spent: Some(0), ..Records::of(3) };
    let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
    assert_eq!(reply.reads.iter().map(|made| made.read).collect::<Vec<_>>(), vec![Read::Words, Read::Vector, Read::Time], "before the deadline, every read");
    assert!(!reply.why.iter().any(|why| matches!(why, Why::Deadline { .. })), "{:?}", reply.why);
}

/// Past the deadline the reply is made of what the first read found by then, with no more work than that: the read is
/// not asked again for the results it is short of, and a row too long to serve whole is served as a passage of no more
/// bytes than a passage may have tokens, around a word asked for: no text is cut into tokens for it.
#[test]
fn past_its_deadline_a_read_is_not_asked_again_and_long_rows_are_served_by_their_bytes() {
    let field = "Water stood in the lower field. ".repeat(60);
    let said = format!("{field}We saw a heron. {field}");
    let turn = core_pack_api::base::hex::encode(&id(b"a turn").to_stored());
    let hit = |n: u32| {
        let key = RowKey::new(TABLE_ENTITY, id(&n.to_be_bytes()).to_stored().to_vec());
        (key, entity(MESSAGE, &said, &[("turn", turn.clone())]))
    };
    let hits = (0..100).map(hit).collect();
    let core = Records {
        spent: Some(5_000),
        ..Records::handing(BTreeMap::new(), hits)
    };
    let settings = BTreeMap::from([(crate::keys::PASSAGE_TOKENS, Value::Int(64))]);
    let asked = AskArgs {
        deadline_ms: Some(1),
        ..light("heron")
    };
    let reply = ask(
        &ActContext { settings, ..cx() },
        &NoRows,
        &core,
        &asked,
        None,
    );
    let reply = reply.expect("a deadline is not an error");
    assert_eq!(
        *core.searches.borrow(),
        [80],
        "asked once, though its hits are of one turn"
    );
    assert_eq!((reply.mark, reply.rows.is_empty()), (Mark::Partial, false));
    for row in &reply.rows {
        assert!(
            row.text.len() <= 64 && row.text.contains("heron"),
            "{:?}",
            row.text
        );
    }
}

/// Another pack's read that is a leg of the ask is told in its frame what is left of the deadline the caller named;
/// where none is named it is told none, whatever the effort's own is.
#[test]
fn another_packs_read_is_handed_what_is_left_of_a_named_deadline() {
    let plan = serde_json::json!({ "Written": { "name": "mine", "rounds": [{
        "gather": [{ "read": "quotes.find" }],
        "process": { "Fixed": { "operations": [], "next": "Return" } }
    }] } });
    let plan: PlanAsked = serde_json::from_value(plan).expect("a plan reads");
    for (deadline_ms, left) in [(Some(10), Some(7)), (None, None)] {
        let core = Records {
            spent: Some(3_000),
            ..Records::of(0)
        };
        let asked = AskArgs {
            deadline_ms,
            plan: Some(plan.clone()),
            ..light("heron")
        };
        ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
        assert_eq!(*core.handed_on.borrow(), [left]);
    }
}

/// A question no evidence is found for (here a malformed one) is answered `abstained`. Past the deadline the same reply
/// is `partial` and names the deadline, and does not say that there is no evidence: nobody knows what the reads it cut
/// would have found.
#[test]
fn a_reply_cut_by_its_deadline_does_not_say_that_there_is_no_evidence() {
    let malformed = "h".repeat(crate::evidence_floors::ANOMALOUS_REPEAT_RUN);
    let deadline = Why::Deadline { deadline_ms: 1 };
    let ends = [
        (0, Mark::Abstained, Why::NoEvidence),
        (5_000, Mark::Partial, deadline),
    ];
    for (spent, mark, why) in ends {
        let core = Records {
            spent: Some(spent),
            ..Records::of(3)
        };
        let asked = AskArgs {
            deadline_ms: Some(1),
            ..light(&malformed)
        };
        let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("not an error");
        assert_eq!((reply.mark, reply.why), (mark, vec![why]));
    }
}

/// An ask that names no deadline is cut only between its reads: the 100 ms of call mode keep a further one from being
/// made, and a reply that takes longer once they are made is whole. One that names those 100 ms keeps to them to its
/// end.
#[test]
fn an_ask_that_names_no_deadline_is_whole_once_its_reads_are_made() {
    for (deadline_ms, mark) in [(None, Mark::Full), (Some(100), Mark::Partial)] {
        // The read by words ends at 60 ms, and the one by time, begun before 100, at 120.
        let core = Records {
            spent: Some(0),
            a_read_takes: 60_000,
            ..Records::of(3)
        };
        let asked = AskArgs {
            effort: Some("call".into()),
            deadline_ms,
            ..light("heron")
        };
        let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
        let reads: Vec<Read> = reply.reads.iter().map(|made| made.read).collect();
        assert_eq!((reply.mark, reads), (mark, vec![Read::Words, Read::Time]));
    }
}

/// A reply made with less left to its deadline than the core needs to write the act down and to send the rows is not
/// with its caller by then: it is `partial` and names the deadline, though its reads were all made.
#[test]
fn a_reply_too_late_to_be_sent_by_its_deadline_is_partial_and_has_every_row() {
    for (deadline_ms, mark, why) in [
        (8, Mark::Partial, vec![Why::Deadline { deadline_ms: 8 }]),
        (9, Mark::Full, Vec::new()),
    ] {
        let core = Records {
            spent: Some(4_000),
            ..Records::of(3)
        };
        let asked = AskArgs {
            deadline_ms: Some(deadline_ms),
            ..light("heron")
        };
        let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
        assert_eq!((reply.mark, reply.why), (mark, why));
        assert_eq!((reply.reads.len(), reply.rows.len()), (2, 3));
    }
}

/// A spread over time reads as many times as deep as it has stretches: the rows of one day that match fill a read
/// alone, and the row of a week before is found and has its turn. With no spread the read is as deep as before.
#[test]
fn a_spread_reads_past_the_rows_of_a_day_that_fill_a_read_alone() {
    let row = |n: u32| {
        let when = if n < 100 { NOW_MS - 1_000 } else { NOW_MS - 7 * 86_400_000 };
        let key = RowKey::new(TABLE_RECORD, n.to_be_bytes().to_vec());
        (key, Row::new(Name::new("memory.record"), place(), stamp(when), Vec::new()))
    };
    for (spread_stretches, limit) in [(None, 80), (Some(2), 160)] {
        let core = Records::handing(BTreeMap::new(), (0..101).map(row).collect());
        let asked = AskArgs { spread_stretches, rows: Some(2), ..light("heron") };
        let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
        assert_eq!(*core.searches.borrow(), vec![limit]);
        let of_last_week = reply.rows.iter().any(|served| served.key == row(100).0);
        assert_eq!(of_last_week, spread_stretches.is_some(), "{:?}", reply.served_as);
    }
}

/// An entity with a document the reader is shown is served with both its label and its document
/// body (never its title alone): whole when short, as a matching passage when long, and whole
/// again on `Step::Expand`.
#[test]
fn an_entity_with_a_document_is_served_with_its_body_and_expands_whole() {
    use crate::forms::ServedText;
    let mut ctx = cx();
    ctx.settings.insert(
        crate::keys::PASSAGE_TOKENS,
        core_pack_api::decls::setting::Value::Int(256),
    );
    let key = RowKey::new(TABLE_ENTITY, id(b"note").to_stored().to_vec());
    let row = (key.clone(), entity("notes.note", "Morning brew", &[]));

    // Short body: label + body served whole.
    let short_body = "We switched to high mountain jasmine oolong.";
    let core = Records {
        document: Some(short_body.into()),
        ..Records::handing(BTreeMap::from([row.clone()]), vec![row.clone()])
    };
    let reply = ask(&ctx, &NoRows, &core, &light("oolong"), None).expect("answered");
    assert_eq!(reply.rows.len(), 1);
    assert_eq!(reply.rows[0].text, format!("Morning brew\n{short_body}"));
    assert!(reply.served_as.is_none(), "short entity body is served whole");

    // Long body: served as a matching passage, and Step::Expand opens label + full body.
    let filler = " Water stood in the lower field and nothing was sown there.".repeat(40);
    let long_body = format!("{filler} We found the verdigris lantern.{filler}");
    let core = Records {
        document: Some(long_body.clone()),
        ..Records::handing(BTreeMap::from([row.clone()]), vec![row])
    };
    let reply = ask(&ctx, &NoRows, &core, &light("verdigris lantern"), None).expect("answered");
    assert_eq!(reply.rows.len(), 1);
    assert!(
        reply.rows[0].text.contains("verdigris lantern"),
        "{}",
        reply.rows[0].text
    );
    let ServedText::Passage { whole } = &reply.served_as.expect("passage told").texts[0] else {
        panic!("expected a passage for a long note body");
    };
    let expanded = super::step::step(
        &ctx,
        &NoRows,
        &core,
        &StepArgs {
            handle: None,
            step: Step::Expand {
                reference: whole.clone(),
            },
        },
    )
    .expect("expanded");
    assert_eq!(expanded.rows.len(), 1);
    assert_eq!(expanded.rows[0].text, format!("Morning brew\n{long_body}"));
}

/// Of an ask for one class of writers, a message that is found is served as its turn where one of them wrote the turn, else
/// as itself where one wrote the message; where turns alone are asked for, as its turn or not at all.
#[test]
fn a_message_and_its_turn_are_each_held_to_who_wrote_it() {
    let key = |of: &[u8]| RowKey::new(TABLE_ENTITY, id(of).to_stored().to_vec());
    let (turn, message) = (key(b"a turn"), key(b"a message"));
    let of_turn = [("turn", core_pack_api::base::hex::encode(&turn.key))];
    let hit = entity(MESSAGE, "a heron by the river", &of_turn);
    let turn_row = entity(TURN, "the turn of the heron", &[]);
    for (class, kinds, expected) in [
        (WriterClass::Human, vec![], vec![&turn]),
        (WriterClass::Agent, vec![], vec![&message]),
        (WriterClass::Agent, vec![Name::new(TURN)], vec![]),
    ] {
        let given = BTreeMap::from([(turn.clone(), turn_row.clone())]);
        let core = Records {
            classes: BTreeMap::from([
                (turn.clone(), WriterClass::Human),
                (message.clone(), WriterClass::Agent),
            ]),
            ..Records::handing(given, vec![(message.clone(), hit.clone())])
        };
        let asked = AskArgs {
            kinds,
            writer_classes: Some(vec![class]),
            ..light("heron")
        };
        let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
        let served: Vec<&RowKey> = reply.rows.iter().map(|row| &row.key).collect();
        assert_eq!(served, expected, "{class:?} {:?}", asked.kinds);
    }
}

/// A message whose turn stands outside the places asked does not fold into it, so that a writer asked for wrote the turn
/// is nothing to it: it is not served, and takes no place of a row that is.
#[test]
fn a_message_takes_no_place_for_a_turn_that_stands_outside_the_places_asked() {
    let key = |of: &[u8]| RowKey::new(TABLE_ENTITY, id(of).to_stored().to_vec());
    let room = Place {
        project: Axis::One(id(b"a room")),
        ..place()
    };
    let in_the_room = |mut row: Row| {
        row.place = room;
        row
    };
    let (turn, message, note) = (key(b"a turn"), key(b"a message"), key(b"a note"));
    let of_turn = [("turn", core_pack_api::base::hex::encode(&turn.key))];
    let said = in_the_room(entity(MESSAGE, "a heron by the river", &of_turn));
    let noted = in_the_room(entity("memory.entity", "a heron", &[]));
    let given = BTreeMap::from([(turn.clone(), entity(TURN, "the turn of the heron", &[]))]);
    let core = Records {
        classes: BTreeMap::from([
            (turn, WriterClass::Human),
            (message.clone(), WriterClass::Agent),
            (note.clone(), WriterClass::Human),
        ]),
        ..Records::handing(given, vec![(message, said), (note.clone(), noted)])
    };
    let leg = json!({ "read": crate::arms::WORDS, "rows": 1 });
    let rounds = json!([round(json!([leg]), json!("Return"))]);
    let plan = json!({ "Written": { "name": "mine", "rounds": rounds } });
    let asked = AskArgs {
        plan: Some(serde_json::from_value(plan).expect("a plan reads")),
        inside: vec![room],
        writer_classes: Some(vec![WriterClass::Human]),
        ..light("heron")
    };
    let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
    let served: Vec<&RowKey> = reply.rows.iter().map(|row| &row.key).collect();
    assert_eq!(served, [&note]);
}

/// A leg asked from a turn passes over a message that would come back as that turn, and no other: where the turn is by a
/// writer who is not asked for, its message comes back as itself and is answered.
#[test]
fn a_leg_asked_from_a_turn_answers_its_message_where_another_wrote_the_turn() {
    let key = |of: &[u8]| RowKey::new(TABLE_ENTITY, id(of).to_stored().to_vec());
    let (turn, message) = (key(b"a turn"), key(b"a message"));
    let of_turn = [("turn", core_pack_api::base::hex::encode(&turn.key))];
    let hit = entity(MESSAGE, "a heron by the river", &of_turn);
    let turn_row = entity(TURN, "the turn of the heron", &[]);
    let leg = json!({ "read": crate::arms::WORDS, "seeds": [turn] });
    let rounds = json!([round(json!([leg]), json!("Return"))]);
    let plan = json!({ "Written": { "name": "mine", "rounds": rounds } });
    for (writer_classes, expected) in [
        (None, vec![]),
        (Some(vec![WriterClass::Human]), vec![]),
        (Some(vec![WriterClass::Agent]), vec![&message]),
    ] {
        let given = BTreeMap::from([(turn.clone(), turn_row.clone())]);
        let core = Records {
            classes: BTreeMap::from([
                (turn.clone(), WriterClass::Human),
                (message.clone(), WriterClass::Agent),
            ]),
            ..Records::handing(given, vec![(message.clone(), hit.clone())])
        };
        let asked = AskArgs {
            plan: Some(serde_json::from_value(plan.clone()).expect("a plan reads")),
            writer_classes,
            ..light("heron")
        };
        let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
        let served: Vec<&RowKey> = reply.rows.iter().map(|row| &row.key).collect();
        assert_eq!(served, expected, "{:?}", asked.writer_classes);
    }
}

/// The rows of writers not asked for are passed over before they count, however many there are: behind a thousand of them
/// the one row asked for is found by its words, in a window and among the rows nearest now.
#[test]
fn the_rows_of_other_writers_never_fill_a_read() {
    let searches = |asked: AskArgs| {
        let last = Records::of(1_001).hits[1_000].0.clone();
        let core = Records {
            classes: BTreeMap::from([(last.clone(), WriterClass::Human)]),
            ..Records::of(1_001)
        };
        let asked = AskArgs {
            writer_classes: Some(vec![WriterClass::Human]),
            ..asked
        };
        let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
        let served: Vec<RowKey> = reply.rows.into_iter().map(|row| row.key).collect();
        assert_eq!(served, [last]);
        core.searches.into_inner()
    };
    assert_eq!(searches(light("heron")), [80, 160, 320, 640, 1_280]);
    let window = Some(TimeWindow {
        clock: Clock::Learned,
        ..TimeWindow::default()
    });
    let in_a_window = AskArgs {
        window,
        ..light("")
    };
    for by_time in [in_a_window, light("")] {
        assert!(searches(by_time).is_empty());
    }
}

/// The vector of each row served is asked of the core, of none that was cut, and only for a caller who asks for them.
#[test]
fn a_vector_is_read_of_each_row_served_and_of_no_other() {
    for include_vectors in [None, Some(false), Some(true)] {
        let core = Records::of(5);
        let asked = AskArgs {
            rows: Some(2),
            include_vectors,
            ..light("heron")
        };
        let reply = ask(&cx(), &NoRows, &core, &asked, None).expect("answered");
        let served: Vec<RowKey> = reply.rows.into_iter().map(|row| row.key).collect();
        let expected = match include_vectors {
            Some(true) => (served, Some(vec![None, None])),
            _ => (Vec::new(), None),
        };
        assert_eq!((core.vectors_read.into_inner(), reply.vectors), expected);
    }
}

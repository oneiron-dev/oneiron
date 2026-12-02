//! The body against a stand-in of the core, for the ceilings of its reads: no test vault through the base host
//! holds the thousands of rows that meet them (a door there would loop hundreds of puts).

use super::ask::{PER_SCAN_CAP_FACTOR, TIME_READ_ROWS_AT_MOST, ask};
use crate::forms::{AskArgs, Clock, Read, Signal, TimeWindow, Why};
use crate::turn_fold::{MESSAGE, TURN};
use crate::time_score::MAX_SEARCH_LIMIT;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{EntityBody, Filter, Found, Hit, MemoryCalls, NewRecord, Query, RecordId, Seen, TABLE_ENTITY, TABLE_RECORD, WriteContext};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, Stamp, View};
use core_pack_api::{ActContext, BoundEnvelope, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall};
use std::cell::RefCell;
use std::collections::BTreeMap;

const TEST: Purpose = Purpose::new("recall.stand_in_test");
const NOW_MS: u64 = 1_000_000_000;

fn id(of: &[u8]) -> Id {
    Id::of(TEST, &[of])
}

fn not_made() -> Refusal {
    Refusal::new(crate::words::INPUT_REFUSED, "the stand-in of the core makes no such move")
}

struct NoRows;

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
/// rows of `given` by key; it keeps the limit of every read it is asked.
struct Records {
    hits: Vec<(RowKey, Row)>,
    given: BTreeMap<RowKey, Row>,
    searches: RefCell<Vec<usize>>,
    reads: RefCell<Vec<usize>>,
}

fn stamp(when: u64) -> Stamp {
    Stamp { who: id(b"member-a"), when: Moment(when), basis: id(b"an act"), machine: id(b"a machine") }
}

fn place() -> Place {
    Place::whole_world(id(b"a world"))
}

impl Records {
    fn of(records: usize) -> Records {
        let record = |n: usize| (RowKey::new(TABLE_RECORD, (n as u64).to_be_bytes().to_vec()), Row::new(Name::new("memory.record"), place(), stamp(NOW_MS - 1_000 - n as u64), Vec::new()));
        Records::handing(BTreeMap::new(), (0..records).map(record).collect())
    }
    fn handing(given: BTreeMap<RowKey, Row>, hits: Vec<(RowKey, Row)>) -> Records {
        Records { hits, given, searches: RefCell::new(Vec::new()), reads: RefCell::new(Vec::new()) }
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
    fn read_rows(&self, _view: &dyn View, table: &Name, _filter: &Filter, limit: usize) -> Vec<Seen> {
        if *table != TABLE_RECORD {
            return Vec::new();
        }
        self.reads.borrow_mut().push(limit);
        self.first(limit).map(|(_, (key, row))| Seen { key: key.clone(), row: row.clone() }).collect()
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
}

fn cx() -> ActContext {
    let actor = Holder::person(id(b"member-a"));
    ActContext { actor, for_whom: actor, place: place(), settings: Default::default(), at: Moment(NOW_MS), act: id(b"this act"), scope: ScopeValue::nothing(actor.id, Moment(NOW_MS)) }
}

fn light(question: &str) -> AskArgs {
    AskArgs { question: question.into(), effort: Some("light".into()), ..AskArgs::default() }
}

/// A word read that the kinds asked for leave short is asked again, doubled, only up to the fold cap (its first
/// limit, the list depth of 80, times 4), never to the whole vault; stopped there, the reply names the ceiling.
#[test]
fn a_read_short_of_the_kinds_asked_stops_doubling_at_the_fold_cap_and_says_so() {
    let core = Records::of(5_000);
    let reply = ask(&cx(), &NoRows, &core, &AskArgs { kinds: vec![Name::new("memory.claim")], ..light("heron") }, None).expect("answered");
    let fold_cap = 80 * PER_SCAN_CAP_FACTOR;
    assert_eq!(*core.searches.borrow(), vec![80, 160, fold_cap], "doubled to the fold cap and no further");
    assert!(reply.why.contains(&Why::ReadCeiling { read: Read::Words, at_most: fold_cap as u32 }), "{:?}", reply.why);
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

fn entity(kind: &'static str, label: &str, fields: &[(&str, String)]) -> Row {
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
    let hex: String = turn_key.key.iter().map(|byte| format!("{byte:02x}")).collect();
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

/// The cut to the reader's budget offers critical rows first: with room for one row, the critical one is kept
/// though an ordinary row ranks above it; a later, shorter row still fits what is left.
#[test]
fn the_reader_budget_keeps_the_critical_row_first() {
    use super::ask::cut_to_reader_budget;
    use crate::forms::{CutWhy, Served};
    let row = |name: &[u8], text: &str| Served { key: RowKey::new(TABLE_RECORD, name.to_vec()), version: id(name), kind: Name::new("memory.record"), place: place(), sources: Vec::new(), sources_not_shown: 0, score: 1.0, parts: Vec::new(), text: text.into() };
    let words = "the heron stood in the shallows of the river at dawn";
    let tokens = tiktoken_rs::o200k_base_singleton().count_ordinary(words) as u64;
    let mut served = vec![row(b"ordinary", words), row(b"critical", words), row(b"empty", "")];
    let cut = cut_to_reader_budget(&mut served, tokens, &|row: &Served| row.key.key == b"critical");
    assert_eq!(served.iter().map(|row| row.key.key.as_slice()).collect::<Vec<_>>(), vec![b"critical".as_slice(), b"empty"], "the critical row, then a row that still fits");
    assert_eq!(cut.iter().map(|cut| (cut.key.key.as_slice(), cut.why)).collect::<Vec<_>>(), vec![(b"ordinary".as_slice(), CutWhy::ReaderBudget)]);
}

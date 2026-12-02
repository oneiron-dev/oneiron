//! The body against a stand-in of the core, for the ceilings of its reads: no test vault through the base host
//! holds the thousands of rows that meet them (a door there would loop hundreds of puts).

use super::ask::{PER_SCAN_CAP_FACTOR, TIME_READ_ROWS_AT_MOST, ask};
use crate::forms::{AskArgs, Clock, Read, TimeWindow, Why};
use crate::time_score::MAX_SEARCH_LIMIT;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{Filter, Found, Hit, MemoryCalls, NewRecord, Query, RecordId, Seen, TABLE_RECORD, WriteContext};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, Stamp, View};
use core_pack_api::{ActContext, BoundEnvelope, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall};
use std::cell::RefCell;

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

/// A core whose Memory holds `records` records, every one a hit of any question and inside any window; it keeps
/// the limit of every read it is asked.
struct Records {
    records: usize,
    searches: RefCell<Vec<usize>>,
    reads: RefCell<Vec<usize>>,
}

impl Records {
    fn of(records: usize) -> Records {
        Records { records, searches: RefCell::new(Vec::new()), reads: RefCell::new(Vec::new()) }
    }
    fn first(&self, limit: usize) -> impl Iterator<Item = (RowKey, Row)> {
        let count = if limit == 0 { self.records } else { self.records.min(limit) };
        (0..count).map(|n| {
            let stamp = Stamp { who: id(b"member-a"), when: Moment(NOW_MS - 1_000 - n as u64), basis: id(b"an act"), machine: id(b"a machine") };
            (RowKey::new(TABLE_RECORD, (n as u64).to_be_bytes().to_vec()), Row::new(Name::new("memory.record"), Place::whole_world(id(b"a world")), stamp, Vec::new()))
        })
    }
}

impl MemoryCalls for Records {
    fn put_record(&self, _view: &dyn View, _kind: &KindDecl, _cx: &WriteContext, _new: NewRecord) -> Result<(RecordId, Batch), Refusal> {
        Err(not_made())
    }
    fn archive(&self, _view: &dyn View, _cx: &WriteContext, _key: &RowKey) -> Result<Batch, Refusal> {
        Err(not_made())
    }
    fn read_row(&self, _view: &dyn View, _key: &RowKey) -> Option<Row> {
        None
    }
    fn read_rows(&self, _view: &dyn View, table: &Name, _filter: &Filter, limit: usize) -> Vec<Seen> {
        if *table != TABLE_RECORD {
            return Vec::new();
        }
        self.reads.borrow_mut().push(limit);
        self.first(limit).map(|(key, row)| Seen { key, row }).collect()
    }
    fn plain_search(&self, _view: &dyn View, query: &Query) -> Vec<Found> {
        self.searches.borrow_mut().push(query.limit);
        let total = self.records as f32;
        self.first(query.limit).enumerate().map(|(n, (key, row))| Found { hit: Hit { row: key, score: 1.0 - n as f32 / (2.0 * total) }, row }).collect()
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
    ActContext { actor, for_whom: actor, place: Place::whole_world(id(b"a world")), settings: Default::default(), at: Moment(NOW_MS), act: id(b"this act"), scope: ScopeValue::nothing(actor.id, Moment(NOW_MS)) }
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

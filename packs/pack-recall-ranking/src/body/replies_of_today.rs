//! Today's answers, byte for byte: every effort crossed with what an ask may name, asked of the body against the
//! stand-in of the core, and one kept line for each in `replies_of_today.tsv`: its name, the hash of the reply's bytes,
//! and every read the body asked of the core, in order, with its limit and the rows it named. The lines were recorded
//! while an effort's reads still stood in code: they hold that an effort's own plan answers as the effort did, with the
//! same reads. A change that is meant to move an answer records them anew: the test prints each line it finds. When a
//! record came to say when it occurred (23 Dec 2026), the reads of the records by that clock joined the lines, and no
//! hash of a reply changed. Below them, over the same vault: how many rows a reply that abstains says the floors
//! withheld.
//!
//! The shipped value of `recall.rows.default` was 20 then, and every case still runs under it.

use super::ask::ask;
use super::stand_in_tests::{NoRows, Records, cx, entity, id, place};
use super::step::step;
use crate::evidence_floors::ANOMALOUS_REPEAT_RUN;
use crate::forms::{AskArgs, Clock, Mark, Read, Step, StepArgs, TimeWindow, Why};
use crate::{FLOOR_STRONG, FLOOR_WEAK, floor_pair, keys};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::document::{DocumentId, DocumentRead, Version};
use core_pack_api::rows::memory::{
    ApprovalState, BeliefState, ByClocks, ClaimBody, ClaimId, EntityId, Filter, Found, Hit,
    MemoryCalls, NewRecord, Query, RecordBody, RecordId, Seen, Source, SourcesOf, TABLE_ENTITY,
    TABLE_RECORD, WriteContext, Writer, WriterClass, claim_key,
};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, Stamp, View};
use core_pack_api::{
    ActContext, BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall, SettingsInForce,
};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

pub(super) const NOW: u64 = 1_797_984_000_000;
const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

/// The rows of the small vault, a line each. A record: its name, the hours since it was written, its words.
const RECORDS: &str = "\
r0 960 the heron stood in the shallows of the river at dawn
r1 72 a heron nests by the mill
r2 48 notes on the water level of the river this week
r3 24 minutes of the tuesday meeting
r4 2400 an old list of birds
r5 12 a parcel for the neighbours
r6 20 a letter from another world";
/// An entity: its name, its kind, the hours, the turn a message is of (t9 is given to nobody), its label.
const ENTITIES: &str = "\
e0 memory.contact 1200 - Ann of the heron watch
e1 x.project 1080 - river survey
e2 x.project 1056 - mill restoration
e3 x.place 1032 - the weir
e4 x.place 1008 - the upper marsh
e5 x.place 48 - the lower marsh
s0 session 24 - a session about herons
t0 talk.turn 480 - what the heron did today
t1 talk.turn 144 - where the nest is
m0 talk.message 480 t0 the heron came back
m1 talk.message 480 t0 a heron again
m2 talk.message 144 t1 by the mill, the heron
m3 talk.message 96 t9 a heron nobody asked about";
/// A claim: its name, the entity it is about, its predicate, the hours, the days from now it holds from and until, its
/// state, its value.
const CLAIMS: &str = "\
c0 e0 identity.role 720 .. stands keeper of the heron hide
c1 e1 status.phase 864 -10..30 stands running
c2 e1 status.phase 840 ..-5 stands planned
c3 e0 identity.role 1440 .. replaced a visitor
c4 e2 topic.note 480 .. withdrawn the mill is sold
c5 e2 topic.note 48 .. proposed the mill has a ghost
c6 e3 topic.note 792 -40..-20 stands the weir leaks
c7 e2 availability.week 72 -2..-1 stands closed
c8 e4 status.water 120 -30.. stands high
c9 e0 identity.role 720 .. unreadable -";
/// An entity that has a document: its name, the document's words.
const DOCUMENTS: &str = "\
e1 one heron was counted at the weir, two at the upper marsh and none below the mill
t1 the nest is in the old ash by the mill, and a heron has sat on it since the first warm week";
/// What a search for the heron finds, and what one by the near and by the faint vector does, best first.
const WORDS: &str = "r0 9.1 m0 7.7 r1 7.2 c0 6.0 c3 5.5 m1 5.1 c9 4.9 m3 4.4 e0 4.1 c5 3.9 s0 3.3 \
                     c2 2.6 m2 2.2 e1 1.1";
const NEAR: &str = "r1 0.82 r2 0.74 m2 0.66 c1 0.55 e2 0.41 c4 0.40 r4 0.21 c6 0.12 e4 0.05";
const FAINT: &str = "r4 0.21 c6 0.12 e4 0.05";
/// The space of the vectors the vault's own embedder makes.
pub(super) const EMBEDDER: &[u8] = b"the vault's own embedder";
/// The links of the graph: each effort walks a step further along the chain.
const LINKS: [(&str, &str); 5] = [
    ("e0", "e1"),
    ("e1", "e2"),
    ("e2", "e3"),
    ("e3", "e4"),
    ("e0", "e5"),
];

/// A vault over the stand-in: rows of Memory's three content tables, what a search finds of them, the links of the
/// graph and the rows a row was written from. It keeps every read it is asked, in order.
pub(super) struct Vault {
    core: Records,
    names: BTreeMap<RowKey, String>,
    words: Vec<(RowKey, f32)>,
    pub(super) near: Vec<(RowKey, f32)>,
    pub(super) faint: Vec<(RowKey, f32)>,
    sources: BTreeMap<RowKey, SourcesOf>,
    documents: BTreeMap<RowKey, &'static str>,
    /// The vault has an embedder of its own, which makes the vector of a question.
    pub(super) embeds: bool,
    /// The time of the act each read takes, in microseconds.
    pub(super) a_read_takes: u64,
    /// Rows returned across pages, counting repeated reads of the same row.
    page_rows: Cell<usize>,
    /// Each read and the row it named; a read that names several is there once for each.
    asked: RefCell<Vec<(String, Option<String>)>>,
}

impl Vault {
    fn of(rows: Vec<(String, RowKey, Row)>) -> Vault {
        let names = rows
            .iter()
            .map(|(name, key, _)| (key.clone(), name.clone()))
            .collect();
        let given = rows.into_iter().map(|(_, key, row)| (key, row)).collect();
        Vault {
            core: Records::handing(given, Vec::new()),
            names,
            words: Vec::new(),
            near: Vec::new(),
            faint: Vec::new(),
            sources: BTreeMap::new(),
            documents: BTreeMap::new(),
            embeds: false,
            a_read_takes: 0,
            page_rows: Cell::new(0),
            asked: RefCell::new(Vec::new()),
        }
    }

    pub(super) fn small() -> Vault {
        let mut rows = Vec::new();
        for line in RECORDS.lines() {
            let [name, hours, text] = parts(line);
            rows.push(record(name, "memory.record", hours, text));
        }
        // One of another world: the rows nearest now are those of the worlds the matches stand in.
        rows[6].2.place = Place::whole_world(id(b"another world"));
        for line in ENTITIES.lines() {
            let [name, kind, hours, turn, label] = parts(line);
            let turn = [("turn", hex::encode(&id(turn.as_bytes()).to_stored()))];
            let fields = if kind == "talk.message" {
                &turn[..]
            } else {
                &[]
            };
            let mut row = entity(kind, label, fields);
            row.stamp.when = hours_ago(hours);
            rows.push((
                name.into(),
                RowKey::by_id(TABLE_ENTITY, id(name.as_bytes())),
                row,
            ));
        }
        rows.extend(CLAIMS.lines().map(claim));

        let mut vault = Vault::of(rows);
        vault.words = vault.hits(WORDS);
        vault.near = vault.hits(NEAR);
        vault.faint = vault.hits(FAINT);
        let sources: [(&str, &[&str], usize); 4] = [
            ("r1", &["r0"], 1),
            ("c0", &["r0", "r1"], 0),
            ("c1", &[], 2),
            ("t0", &["m0", "m1"], 0),
        ];
        for (row, shown, not_shown) in sources {
            let shown = shown.iter().map(|name| vault.key(name)).collect();
            vault
                .sources
                .insert(vault.key(row), SourcesOf { shown, not_shown });
        }
        for line in DOCUMENTS.lines() {
            let [name, document] = parts(line);
            vault.documents.insert(vault.key(name), document);
        }
        vault
    }

    /// Many records that the heron's words find, one of a hundred of a rare kind.
    fn crowd() -> Vault {
        let kind = |n: u64| if n % 100 == 99 { "x.rare" } else { "x.other" };
        let row = |n: u64| {
            record(
                &format!("n{n}"),
                kind(n),
                &(40 * 24 + n).to_string(),
                "a heron",
            )
        };
        let mut vault = Vault::of((0..1_300).map(row).collect());
        let hits: Vec<String> = (0..1_300).map(|n| format!("n{n} {}", 2_000 - n)).collect();
        vault.words = vault.hits(&hits.join(" "));
        vault
    }

    pub(super) fn key(&self, name: &str) -> RowKey {
        let found = self.names.iter().find(|(_, named)| *named == name);
        found.expect("a row of the vault").0.clone()
    }

    pub(super) fn hits(&self, found: &str) -> Vec<(RowKey, f32)> {
        let keys: BTreeMap<&str, &RowKey> = self
            .names
            .iter()
            .map(|(key, name)| (name.as_str(), key))
            .collect();
        let words: Vec<&str> = found.split(' ').collect();
        let hit = |hit: &[&str]| (keys[hit[0]].clone(), hit[1].parse().expect("a score"));
        words.chunks(2).map(hit).collect()
    }

    fn keep(&self, read: String, of: impl IntoIterator<Item = RowKey>) {
        let name = |key: RowKey| self.names.get(&key).cloned().unwrap_or("?0".into());
        let mut of: Vec<Option<String>> = of.into_iter().map(|key| Some(name(key))).collect();
        if of.is_empty() {
            of.push(None);
        }
        self.asked
            .borrow_mut()
            .extend(of.into_iter().map(|of| (read.clone(), of)));
    }

    /// The rows of `table` the filter selects, in key order.
    fn selected(&self, table: &Name, filter: &Filter) -> Vec<Seen> {
        let of_table = self
            .core
            .given
            .iter()
            .filter(|(key, _)| key.table == *table);
        let seen = |(key, row): (&RowKey, &Row)| Seen {
            key: key.clone(),
            row: row.clone(),
        };
        of_table
            .filter(|(_, row)| filter.selects(row))
            .map(seen)
            .collect()
    }

    /// Every read asked, in order: reads of one kind that follow each other share its name, and rows numbered in turn
    /// are written as a run.
    fn reads(&self) -> String {
        let asked = self.asked.borrow();
        let mut kinds: Vec<(&str, Vec<&str>)> = Vec::new();
        for (read, of) in asked.iter() {
            match (kinds.last_mut(), of) {
                (Some((last, rows)), Some(of)) if last == read => rows.push(of),
                _ => kinds.push((read.as_str(), of.iter().map(String::as_str).collect())),
            }
        }
        let written = |(read, rows): &(&str, Vec<&str>)| {
            let numbered = |name: &str| (name[..1].to_owned(), name[1..].parse::<u32>().ok());
            let mut text = (*read).to_owned();
            for run in rows.chunk_by(|a, b| {
                let ((a, before), (b, after)) = (numbered(a), numbered(b));
                a == b && before.map(|n| n + 1) == after
            }) {
                text.push_str(&format!(" {}", run[0]));
                if let [_, .., last] = run {
                    text.push_str(&format!("-{}", &last[1..]));
                }
            }
            text
        };
        kinds.iter().map(written).collect::<Vec<_>>().join("; ")
    }
}

/// A line's first words, and its rest.
fn parts<const N: usize>(line: &'static str) -> [&'static str; N] {
    let parts: Vec<&str> = line.splitn(N, ' ').collect();
    parts.try_into().expect("a line of the vault")
}

fn hours_ago(hours: &str) -> Moment {
    Moment(NOW - hours.parse::<u64>().expect("hours") * HOUR)
}

fn row(kind: &'static str, hours: &str, body: &impl serde::Serialize) -> Row {
    let (who, when) = (id(b"member-a"), hours_ago(hours));
    let stamp = Stamp {
        who,
        when,
        basis: id(b"an act"),
        machine: id(b"a machine"),
    };
    Row::new(
        Name::new(kind),
        place(),
        stamp,
        postcard::to_allocvec(body).expect("a body encodes"),
    )
}

fn record(name: &str, kind: &'static str, hours: &str, text: &str) -> (String, RowKey, Row) {
    let body = RecordBody {
        text: text.into(),
        fields: BTreeMap::new(),
        writer: Writer {
            id: id(b"member-a"),
            class: WriterClass::Human,
        },
        source: Source::Observed,
        level: 0,
        occurred: None,
    };
    let key = RowKey::by_id(TABLE_RECORD, id(name.as_bytes()));
    (name.into(), key, row(kind, hours, &body))
}

fn claim(line: &'static str) -> (String, RowKey, Row) {
    let [name, about, predicate, hours, holds, state, value] = parts(line);
    let day = |days: &str| {
        let days: i64 = days.parse().ok()?;
        Some(Moment(NOW.saturating_add_signed(days * DAY as i64)))
    };
    let (from, until) = holds.split_once("..").expect("a window");
    let (belief, approval) = match state {
        "replaced" => (BeliefState::Replaced, ApprovalState::Approved),
        "withdrawn" => (BeliefState::Withdrawn, ApprovalState::Approved),
        "proposed" => (BeliefState::Believed, ApprovalState::Proposed),
        _ => (BeliefState::Believed, ApprovalState::Approved),
    };
    let subject = EntityId(id(about.as_bytes()));
    let body = ClaimBody {
        subject,
        predicate: Name::new(predicate),
        value: value.into(),
        holds: Window {
            from: day(from),
            until: day(until),
        },
        believed: Window::ALWAYS,
        writer: Writer {
            id: id(b"member-a"),
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: 0,
        belief,
        approval,
        supersedes: None,
        replaced_by: None,
    };
    let mut row = row("memory.claim", hours, &body);
    if state == "unreadable" {
        row.body.clear();
    }
    (
        name.into(),
        claim_key(subject, ClaimId(id(name.as_bytes()))),
        row,
    )
}

fn first<T>(mut rows: Vec<T>, limit: usize) -> Vec<T> {
    rows.truncate(if limit == 0 { usize::MAX } else { limit });
    rows
}

impl MemoryCalls for Vault {
    fn put_record(
        &self,
        view: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        new: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        self.core.put_record(view, kind, cx, new)
    }
    fn archive(&self, view: &dyn View, cx: &WriteContext, key: &RowKey) -> Result<Batch, Refusal> {
        self.core.archive(view, cx, key)
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        self.keep("row".into(), [key.clone()]);
        self.core.read_row(view, key)
    }
    fn read_rows(&self, _: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        self.keep(format!("rows {table} {limit}"), []);
        first(self.selected(table, filter), limit)
    }
    fn read_rows_after(
        &self,
        _view: &dyn View,
        table: &Name,
        filter: &Filter,
        prefix: &[u8],
        after: Option<&[u8]>,
        limit: usize,
    ) -> Vec<Seen> {
        self.keep(
            format!("{table} {limit} of"),
            [RowKey::new(TABLE_ENTITY, prefix)],
        );
        let mut rows = self.selected(table, filter);
        rows.retain(|seen| seen.key.key.starts_with(prefix));
        rows.retain(|seen| after.is_none_or(|after| *seen.key.key > *after));
        let page = first(rows, limit);
        self.page_rows.set(self.page_rows.get() + page.len());
        page
    }
    fn read_by_clocks(
        &self,
        _view: &dyn View,
        table: &Name,
        filter: &Filter,
        by: &ByClocks,
        limit: usize,
    ) -> Vec<Seen> {
        let clock = if by.holds.is_some() {
            "held"
        } else {
            "written"
        };
        self.keep(format!("{clock} {table} {limit}"), []);
        by.pick(table, self.selected(table, filter), limit)
    }
    fn plain_search(&self, _view: &dyn View, query: &Query) -> Vec<Found> {
        let (by, hits) = match (&query.words, &query.vector) {
            (Some(words), _) if words.contains("heron") => ("words", self.words.clone()),
            (Some(_), _) => ("words", Vec::new()),
            (None, Some(vector)) if vector[0] > 0.5 => ("vector", self.near.clone()),
            (None, _) => ("vector", self.faint.clone()),
        };
        let own = if query.vector_space == Some(id(EMBEDDER)) {
            "embedded "
        } else {
            ""
        };
        self.keep(format!("{own}{by} {}", query.limit), []);
        let found = |(row, score): (RowKey, f32)| Found {
            row: self.core.given[&row].clone(),
            hit: Hit { row, score },
        };
        first(hits, query.limit).into_iter().map(found).collect()
    }
    fn sources_of(&self, _view: &dyn View, row: &RowKey) -> Option<SourcesOf> {
        self.keep("sources".into(), [row.clone()]);
        self.sources.get(row).cloned()
    }
    fn read_document(&self, _view: &dyn View, entity: EntityId) -> Option<String> {
        let key = RowKey::by_id(TABLE_ENTITY, entity.0);
        self.keep("document of".into(), [key.clone()]);
        self.documents.get(&key).map(|text| (*text).to_owned())
    }
    fn read_at(
        &self,
        _view: &dyn View,
        document: DocumentId,
        _at: Option<&Version>,
    ) -> Option<DocumentRead> {
        let key = RowKey::by_id(TABLE_ENTITY, document.entity.0);
        self.keep("document of".into(), [key.clone()]);
        self.documents.get(&key).map(|text| DocumentRead {
            text: (*text).to_owned(),
            version: Version::default(),
            places: Vec::new(),
            skipped: Vec::new(),
            waiting: Vec::new(),
        })
    }
    fn graph_walk(&self, _view: &dyn View, seeds: &[Id], steps: u32) -> Vec<(Id, f32)> {
        let from = seeds.iter().map(|seed| RowKey::by_id(TABLE_ENTITY, *seed));
        self.keep(format!("walk {steps} from"), from);
        let links = LINKS.map(|(a, b)| (id(a.as_bytes()), id(b.as_bytes())));
        let mut far: BTreeMap<Id, u32> = seeds.iter().map(|seed| (*seed, 0)).collect();
        for step in 1..=steps {
            let ends = links.iter().flat_map(|&(a, b)| [(a, b), (b, a)]);
            let reached: Vec<(Id, Id)> = ends.filter(|(from, _)| far.contains_key(from)).collect();
            for (_, entity) in reached {
                far.entry(entity).or_insert(step);
            }
        }
        let weight = |(entity, far): (Id, u32)| (entity, 1.0 / (1.0 + far as f32));
        let mut reached: Vec<(Id, f32)> = far.into_iter().map(weight).collect();
        reached.sort_by(|a, b| b.1.total_cmp(&a.1));
        reached
    }
}

impl CoreCalls for Vault {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        self.core.call_verb(verb, input)
    }
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        self.core.stage_blob(bytes)
    }
    fn read_blob(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        self.core.read_blob(view, row, hash, range)
    }
    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        self.core.fill_outcome(call)
    }
    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        self.core.call_port(call, request, bound)
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
    /// Near the heron for a question of it, faint for any other. Within no time none is made, and nothing is asked.
    fn question_vector(&self, question: &str, within_ms: u64) -> Option<(Vec<f32>, Id)> {
        if !self.embeds || within_ms == 0 {
            return None;
        }
        self.keep(format!("embed within {within_ms}"), []);
        let near = question.contains("heron");
        let vector = if near { [1.0, 0.0] } else { [0.0, 1.0] };
        Some((vector.into(), id(EMBEDDER)))
    }
    fn act_spent_micros(&self) -> Result<u64, Refusal> {
        Ok(self.a_read_takes * self.asked.borrow().len() as u64)
    }
}

#[test]
fn a_walk_charges_each_place_for_the_claims_it_reads_even_where_they_overlap() {
    use super::walk::Walk;
    use core_pack_api::rows::scope::Axis;

    let mut vault = Vault::small();
    let project = Place {
        project: Axis::One(id(b"a project")),
        ..place()
    };
    // Both claims of e1 stand in the project and hence in the world too.
    for name in ["c1", "c2"] {
        let key = vault.key(name);
        vault.core.given.get_mut(&key).expect("a claim").place = project;
    }
    let filters = [project, place()].map(|inside| Filter {
        inside: Some(inside),
        ..Filter::default()
    });
    let walk = Walk {
        links: 0,
        inside: &[],
        filters: filters.into(),
        wants: &|_, _| true,
        limit: 4,
        read_at_most: 4,
        deadline: None,
    };
    let mut why = Vec::new();
    let seed = [vault.key("e1")];
    let found = walk.rows_from(&vault, &NoRows, &seed, &mut BTreeMap::new(), &mut why);
    assert_eq!(vault.page_rows.get(), walk.read_at_most - 1, "one entity");
    assert_eq!(found.len(), 2, "the repeated claim counts as one find");
    assert!(why.contains(&Why::ReadCeiling {
        read: Read::Walk,
        at_most: 4,
    }));
}

/// What every effort is asked with, by words, by a vector, by both and by neither.
const CROSSED: [&str; 19] = [
    "nothing more",
    "a window by occurred",
    "a window by learned",
    "a window by either",
    "a window by both",
    "seeds",
    "claims",
    "turns",
    "rows 0",
    "rows 5",
    "rows 2000",
    "a budget that cuts some",
    "a budget that cuts all",
    "a deadline past",
    "a deadline on the way",
    "a continue",
    "a spread over time",
    "passages",
    "an embedder",
];
/// What medium effort is asked once, by both: questions that find little, more of the loop's steps, the Settings; and,
/// by words alone, of a vault that has an embedder.
const ONCE: [&str; 28] = [
    "no effort named",
    "words that find nothing",
    "words that find nothing and a faint vector",
    "a faint vector alone",
    "a question that is no text",
    "a window with no end",
    "a window with no start",
    "a window, seeds and kinds at max",
    "a form of text",
    "a continue under a budget",
    "a widen",
    "a reader who is given no search",
    "a budget of the Setting",
    "rows and an effort of the Settings",
    "a short list of the Setting",
    "weights, half-lives and decay of the Settings",
    "floors of a kind in a space",
    "a spread over a window",
    "a spread, a continue",
    "a spread of rows that do not match",
    "passages, a spread and a form of text",
    "passages, a continue under a budget",
    "an embedder, a deadline past",
    "an embedder, a deadline on the way",
    "an embedder that comes too late",
    "an embedder, a continue",
    "an embedder, words that find nothing",
    "an embedder, floors of a kind in its space",
];
/// What medium effort is asked of the crowd, by words, where the reads meet their ceilings.
const OF_THE_CROWD: [&str; 6] = [
    "rows 0",
    "rows 2000",
    "a rare kind",
    "a rare kind, a continue",
    "a spread over time",
    "a rare kind, a spread",
];

/// One ask, and the step after it where it is the first of a loop.
#[derive(Default)]
struct Case {
    args: AskArgs,
    settings: SettingsInForce,
    then: Option<Step>,
    embeds: bool,
    a_read_takes: u64,
}

impl Case {
    fn of(effort: &str, by: &str, what: &str) -> Case {
        let mut case = Case::default();
        // The lines were recorded while the old engine embedder's pair stood for every space. The pack ships with no
        // pair now, so each ask names that one: with it set, every reply is what it was.
        let old_pair = ("default".to_owned(), floor_pair(FLOOR_WEAK, FLOOR_STRONG));
        case.settings
            .insert(keys::FLOOR, Value::Map([old_pair].into()));
        case.settings.insert(keys::ROWS_DEFAULT, Value::Int(20));
        case.args.effort = Some(effort.into());
        if by == "words" || by == "both" {
            case.args.question = "heron".into();
        }
        if by == "vector" || by == "both" {
            case.args.vector = Some(vec![1.0, 0.0]);
        }
        case.name(what);
        case
    }

    fn name(&mut self, what: &str) {
        self.embeds = what.starts_with("an embedder");
        let args = &mut self.args;
        match what {
            "nothing more" | "an embedder" => {}
            "an embedder, a deadline past" => {
                (args.deadline_ms, self.a_read_takes) = (Some(1), 5_000);
            }
            "an embedder, a deadline on the way" => {
                (args.deadline_ms, self.a_read_takes) = (Some(4), 1_000);
            }
            "an embedder that comes too late" => {
                (args.deadline_ms, self.a_read_takes) = (Some(6), 3_000);
            }
            "an embedder, a continue" => (args.rows, self.then) = (Some(5), Some(Step::Continue)),
            "an embedder, words that find nothing" => args.question = "a walrus".into(),
            "an embedder, floors of a kind in its space" => {
                self.settings.insert(keys::FLOOR, floors_in(id(EMBEDDER)));
            }
            "a window by occurred" => args.window = window(Clock::Occurred, Some(45), Some(15)),
            "a window by learned" => args.window = window(Clock::Learned, Some(45), Some(15)),
            "a window by either" => args.window = window(Clock::Either, Some(45), Some(15)),
            "a window by both" => args.window = window(Clock::Both, Some(45), Some(15)),
            "a window with no end" => args.window = window(Clock::Either, Some(6), None),
            "a window with no start" => args.window = window(Clock::Occurred, None, Some(6)),
            // An entity, a claim, a record (which has no entity) and a row nobody is given.
            "seeds" => {
                args.seeds = ["e2", "c6", "r0"]
                    .map(|name| Vault::small().key(name))
                    .into();
                args.seeds
                    .push(RowKey::by_id(TABLE_ENTITY, id(b"nobody's")));
            }
            "claims" => args.kinds = vec![Name::new("memory.claim")],
            "turns" => args.kinds = vec![Name::new("talk.turn")],
            "a rare kind" => args.kinds = vec![Name::new("x.rare")],
            "rows 0" => args.rows = Some(0),
            "rows 5" => args.rows = Some(5),
            "rows 2000" => args.rows = Some(2_000),
            "a budget that cuts some" => args.reader_tokens = Some(30),
            "a budget that cuts all" => args.reader_tokens = Some(1),
            "a deadline past" => (args.deadline_ms, self.a_read_takes) = (Some(1), 5_000),
            "a deadline on the way" => (args.deadline_ms, self.a_read_takes) = (Some(3), 1_000),
            "a continue" => (args.rows, self.then) = (Some(5), Some(Step::Continue)),
            "a continue under a budget" => {
                (args.reader_tokens, self.then) = (Some(11), Some(Step::Continue));
            }
            "a rare kind, a continue" => {
                args.kinds = vec![Name::new("x.rare")];
                (args.rows, self.then) = (Some(2), Some(Step::Continue));
            }
            "a widen" => (args.rows, self.then) = (Some(3), Some(Step::Widen)),
            "a spread over time" => args.spread_stretches = Some(3),
            "a spread over a window" => {
                args.window = window(Clock::Either, Some(45), Some(15));
                args.spread_stretches = Some(4);
            }
            "a spread, a continue" => {
                (args.rows, args.spread_stretches) = (Some(4), Some(4));
                self.then = Some(Step::Continue);
            }
            "a spread of rows that do not match" => {
                (args.question, args.vector) = (String::new(), None);
                args.spread_stretches = Some(3);
            }
            "a rare kind, a spread" => {
                args.kinds = vec![Name::new("x.rare")];
                (args.rows, args.spread_stretches) = (Some(5), Some(2));
            }
            "passages" => {
                self.settings.insert(keys::PASSAGE_TOKENS, Value::Int(4));
            }
            "passages, a spread and a form of text" => {
                self.settings.insert(keys::PASSAGE_TOKENS, Value::Int(4));
                (args.spread_stretches, args.form) = (Some(3), Some("json".into()));
            }
            "passages, a continue under a budget" => {
                self.settings.insert(keys::PASSAGE_TOKENS, Value::Int(4));
                (args.reader_tokens, self.then) = (Some(11), Some(Step::Continue));
            }
            "no effort named" => args.effort = None,
            "words that find nothing" => {
                (args.question, args.vector) = ("a walrus".into(), None);
            }
            "words that find nothing and a faint vector" => {
                (args.question, args.vector) = ("a walrus".into(), Some(vec![0.0, 1.0]));
            }
            "a faint vector alone" => {
                (args.question, args.vector) = (String::new(), Some(vec![0.0, 1.0]));
            }
            "a question that is no text" => args.question = "z".repeat(40),
            "a window, seeds and kinds at max" => {
                args.effort = Some("max".into());
                args.window = window(Clock::Either, Some(45), Some(15));
                args.seeds = vec![Vault::small().key("e1")];
                args.kinds = vec![Name::new("memory.claim"), Name::new("x.project")];
            }
            "a form of text" => args.form = Some("md".into()),
            "a reader who is given no search" => {
                args.reader = Some("small".into());
                let none = [("small".to_owned(), Value::Text("none".into()))];
                self.settings
                    .insert(keys::READER_BUDGET, Value::Map(none.into()));
            }
            "a budget of the Setting" => {
                self.settings
                    .insert(keys::READER_BUDGET, ints(&[("default", 20)]));
            }
            "rows and an effort of the Settings" => {
                args.effort = None;
                self.settings.insert(keys::ROWS_DEFAULT, Value::Int(4));
                self.settings
                    .insert(keys::EFFORT_DEFAULT, Value::Text("high".into()));
            }
            "a short list of the Setting" => {
                self.settings.insert(keys::FUSION_LIST_DEPTH, Value::Int(4));
                self.settings.insert(keys::ROWS_DEFAULT, Value::Int(3));
            }
            "weights, half-lives and decay of the Settings" => {
                let weights = ints(&[("relevance", 200), ("recency", 700)]);
                let half_lives = ints(&[("memory.record", 7), ("default", 90)]);
                let decay = ints(&[("durable_days", 30), ("floor", 200)]);
                self.settings.insert(keys::BLEND_WEIGHTS, weights);
                self.settings.insert(keys::DECAY_HALF_LIFE, half_lives);
                self.settings.insert(keys::DECAY_ACCESS, decay);
            }
            "floors of a kind in a space" => {
                let space = id(b"a space of vectors");
                args.vector_space = Some(space);
                self.settings.insert(keys::FLOOR, floors_in(space));
            }
            _ => panic!("no such ask: {what}"),
        }
    }

    /// The kept line of this ask.
    fn line(&self, name: &str, mut vault: Vault) -> String {
        (vault.embeds, vault.a_read_takes) = (self.embeds, self.a_read_takes);
        let settings = self.settings.clone();
        let cx = ActContext {
            at: Moment(NOW),
            settings,
            ..cx()
        };
        let bytes = match &self.then {
            None => {
                let reply = ask(&cx, &NoRows, &vault, &self.args, None).expect("answered");
                postcard::to_allocvec(&reply).expect("a reply encodes")
            }
            Some(then) => {
                let steps = [Step::Search(self.args.clone()), then.clone()];
                let mut handle = None;
                let mut bytes = Vec::new();
                for one in steps {
                    let args = StepArgs {
                        handle: handle.take(),
                        step: one,
                    };
                    let reply = step(&cx, &NoRows, &vault, &args).expect("a step answers");
                    bytes.extend(postcard::to_allocvec(&reply).expect("a reply encodes"));
                    handle = reply.handle;
                }
                bytes
            }
        };
        format!("{name}\t{}\t{}", &id(&bytes).to_hex()[2..18], vault.reads())
    }
}

/// A window from and until so many days ago.
fn window(clock: Clock, from: Option<u64>, until: Option<u64>) -> Option<TimeWindow> {
    let moment = |days: u64| NOW - days * DAY;
    Some(TimeWindow {
        from_ms: from.map(moment),
        until_ms: until.map(moment),
        clock,
    })
}

/// High floors, and low ones for one kind in `space`.
fn floors_in(space: Id) -> Value {
    let of_kind = format!("{}/x.project", space.to_hex());
    let floors = [
        ("default".to_owned(), ints(&[("weak", 75), ("strong", 80)])),
        (of_kind, ints(&[("weak", 5), ("strong", 9)])),
    ];
    Value::Map(floors.into())
}

fn ints(entries: &[(&str, i64)]) -> Value {
    let entry = |(name, value): &(&str, i64)| ((*name).to_owned(), Value::Int(*value));
    Value::Map(entries.iter().map(entry).collect())
}

#[test]
fn every_effort_answers_as_it_did_to_the_byte_with_the_same_reads() {
    let mut found = Vec::new();
    for effort in ["light", "medium", "high", "xhigh", "max", "call"] {
        for by in ["words", "vector", "both", "neither"] {
            for what in CROSSED {
                let name = format!("{effort}, {by}, {what}");
                found.push(Case::of(effort, by, what).line(&name, Vault::small()));
            }
        }
    }
    found.extend(ONCE.map(|what| {
        let by = if what.starts_with("an embedder") {
            "words"
        } else {
            "both"
        };
        Case::of("medium", by, what).line(what, Vault::small())
    }));
    found.extend(OF_THE_CROWD.map(|what| {
        Case::of("medium", "words", what).line(&format!("the crowd, {what}"), Vault::crowd())
    }));
    for line in &found {
        println!("{line}");
    }
    let kept: Vec<&str> = include_str!("replies_of_today.tsv").lines().collect();
    let moved: Vec<String> = found
        .iter()
        .zip(kept.iter().copied().chain(std::iter::repeat("no line")))
        .filter(|(found, kept)| found != kept)
        .map(|(found, kept)| format!("kept:  {kept}\nfound: {found}"))
        .collect();
    let first = moved.iter().take(5).cloned().collect::<Vec<_>>().join("\n");
    let (moves, asks) = (moved.len(), found.len());
    assert!(
        moved.is_empty(),
        "{moves} of {asks} asks moved, the first:\n{first}"
    );
    assert_eq!(asks, kept.len(), "a kept line is of no ask");
}

/// The space of the vector the questions below are asked by.
const FLOORED: &[u8] = b"a space with floors of its own";

/// An act in whose Settings a record has this pair of floors in that space, in hundredths, and nothing else has any.
fn under(weak: i64, strong: i64) -> ActContext {
    let records = format!("{}/memory.record", id(FLOORED).to_hex());
    let pair = ints(&[("weak", weak), ("strong", strong)]);
    ActContext {
        at: Moment(NOW),
        settings: [(keys::FLOOR, Value::Map([(records, pair)].into()))].into(),
        ..cx()
    }
}

/// The small vault, of which that vector finds these records.
fn finding(near: &str) -> Vault {
    let mut vault = Vault::small();
    vault.near = vault.hits(near);
    vault
}

fn by_vector(question: &str) -> AskArgs {
    AskArgs {
        question: question.into(),
        vector: Some(vec![1.0, 0.0]),
        vector_space: Some(id(FLOORED)),
        ..AskArgs::default()
    }
}

/// How many records the vector found and how many the floors withheld, as the reply to `question` says it under the floors
/// 0.60 and 0.70. No word of it stands in a row, and the reply abstains.
fn found_and_withheld(question: &str, near: &str) -> (u32, u32) {
    let (vault, asked) = (finding(near), by_vector(question));
    let reply = ask(&under(60, 70), &NoRows, &vault, &asked, None).expect("answered");
    assert_eq!(
        (reply.mark, reply.why, reply.rows.len()),
        (Mark::Abstained, vec![Why::NoEvidence], 0)
    );
    let found = reply.reads.iter().filter(|made| made.read == Read::Vector);
    let found = found.map(|made| made.hits).sum();
    (found, reply.withheld_by_floor)
}

/// The best score stands well clear of the next, so that they are no flat list.
#[test]
fn a_reply_that_abstains_with_every_score_under_its_floor_counts_each_row_it_held_back() {
    let told = found_and_withheld("a walrus", "r1 0.55 r2 0.40 r4 0.25");
    assert_eq!(told, (3, 3));
}

/// None of the scores lies under the weak floor, and none is strong.
#[test]
fn a_reply_that_abstains_by_its_flat_scores_counts_each_row_it_held_back() {
    let told = found_and_withheld("a walrus", "r1 0.66 r2 0.65 r4 0.64");
    assert_eq!(told, (3, 3));
}

/// The rows of the first case, which its floors would hold back too.
#[test]
fn a_reply_that_abstains_because_its_question_is_malformed_counts_no_row() {
    let malformed = "z".repeat(ANOMALOUS_REPEAT_RUN);
    let told = found_and_withheld(&malformed, "r1 0.55 r2 0.40 r4 0.25");
    assert_eq!(told, (3, 0));
}

/// The floors are raised between two steps of a loop: the second abstains, and of the three rows found its caller has one.
#[test]
fn a_step_that_abstains_does_not_count_the_row_the_step_before_it_served() {
    let vault = finding("r1 0.55 r2 0.40 r4 0.25");
    let stepped = |cx: &ActContext, handle: Option<Vec<u8>>, one: Step| {
        let args = StepArgs { handle, step: one };
        step(cx, &NoRows, &vault, &args).expect("a step answers")
    };
    let for_one_row = AskArgs {
        rows: Some(1),
        ..by_vector("a walrus")
    };
    let first = stepped(&under(10, 90), None, Step::Search(for_one_row));
    let next = stepped(&under(60, 70), first.handle, Step::Continue);
    assert_eq!((first.rows.len(), next.mark), (1, Mark::Abstained));
    assert_eq!(next.withheld_by_floor, 2);
}

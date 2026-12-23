//! The list of tasks a block may show: the forms of `tasks.list`, spelled again from its published names, byte for byte
//! (a pack's crate names no other pack's crate). `hosts/home/tests/context_definition.rs` reads
//! an answer of the real verb.

use crate::forms::{Cell, CellValue, TypedRow};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::definition::{CellTest, Query};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::Deserialize;

pub(super) const LIST: Name = Name::new("tasks.list");

/// The cell that is `true` of a task that is not done: a block that tests it asks for those alone.
pub(super) const LIVE: &str = "live";
/// The cell of the moment a task was made: a block that orders by it, newest first, asks for that order.
const MADE: &str = "made";

/// The input of `tasks.list` a block's own fields come to: the live alone, the newest first, so many.
pub(super) fn asked(query: &Query, most: usize) -> Vec<u8> {
    let live = |test: &CellTest| test.cell == LIVE && test.is == ["true"];
    let live_only = query.filter.iter().any(live);
    let newest = query.sort.first();
    let newest_first = newest.is_some_and(|key| key.cell == MADE && key.descending);
    let count = u32::try_from(most).unwrap_or(u32::MAX);
    let none: Option<Id> = None;
    // asked, origin, role, live_only, count, after, ready_only, cut, stamp_only, newest_first
    let of_whom = (&none, &none, None::<u8>);
    let input = (of_whom, live_only, count, &none, [false; 3], newest_first);
    postcard::to_allocvec(&input).expect("plain data")
}

#[derive(Clone, Copy, Deserialize)]
enum Role {
    Task,
    Goal,
    Milestone,
    Habit,
    Checkin,
    Ask,
}

#[derive(Clone, Copy, Deserialize)]
enum State {
    Open,
    Assigned,
    Taken,
    Blocked,
    Unconfirmed,
    Done,
    Failed,
    Cancelled,
    Forked,
    Asked,
    Settled,
    Withdrawn,
}

type AskOption = (String, String);
type Judged = (u32, Id);

#[derive(Deserialize)]
enum Decide {
    First,
    All { _answer: String },
    AtLeast { _count: u16, _answer: String },
}

#[derive(Deserialize)]
struct AskSpec {
    _what: String,
    _options: Vec<AskOption>,
    _rec: Option<AskOption>,
    _who: Vec<Id>,
    _need: u16,
    _decide: Option<Decide>,
    _until: Option<Moment>,
    _default: Branch,
    _consult: bool,
}

#[derive(Deserialize)]
enum Branch {
    Proceed,
    Hold,
    AskMe,
}

#[derive(Deserialize)]
enum Settled {
    Decided { _option: String },
    Collected { _words: Vec<(Id, String)> },
    ByDefault { _branch: Branch },
    NoAnswer,
    No,
    Conflict,
}

#[derive(Deserialize)]
struct Brief {
    _objective: String,
    _intent: String,
    _limits: Vec<String>,
    _read_first: Vec<String>,
    _done_means: Vec<String>,
    _ask_when: Vec<String>,
}

#[derive(Deserialize)]
enum Outcome {
    Done,
    Failed,
}

#[derive(Deserialize)]
struct ResultSeen {
    _outcome: Outcome,
    _text: String,
    _attempt: Option<Id>,
    _by: Id,
    _behind: Option<Id>,
    _judged: Option<Judged>,
}

#[derive(Deserialize)]
struct WordSeen {
    _by: Id,
    _option: String,
    _evidence: Vec<Id>,
    _counted: bool,
}

#[derive(Deserialize)]
struct AskSeen {
    _asker: Id,
    _spec: AskSpec,
    _words: Vec<WordSeen>,
    _settlement: Option<Settled>,
}

#[derive(Deserialize)]
struct TaskSeen {
    _task: Id,
    line: String,
    role: Role,
    state: State,
    ready: bool,
    _parent: Option<Id>,
    _waits_on: Vec<Id>,
    due: Option<Moment>,
    _type_ref: Option<Id>,
    owner: Option<Id>,
    assignee: Option<Id>,
    _holder: Option<Id>,
    _attempt: Option<Id>,
    _partner: Option<Id>,
    _open_to_take: bool,
    _watch: bool,
    _blocked_on: Vec<Id>,
    _fork: Option<(Id, Id)>,
    _brief: Option<Brief>,
    _result: Option<ResultSeen>,
    _ask: Option<AskSeen>,
    key: RowKey,
    _done_at: Option<Moment>,
}

fn role(role: Role) -> Name {
    match role {
        Role::Task => Name::new("task"),
        Role::Goal => Name::new("goal"),
        Role::Milestone => Name::new("milestone"),
        Role::Habit => Name::new("habit"),
        Role::Checkin => Name::new("checkin"),
        Role::Ask => Name::new("ask"),
    }
}

fn state(state: State) -> Name {
    match state {
        State::Open => Name::new("open"),
        State::Assigned => Name::new("assigned"),
        State::Taken => Name::new("taken"),
        State::Blocked => Name::new("blocked"),
        State::Unconfirmed => Name::new("unconfirmed"),
        State::Done => Name::new("done"),
        State::Failed => Name::new("failed"),
        State::Cancelled => Name::new("cancelled"),
        State::Forked => Name::new("forked"),
        State::Asked => Name::new("asked"),
        State::Settled => Name::new("settled"),
        State::Withdrawn => Name::new("withdrawn"),
    }
}

/// The tasks of an answer, in its order, each with the cells a line shows; `None`: it does not read.
pub(super) fn rows(output: &[u8]) -> Option<Vec<TypedRow>> {
    let (tasks, _) = postcard::take_from_bytes::<Vec<(u32, TaskSeen)>>(output).ok()?;
    let row = |(_, seen): (u32, TaskSeen)| {
        let cell = |label: &str, value| Cell {
            label: label.to_owned(),
            value,
        };
        let mut cells = vec![
            cell("line", CellValue::Text(seen.line)),
            cell("state", CellValue::Word(state(seen.state))),
            cell("role", CellValue::Word(role(seen.role))),
            cell("ready", CellValue::Flag(seen.ready)),
        ];
        cells.extend(seen.due.map(|due| cell("due", CellValue::At(due))));
        let people = [("owner", seen.owner), ("assignee", seen.assignee)];
        for (label, person) in people {
            cells.extend(person.map(|person| cell(label, CellValue::Person(person))));
        }
        TypedRow {
            key: seen.key,
            cells,
            verbs: Vec::new(),
            pinned: false,
        }
    };
    Some(tasks.into_iter().map(row).collect())
}

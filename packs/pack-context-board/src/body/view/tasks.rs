//! The list of tasks a block may show: the forms of `tasks.list`, spelled again from its published names, byte for byte
//! (a pack's crate names no other pack's crate). `hosts/home/tests/context_definition.rs` reads
//! an answer of the real verb.

use super::sources::encoded;
use crate::forms::{Cell, CellValue, TypedRow, WhyOmitted};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::definition::{CellTest, Query};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub(super) const LIST: Name = Name::new("tasks.list");

/// The cell that is `true` of a task that has not ended.
const LIVE: &str = "live";
/// The cell of when a task was made. The list does not tell the moment, but gives its tasks in that order where it is
/// asked to: the cell is a task's number in it, and the first one made has the lowest.
const MADE: &str = "made";

/// The input of the list.
#[derive(Serialize)]
struct Input {
    asked: Option<Id>,
    origin: Option<Id>,
    role: Option<u8>,
    live_only: bool,
    count: u32,
    after: Option<Id>,
    ready_only: bool,
    cut: bool,
    stamp_only: bool,
    newest_first: bool,
}

impl Input {
    /// The input these bytes are. They may end before any field: it is none, nought or false then.
    fn read(mut bytes: &[u8]) -> Option<Input> {
        let bytes = &mut bytes;
        let input = Input {
            asked: field(bytes)?,
            origin: field(bytes)?,
            role: field(bytes)?,
            live_only: field(bytes)?,
            count: field(bytes)?,
            after: field(bytes)?,
            ready_only: field(bytes)?,
            cut: field(bytes)?,
            stamp_only: field(bytes)?,
            newest_first: field(bytes)?,
        };
        bytes.is_empty().then_some(input)
    }
}

fn field<T: DeserializeOwned + Default>(bytes: &mut &[u8]) -> Option<T> {
    if bytes.is_empty() {
        return Some(T::default());
    }
    let (value, rest) = postcard::take_from_bytes(bytes).ok()?;
    *bytes = rest;
    Some(value)
}

/// A list read to its end.
pub(super) struct List {
    pub tasks: Vec<Task>,
    /// The most tasks its input asks for.
    pub most: usize,
    /// How many rows at the place read as no task.
    unreadable: u32,
}

/// A task of a list.
pub(super) struct Task {
    /// Its cells, with [`LIVE`] and [`MADE`]: a block may test and order by them, and no line shows them.
    pub row: TypedRow,
    /// The other tasks it names: those it waits on, by which it is ready or is not, and the one it is a part of.
    names: Vec<Id>,
    /// Its bytes in the answer.
    given: Vec<u8>,
}

impl Task {
    /// The rows of the task and of those it names.
    pub fn rows(&self) -> impl Iterator<Item = RowKey> {
        let names = self.names.iter();
        let named = names.map(|task| RowKey::by_id(TABLE_ENTITY, *task));
        named.chain([self.row.key.clone()])
    }

    /// The row a line is drawn of.
    pub fn drawn(mut self) -> TypedRow {
        let shown = |cell: &Cell| cell.label != LIVE && cell.label != MADE;
        self.row.cells.retain(shown);
        self.row
    }
}

impl List {
    /// The verb's answer with the tasks that are left here, in this order, of the `total` there are.
    pub fn output(&self, total: u64) -> Vec<u8> {
        let mut output = encoded(&self.tasks.len());
        output.extend(self.tasks.iter().flat_map(|task| &task.given));
        let more = total > self.tasks.len() as u64;
        output.extend(encoded(&(more, self.unreadable, None::<Id>)));
        output
    }
}

/// The list a block asks for, read from page to page to its end: the block's own tests, order and number are of every
/// task there is, not of those that stand on one page. `args`: the input an author wrote, empty where nobody did.
/// `ask`: puts an input to the verb.
pub(super) fn whole(
    query: &Query,
    args: &[u8],
    mut ask: impl FnMut(Vec<u8>) -> Result<Vec<u8>, WhyOmitted>,
) -> Result<List, WhyOmitted> {
    let mut input = Input::read(args).ok_or(WhyOmitted::Unreadable)?;
    let mut list = List {
        tasks: Vec::new(),
        most: match input.count {
            0 => usize::MAX,
            count => usize::try_from(count).unwrap_or(usize::MAX),
        },
        unreadable: 0,
    };
    // A page is as long as the verb lets one be.
    input.count = u32::MAX;
    if args.is_empty() {
        let live = |test: &CellTest| test.cell == LIVE && test.is == ["true"];
        input.live_only = query.filter.iter().any(live);
    }
    let tested = query.filter.iter().map(|test| &test.cell);
    let mut cells = tested.chain(query.sort.iter().map(|key| &key.cell));
    input.newest_first |= cells.any(|cell| cell == MADE);
    loop {
        let page = page(&ask(encoded(&input))?).ok_or(WhyOmitted::Unreadable)?;
        list.tasks.extend(page.tasks);
        // In an order of its own the verb walks the whole place for each page, and counts for all of it.
        let of_all = input.newest_first || input.ready_only;
        let before = if of_all { 0 } else { list.unreadable };
        list.unreadable = page.unreadable.saturating_add(before);
        if page.next.is_none() || page.next == input.after {
            break;
        }
        input.after = page.next;
    }
    if input.newest_first {
        for (task, number) in list.tasks.iter_mut().rev().zip(1..) {
            task.row.cells.push(cell(MADE, CellValue::Int(number)));
        }
    }
    Ok(list)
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
    parent: Option<Id>,
    waits_on: Vec<Id>,
    due: Option<Moment>,
    _type_ref: Option<Id>,
    owner: Option<Id>,
    assignee: Option<Id>,
    _holder: Option<Id>,
    _attempt: Option<Id>,
    _partner: Option<Id>,
    _open_to_take: bool,
    _watch: bool,
    blocked_on: Vec<Id>,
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

fn cell(label: &str, value: CellValue) -> Cell {
    Cell {
        label: label.to_owned(),
        value,
    }
}

/// The task the list gave these bytes of.
fn task(seen: TaskSeen, given: &[u8]) -> Task {
    let ended = matches!(
        seen.state,
        State::Done | State::Failed | State::Cancelled | State::Settled | State::Withdrawn
    );
    let mut cells = vec![
        cell("line", CellValue::Text(seen.line)),
        cell("state", CellValue::Word(state(seen.state))),
        cell("role", CellValue::Word(role(seen.role))),
        cell("ready", CellValue::Flag(seen.ready)),
        cell(LIVE, CellValue::Flag(!ended)),
    ];
    cells.extend(seen.due.map(|due| cell("due", CellValue::At(due))));
    let people = [("owner", seen.owner), ("assignee", seen.assignee)];
    for (label, person) in people {
        cells.extend(person.map(|person| cell(label, CellValue::Person(person))));
    }
    let row = TypedRow {
        key: seen.key,
        cells,
        verbs: Vec::new(),
        pinned: false,
    };
    let waits = seen.waits_on.into_iter().chain(seen.blocked_on);
    Task {
        row,
        names: waits.chain(seen.parent).collect(),
        given: given.to_vec(),
    }
}

/// One answer of the list.
struct Page {
    tasks: Vec<Task>,
    unreadable: u32,
    /// Where the next page goes on.
    next: Option<Id>,
}

/// The page an answer is; `None`: it does not read.
fn page(answer: &[u8]) -> Option<Page> {
    let (count, mut rest) = postcard::take_from_bytes::<usize>(answer).ok()?;
    let mut tasks = Vec::new();
    for _ in 0..count {
        let ((_, seen), after) = postcard::take_from_bytes::<(u32, TaskSeen)>(rest).ok()?;
        tasks.push(task(seen, &rest[..rest.len() - after.len()]));
        rest = after;
    }
    type End = (bool, u32, Option<Id>);
    let ((_, unreadable, next), _) = postcard::take_from_bytes::<End>(rest).ok()?;
    Some(Page {
        tasks,
        unreadable,
        next,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::definition::SortKey;

    fn id(number: u8) -> Id {
        Id::of(Purpose::new("board.tests"), &[&[number]])
    }

    /// An answer of the verb with these tasks, each in the state of its own number, and nothing more said of it.
    fn answer(tasks: std::ops::Range<u8>, next: Option<Id>) -> Vec<u8> {
        let task = |number: u8| {
            // Its depth, the task, its line, role and state, and that it is ready; sixteen fields that say nothing;
            // its key, and no moment it was done at.
            let begins = (0_u32, id(number), "a line", 0_u8, number, true);
            let key = RowKey::by_id(TABLE_ENTITY, id(number));
            [encoded(&begins), vec![0; 16], encoded(&key), vec![0]].concat()
        };
        let mut answer = encoded(&tasks.len());
        answer.extend(tasks.flat_map(task));
        answer.extend(encoded(&(next.is_some(), 0_u32, next)));
        answer
    }

    /// The verb gives two tasks, then a page that holds none and is not the last, then the others: a block's tests,
    /// order and count are of all twelve, and what it hands on is one whole answer of the verb.
    #[test]
    fn a_list_is_read_from_page_to_page_to_its_end() {
        let query = Query {
            read: LIST,
            args: Vec::new(),
            filter: Vec::new(),
            rows: Some(1),
            sort: vec![SortKey {
                cell: MADE.to_owned(),
                descending: false,
            }],
        };
        let mut asked = Vec::new();
        let list = whole(&query, &[], |input| {
            let input = Input::read(&input).expect("an input of the verb");
            asked.push((input.after, input.count, input.newest_first));
            Ok(match asked.len() {
                1 => answer(0..2, Some(id(1))),
                2 => answer(0..0, Some(id(99))),
                _ => answer(2..12, None),
            })
        });
        let list = list.unwrap_or_else(|why| panic!("the list reads: {why:?}"));
        let after = [None, Some(id(1)), Some(id(99))];
        assert_eq!(asked, after.map(|after| (after, u32::MAX, true)));
        assert_eq!(list.output(12), answer(0..12, None));
        let cells = |label: &str| -> Vec<CellValue> {
            let cells = list.tasks.iter().flat_map(|task| &task.row.cells);
            let cells = cells.filter(|cell| cell.label == label);
            cells.map(|cell| cell.value.clone()).collect()
        };
        // The first is the newest. Done, failed, cancelled, settled and withdrawn are ends.
        let made: Vec<CellValue> = (1..=12).rev().map(CellValue::Int).collect();
        let live: Vec<CellValue> = (0..12)
            .map(|state| CellValue::Flag(![5, 6, 7, 10, 11].contains(&state)))
            .collect();
        assert_eq!((cells(MADE), cells(LIVE)), (made, live));
    }
}

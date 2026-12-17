//! The TASKS section of the context board: the entry that fills `board.section`. It answers TYPED rows (the
//! reader's tasks, their state, what each waits on) and the board draws them; a task that does not read is left
//! out and hides no other. The port's forms are the pack `board`'s, spelt again here from its published names.
// The board pack has landed: the test of sentence 5's board half runs it, and its frame reads these bytes.

use super::rows::{Loaded, task_key};
use super::{Act, done};
use crate::state::TaskState;
use crate::tree::Role;
use crate::verbs;
use core_pack_api::ActInput;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    State,
    Query,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActorClass {
    Human,
    Agent,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhoFilter {
    Mine,
    Actor(Id),
    Class(ActorClass),
    Group(Id),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionLayoutState {
    pub folded: bool,
    pub keep: Vec<RowKey>,
    pub who: Option<WhoFilter>,
    pub status: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionRequest {
    pub part: Part,
    pub message: Option<String>,
    pub budget_tokens: u32,
    pub rows_max: u32,
    pub after: Option<RowKey>,
    pub layout: SectionLayoutState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellValue {
    Text(String),
    Int(i64),
    Flag(bool),
    At(Moment),
    Row(RowKey),
    Person(Id),
    Word(Name),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub label: String,
    pub value: CellValue,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedRow {
    pub key: RowKey,
    pub cells: Vec<Cell>,
    pub verbs: Vec<Name>,
    pub pinned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    pub label: String,
    pub count: u64,
    pub rows: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SectionAnswer {
    pub rows: Vec<TypedRow>,
    pub total: u64,
    pub counts: Vec<Count>,
}

/// The board keeps at most 16 cells of a row: the fixed cells, then what the task waits on.
const WAITS_SHOWN: usize = 4;
/// The most rows a count names as needing attention.
const ATTENTION_ROWS: usize = 8;

impl Act<'_> {
    /// True when the task is one of `person`'s: it owns it, is assigned to it, is one of the two a fork names,
    /// holds it, or is asked by it.
    fn is_of(task: &Loaded, person: Id) -> bool {
        let standing = &task.standing;
        standing.owner == Some(person) || standing.assignee == Some(person) || standing.fork.is_some_and(|(one, other)| one == person || other == person) || standing.holder.is_some_and(|holder| holder.by == person) || task.meta.ask.as_ref().is_some_and(|spec| spec.who.contains(&person))
    }

    /// The verbs of this pack the reader may call with the row, by the task's state and the reader's part in it.
    fn verbs_for(task: &Loaded, reader: Id) -> Vec<Name> {
        let (owner, assignee) = (task.standing.owner == Some(reader), task.standing.assignee == Some(reader));
        let holder = task.standing.holder.is_some_and(|holder| holder.by == reader);
        let asked = task.meta.ask.as_ref().is_some_and(|spec| spec.who.contains(&reader));
        let mut names = match task.state {
            TaskState::Open if task.meta.open_to_take => vec![verbs::TAKE],
            TaskState::Assigned if assignee => vec![verbs::ACCEPT, verbs::DECLINE],
            TaskState::Taken if holder => vec![verbs::REPORT, verbs::FINISH, verbs::GIVE_BACK, verbs::ASK],
            TaskState::Blocked if holder => vec![verbs::REPORT, verbs::GIVE_BACK],
            TaskState::Asked if asked => vec![verbs::ANSWER],
            TaskState::Done if owner => vec![verbs::REDO],
            // A fork is resolved by its owner's word: the board offers him the two verbs that write on it.
            TaskState::Forked if owner => vec![verbs::ASSIGN, verbs::REASSIGN],
            _ => Vec::new(),
        };
        if !task.pauses.active.is_empty() {
            names.retain(|verb| verb != &verbs::TAKE && verb != &verbs::ACCEPT);
        }
        if owner && !task.state.is_end() {
            names.push(if task.meta.role == Role::Ask { verbs::ASK_WITHDRAW } else { verbs::CANCEL });
        }
        names
    }

    fn typed_row(&self, task: &Loaded, reader: Id, states: &BTreeMap<Id, TaskState>) -> TypedRow {
        let seen = self.seen(task, false, states);
        let cell = |label: &str, value: CellValue| Cell { label: label.to_string(), value };
        let mut cells = vec![cell("role", CellValue::Text(task.meta.role.word().to_string())), cell("state", CellValue::Text(task.state.word().to_string())), cell("line", CellValue::Text(task.line.clone())), cell("ready", CellValue::Flag(seen.ready))];
        cells.extend(seen.due.map(|due| cell("due", CellValue::At(due))));
        cells.extend(seen.owner.map(|owner| cell("owner", CellValue::Person(owner))));
        cells.extend(seen.assignee.map(|assignee| cell("assignee", CellValue::Person(assignee))));
        cells.extend(seen.holder.map(|holder| cell("holder", CellValue::Person(holder))));
        cells.extend(seen.parent.map(|parent| cell("parent", CellValue::Row(task_key(parent)))));
        // What it waits on: what its holder reported while blocked, else what it was made to wait on.
        let waits = if seen.blocked_on.is_empty() { &seen.waits_on } else { &seen.blocked_on };
        cells.extend(waits.iter().take(WAITS_SHOWN).map(|on| cell("waits_on", CellValue::Row(task_key(*on)))));
        if waits.len() > WAITS_SHOWN {
            cells.push(cell("waits_on_more", CellValue::Int((waits.len() - WAITS_SHOWN) as i64)));
        }
        let pinned = task.standing.holder.is_some_and(|holder| holder.by == reader);
        TypedRow { key: task_key(task.id), cells, verbs: Self::verbs_for(task, reader), pinned }
    }

    /// The entry `tasks.board_section`: a read. The reader is the one the act is for; the place is the act's.
    pub fn board_section(&self, input: &[u8]) -> Result<Answer, Refusal> {
        let unreadable = || super::refuse(crate::words::INPUT_UNREADABLE, "the request does not read as the board's section request");
        let request: SectionRequest = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args).map_err(|_| unreadable())?;
        // The TASKS section rides the state part.
        if request.part != Part::State {
            return done(&SectionAnswer::default(), Batch::new());
        }
        let reader = self.cx.for_whom.id;
        let layout = &request.layout;
        // A filter of the board that this pack does not read is refused, never read as "everyone". `Mine` is the
        // section itself: it holds the reader's own tasks and no others.
        if let Some(WhoFilter::Class(_) | WhoFilter::Group(_)) = layout.who {
            return Err(super::refuse(crate::words::NOT_BUILT, "the TASKS section filters by one person or by the reader: a filter by class or by group is not built"));
        }
        // Only the reader's live tasks are held: the walk passes every task of the place, so none is hidden
        // behind ended ones.
        let walked = self.walk(None, super::rows::ceilings::TASKS_WALKED, |task| !task.state.is_end() && Self::is_of(task, reader));
        let (tasks, cut_after) = (walked.tasks, walked.next);
        let states: BTreeMap<Id, TaskState> = tasks.iter().map(|task| (task.id, task.state)).collect();
        let live: Vec<&Loaded> = tasks.iter().collect();
        let total = live.len() as u64;
        // The counts, by state, in the order of the states; the rows that need the reader's word or work first.
        let mut by_state: BTreeMap<TaskState, Vec<&Loaded>> = BTreeMap::new();
        for task in &live {
            by_state.entry(task.state).or_default().push(task);
        }
        let mut counts: Vec<Count> = by_state.iter().take(8).map(|(state, tasks)| Count { label: state.word().to_string(), count: tasks.len() as u64, rows: tasks.iter().filter(|task| !Self::verbs_for(task, reader).is_empty()).take(ATTENTION_ROWS).map(|task| task_key(task.id)).collect() }).collect();
        // The walk was cut at its ceiling: said as a count of its own, which names the last task walked. The tasks
        // behind it are in no row and no count of this answer.
        counts.extend(cut_after.map(|last| Count { label: "cut_after".to_string(), count: super::rows::ceilings::TASKS_WALKED as u64, rows: vec![task_key(last)] }));
        let shown = live.into_iter().filter(|task| {
            let who = match layout.who {
                Some(WhoFilter::Actor(actor)) => Self::is_of(task, actor),
                Some(WhoFilter::Mine) | None => true,
                Some(WhoFilter::Class(_) | WhoFilter::Group(_)) => false,
            };
            who && (layout.status.is_empty() || layout.status.iter().any(|status| status == task.state.word())) && (!layout.folded || layout.keep.contains(&task_key(task.id)))
        });
        // The section's own order is the order of the tasks' keys; a window starts after the row named.
        let rows = shown.filter(|task| request.after.as_ref().is_none_or(|after| task_key(task.id).key > after.key)).take(request.rows_max as usize).map(|task| self.typed_row(task, reader, &states)).collect();
        done(&SectionAnswer { rows, total, counts }, Batch::new())
    }
}

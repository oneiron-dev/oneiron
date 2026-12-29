//! The TASKS section of the context board: the entry that fills `board.section`. It answers TYPED rows (the
//! reader's tasks, their state, what each waits on) and the board draws them; a task that does not read is left
//! out and hides no other. The port's forms are the pack `board`'s, from the crate of its published forms (`forms-board`).

use super::roster::Roster;
use super::rows::{Loaded, task_key, task_of_key};
use super::{Act, Reading, done};
use crate::state::TaskState;
use crate::tree::Role;
use crate::verbs;
use core_pack_api::ActInput;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::store::Batch;
use std::collections::{BTreeMap, BTreeSet};
pub use forms_board::{
    ActorClass, Cell, CellValue, Count, Part, SectionAnswer, SectionLayoutState, SectionRequest,
    TypedRow, WhoFilter,
};

/// The board keeps at most 16 cells of a row: the fixed cells, then what the task waits on.
const WAITS_SHOWN: usize = 4;
/// The most rows a count names as needing attention.
const ATTENTION_ROWS: usize = 8;

/// Resolve the requested roster once for the whole section, not once per task.
enum Who {
    Mine,
    Actor(Id),
    Class(ActorClass, BTreeMap<Id, PersonKind>),
    Group(BTreeSet<Id>),
}

impl Who {
    fn includes(&self, actor: Id) -> bool {
        match self {
            Self::Mine => true, // The section already contains only the reader's tasks.
            Self::Actor(id) => actor == *id,
            Self::Group(group) => group.contains(&actor),
            Self::Class(class, people) => {
                let kind = match people.get(&actor) {
                    Some(PersonKind::Human) => ActorClass::Human,
                    Some(PersonKind::Agent) => ActorClass::Agent,
                    None => ActorClass::System,
                };
                kind == *class
            }
        }
    }
}

/// All filters use the same roles as Mine, including both sides of a fork and each addressee.
fn actors(task: &Loaded) -> impl Iterator<Item = Id> + '_ {
    let standing = &task.standing;
    let fork = standing.fork.into_iter().flat_map(|(one, other)| [one, other]);
    let asked = task.meta.ask.iter().flat_map(|spec| spec.who.iter().copied());
    standing
        .owner
        .into_iter()
        .chain(standing.assignee)
        .chain(fork)
        .chain(standing.holder.map(|holder| holder.by))
        .chain(asked)
}

impl Act<'_> {

    /// The verbs of this pack the reader may call with the row, by the task's state and the reader's part in it.
    fn verbs_for(task: &Loaded, reader: Id) -> Vec<Name> {
        let (owner, assignee) = (task.standing.owner == Some(reader), task.standing.assignee == Some(reader));
        let holder = task.standing.holder.is_some_and(|holder| holder.by == reader);
        let asked = task.meta.ask.as_ref().is_some_and(|spec| spec.who.contains(&reader));
        let in_review = task.in_review().is_some();
        let mut names = match task.state {
            TaskState::Open if task.meta.open_to_take => vec![verbs::TAKE],
            TaskState::Assigned if assignee => vec![verbs::ACCEPT, verbs::DECLINE],
            TaskState::Taken if holder => vec![verbs::REPORT, verbs::FINISH, verbs::GIVE_BACK, verbs::ASK],
            // The result waits: its reviewer's word is next, and its holder adds nothing to it.
            TaskState::Blocked if in_review && task.reviewer() == Some(reader) => vec![verbs::ACCEPT, verbs::REDO, verbs::REASSIGN],
            TaskState::Blocked if in_review && holder => vec![verbs::GIVE_BACK],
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

    fn typed_row(&self, task: &Loaded, reader: Id, states: &BTreeMap<Id, TaskState>) -> Reading<TypedRow> {
        let seen = self.seen(task, false, states)?;
        let cell = |label: &str, value: CellValue| Cell { label: label.to_string(), value };
        let mut cells = vec![cell("role", CellValue::Text(task.meta.role.word().to_string())), cell("state", CellValue::Text(task.state.word().to_string())), cell("line", CellValue::Text(task.line.clone())), cell("ready", CellValue::Flag(seen.ready))];
        cells.extend(seen.due.map(|due| cell("due", CellValue::At(due))));
        cells.extend(seen.owner.map(|owner| cell("owner", CellValue::Person(owner))));
        cells.extend(seen.assignee.map(|assignee| cell("assignee", CellValue::Person(assignee))));
        cells.extend(seen.holder.map(|holder| cell("holder", CellValue::Person(holder))));
        cells.extend(seen.parent.map(|parent| cell("parent", CellValue::Row(task_key(parent)))));
        // What it waits on: the reviewer of its holder's result, else what its holder reported while blocked, else what
        // it was made to wait on.
        let reviewer = task.in_review().and_then(|_| task.reviewer());
        let review = |reviewer| cell("waits_for_review_by", CellValue::Person(reviewer));
        cells.extend(reviewer.map(review));
        let waits: &[Id] = match reviewer {
            Some(_) => &[],
            None if seen.blocked_on.is_empty() => &seen.waits_on,
            None => &seen.blocked_on,
        };
        cells.extend(waits.iter().take(WAITS_SHOWN).map(|on| cell("waits_on", CellValue::Row(task_key(*on)))));
        if waits.len() > WAITS_SHOWN {
            cells.push(cell("waits_on_more", CellValue::Int((waits.len() - WAITS_SHOWN) as i64)));
        }
        if let Some(due) = self.reminder(task, reader) {
            cells.push(cell("remind_after", CellValue::At(due)));
        }
        if task.lapsed_consult(reader) {
            let menu: Vec<_> = self.recovery().iter().map(|choice| choice.word()).collect();
            cells.push(cell("expiry_recovery", CellValue::Text(menu.join(","))));
        }
        let pinned = task.standing.holder.is_some_and(|holder| holder.by == reader);
        Ok(TypedRow { key: task_key(task.id), cells, verbs: Self::verbs_for(task, reader), pinned })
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
        let who = match layout.who {
            None | Some(WhoFilter::Mine) => Who::Mine,
            Some(WhoFilter::Actor(id)) => Who::Actor(id),
            Some(WhoFilter::Class(class)) => match self.people()? {
                Roster::Ready(people) => Who::Class(class, people),
                Roster::Held(held) => return Ok(Answer::waiting_on(held)),
            },
            Some(WhoFilter::Group(id)) => match self.group(id)? {
                Roster::Ready(group) => Who::Group(group),
                Roster::Held(held) => return Ok(Answer::waiting_on(held)),
            },
        };
        let after = request
            .after
            .as_ref()
            .map(|key| task_of_key(key).ok_or_else(unreadable))
            .transpose()?;
        // Counts cover the reader's section before filters and the window. A lapsed
        // consult still has a choice for its asker despite the settlement.
        let walked = ready!(self.walk_where(
            None,
            super::rows::ceilings::TASKS_WALKED,
            |_| true,
            |task| {
                Ok((!task.state.is_end() && actors(task).any(|id| id == reader))
                    || task.lapsed_consult(reader))
            },
        ));
        let (tasks, cut_after) = (walked.tasks, walked.next);
        let states = Self::states(&tasks);
        let total = tasks.len() as u64;
        // The counts, by state, in the order of the states; the rows that need the reader's word or work first.
        let mut by_state: BTreeMap<TaskState, Vec<&Loaded>> = BTreeMap::new();
        for task in &tasks {
            by_state.entry(task.state).or_default().push(task);
        }
        let mut counts: Vec<Count> = by_state.iter().take(8).map(|(state, tasks)| Count { label: state.word().to_string(), count: tasks.len() as u64, rows: tasks.iter().filter(|task| !Self::verbs_for(task, reader).is_empty()).take(ATTENTION_ROWS).map(|task| task_key(task.id)).collect() }).collect();
        // The walk was cut at its ceiling: said as a count of its own, which names the last task walked. The tasks
        // behind it are in no row and no count of this answer.
        counts.extend(cut_after.map(|last| Count { label: "cut_after".to_string(), count: super::rows::ceilings::TASKS_WALKED as u64, rows: vec![task_key(last)] }));
        let rows = tasks
            .iter()
            .filter(|task| after.is_none_or(|id| task.id.to_stored() > id.to_stored()))
            .filter(|task| !layout.folded || layout.keep.contains(&task_key(task.id)))
            .filter(|task| {
                layout.status.is_empty()
                    || layout.status.iter().any(|status| status == task.state.word())
            })
            .filter(|task| actors(task).any(|actor| who.includes(actor)))
            .take(request.rows_max as usize)
            .map(|task| self.typed_row(task, reader, &states))
            .collect::<Reading<Vec<_>>>();
        let rows = ready!(rows);
        done(&SectionAnswer { rows, total, counts }, Batch::new())
    }
}

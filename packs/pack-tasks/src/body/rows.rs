//! The pack's rows: how a key is made, how a task is read with everything its state is worked out from, and how a
//! row is drafted. One place for each.

use super::{Act, refuse};
use crate::facts::{self, Fact, FactSeen, FoldRules, Standing};
use crate::forms::{AnswerRow, AskSeen, AskSpec, Brief, FactRow, ReportRow, ResultRow, ResultSeen, SettlementRow, TaskSeen, WordSeen};
use crate::state::{self, TaskState};
use crate::tree::Role;
use crate::{PACK, ask_rule, kinds, purposes, revisions, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::memory::{EntityBody, EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Draft, Row, RowKey};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

/// The ceilings of what a caller hands in and of what one read walks. No Setting lifts them.
pub mod ceilings {
    pub const LINE_BYTES: usize = 1_024;
    pub const TEXT_BYTES: usize = 16_384;
    pub const LIST_ITEMS: usize = 64;
    /// The most tasks one task waits on (today's 256 of a wait set).
    pub const WAITS_ON: usize = 256;
    /// The most tasks ONE call of `tasks.list` loads at a place; the answer then names where the next call goes on.
    pub const TASKS_READ: usize = 4_096;
    /// The most tasks a tree, a section of the board and a cancel's look for open asks load at a place.
    pub const TASKS_WALKED: usize = 65_536;
    /// The rows of Memory's entity table one page of a walk asks the view for, and the most rows one walk passes.
    pub const PAGE_ROWS: usize = 4_096;
    pub const ROWS_WALKED: usize = 1_048_576;
    /// The most check-ins of one habit a streak is made from; past it the answer says the streak is partial.
    pub const CHECKINS_READ: usize = 65_536;
    pub const TREE_DEPTH: u32 = 64;
    /// The most revisions one brief holds: each is kept whole in the entity's document.
    pub const REVISIONS: usize = 1_024;
}

/// The key of a task: its entity's.
pub fn task_key(task: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, task)
}

/// The task a key of Memory's entity table names.
pub fn task_of_key(key: &RowKey) -> Option<Id> {
    (key.table == TABLE_ENTITY).then(|| Id::from_stored(&key.key)).flatten()
}

/// The key of a row that hangs on a task: the task's stored id, `/`, the row's own part.
pub fn part_key(kind: &Name, task: Id, part: &[u8]) -> RowKey {
    RowKey::new(kind.clone(), [task.to_stored().as_slice(), b"/", part].concat())
}

/// The key of a row whose own part is an id.
pub fn id_key(kind: &Name, task: Id, own: Id) -> RowKey {
    part_key(kind, task, &own.to_stored())
}

/// The one settlement of an ask.
pub fn settlement_key(ask: Id) -> RowKey {
    part_key(&kinds::SETTLEMENT, ask, b"settlement")
}

/// The one streak of a habit.
pub fn streak_key(habit: Id) -> RowKey {
    part_key(&kinds::STREAK, habit, b"streak")
}

/// A fact's own id: the task, and the fact itself. The same fact written twice is one row: facts meet as a set.
pub fn fact_id(task: Id, fact: &Fact) -> Id {
    Id::of(purposes::FACT, &[&task.to_stored(), &postcard::to_allocvec(fact).expect("a fact encodes: plain data")])
}

/// The id of the one row of its sort an act writes for a task (a result, a report, an answer, a try).
pub fn act_row_id(act: Id, sort: &[u8]) -> Id {
    Id::of(purposes::ROW, &[&act.to_stored(), sort])
}

/// The task a row of one of the pack's own tables hangs on: the stored id `part_key` wrote before the `/`. The
/// id's own reader says where it ends.
pub fn task_of_part_key(key: &[u8]) -> Option<Id> {
    key.iter().enumerate().filter(|(_, byte)| **byte == b'/').find_map(|(at, _)| Id::from_stored(&key[..at]))
}

fn id_of_hex(text: &str) -> Option<Id> {
    Id::from_stored(&hex::decode_vec(text)?)
}

/// What a task's entity holds beside its line, read from its small facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub role: Role,
    /// How many revisions the brief has: its words are in the entity's document.
    pub revision: u32,
    pub priority: Option<u8>,
    /// What the entity's id was made from (an id, no content): a rewrite of the entity names it again.
    pub made_as: Vec<u8>,
    pub parent: Option<Id>,
    pub waits_on: Vec<Id>,
    pub due: Option<Moment>,
    pub type_ref: Option<Id>,
    pub open_to_take: bool,
    pub watch: bool,
    pub partner: Option<Id>,
    pub origin: Option<Id>,
    pub ask: Option<AskSpec>,
    /// What the one asked in a consult should read.
    pub context: Vec<Id>,
}

impl Meta {
    pub fn of_role(role: Role) -> Meta {
        Meta { role, revision: 0, priority: None, made_as: Vec::new(), parent: None, waits_on: Vec::new(), due: None, type_ref: None, open_to_take: false, watch: false, partner: None, origin: None, ask: None, context: Vec::new() }
    }

    /// The entity's small facts. A value that is "none" is left out.
    pub fn fields(&self) -> BTreeMap<String, String> {
        let mut fields = BTreeMap::new();
        let mut set = |name: &str, value: Option<String>| {
            if let Some(value) = value.filter(|value| !value.is_empty()) {
                fields.insert(name.to_string(), value);
            }
        };
        let ids = |ids: &[Id]| Some(ids.iter().map(Id::to_hex).collect::<Vec<_>>().join(","));
        set("role", Some(self.role.word().to_string()));
        set("parent", self.parent.map(|id| id.to_hex()));
        set("waits_on", ids(&self.waits_on));
        set("due", self.due.map(|due| due.0.to_string()));
        set("type", self.type_ref.map(|id| id.to_hex()));
        set("open_to_take", self.open_to_take.then(|| "1".to_string()));
        set("watch", self.watch.then(|| "1".to_string()));
        set("partner", self.partner.map(|id| id.to_hex()));
        set("origin", self.origin.map(|id| id.to_hex()));
        set("ask", self.ask.as_ref().map(|spec| hex::encode(&postcard::to_allocvec(spec).expect("an ask's form encodes: plain data"))));
        set("context", ids(&self.context));
        set("revision", (self.revision > 0).then(|| self.revision.to_string()));
        set("priority", self.priority.map(|priority| priority.to_string()));
        set("made_as", Some(hex::encode(&self.made_as)));
        fields
    }

    /// Reads the small facts back; `None` when the role does not read (the row is then skipped, never an error).
    pub fn read(fields: &BTreeMap<String, String>) -> Option<Meta> {
        let id = |name: &str| fields.get(name).and_then(|text| id_of_hex(text));
        let ids = |name: &str| fields.get(name).map(|list| list.split(',').filter_map(id_of_hex).collect::<Vec<_>>()).unwrap_or_default();
        Some(Meta {
            role: Role::from_word(fields.get("role")?)?,
            revision: fields.get("revision").and_then(|number| number.parse().ok()).unwrap_or(0),
            priority: fields.get("priority").and_then(|priority| priority.parse().ok()),
            made_as: fields.get("made_as").and_then(|text| hex::decode_vec(text)).unwrap_or_default(),
            parent: id("parent"),
            waits_on: ids("waits_on"),
            due: fields.get("due").and_then(|due| due.parse().ok()).map(Moment),
            type_ref: id("type"),
            open_to_take: fields.contains_key("open_to_take"),
            watch: fields.contains_key("watch"),
            partner: id("partner"),
            origin: id("origin"),
            ask: fields.get("ask").and_then(|text| hex::decode_vec(text)).and_then(|bytes| postcard::from_bytes(&bytes).ok()),
            context: ids("context"),
        })
    }
}

/// A task with everything its state is worked out from.
pub struct Loaded {
    pub id: Id,
    pub place: Place,
    pub line: String,
    pub meta: Meta,
    pub facts: Vec<FactSeen>,
    pub results: Vec<(state::ResultSeen, ResultRow)>,
    pub reports: Vec<(state::ReportSeen, ReportRow)>,
    pub answers: Vec<(ask_rule::WordSeen, AnswerRow)>,
    /// What the ask settled to, READ from its words (`ask_rule::settled_at`), with the answers that settled it.
    pub settled: Option<(ask_rule::Settled, Vec<Id>)>,
    /// A settlement row is stored: the settling's effects ran on some machine. It never overrules `settled`.
    pub settlement_stored: bool,
    pub standing: Standing,
    pub state: TaskState,
}

impl Loaded {
    /// The last try whose Accepted fact COUNTS: the one a next try follows. A fact that proves nothing (an accept by
    /// one who was never assigned, whatever number it claims) is not followed, so it cannot stand in a next try's way.
    pub fn last_try(&self) -> Option<(Id, u32)> {
        self.standing.tries.last().map(|holder| (holder.attempt, holder.number))
    }

    /// The result that closes the task, with its text.
    pub fn closing(&self) -> Option<&(state::ResultSeen, ResultRow)> {
        let seen: Vec<state::ResultSeen> = self.results.iter().map(|(seen, _)| seen.clone()).collect();
        let closing = state::closing_result(&self.standing, &seen, &set_aside(&self.facts))?.id;
        self.results.iter().find(|(seen, _)| seen.id == closing)
    }

    /// What the holder of the open try reported it waits on, while the task reads as blocked.
    pub fn blocked_on(&self) -> Vec<Id> {
        let open = self.standing.holder.map(|holder| holder.attempt);
        if self.state != TaskState::Blocked {
            return Vec::new();
        }
        self.reports.iter().filter(|(seen, _)| seen.attempt == open && seen.kind == state::ReportKind::Blocked).max_by_key(|(seen, _)| (seen.at, seen.id)).map(|(seen, _)| seen.on.clone()).unwrap_or_default()
    }
}

/// What one walk of the tasks at a place gave.
#[derive(Default)]
pub struct Walked {
    pub tasks: Vec<Loaded>,
    /// The last row passed when rows were left: a next walk goes on after it.
    pub next: Option<Id>,
    pub unreadable: u32,
}

/// The results a later Assigned fact set aside (a redo).
fn set_aside(facts: &[FactSeen]) -> BTreeSet<Id> {
    facts.iter().filter_map(|seen| if let Fact::Assigned { sets_aside, .. } = &seen.fact { *sets_aside } else { None }).collect()
}

impl Act<'_> {
    /// The rows of one kind that hang on a task, each with its own id from its key. A row that does not read as
    /// its form is skipped: a row that proves nothing moves nothing.
    fn parts<T: Serialize + DeserializeOwned>(&self, kind: &Name, task: Id) -> Vec<(Id, Row, T)> {
        let prefix = [task.to_stored().as_slice(), b"/"].concat();
        self.view
            .scan(kind, &prefix)
            .into_iter()
            .filter_map(|(key, row)| {
                let own = Id::from_stored(key.get(prefix.len()..)?)?;
                let body = row.read_in_form::<T>().ok()?;
                (&row.kind == kind).then_some((own, row, body))
            })
            .collect()
    }

    /// Who wrote a row, by the Gate's stamp. A row the pack's own job wrote for a task stands as its owner's.
    fn writer_of(&self, row: &Row, owner: Option<Id>) -> Id {
        if row.stamp.who == pack_holder(&PACK).id { owner.unwrap_or(row.stamp.who) } else { row.stamp.who }
    }

    /// Reads one task inside the call's place. A task that is not there, is outside the place or is not shown to
    /// this act's reader answers as one that does not exist.
    pub fn load(&self, task: Id) -> Result<Loaded, Refusal> {
        self.try_load(task).ok_or_else(|| refuse(words::NO_SUCH_TASK, "no task with that id at this place"))
    }

    pub fn try_load(&self, task: Id) -> Option<Loaded> {
        let row = self.view.get(&task_key(task)).filter(|row| row.kind == kinds::TASK && (self.everywhere || row.place.is_inside(&self.cx.place)))?;
        let body = row.read::<EntityBody>()?;
        let meta = Meta::read(&body.fields)?;
        let inside = |row: &Row| self.everywhere || row.place.is_inside(&self.cx.place);
        let facts: Vec<FactSeen> =
            self.parts::<FactRow>(&kinds::FACT, task).into_iter().filter(|(_, row, body)| inside(row) && body.task == task).map(|(id, row, body)| FactSeen { id, fact: body.fact, written_by: row.stamp.who, at: row.stamp.when }).collect();
        let owner = facts.iter().find_map(|seen| if let Fact::Owner { owner } = &seen.fact { (seen.written_by == *owner).then_some(*owner) } else { None });
        let results: Vec<(state::ResultSeen, ResultRow)> = self
            .parts::<ResultRow>(&kinds::RESULT, task)
            .into_iter()
            .filter(|(_, row, body)| inside(row) && body.task == task)
            .map(|(id, row, body)| (state::ResultSeen { id, attempt: body.attempt, outcome: body.outcome, by: self.writer_of(&row, owner), at: row.stamp.when }, body))
            .collect();
        let reports: Vec<(state::ReportSeen, ReportRow)> = self
            .parts::<ReportRow>(&kinds::REPORT, task)
            .into_iter()
            .filter(|(_, row, body)| inside(row) && body.task == task)
            .map(|(id, row, body)| (state::ReportSeen { id, attempt: body.attempt, kind: body.kind, on: body.on.clone(), by: row.stamp.who, at: row.stamp.when }, body))
            .collect();
        let answers: Vec<(ask_rule::WordSeen, AnswerRow)> = self
            .parts::<AnswerRow>(&kinds::ANSWER, task)
            .into_iter()
            .filter(|(_, row, body)| inside(row) && body.ask == task)
            .map(|(id, row, body)| (ask_rule::WordSeen { id, by: row.stamp.who, option: body.option.clone(), at: row.stamp.when }, body))
            .collect();
        let settlement_stored = self.view.get(&settlement_key(task)).is_some_and(|row| row.kind == kinds::SETTLEMENT && inside(&row) && row.read_in_form::<SettlementRow>().is_ok_and(|row| row.ask == task));
        let (results_seen, reports_seen): (Vec<_>, Vec<_>) = (results.iter().map(|(seen, _)| seen.clone()).collect(), reports.iter().map(|(seen, _)| seen.clone()).collect());
        let closed = state::closed_tries(&results_seen, &reports_seen);
        // NEED[roster]: the project's lead is no value a body can read, so nobody assigns beside the owner.
        let rules = FoldRules { lead: None, open_to_take: meta.open_to_take, is_ask: meta.role == Role::Ask };
        let standing = facts::fold(&facts, &closed, &rules);
        // An ask's settlement is the fold of its words, never the stored row: two machines that settled one ask
        // apart read the same settlement once they hold the same rows.
        let settled = meta.ask.as_ref().and_then(|spec| ask_rule::settled_at(spec, &answers.iter().map(|(seen, _)| seen.clone()).collect::<Vec<_>>(), standing.cancelled_at, self.cx.at));
        let state = state::state_of(meta.role, &standing, &results_seen, &reports_seen, &set_aside(&facts), settled.is_some());
        Some(Loaded { id: task, place: row.place, line: body.label, meta, facts, results, reports, answers, settled, settlement_stored, standing, state })
    }

    /// The tasks at the call's place that this act's view gives, in the order of their keys, from the row after
    /// `after`: the walk follows the view page by page until the table ends, `tasks_most` tasks were loaded or the
    /// ceiling of rows passed is met; `next` then names the last row passed, where a next walk goes on, so that no
    /// task is hidden behind the ones before it. Only the tasks `keep` picks are held. A row of the kind that does
    /// not read as a task is counted, never dropped unsaid.
    pub fn walk(&self, after: Option<Id>, tasks_most: usize, keep: impl Fn(&Loaded) -> bool) -> Walked {
        let after_key = |key: &[u8]| [key, &[0u8]].concat();
        let mut from = after.map_or_else(Vec::new, |after| after_key(&after.to_stored()));
        let mut walked = Walked::default();
        let (mut loaded, mut passed) = (0usize, 0usize);
        loop {
            let page = self.view.scan_range(&TABLE_ENTITY, &from, None, ceilings::PAGE_ROWS + 1);
            let rows_follow = page.len() > ceilings::PAGE_ROWS;
            let in_page = page.len().min(ceilings::PAGE_ROWS);
            for (at, (key, row)) in page.iter().take(ceilings::PAGE_ROWS).enumerate() {
                from = after_key(key);
                passed += 1;
                if row.kind == kinds::TASK && row.place.is_inside(&self.cx.place) {
                    loaded += 1;
                    match Id::from_stored(key).and_then(|task| self.try_load(task)) {
                        Some(task) if keep(&task) => walked.tasks.push(task),
                        Some(_) => {}
                        None => walked.unreadable += 1,
                    }
                }
                if (loaded >= tasks_most || passed >= ceilings::ROWS_WALKED) && (at + 1 < in_page || rows_follow) {
                    walked.next = Id::from_stored(key);
                    return walked;
                }
            }
            if !rows_follow {
                return walked;
            }
        }
    }

    /// One task as a read gives it. `states`: the states of the tasks at hand, for "ready"; a task it waits on
    /// that is not among them is read once, and one the reader cannot see counts as not done.
    pub fn seen(&self, task: &Loaded, with_brief: bool, states: &BTreeMap<Id, TaskState>) -> TaskSeen {
        let waits: Vec<Option<TaskState>> = task.meta.waits_on.iter().map(|on| states.get(on).copied().or_else(|| self.try_load(*on).map(|on| on.state))).collect();
        let result = task.closing().map(|(seen, row)| ResultSeen { outcome: row.outcome, text: row.text.clone(), attempt: row.attempt, by: seen.by, behind: row.behind, judged: row.judged });
        let ask = task.meta.ask.as_ref().map(|spec| {
            let words: Vec<ask_rule::WordSeen> = task.answers.iter().map(|(seen, _)| seen.clone()).collect();
            // A word counts when it is one of the answers that settled the ask, or, while the ask is open, a counted one.
            let counted: BTreeSet<Id> = match &task.settled {
                Some((_, answers)) => answers.iter().copied().collect(),
                None => ask_rule::counted(spec, &words).into_iter().map(|word| word.id).collect(),
            };
            AskSeen {
                asker: task.standing.owner.unwrap_or(task.id),
                spec: spec.clone(),
                words: task.answers.iter().map(|(seen, row)| WordSeen { by: seen.by, option: row.option.clone(), evidence: row.evidence.clone(), counted: counted.contains(&seen.id) }).collect(),
                settlement: task.settled.as_ref().map(|(how, _)| how.clone()),
            }
        });
        TaskSeen {
            task: task.id,
            line: task.line.clone(),
            role: task.meta.role,
            state: task.state,
            ready: state::ready(&waits),
            parent: task.meta.parent,
            waits_on: task.meta.waits_on.clone(),
            due: task.meta.due,
            type_ref: task.meta.type_ref,
            owner: task.standing.owner,
            assignee: task.standing.assignee,
            holder: task.standing.holder.map(|holder| holder.by),
            attempt: task.standing.holder.map(|holder| holder.attempt),
            partner: task.meta.partner,
            open_to_take: task.meta.open_to_take,
            watch: task.meta.watch,
            blocked_on: task.blocked_on(),
            fork: task.standing.fork,
            brief: with_brief.then(|| self.briefs(task).pop().unwrap_or_default()),
            result,
            ask,
        }
    }

    /// Every revision of a task's brief, the first one first, read from the entity's document through this act's
    /// view. A document this act is not shown reads as no brief.
    pub fn briefs(&self, task: &Loaded) -> Vec<Brief> {
        self.core.memory().read_document(self.view, EntityId(task.id)).map(|document| revisions::read(&document)).unwrap_or_default()
    }

    /// The draft of a row that hangs on a task, at the task's own place. The key is read through this act's view
    /// first: the Gate takes a put over a row that stands (the same fact met again, a habit's streak made again)
    /// only where the act's view gave that row.
    pub fn draft<T: Serialize>(&self, kind: &Name, key: RowKey, place: Place, body: &T) -> Result<Draft, Refusal> {
        let _shown = self.view.get(&key);
        Draft::in_form(key, kind.clone(), place, body).map_err(|_| refuse(words::ROW_UNREADABLE, format!("a row of {kind} does not write as its form")))
    }

    pub fn fact(&self, task: Id, place: Place, fact: Fact) -> Result<Draft, Refusal> {
        self.draft(&kinds::FACT, id_key(&kinds::FACT, task, fact_id(task, &fact)), place, &FactRow { task, fact })
    }
}

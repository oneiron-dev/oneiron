//! The pack's rows: how a key is made, how a task is read with everything its state is worked out from, and how a
//! row is drafted. One place for each.

use super::pauses::Pauses;
use super::{Act, Reading, refuse};
use crate::facts::{self, Fact, FactSeen, FoldRules, Standing};
use crate::forms::{
    AcceptedSeen, AnswerRow, AskSeen, AskSpec, Brief, FactRow, ReportRow, ResultRow, ResultSeen,
    SettlementRow, TaskSeen, TaskShortName, WordSeen,
};
use crate::state::{self, ReportKind, TaskState};
use crate::tree::Role;
use crate::{PACK, ask_rule, kinds, purposes, revisions, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::memory::{EntityBody, EntityId, Filter, TABLE_ENTITY};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{Draft, Row, RowKey};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

/// The ceilings of what a caller hands in and of what one read walks. No Setting lifts them. None stands on a task's
/// own line and brief: `plan.cut.*` of `work-planning` bounds a cut's, where it is set, and nothing else does.
pub mod ceilings {
    /// One label of a pause, a note or a carried event.
    pub const LINE_BYTES: usize = 1_024;
    /// One report, one result or the answer of a question.
    pub const TEXT_BYTES: usize = 16_384;
    /// The most tasks one task waits on (today's 256 of a wait set).
    pub const WAITS_ON: usize = 256;
    /// The most rows of Memory one task is written from.
    pub const SOURCES: usize = 64;
    /// The most bytes of a caller's key on `tasks.create`.
    pub const CALLER_KEY_BYTES: usize = 256;
    /// The most tasks ONE call of `tasks.list` loads at a place; the answer then names where the next call goes on.
    pub const TASKS_READ: usize = 4_096;
    /// The most tasks a tree and a section of the board load at a place; the answer then says where it was cut.
    pub const TASKS_WALKED: usize = 65_536;
    /// The most check-ins of one habit a streak is made from; past it the answer says the streak is partial.
    pub const CHECKINS_READ: usize = 65_536;
    pub const TREE_DEPTH: u32 = 64;
    /// The most revisions one brief holds: each is kept whole in the entity's document.
    pub const REVISIONS: usize = 1_024;
    /// The most tasks one `tasks.dispatch` gives.
    pub const GIVES: usize = 256;
    /// The most source events one carried segment (`tasks.steer` `Carry`) holds.
    pub const EVENTS: usize = 256;
    /// The most characters (not bytes) of a task's short name, once trimmed.
    pub const SHORT_NAME_CHARS: usize = 40;
}

/// Characters forbidden inside a task's short name: Unicode control chars (`Cc`), Unicode line/paragraph separators
/// (`U+2028`, `U+2029`), and bidi override/isolate/mark format characters (M-8).
pub(super) fn is_forbidden_short_name_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
        )
}

/// Validates a stored `short_name` entity field on read so empty, over-length, control, line-break, or bidi-spoofed
/// values injected via raw entity writes are never served (M-8).
pub(super) fn clean_stored_short_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    if name.is_empty()
        || name.chars().any(is_forbidden_short_name_char)
        || name.chars().count() > ceilings::SHORT_NAME_CHARS
    {
        return None;
    }
    Some(name.to_string())
}

/// The key of a task: its entity's.
pub fn task_key(task: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, task)
}

/// The task a key of Memory's entity table names.
pub fn task_of_key(key: &RowKey) -> Option<Id> {
    (key.table == TABLE_ENTITY)
        .then(|| Id::from_stored(&key.key))
        .flatten()
}

/// The key of a row that hangs on a task: the task's stored id, `/`, the row's own part.
pub fn part_key(kind: &Name, task: Id, part: &[u8]) -> RowKey {
    RowKey::new(
        kind.clone(),
        [task.to_stored().as_slice(), b"/", part].concat(),
    )
}

/// The key of a row whose own part is an id.
pub fn id_key(kind: &Name, task: Id, own: Id) -> RowKey {
    part_key(kind, task, &own.to_stored())
}

/// One slot per source ordinal. Competing extensions cannot overwrite a slot.
pub fn entry_key(task: Id, seq: u64) -> RowKey {
    part_key(&kinds::ENTRY, task, &seq.to_be_bytes())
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
    Id::of(
        purposes::FACT,
        &[
            &task.to_stored(),
            &postcard::to_allocvec(fact).expect("a fact encodes: plain data"),
        ],
    )
}

/// The id of the one row of its sort an act writes for a task (a result, a report, an answer, a try).
pub fn act_row_id(act: Id, sort: &[u8]) -> Id {
    Id::of(purposes::ROW, &[&act.to_stored(), sort])
}

/// The task a row of one of the pack's own tables hangs on: the stored id `part_key` wrote before the `/`. The
/// id's own reader says where it ends.
pub fn task_of_part_key(key: &[u8]) -> Option<Id> {
    key.iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'/')
        .find_map(|(at, _)| Id::from_stored(&key[..at]))
}

fn id_of_hex(text: &str) -> Option<Id> {
    Id::from_stored(&hex::decode_vec(text)?)
}

/// What a task's entity holds beside its line, read from its small facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub role: Role,
    /// How many revisions the brief had when this row was written. A read counts them in the entity's document, where
    /// their words are: the row that stands and the text that stands need not be one machine's.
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
    /// How many revises wrote this task (the brief's, the line's, the priority's): `ReviseArgs::expected`.
    pub edits: u32,
    /// Who the task was made with to accept its result, and after how long the result counts as accepted with no word
    /// of theirs (`None`: it waits).
    pub reviewer: Option<Id>,
    pub accept_after_ms: Option<u64>,
    /// The short name the task is shown by, trimmed and never blank (`ReviewedCreateArgs::short_name`). A row
    /// written before 29 Dec 2026 has none.
    pub short_name: Option<String>,
}

impl Meta {
    pub fn of_role(role: Role) -> Meta {
        Meta {
            role,
            revision: 0,
            priority: None,
            made_as: Vec::new(),
            parent: None,
            waits_on: Vec::new(),
            due: None,
            type_ref: None,
            open_to_take: false,
            watch: false,
            partner: None,
            origin: None,
            ask: None,
            context: Vec::new(),
            edits: 0,
            reviewer: None,
            accept_after_ms: None,
            short_name: None,
        }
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
        set(
            "ask",
            self.ask.as_ref().map(|spec| {
                hex::encode(
                    &postcard::to_allocvec(spec).expect("an ask's form encodes: plain data"),
                )
            }),
        );
        set("context", ids(&self.context));
        set(
            "revision",
            (self.revision > 0).then(|| self.revision.to_string()),
        );
        set(
            "priority",
            self.priority.map(|priority| priority.to_string()),
        );
        set("edits", (self.edits > 0).then(|| self.edits.to_string()));
        set("made_as", Some(hex::encode(&self.made_as)));
        set("reviewer", self.reviewer.map(|id| id.to_hex()));
        set(
            "accept_after_ms",
            self.accept_after_ms.map(|ms| ms.to_string()),
        );
        set("short_name", self.short_name.clone());
        fields
    }

    /// Reads the small facts back; `None` when the role does not read (the row is then skipped, never an error).
    pub fn read(fields: &BTreeMap<String, String>) -> Option<Meta> {
        let id = |name: &str| fields.get(name).and_then(|text| id_of_hex(text));
        let ids = |name: &str| {
            fields
                .get(name)
                .map(|list| list.split(',').filter_map(id_of_hex).collect::<Vec<_>>())
                .unwrap_or_default()
        };
        Some(Meta {
            role: Role::from_word(fields.get("role")?)?,
            revision: fields
                .get("revision")
                .and_then(|number| number.parse().ok())
                .unwrap_or(0),
            priority: fields
                .get("priority")
                .and_then(|priority| priority.parse().ok()),
            made_as: fields
                .get("made_as")
                .and_then(|text| hex::decode_vec(text))
                .unwrap_or_default(),
            parent: id("parent"),
            waits_on: ids("waits_on"),
            due: fields
                .get("due")
                .and_then(|due| due.parse().ok())
                .map(Moment),
            type_ref: id("type"),
            open_to_take: fields.contains_key("open_to_take"),
            watch: fields.contains_key("watch"),
            partner: id("partner"),
            origin: id("origin"),
            ask: fields
                .get("ask")
                .and_then(|text| hex::decode_vec(text))
                .and_then(|bytes| ask_rule::spec_from_stored(&bytes)),
            context: ids("context"),
            edits: fields
                .get("edits")
                .and_then(|number| number.parse().ok())
                .unwrap_or(0),
            reviewer: id("reviewer"),
            accept_after_ms: fields
                .get("accept_after_ms")
                .and_then(|number| number.parse().ok()),
            short_name: fields
                .get("short_name")
                .and_then(|raw| clean_stored_short_name(raw)),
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
    pub(super) fact_bases: BTreeMap<Id, Id>,
    pub(super) report_bases: BTreeMap<Id, Id>,
    pub(super) pauses: Pauses,
    /// What the tries left: the rows of `tasks.result`, and each result its reviewer sent back.
    pub results: Vec<(state::ResultSeen, ResultRow)>,
    /// How each result that waited for a reviewer was accepted.
    pub accepted: Vec<AcceptedSeen>,
    pub reports: Vec<(state::ReportSeen, ReportRow)>,
    pub answers: Vec<(ask_rule::WordSeen, AnswerRow)>,
    /// The ask's ONE settlement, as its stored row says it, with the answers that settled it. It is written once
    /// and never worked out again: an ask whose words meet its rule and that has no stored settlement reads as
    /// answered and not yet settled.
    pub settled: Option<(ask_rule::Settled, Vec<Id>)>,
    closing: Option<Id>,
    pub closed: BTreeSet<Id>,
    pub rules: FoldRules,
    pub standing: Standing,
    pub state: TaskState,
}

struct Projection {
    standing: Standing,
    closed: BTreeSet<Id>,
    closing: Option<Id>,
    state: TaskState,
}

// A proposed hand-back can release another try. Preview it under the same rules
// used to read the committed task, without copying report texts or wait lists.
fn project(
    role: Role,
    rules: &FoldRules,
    facts: &[FactSeen],
    results: &[(state::ResultSeen, ResultRow)],
    reports: &[(state::ReportSeen, ReportRow)],
    settled: bool,
    released: impl IntoIterator<Item = Id>,
) -> Projection {
    let back: BTreeSet<_> = reports.iter().filter_map(|(seen, _)| seen.released())
        .chain(released).collect();
    let closed = results.iter().filter_map(|(seen, _)| seen.attempt)
        .chain(back.iter().copied()).collect();
    let standing = facts::fold(facts, &closed, &back, rules);
    let closing = state::closing_among(
        &standing,
        results.iter().map(|(seen, _)| seen),
        &set_aside(facts),
    );
    let state = state::state_with(
        role, &standing, closing, reports.iter().map(|(seen, _)| seen), settled,
    );
    Projection { standing, closed, closing: closing.map(|seen| seen.id), state }
}

impl Loaded {
    pub(super) fn preview(
        &self,
        facts: &[FactSeen],
        released: impl IntoIterator<Item = Id>,
    ) -> (Standing, TaskState) {
        let after = project(self.meta.role, &self.rules, facts, &self.results, &self.reports,
            self.settled.is_some(), released);
        (after.standing, after.state)
    }

    /// Do not certify the remaining rows if a settlement lost an answer,
    /// or if a closing fact, resume, reassignment or disposition lost the row it is about.
    fn parts_complete(&self) -> bool {
        if let Some((_, answers)) = &self.settled {
            let ids: BTreeSet<_> = self.answers.iter().map(|(word, _)| word.id).collect();
            if !answers.iter().all(|id| ids.contains(id)) {
                return false;
            }
        }
        let results: BTreeSet<_> = self.results.iter().map(|(result, _)| result.id).collect();
        let tries: BTreeSet<_> = self
            .facts
            .iter()
            .filter_map(|seen| match seen.fact {
                Fact::Accepted { attempt, .. } => Some(attempt),
                _ => None,
            })
            .collect();
        let pauses: BTreeSet<_> = self
            .facts
            .iter()
            .filter_map(|seen| {
                matches!(seen.fact, Fact::Paused { .. } | Fact::PausedHandedIn { .. })
                    .then_some(seen.id)
            })
            .collect();
        let assignments: BTreeSet<_> = self
            .facts
            .iter()
            .filter_map(|seen| {
                matches!(
                    seen.fact,
                    Fact::Assigned { .. } | Fact::LeadAssigned { .. } | Fact::Given { .. }
                )
                .then_some(seen.id)
            })
            .collect();
        let mut referenced = self
            .results
            .iter()
            .filter_map(|(r, _)| r.attempt)
            .chain(self.reports.iter().filter_map(|(r, _)| r.attempt));
        if !referenced.all(|attempt| tries.contains(&attempt)) {
            return false;
        }
        self.facts.iter().all(|seen| {
            let linked = match &seen.fact {
                Fact::Closed { result, .. }
                | Fact::Reopened {
                    sets_aside: result, ..
                } => results.contains(result),
                Fact::Assigned {
                    replaces,
                    sets_aside,
                    ..
                }
                | Fact::LeadAssigned {
                    replaces,
                    sets_aside,
                    ..
                } => {
                    replaces.is_none_or(|prev| assignments.contains(&prev))
                        && sets_aside.is_none_or(|result| results.contains(&result))
                }
                Fact::Accepted {
                    after: Some(attempt),
                    ..
                }
                | Fact::TryDisposed { attempt, .. }
                | Fact::Paused { attempt, .. }
                | Fact::PausedHandedIn { attempt, .. } => tries.contains(attempt),
                Fact::Resumed { pause, .. } => pauses.contains(pause),
                _ => true,
            };
            linked && seen.id == fact_id(self.id, &seen.fact)
        })
    }

    /// The last try whose Accepted fact COUNTS: the one a next try follows. A fact that proves nothing (an accept by
    /// one who was never assigned, whatever number it claims) is not followed, so it cannot stand in a next try's way.
    /// Nor is a try the fold closed over one who stands no more: the assignee's try names no such try as its "after".
    pub fn last_try(&self) -> Option<(Id, u32)> {
        self.standing
            .tries
            .iter()
            .rev()
            .find(|holder| !self.standing.overruled.contains(&holder.attempt))
            .map(|holder| (holder.attempt, holder.number))
    }

    /// The result that closes the task, with its text.
    pub fn closing(&self) -> Option<&(state::ResultSeen, ResultRow)> {
        let closing = self.closing?;
        self.results.iter().find(|(seen, _)| seen.id == closing)
    }

    /// What the task waits on, while it reads as blocked: the reviewer of the result that waits, else what the holder
    /// of the open try reported.
    pub fn blocked_on(&self) -> Vec<Id> {
        let open = self.standing.holder.map(|holder| holder.attempt);
        if self.state != TaskState::Blocked {
            return Vec::new();
        }
        if self.in_review().is_some() {
            return self.reviewer().into_iter().collect();
        }
        self.reports
            .iter()
            .filter(|(seen, _)| seen.attempt == open && seen.kind == ReportKind::Blocked)
            .max_by_key(|(seen, _)| (seen.at, seen.id))
            .map(|(seen, _)| seen.on.clone())
            .unwrap_or_default()
    }

    /// What a page of tasks says of one that has a short name.
    pub fn task_short_name(&self) -> Option<TaskShortName> {
        let short_name = self.meta.short_name.clone()?;
        Some(TaskShortName {
            task: self.id,
            short_name,
        })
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
pub(super) fn set_aside(facts: &[FactSeen]) -> BTreeSet<Id> {
    facts
        .iter()
        .filter_map(|seen| match &seen.fact {
            Fact::Assigned { by, sets_aside, .. } | Fact::LeadAssigned { by, sets_aside, .. }
                if *by == seen.written_by =>
            {
                *sets_aside
            }
            // A steering reopen (row m3-steer-table-inside), from its proved writer.
            Fact::Reopened { by, sets_aside } if *by == seen.written_by => Some(*sets_aside),
            _ => None,
        })
        .collect()
}

/// A self-assignment accepted in the same act proves a take, not a lead's
/// assignment. Only an unproved non-owner assignment needs the live lead.
fn assignment_rules(
    facts: &[FactSeen],
    bases: &BTreeMap<Id, Id>,
    owner: Option<Id>,
) -> (bool, bool) {
    let mut took = false;
    let mut needs_lead = false;
    for assigned in facts {
        let Fact::Assigned { to, by, .. } = assigned.fact else {
            continue;
        };
        if by != assigned.written_by {
            continue;
        }
        if to == by
            && facts.iter().any(|accepted| {
                matches!(accepted.fact, Fact::Accepted { by: who, .. } if who == by)
                    && accepted.written_by == by
                    && bases[&accepted.id] == bases[&assigned.id]
            })
        {
            took = true;
        } else if owner.is_some_and(|owner| owner != by) {
            needs_lead = true;
        }
    }
    (took, needs_lead)
}

/// A task read needs the writer and moment, not a manufactured store stamp.
/// Stored rows supply both from their stamp. For this act's drafts only, the
/// proposal uses the proved actor and recording clock from the act context.
struct Source {
    kind: Name,
    place: Place,
    who: Id,
    when: Moment,
    basis: Id,
    body: Vec<u8>,
}

impl From<Row> for Source {
    fn from(row: Row) -> Self {
        Self {
            kind: row.kind,
            place: row.place,
            who: row.stamp.who,
            when: row.stamp.when,
            basis: row.stamp.basis,
            body: row.body,
        }
    }
}

struct TaskRows<'a> {
    act: &'a Act<'a>,
    puts: &'a [&'a Draft],
}

impl TaskRows<'_> {
    fn proposed(&self, draft: &Draft) -> Source {
        Source {
            kind: draft.kind.clone(),
            place: draft.place,
            who: self.act.me(),
            when: self.act.cx.at,
            basis: self.act.cx.act,
            body: draft.body.clone(),
        }
    }

    fn inside(&self, row: &Source) -> bool {
        self.act.everywhere || row.place.is_inside(&self.act.cx.place)
    }

    fn get(&self, key: &RowKey) -> Option<Source> {
        self.puts
            .iter()
            .find(|d| d.key == *key)
            .map(|d| self.proposed(d))
            .or_else(|| self.act.view.get(key).map(Source::from))
            .filter(|row| self.inside(row))
    }

    /// The rows of one kind that hang on a task inside the act's place, each with its own id from its key.
    /// `None`: a row under the task's prefix does not read as its form, has no id for its own part or names another
    /// task. The read of the task then FAILS: a row a later build wrote (a cancel, a result, a give-back) is never
    /// skipped into "a live task" (the old fold's strict read, `task_authority/mod.rs`, `task_authority_facts_in`).
    fn parts<T: Serialize + DeserializeOwned>(
        &self,
        kind: &Name,
        task: Id,
        names: impl Fn(&T) -> Id,
    ) -> Option<Vec<(Id, Source, T)>> {
        let prefix = [task.to_stored().as_slice(), b"/"].concat();
        let stored = self
            .act
            .view
            .scan(kind, &prefix)
            .into_iter()
            .filter(|(key, _)| {
                !self
                    .puts
                    .iter()
                    .any(|d| d.key.table == *kind && d.key.key == *key)
            })
            .map(|(key, row)| (key, Source::from(row)));
        let proposed = self
            .puts
            .iter()
            .filter(|d| d.key.table == *kind && d.key.key.starts_with(&prefix))
            .map(|d| (d.key.key.clone(), self.proposed(d)));
        stored
            .chain(proposed)
            .filter(|(_, row)| self.inside(row))
            .map(|(key, row)| {
                let own = Id::from_stored(key.get(prefix.len()..)?)?;
                let body = core_pack_api::rows::form::decode::<T>(&row.body).ok()?;
                (&row.kind == kind && names(&body) == task).then_some((own, row, body))
            })
            .collect()
    }
}

impl Act<'_> {
    /// Who wrote a row, by the Gate's stamp. A row the pack's own job wrote for a task stands as its owner's.
    fn writer_of(&self, row: &Source, owner: Option<Id>) -> Id {
        if row.who == pack_holder(&PACK).id {
            owner.unwrap_or(row.who)
        } else {
            row.who
        }
    }

    /// Reads one task inside the call's place. A task that is not there, is outside the place or is not shown to
    /// this act's reader answers as one that does not exist; one that stands and whose rows do not read is refused
    /// as unreadable, never read as a task with fewer rows.
    pub fn load(&self, task: Id) -> Reading<Loaded> {
        self.try_load(task)?
            .ok_or_else(|| match self.task_row(task) {
                Some(_) => refuse(
                    words::ROW_UNREADABLE,
                    "a row of this task does not read as its form: the task is not read past it",
                ),
                None => refuse(words::NO_SUCH_TASK, "no task with that id at this place"),
            })
            .map_err(Into::into)
    }

    fn task_row(&self, task: Id) -> Option<Row> {
        self.view.get(&task_key(task)).filter(|row| {
            row.kind == kinds::TASK && (self.everywhere || row.place.is_inside(&self.cx.place))
        })
    }

    pub fn try_load(&self, task: Id) -> Reading<Option<Loaded>> {
        self.load_after(task, &[])
    }

    pub(super) fn load_after(&self, task: Id, puts: &[&Draft]) -> Reading<Option<Loaded>> {
        self.load_with_leads(task, puts, &mut BTreeMap::new())
            .transpose()
    }

    /// A walk asks once per project, never once per task and never across acts.
    fn load_with_leads(
        &self,
        task: Id,
        puts: &[&Draft],
        leads: &mut BTreeMap<Id, Option<Id>>,
    ) -> Option<Reading<Loaded>> {
        let rows = TaskRows { act: self, puts };
        let row = rows
            .get(&task_key(task))
            .filter(|r| r.kind == kinds::TASK)?;
        let body: EntityBody = postcard::from_bytes(&row.body).ok()?;
        let mut meta = Meta::read(&body.fields)?;
        let mut fact_bases = BTreeMap::new();
        let facts: Vec<FactSeen> = rows
            .parts::<FactRow>(&kinds::FACT, task, |row| row.task)?
            .into_iter()
            .map(|(id, row, body)| {
                fact_bases.insert(id, row.basis);
                FactSeen {
                    id,
                    fact: body.fact,
                    written_by: row.who,
                    at: row.when,
                }
            })
            .collect();
        let owner = facts.iter().find_map(|seen| {
            if let Fact::Owner { owner } = &seen.fact {
                (seen.written_by == *owner).then_some(*owner)
            } else {
                None
            }
        });
        let mut report_bases = BTreeMap::new();
        let reports: Vec<(state::ReportSeen, ReportRow)> = rows
            .parts::<ReportRow>(&kinds::REPORT, task, |row| row.task)?
            .into_iter()
            .map(|(id, row, body)| {
                report_bases.insert(id, row.basis);
                (
                    state::ReportSeen {
                        id,
                        attempt: body.attempt,
                        kind: body.kind,
                        on: body.on.clone(),
                        by: row.who,
                        at: row.when,
                    },
                    body,
                )
            })
            .collect();
        let handed_in: BTreeMap<Id, Id> = reports
            .iter()
            .filter(|(seen, _)| seen.kind == ReportKind::InReview)
            .filter_map(|(seen, _)| Some((seen.attempt?, seen.by)))
            .collect();
        let mut accepted = Vec::new();
        let mut results: Vec<(state::ResultSeen, ResultRow)> = rows
            .parts::<ResultRow>(&kinds::RESULT, task, |row| row.task)?
            .into_iter()
            .map(|(id, row, body)| {
                // Of a try whose result waited for a reviewer, the row was written by whoever accepted it (the pack's
                // own job: by the rule the task names), and the result is the holder's who handed it in.
                let holder = body.attempt.and_then(|attempt| handed_in.get(&attempt));
                if holder.is_some() {
                    let by_rule = row.who == pack_holder(&PACK).id;
                    accepted.push(AcceptedSeen {
                        result: id,
                        at: row.when,
                        by: (!by_rule).then_some(row.who),
                        accept_after_ms: meta.accept_after_ms.filter(|_| by_rule),
                    });
                }
                (
                    state::ResultSeen {
                        id,
                        attempt: body.attempt,
                        outcome: body.outcome,
                        by: holder
                            .copied()
                            .unwrap_or_else(|| self.writer_of(&row, owner)),
                        at: row.when,
                    },
                    body,
                )
            })
            .collect();
        accepted.sort_by_key(|entry| (entry.at, entry.result));
        // A result its reviewer sent back closed its try, and is kept as a redone one is: set aside, never closing.
        let set_aside = set_aside(&facts);
        let sent_back = reports
            .iter()
            .filter(|(seen, _)| seen.kind == ReportKind::InReview && set_aside.contains(&seen.id))
            .map(|(seen, row)| {
                let row = row.as_result();
                let kept = state::ResultSeen {
                    id: seen.id,
                    attempt: seen.attempt,
                    outcome: row.outcome,
                    by: seen.by,
                    at: seen.at,
                };
                (kept, row)
            });
        results.extend(sent_back);
        let answers: Vec<(ask_rule::WordSeen, AnswerRow)> = rows
            .parts::<AnswerRow>(&kinds::ANSWER, task, |row| row.ask)?
            .into_iter()
            .map(|(id, row, body)| {
                (
                    ask_rule::WordSeen {
                        id,
                        by: row.who,
                        option: body.option.clone(),
                        at: row.when,
                    },
                    body,
                )
            })
            .collect();
        // The ONE settlement: the stored row is the state, on every machine that holds it. It is never worked out
        // again from the words, so a word that arrives later (also from another machine) changes nothing.
        let settled = match rows.get(&settlement_key(task)) {
            Some(row) => Some(
                core_pack_api::rows::form::decode::<SettlementRow>(&row.body)
                    .ok()
                    .filter(|stored| row.kind == kinds::SETTLEMENT && stored.ask == task)
                    .map(|stored| (stored.how, stored.answers))?,
            ),
            None => None,
        };
        let (took, needs_lead) = assignment_rules(&facts, &fact_bases, owner);
        let lead = match row.place.project {
            Axis::One(project) if needs_lead && meta.role != Role::Ask => {
                if let Some(lead) = leads.get(&project) {
                    *lead
                } else {
                    let lead = match self.read_lead(row.place) {
                        Ok(lead) => lead,
                        Err(stop) => return Some(Err(stop)),
                    };
                    leads.insert(project, lead);
                    lead
                }
            }
            _ => None,
        };
        // Only the fold sees earlier eligibility. Admission always uses the current gate.
        let pauses = Pauses::read(task, &facts, &fact_bases, &reports, &report_bases)?;
        let rules = FoldRules {
            lead,
            open_to_take: meta.open_to_take || !pauses.history.is_empty() || took,
            is_ask: meta.role == Role::Ask,
        };
        let Projection { standing, closed, closing, state } = project(
            meta.role, &rules, &facts, &results, &reports, settled.is_some(), [],
        );
        if !pauses.counted(&standing) || (meta.open_to_take && !pauses.active.is_empty()) {
            return None;
        }
        // Who may answer a consult is what the asker's ConsultAssignee fact proves; the entity's own field is
        // display and never admission (the old `task_authority/mod.rs`, the note on `ConsultAssignee`).
        if let Some(spec) = meta.ask.as_mut().filter(|spec| spec.consult) {
            spec.who = standing
                .consult
                .and_then(|(_, assignee)| assignee)
                .into_iter()
                .collect();
        }
        Some(Ok(Loaded {
            id: task,
            place: row.place,
            line: body.label,
            meta,
            facts,
            fact_bases,
            report_bases,
            pauses,
            results,
            accepted,
            reports,
            answers,
            settled,
            closing,
            closed,
            rules,
            standing,
            state,
        }))
    }

    /// A cut cannot tolerate the lossy defaults used for display by `Meta::read`.
    /// Check the original fields before a consult overlays its current assignee.
    pub(super) fn checked_task(&self, task: Id, row: &Row) -> Option<Reading<Loaded>> {
        let (body, []) = postcard::take_from_bytes::<EntityBody>(&row.body).ok()? else {
            return None;
        };
        let meta = Meta::read(&body.fields)?;
        let identity = core_pack_api::rows::memory::entity_id(&kinds::TASK, &meta.made_as);
        if body.kind != kinds::TASK || identity.0 != task || meta.fields() != body.fields {
            return None;
        }
        if (meta.role == Role::Ask) != meta.ask.is_some() {
            return None;
        }
        let loaded = self.try_load(task).transpose()?;
        match loaded {
            Ok(task) if task.standing.owner.is_none() || !task.parts_complete() => None,
            other => Some(other),
        }
    }

    /// The tasks at the call's place that this act's view gives, in the order of their keys, from the row after
    /// `after`: Memory is asked for this pack's own kind inside the place, at most `tasks_most` tasks are loaded,
    /// and `next` then names the last one loaded, where a next walk goes on, so that no task is hidden behind the
    /// ones before it. Only the tasks `keep` picks are held. A row of the kind that does not read as a task is
    /// counted, never dropped unsaid.
    ///
    /// A task whose own row reads and whose fields `first` turns down is passed over UNLOADED
    /// (row m3-seat-answered-while-six-others-call: `tasks.questions` read every fact, result, report and answer of
    /// the 2000 rows of a table to keep its asks): neither held nor counted unreadable. Only for a `keep` that turns
    /// down every task `first` does, so the tasks held are the same.
    pub fn walk_where(
        &self,
        after: Option<Id>,
        tasks_most: usize,
        first: impl Fn(&Meta) -> bool,
        keep: impl Fn(&Loaded) -> Reading<bool>,
    ) -> Reading<Walked> {
        let filter = Filter {
            kinds: vec![kinds::TASK],
            inside: Some(self.cx.place),
            ..Filter::default()
        };
        // A cursor is an exclusive key bound, even if that task has since been erased.
        let after = after.map(|id| id.to_stored());
        let page = self.core.memory().read_rows_after(
            self.view,
            &TABLE_ENTITY,
            &filter,
            b"",
            after.as_ref().map(|key| key.as_slice()),
            tasks_most + 1,
        );
        let mut leads = BTreeMap::new();
        let mut walked = Walked::default();
        let mut last = None;
        for seen in page.iter().take(tasks_most) {
            last = task_of_key(&seen.key);
            let passed = seen
                .row
                .read::<EntityBody>()
                .and_then(|body| Meta::read(&body.fields))
                .is_some_and(|meta| !first(&meta));
            if passed {
                continue;
            }
            match last
                .and_then(|task| self.load_with_leads(task, &[], &mut leads))
                .transpose()?
            {
                Some(task) if keep(&task)? => walked.tasks.push(task),
                Some(_) => {}
                None => walked.unreadable += 1,
            }
        }
        walked.next = last.filter(|_| page.len() > tasks_most);
        Ok(walked)
    }

    // Stream through all matching pages when a caller needs a global order or aggregate.
    pub(super) fn walk_all(
        &self,
        first: impl Fn(&Meta) -> bool,
        keep: impl Fn(&Loaded) -> Reading<bool>,
        mut visit: impl FnMut(Loaded) -> Reading<()>,
    ) -> Reading<u32> {
        let (mut unreadable, mut after) = (0, None);
        loop {
            let page = self.walk_where(after, ceilings::TASKS_READ, &first, &keep)?;
            unreadable += page.unreadable;
            for row in page.tasks {
                visit(row)?;
            }
            after = page.next;
            if after.is_none() {
                return Ok(unreadable);
            }
        }
    }

    pub(super) fn waits_ready(&self, waits: &[Id], states: &BTreeMap<Id, TaskState>) -> Reading<bool> {
        // Check every dependency even after a miss. Later dependencies can refuse or hold a call.
        let mut ready = true;
        for id in waits {
            let state = match states.get(id) {
                Some(&state) => Some(state),
                None => self.try_load(*id)?.map(|task| task.state),
            };
            ready &= state::satisfied(state);
        }
        Ok(ready)
    }

    /// One task as a read gives it. `states`: the states of the tasks at hand, for "ready"; a task it waits on
    /// that is not among them is read once, and one the reader cannot see counts as not done.
    pub fn seen(
        &self,
        task: &Loaded,
        with_brief: bool,
        states: &BTreeMap<Id, TaskState>,
    ) -> Reading<TaskSeen> {
        let ready = self.waits_ready(&task.meta.waits_on, states)?;
        Ok(self.details(task, with_brief, ready))
    }

    pub(super) fn details(&self, task: &Loaded, with_brief: bool, ready: bool) -> TaskSeen {
        let closing = task.closing();
        let result = closing.map(|(seen, row)| ResultSeen {
            outcome: row.outcome,
            text: row.text.clone(),
            attempt: row.attempt,
            by: seen.by,
            behind: row.behind,
            judged: row.judged,
        });
        let ask = task.meta.ask.as_ref().map(|spec| {
            let words: Vec<ask_rule::WordSeen> =
                task.answers.iter().map(|(seen, _)| seen.clone()).collect();
            // A word counts when it is one of the answers that settled the ask, or, while the ask is open, a counted one.
            let counted: BTreeSet<Id> = match &task.settled {
                Some((_, answers)) => answers.iter().copied().collect(),
                None => ask_rule::counted(spec, &words)
                    .into_iter()
                    .map(|word| word.id)
                    .collect(),
            };
            AskSeen {
                asker: task.standing.owner.unwrap_or(task.id),
                spec: spec.clone().into(),
                words: task
                    .answers
                    .iter()
                    .map(|(seen, row)| WordSeen {
                        by: seen.by,
                        option: row.option.clone(),
                        evidence: row.evidence.clone(),
                        counted: counted.contains(&seen.id),
                    })
                    .collect(),
                settlement: task.settled.as_ref().map(|(how, _)| how.clone()),
            }
        });
        TaskSeen {
            task: task.id,
            line: task.line.clone(),
            role: task.meta.role,
            state: task.state,
            ready,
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
            key: task_key(task.id),
            done_at: (task.state == TaskState::Done)
                .then(|| closing.map(|(seen, _)| seen.at))
                .flatten(),
        }
    }

    /// Every revision of a task's brief, the first one first, read from the entity's document through this act's
    /// view. A document this act is not shown reads as no brief.
    pub fn briefs(&self, task: &Loaded) -> Vec<Brief> {
        self.core
            .memory()
            .read_document(self.view, EntityId(task.id))
            .map(|document| revisions::read(&document))
            .unwrap_or_default()
    }

    /// The draft of a row that hangs on a task, at the task's own place. The key is read through this act's view
    /// first: the Gate takes a put over a row that stands (the same fact met again, a habit's streak made again)
    /// only where the act's view gave that row.
    pub fn draft<T: Serialize>(
        &self,
        kind: &Name,
        key: RowKey,
        place: Place,
        body: &T,
    ) -> Result<Draft, Refusal> {
        let _shown = self.view.get(&key);
        Draft::in_form(key, kind.clone(), place, body).map_err(|_| {
            refuse(
                words::ROW_UNREADABLE,
                format!("a row of {kind} does not write as its form"),
            )
        })
    }

    pub fn fact(&self, task: Id, place: Place, fact: Fact) -> Result<Draft, Refusal> {
        self.draft(
            &kinds::FACT,
            id_key(&kinds::FACT, task, fact_id(task, &fact)),
            place,
            &FactRow { task, fact },
        )
    }
}

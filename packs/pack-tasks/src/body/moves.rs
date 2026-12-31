//! The moves of a task: create, assign, accept, take, decline, report, wait, give back, refuse, finish, redo, fail,
//! cancel, a habit's check-in and the watcher's job. Each writes the fact, the report or the result of its row in
//! the design's table of moves, and nothing else; the state is read, never written. The job of a task's due moment
//! stands beside them: it writes no row of the pack's own and has someone woken.
// PORTED FROM crates/oneiron/src/task_verb/highway.rs, highway_accept.rs, highway_block.rs, highway_post.rs,
// highway_redo.rs, highway_report.rs, highway_status.rs, lifecycle_facade.rs, cancel_settlement.rs and
// watch_task.rs @ fc850abbb26 (the rules; the queue, the lease and the receipts around them are the core's)

use super::roster::Roster;
use super::rows::task_of_part_key;
use super::rows::{Loaded, Meta, act_row_id, ceilings, fact_id, id_key, set_aside, streak_key, task_key, task_of_key};
use super::{Act, Reading, done, refuse};
use crate::facts::{self, Fact, FactSeen, Holder, TryDisposition};
use crate::ask_rule::Settled;
use crate::forms::{PauseArgs, ReviewedCreateArgs};
use crate::forms::{AssignArgs, Brief, BriefRef, BriefSeen, CheckedIn, CheckinArgs, CreateArgs, Created, DispatchArgs, Dispatched, FinishArgs, Placing, SteerArgs, Steered, Moved, NoteArgs, ReportArgs, ReportRow, ResultRow, ReviseArgs, Revised, StreakRow, TaskRef, WaitArgs};
use crate::refusal::{self, RefusalDomain, RefusalLevel, RefusalOutcome, VaultKind};
use crate::state::{self, Outcome, ReportKind, TaskState};
use crate::tree::{self, Role};
use crate::{DISPATCH_WAKE, PACK, jobs, keys, kinds, purposes, receipts, revisions, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Axis, Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey};
use core_pack_api::{ActInput, Answer, InnerCall, armed_about};
use forms_dispatch::{Cause, WakeArgs};

/// A day on the recording clock, for a habit's streak.
const DAY_MS: u64 = 86_400_000;

enum Manager {
    Owner(Id),
    Lead(Id),
}

impl Manager {
    fn assignment(self, to: Id, replaces: Option<Id>, sets_aside: Option<Id>) -> Fact {
        match self {
            Self::Owner(by) => Fact::Assigned { to, by, replaces, sets_aside },
            Self::Lead(by) => Fact::LeadAssigned { to, by, replaces, sets_aside },
        }
    }
}

impl Loaded {
    /// The answer of a move that ends the task: the job of its due moment is armed no more. A watcher's due moment is
    /// `tasks.watch`'s, and this leaves it alone.
    pub(super) fn with_due_disarmed(&self, answer: Answer) -> Answer {
        if self.meta.watch || self.meta.due.is_none() {
            return answer;
        }
        answer.disarming(jobs::DUE, task_key(self.id))
    }
}

impl Act<'_> {
    /// The proved caller.
    pub fn me(&self) -> Id {
        self.cx.actor.id
    }

    pub fn fits(&self, what: &str, bytes: usize, most: usize) -> Result<(), Refusal> {
        if bytes <= most { Ok(()) } else { Err(refuse(words::INPUT_TOO_LARGE, format!("{what} is over its ceiling of {most}"))) }
    }

    /// Puts a task's entity through Memory's move: the id is Memory's, made from who made the task and by which act.
    /// `brief`: the first revision of its brief, for a task that has one (an ask and a check-in have none).
    /// `written_from`: the rows of Memory it is made from; Memory refuses one this act is not shown, and an erase of
    /// one takes the entity and, with it, every row of the pack keyed by the task (`erased_with`).
    pub fn put_task(&self, line: String, meta: &Meta, sort: &[u8], brief: Option<&Brief>, written_from: Vec<RowKey>) -> Result<(Id, Batch), Refusal> {
        let origin = Id::of(purposes::TASK, &[&self.cx.act.to_stored(), &self.me().to_stored(), sort]).to_stored().to_vec();
        self.put_task_of(origin, line, meta, brief, written_from)
    }

    /// The same put, with the origin named: a caller's key makes it from the key, the place and the maker.
    pub(super) fn put_task_of(&self, origin: Vec<u8>, line: String, meta: &Meta, brief: Option<&Brief>, written_from: Vec<RowKey>) -> Result<(Id, Batch), Refusal> {
        let meta = Meta { made_as: origin.clone(), revision: u32::from(brief.is_some()), ..meta.clone() };
        self.write_entity(origin, self.cx.place, line, &meta, brief.map(|brief| revisions::block(1, brief)), written_from)
    }

    /// Puts a task's entity, or writes it again in place (the same `origin`); with `document` its brief's
    /// document as it reads after this write. A write again names no source: Memory keeps the sources it was made from.
    fn write_entity(&self, origin: Vec<u8>, place: Place, line: String, meta: &Meta, document: Option<String>, written_from: Vec<RowKey>) -> Result<(Id, Batch), Refusal> {
        // The writer is the act's PROVED writer, and the source's label follows its class: a person states, an
        // agent's words are a model's, and anything else (a machine, a connector) is a tool's output. Memory judges
        // the label against the proved class when a document is written.
        let writer = self.core.memory().writer().unwrap_or(Writer { id: self.me(), class: WriterClass::Human });
        let source = match writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        let new = NewEntity { origin, place, label: line, fields: meta.fields(), level: level::PRIVATE, document, source, written_from };
        let writer = WriteContext { writer, at: self.cx.at };
        let (EntityId(id), batch) = self.core.memory().put_entity(self.view, self.body.kind(&kinds::TASK), &writer, new)?;
        Ok((id, batch))
    }

    /// The answer a steering close writes into a question's brief holds the ceiling of a text beside the rest of the
    /// brief; a brief that stood over it before is answered all the same (the close's result has its own ceiling).
    /// A task's line and brief have no ceiling: a task is made and revised at any size.
    fn fits_an_answer(&self, before: &[Brief], done_means: &[String]) -> Result<(), Refusal> {
        let bytes = |list: &[String]| list.iter().map(String::len).sum::<usize>();
        let held = before.last().cloned().unwrap_or_default();
        let lists = bytes(&held.limits) + bytes(&held.read_first) + bytes(&held.ask_when);
        let rest = held.objective.len() + held.intent.len() + lists;
        if rest > ceilings::TEXT_BYTES {
            return Ok(());
        }
        self.fits("the brief", rest + bytes(done_means), ceilings::TEXT_BYTES)
    }

    /// `tasks.revise`: the line, the parts of the brief and the priority, each left as it is when not named. A
    /// changed brief is a NEW REVISION, appended to the entity's document (Memory's edit replaces the document
    /// whole, and every edit goes with the entity's erase); the line and the priority are replaced in place. The
    /// answer is the task and the newest revision's number, never words.
    pub fn revise(&self, args: ReviseArgs) -> Result<Answer, Refusal> {
        let task = ready!(self.load(args.task));
        // A tracker may edit only the line, even in an act of the owner or lead.
        let by_the_tracker = self.by_the_tracker();
        if !by_the_tracker {
            ready!(self.manager(&task));
        }
        let short_name = task.meta.short_name.clone();
        let (revised, batch) = self.revised(&task, args, by_the_tracker, short_name)?;
        done(&revised, batch)
    }

    /// The revise's writing, after admission as manager, tracker or through steering.
    fn revised(
        &self,
        task: &Loaded,
        args: ReviseArgs,
        by_the_tracker: bool,
        short_name: Option<String>,
    ) -> Result<(Revised, Batch), Refusal> {
        if !by_the_tracker && args.open_to_take == Some(true) {
            task.unpaused()?;
        }
        // The old inbound edit was refused when the task had moved since the tracker read it (old
        // `task_verb/linear_store.rs`, `Conflict { expected_revision, found }`): the tracker names what it read.
        if (by_the_tracker || args.expected.is_some()) && args.expected != Some(task.meta.edits) {
            let expected = args.expected.map_or_else(|| "no number".to_string(), |number| format!("edit {number}"));
            return Err(refuse(words::MOVED_SINCE_READ, format!("the revise read {expected}; the task stands at edit {}: read it again", task.meta.edits)));
        }
        // The old inbound edit set the label from the tracker's title and kept the tracker's description, priority
        // and status as mirror fields in the tracker's own rows ("Preserve execution spec", old
        // `task_verb/linear_store.rs` `apply_issue_fields`): the tracker's body revises the line, nothing else.
        if by_the_tracker && (ReviseArgs { line: None, expected: None, ..args.clone() }) != ReviseArgs::of(args.task) {
            return Err(refuse(
                words::NOT_OWNER,
                "a tracker revises a task's line only: its description, priority and status are \
                 mirror fields the tracker keeps in its own rows, and only the task's owner or \
                 project lead revises the brief or the priority",
            ));
        }
        if matches!(task.meta.role, Role::Ask | Role::Checkin) {
            return Err(refuse(words::NOT_IN_THAT_STATE, "an ask's words are its form and a check-in has no brief: neither is revised"));
        }
        let line = args.line.as_deref().unwrap_or(&task.line);
        self.not_blank("a task's line", line)?;
        self.write_revision(task, args, self.briefs(task), short_name)
    }

    /// `before`: the revisions the brief's document reads as. They are counted there, never on the task's row: of two
    /// machines' revisions the row and the text that stand need not be one machine's. `short_name`: the one the task
    /// has after the write (a change of it alone writes the row again, as a change of the line does).
    fn write_revision(
        &self,
        task: &Loaded,
        args: ReviseArgs,
        before: Vec<Brief>,
        short_name: Option<String>,
    ) -> Result<(Revised, Batch), Refusal> {
        let line = args.line.unwrap_or_else(|| task.line.clone());
        let held = before.last().cloned().unwrap_or_default();
        let brief = Brief {
            objective: args.objective.unwrap_or_else(|| held.objective.clone()),
            intent: args.intent.unwrap_or_else(|| held.intent.clone()),
            limits: args.limits.unwrap_or_else(|| held.limits.clone()),
            read_first: args.read_first.unwrap_or_else(|| held.read_first.clone()),
            done_means: args.done_means.unwrap_or_else(|| held.done_means.clone()),
            ask_when: args.ask_when.unwrap_or_else(|| held.ask_when.clone()),
        };
        let priority = args.priority.or(task.meta.priority);
        let waits_on = args.waits_on.unwrap_or_else(|| task.meta.waits_on.clone());
        self.fits("what it waits on", waits_on.len(), ceilings::WAITS_ON)?;
        let open_to_take = args.open_to_take.unwrap_or(task.meta.open_to_take);
        let wired = waits_on != task.meta.waits_on || open_to_take != task.meta.open_to_take;
        let revised = brief != held || before.is_empty();
        let renamed = short_name != task.meta.short_name;
        if !revised && !wired && !renamed && line == task.line && priority == task.meta.priority {
            let (task, revision, edits) = (task.id, before.len() as u32, task.meta.edits);
            return Ok((Revised { task, revision, edits }, Batch::new()));
        }
        self.fits("the revisions of a brief", before.len() + usize::from(revised), ceilings::REVISIONS)?;
        let number = before.len() as u32 + u32::from(revised);
        let document = revised.then(|| before.iter().zip(1u32..).map(|(brief, number)| revisions::block(number, brief)).chain([revisions::block(number, &brief)]).collect::<String>());
        let meta = Meta { revision: number, priority, waits_on, open_to_take, short_name, edits: task.meta.edits + 1, ..task.meta.clone() };
        let (_, batch) = self.write_entity(task.meta.made_as.clone(), task.place, line, &meta, document, Vec::new())?;
        Ok((Revised { task: task.id, revision: number, edits: meta.edits }, batch))
    }

    /// `tasks.brief`: one revision of a task's brief, by its number (0: the newest).
    pub fn brief(&self, args: BriefRef) -> Result<Answer, Refusal> {
        let task = ready!(self.load(args.task));
        let briefs = self.briefs(&task);
        let newest = briefs.len() as u32;
        let revision = if args.revision == 0 { newest } else { args.revision };
        let brief = (revision as usize).checked_sub(1).and_then(|at| briefs.get(at)).cloned().ok_or_else(|| refuse(words::NO_SUCH_REVISION, format!("the brief has {newest} revisions")))?;
        done(&BriefSeen { task: task.id, revision, newest, brief, priority: task.meta.priority }, Batch::new())
    }

    /// Two Assigned facts that name different people: no move but the owner's goes on, and the refusal names the
    /// task and both. A fork that was cancelled reads as cancelled: its moves are told that state.
    fn not_forked(&self, task: &Loaded) -> Result<(), Refusal> {
        match task.standing.fork.filter(|_| task.state == TaskState::Forked) {
            Some((one, other)) => Err(fork(task.id, one, other)),
            None => Ok(()),
        }
    }

    /// The project lead shares assign, revise and cancel, not every owner-only move.
    fn manager(&self, task: &Loaded) -> Reading<Manager> {
        if task.standing.owner == Some(self.me()) {
            return Ok(Manager::Owner(self.me()));
        }
        if self.read_lead(task.place)? == Some(self.me()) {
            return Ok(Manager::Lead(self.me()));
        }
        Err(refuse(
            words::NOT_OWNER,
            "only the task's owner or the project's lead makes this move",
        ).into())
    }

    fn owner_only(&self, task: &Loaded) -> Result<(), Refusal> {
        if task.standing.owner == Some(self.me()) { Ok(()) } else { Err(refuse(words::NOT_OWNER, "only the task's owner makes this move")) }
    }

    /// The caller is the body of the pack the risky key `tasks.tracker.filler` names. Such a body reaches only
    /// `tasks.revise` and the reads (`TasksBody::entry`); a tracker ends no task (old `task_verb/linear_store.rs`:
    /// inbound status "never authors Working or Terminal").
    pub(super) fn by_the_tracker(&self) -> bool {
        self.core.calling_pack().is_some_and(|caller| self.tracker_filler() == Some(caller))
    }

    /// The pack the risky key `tasks.tracker.filler` names; `None` while it names none.
    pub(super) fn tracker_filler(&self) -> Option<Name> {
        match self.cx.settings.get(&keys::TRACKER_FILLER) {
            Some(Value::Text(name)) if !name.is_empty() => Name::parse(name).ok(),
            _ => None,
        }
    }

    fn holder_only(&self, task: &Loaded) -> Result<Holder, Refusal> {
        self.not_forked(task)?;
        match task.standing.holder {
            Some(holder) if holder.by == self.me() => Ok(holder),
            Some(holder) => Err(refuse(words::NOT_HOLDER, format!("the task is held by {}", holder.by.to_hex()))),
            None => Err(refuse(words::NOT_HOLDER, format!("nobody holds the task: it reads as {}", task.state.word()))),
        }
    }

    /// A watcher is assigned to no one and held by no one: its job writes its result.
    fn no_watcher(&self, task: &Loaded, verb: &Name) -> Result<(), Refusal> {
        if task.meta.watch { Err(refuse(words::NOT_IN_THAT_STATE, format!("the task is a watcher: its own job writes its result at its due time, and {verb} is no move of it"))) } else { Ok(()) }
    }

    pub(super) fn in_state(&self, task: &Loaded, verb: &Name, allowed: &[TaskState]) -> Result<(), Refusal> {
        self.not_forked(task)?;
        if allowed.contains(&task.state) { Ok(()) } else { Err(refuse(words::NOT_IN_THAT_STATE, format!("the task reads as {}, and {verb} is no move from there", task.state.word()))) }
    }

    pub(super) fn report(&self, task: &Loaded, attempt: Option<Id>, kind: ReportKind, text: String, on: Vec<Id>) -> Result<Draft, Refusal> {
        self.fits("the text", text.len(), ceilings::TEXT_BYTES)?;
        let row = ReportRow {
            task: task.id,
            attempt,
            kind,
            text,
            on,
            by: self.me(),
            behind: None,
            judged: None,
        };
        self.draft(&kinds::REPORT, id_key(&kinds::REPORT, task.id, act_row_id(self.cx.act, b"report")), task.place, &row)
    }

    fn result(&self, task: Id, place: Place, attempt: Option<Id>, outcome: Outcome, text: String, args: Option<&FinishArgs>) -> Result<(Id, Draft), Refusal> {
        let row = ResultRow { task, attempt, outcome, text, by: self.me(), behind: args.and_then(|args| args.behind), judged: args.and_then(|args| args.judged) };
        self.result_row(place, &row)
    }

    /// The draft of a result, with its own id.
    pub(super) fn result_row(&self, place: Place, row: &ResultRow) -> Result<(Id, Draft), Refusal> {
        self.fits("the result", row.text.len(), ceilings::TEXT_BYTES)?;
        // One result for each try: a second finish of the same try meets the first one's key.
        let own = row.attempt.map_or_else(
            || act_row_id(self.cx.act, b"result"),
            |attempt| Id::of(purposes::ROW, &[&attempt.to_stored(), b"result"]),
        );
        Ok((own, self.draft(&kinds::RESULT, id_key(&kinds::RESULT, row.task, own), place, row)?))
    }

    pub(super) fn moved(&self, task: Id, state: TaskState, attempt: Option<Id>, batch: Batch) -> Result<Answer, Refusal> {
        done(&Moved { task, state, attempt }, batch)
    }

    /// A caller's key fits its ceiling.
    pub(super) fn fits_a_callers_key(&self, key: Option<&[u8]>) -> Result<(), Refusal> {
        key.map_or(Ok(()), |key| self.fits("a caller's key", key.len(), ceilings::CALLER_KEY_BYTES))
    }

    /// The origin of a task or an ask made under a caller's key: from the key, the place and the maker, so two acts
    /// with one key at one place by one maker make one row. `sort` keeps a create's key apart from an ask's.
    pub(super) fn keyed_origin(&self, sort: &[u8], key: &[u8]) -> Vec<u8> {
        let place = postcard::to_allocvec(&self.cx.place).expect("a place encodes: plain data");
        Id::of(purposes::TASK, &[sort, key, &place, &self.me().to_stored()]).to_stored().to_vec()
    }

    /// The origin of an ask made under a caller's key: the key, the place, the asker AND the calling pack (none for
    /// a person through the door), so two packs acting for one person with one key do not meet each other's ask.
    /// (A create's key keeps its id without the pack: landed callers lean on it.)
    pub(super) fn keyed_ask_origin(&self, key: &[u8]) -> Vec<u8> {
        let caller = self.core.calling_pack().map(|pack| pack.as_str().as_bytes().to_vec()).unwrap_or_default();
        self.keyed_origin(&[b"ask caller key".as_slice(), &caller].concat(), key)
    }

    /// A text a move must carry: the line of a task, the reason of a give-back, the cause of a failure.
    pub(super) fn not_blank(&self, what: &str, text: &str) -> Result<(), Refusal> {
        if text.trim().is_empty() { Err(refuse(words::INPUT_UNREADABLE, format!("{what} must not be blank"))) } else { Ok(()) }
    }

    /// A short name as the task keeps it: trimmed, and `None` when that leaves nothing. One with a control character
    /// or a line break inside is refused `tasks.input_unreadable`, one over `ceilings::SHORT_NAME_CHARS` characters
    /// `tasks.input_too_large`.
    pub(super) fn short_name(&self, asked: &str) -> Result<Option<String>, Refusal> {
        let name = asked.trim();
        if name.chars().any(super::rows::is_forbidden_short_name_char) {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "a task's short name holds no control character, line break, or bidi format character",
            ));
        }
        let chars = name.chars().count();
        if chars > ceilings::SHORT_NAME_CHARS {
            return Err(refuse(words::INPUT_TOO_LARGE, format!("a task's short name is {chars} characters, over its ceiling of {}", ceilings::SHORT_NAME_CHARS)));
        }
        Ok((!name.is_empty()).then(|| name.to_string()))
    }

    pub fn create(&self, args: ReviewedCreateArgs) -> Result<Answer, Refusal> {
        let (watch, due, assignee) = (args.create.watch, args.create.due, args.create.assignee);
        let (mut created, mut batch) = ready!(self.made(args, None));
        let task = created.task;
        if let Some(to) = assignee.filter(|_| !created.already_stood) {
            if let Some(held) = self.check_roster(self.cx.place, to)? {
                return Ok(Answer::waiting_on(held));
            }
            let assigned = Fact::Assigned {
                to,
                by: self.me(),
                replaces: None,
                sets_aside: None,
            };
            batch = batch.put(self.fact(task, self.cx.place, assigned)?);
            created.state = TaskState::Assigned;
        }
        let answer = done(&created, batch)?;
        Ok(match (watch, due) {
            (true, Some(due)) if !created.already_stood => answer.arming(jobs::WATCH, task_key(task), due),
            (false, Some(due)) if !created.already_stood => {
                answer.arming(jobs::DUE, task_key(task), due)
            }
            _ => answer,
        })
    }

    /// The create's writing: the task made, or the one of the caller's key that stands (nothing written).
    fn made(
        &self,
        args: ReviewedCreateArgs,
        priority: Option<u8>,
    ) -> Reading<(Created, Batch)> {
        let ReviewedCreateArgs { create: args, reviewer, accept_after_ms, short_name } = args;
        self.not_blank("a task's line", &args.line)?;
        let short_name = match short_name {
            Some(asked) => self.short_name(&asked)?,
            None => None,
        };
        if args.due.is_some_and(|due| due <= self.cx.at) {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "a task's due time must be in the future",
            )
            .into());
        }
        self.fits("what it waits on", args.waits_on.len(), ceilings::WAITS_ON)?;
        self.fits("the rows it is written from", args.written_from.len(), ceilings::SOURCES)?;
        self.fits_a_callers_key(args.caller_key.as_deref())?;
        if matches!(args.role, Role::Ask | Role::Checkin) {
            return Err(refuse(
                words::ROLE_NOT_A_CHILD,
                "an ask is made by tasks.ask and a check-in by tasks.checkin",
            )
            .into());
        }
        // A watcher's work is its own job's at its due time: one with no due time would never fire, and one
        // assigned to someone would start work nobody does.
        if args.watch && (args.due.is_none() || args.assignee.is_some()) {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "a watcher needs a due time and is assigned to no one: set due and leave the assignee out, or drop watch",
            )
            .into());
        }
        if args.watch && reviewer.is_some() {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "a watcher's result is its own job's and waits for no reviewer: leave the reviewer out, or drop watch",
            ).into());
        }
        if accept_after_ms == Some(0) || (accept_after_ms.is_some() && reviewer.is_none()) {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "accept_after_ms is how long a reviewer has to answer: name the reviewer and a time above 0, or leave the time out and the result waits",
            ).into());
        }
        if let Some(reviewer) = reviewer {
            self.may_review(reviewer)?;
        }
        // The parent is read through this act's view: a parent the caller is not shown is no parent.
        let parent = args.parent.map(|parent| self.load(parent)).transpose()?;
        if !tree::may_be_child_of(args.role, parent.as_ref().map(|parent| parent.meta.role)) {
            return Err(refuse(
                words::ROLE_NOT_A_CHILD,
                format!("a {} does not hang there", args.role.word()),
            )
            .into());
        }
        // A watcher's work is its own job's, so no default opens one.
        let open_to_take = args.open_to_take.unwrap_or_else(|| {
            let default = crate::declaration::defaults::OPEN_TO_TAKE;
            let open = self.cx.settings.get(&keys::OPEN_TO_TAKE);
            !args.watch && open.map_or(default, |open| open.as_bool().unwrap_or(false))
        });
        let partner = match self.cx.settings.get(&keys::PARTNER) {
            Some(Value::Text(word)) => word.as_str(),
            _ => crate::declaration::defaults::PARTNER,
        };
        let partner = match partner {
            "companion" => match self.core.companion_of(self.me()) {
                Some(person) => Some(person),
                None => self.read_lead(self.cx.place)?,
            },
            "lead" => self.read_lead(self.cx.place)?,
            _ => None,
        };
        let meta = Meta {
            partner,
            parent: args.parent,
            waits_on: args.waits_on,
            due: args.due,
            type_ref: args.type_ref,
            open_to_take,
            watch: args.watch,
            origin: args.origin,
            priority,
            reviewer,
            accept_after_ms,
            short_name,
            ..Meta::of_role(args.role)
        };
        let (task, mut batch) = match &args.caller_key {
            None => self.put_task(args.line, &meta, b"task", Some(&args.brief), args.written_from)?,
            Some(key) => self.put_task_of(self.keyed_origin(b"caller key", key), args.line, &meta, Some(&args.brief), args.written_from)?,
        };
        // The task of this caller's key stands: nothing is written, and the answer is the standing task.
        if args.caller_key.is_some()
            && let Some(standing) = self.try_load(task)?
        {
            return Ok((Created { task, state: standing.state, already_stood: true }, Batch::new()));
        }
        batch = batch.put(self.fact(task, self.cx.place, Fact::Owner { owner: self.me() })?);
        Ok((
            Created {
                task,
                state: TaskState::Open,
                already_stood: false,
            },
            batch,
        ))
    }

    /// The manager's word on a FORK: an Assigned that stands in place of the forked ones. Every open try of anyone
    /// but the one named is closed as given back (it must not stand in a next try's way); a result either of them
    /// wrote is kept and still closes the task. The answer's state is the one the task then reads as.
    fn resolve_fork(&self, task: &Loaded, to: Id, manager: Manager) -> Result<Answer, Refusal> {
        if let Some(held) = self.check_roster(task.place, to)? {
            return Ok(Answer::waiting_on(held));
        }
        let assigned = manager.assignment(to, task.standing.assignment, None);
        let mut batch = Batch::new().put(self.fact(task.id, task.place, assigned.clone())?);
        let (mut closed, mut given_back) = (task.closed.clone(), state::given_back_tries(&task.reports.iter().map(|(seen, _)| seen.clone()).collect::<Vec<_>>()));
        for open in task.standing.tries.iter().filter(|holder| holder.by != to && !task.closed.contains(&holder.attempt)) {
            let row = ReportRow {
                task: task.id,
                attempt: Some(open.attempt),
                kind: ReportKind::GivenBack,
                text: String::new(),
                on: Vec::new(),
                by: self.me(),
                behind: None,
                judged: None,
            };
            batch = batch.put(self.draft(&kinds::REPORT, id_key(&kinds::REPORT, task.id, Id::of(purposes::ROW, &[&self.cx.act.to_stored(), b"report", &open.attempt.to_stored()])), task.place, &row)?);
            closed.insert(open.attempt);
            given_back.insert(open.attempt);
        }
        let mut facts = task.facts.clone();
        facts.push(FactSeen { id: fact_id(task.id, &assigned), fact: assigned, written_by: self.me(), at: self.cx.at });
        let (results, reports): (Vec<_>, Vec<_>) = (task.results.iter().map(|(seen, _)| seen.clone()).collect(), task.reports.iter().map(|(seen, _)| seen.clone()).collect());
        let standing = facts::fold(&facts, &closed, &given_back, &task.rules);
        let after = state::state_of(
            task.meta.role,
            &standing,
            &results,
            &reports,
            &set_aside(&facts),
            false,
        );
        self.moved(task.id, after, None, batch)
    }

    pub fn assign(&self, verb: &Name, args: AssignArgs) -> Result<Answer, Refusal> {
        let task = ready!(self.load(args.task));
        let manager = ready!(self.manager(&task));
        task.unpaused()?;
        self.no_watcher(&task, verb)?;
        if task.state == TaskState::Forked {
            return self.resolve_fork(&task, args.to, manager);
        }
        // A task takes one assignee: a second, different assignment by its owner is refused before it commits, and
        // the refusal names the task and both people. Over a TAKE the owner's Assigned stands, as the fold has it:
        // the taker named itself, the owner names the one who does the work.
        let over_a_take = task.standing.by_take;
        if let (TaskState::Assigned | TaskState::Taken | TaskState::Blocked, Some(held)) = (task.state, task.standing.assignee) {
            if held != args.to && !over_a_take {
                return Err(fork(task.id, held, args.to));
            }
        }
        self.in_state(&task, verb, if over_a_take { &[TaskState::Open, TaskState::Assigned, TaskState::Taken, TaskState::Blocked] } else { &[TaskState::Open, TaskState::Assigned] })?;
        if let Some(held) = self.check_roster(task.place, args.to)? {
            return Ok(Answer::waiting_on(held));
        }
        let assigned = manager.assignment(args.to, None, None);
        let mut batch = Batch::new().put(self.fact(task.id, task.place, assigned)?);
        // Over a take the taker's live try is closed as given back, as a reassign closes it: it must not count
        // again if the taker is assigned later.
        if let Some(holder) = task.standing.holder.filter(|holder| holder.by != args.to) {
            batch = batch.put(self.report(&task, Some(holder.attempt), ReportKind::GivenBack, String::new(), Vec::new())?);
        }
        self.moved(task.id, TaskState::Assigned, None, batch)
    }

    // CHOICE[S3-Q2]: answer A built for the owner: the live try is closed as given back and a new Assigned names the
    // one it replaces. On a fork it is the owner's word that resolves it.
    /// `tasks.reassign`: the owner gives the task to someone else. While a result waits, its REVIEWER hands the review
    /// to someone else by it, also when that reviewer is the owner; any other owner's gives the task and ends the wait.
    pub fn reassign(&self, verb: &Name, args: AssignArgs) -> Result<Answer, Refusal> {
        let task = ready!(self.load(args.task));
        if let Some((waiting, _)) = task.in_review().filter(|_| task.reviewer() == Some(self.me())) {
            return self.hand_review_on(&task, waiting, args.to);
        }
        self.owner_only(&task)?;
        task.unpaused()?;
        if task.state == TaskState::Forked {
            return self.resolve_fork(&task, args.to, Manager::Owner(self.me()));
        }
        self.in_state(&task, verb, &[TaskState::Assigned, TaskState::Taken, TaskState::Blocked])?;
        if let Some(held) = self.check_roster(task.place, args.to)? {
            return Ok(Answer::waiting_on(held));
        }
        let mut batch = Batch::new().put(self.fact(task.id, task.place, Fact::Assigned { to: args.to, by: self.me(), replaces: task.standing.assignment, sets_aside: None })?);
        if let Some(holder) = task.standing.holder {
            batch = batch.put(self.report(&task, Some(holder.attempt), ReportKind::GivenBack, String::new(), Vec::new())?);
        }
        self.moved(task.id, TaskState::Assigned, None, batch)
    }

    /// `tasks.dispatch` (row m3-dispatch-many-by-a-seat): THE GIVING OF A TABLE'S ROWS. Several tasks, each given to
    /// the one named beside it, in ONE act: every task is read first and the act writes all its gifts or none. The
    /// caller need not own them: the Gate admitted it to the verb's power, which only the vault's Owner holds and
    /// gives by name. Each task must be open, or already given to the same one (then nothing new is written for it);
    /// a task given to another is a fork, refused by name as an assign's is. A task named twice, an ask and a watcher
    /// are refused.
    pub fn dispatch(&self, verb: &Name, args: DispatchArgs) -> Result<Answer, Refusal> {
        if args.gives.is_empty() {
            return Err(refuse(words::INPUT_UNREADABLE, "a dispatch names at least one task and the one it is given to"));
        }
        self.fits("the gives of a dispatch", args.gives.len(), ceilings::GIVES)?;
        let mut named = std::collections::BTreeSet::new();
        let (mut batch, mut moved) = (Batch::new(), Vec::with_capacity(args.gives.len()));
        for give in &args.gives {
            if !named.insert(give.task) {
                return Err(refuse(words::INPUT_UNREADABLE, format!("a dispatch names the task {} twice", give.task.to_hex())));
            }
            let task = ready!(self.load(give.task));
            task.unpaused()?;
            self.no_watcher(&task, verb)?;
            if task.meta.role == Role::Ask {
                return Err(refuse(words::NOT_IN_THAT_STATE, format!("the task {} is an ask: it is given to no one, and {verb} is no move of it", task.id.to_hex())));
            }
            self.in_state(&task, verb, &[TaskState::Open, TaskState::Assigned])?;
            let assigned = task
                .standing
                .assignee
                .filter(|_| task.state == TaskState::Assigned);
            if let Some(held) = assigned.filter(|held| *held != give.to) {
                return Err(fork(task.id, held, give.to));
            }
            if let Some(held) = self.check_roster(task.place, give.to)? {
                return Ok(Answer::waiting_on(held));
            }
            if assigned.is_none() {
                let given = Fact::Given {
                    to: give.to,
                    by: self.me(),
                };
                batch = batch.put(self.fact(task.id, task.place, given)?);
            }
            moved.push(Moved { task: task.id, state: TaskState::Assigned, attempt: None });
        }
        done(&Dispatched { moved }, batch)
    }

    /// `tasks.steer` (row m3-steer-table-inside): THE STEERING OF A TABLE, one act on the rows at the call's place by
    /// one who need not own them. The caller need not own a row: the Gate admitted it to the verb's power,
    /// `tasks.dispatch`, which only the vault's Owner holds and gives by name. An add makes a task as `tasks.create`
    /// does (its maker the steering one); a change revises as `tasks.revise` does; an order puts the row first, last,
    /// before or after another among the place's rows that have not ended and writes their order numbers (the
    /// priority `tasks.list` reads, 1 first) where they changed; a close writes the reason as a result with no try
    /// and the Closed fact that makes it close the task; a reopen sets the closing result aside (the Reopened fact)
    /// and keeps what is left as a report. Each act's receipt and rows stand under the steering one's name.
    pub fn steer(&self, verb: &Name, args: SteerArgs) -> Result<Answer, Refusal> {
        let steered = |task: Id, state: TaskState, ordered: Vec<(Id, Option<u8>)>, batch: Batch| done(&Steered { task, state, ordered }, batch);
        match args {
            SteerArgs::Checked { expected, change } => {
                let action = ready!(self.checked_action(expected, change));
                self.steer(verb, action)
            }
            SteerArgs::Add(row) => {
                let (created, batch) = ready!(self.add_row(row, None));
                steered(created.task, created.state, Vec::new(), batch)
            }
            SteerArgs::AddAt { row, to } => self.add_at(row, to),
            SteerArgs::Change(change) => {
                // A short name named is checked before the task is read: a refused one writes nothing.
                let renamed = change.short_name.as_deref().map(|asked| self.short_name(asked)).transpose()?;
                let task = ready!(self.load(change.task));
                let short_name = renamed.unwrap_or_else(|| task.meta.short_name.clone());
                let revise = ReviseArgs { line: change.line, objective: change.objective, done_means: change.done_means, waits_on: change.waits_on, open_to_take: change.open_to_take, ..ReviseArgs::of(task.id) };
                let (_, batch) = self.revised(&task, revise, false, short_name)?;
                steered(task.id, task.state, Vec::new(), batch)
            }
            SteerArgs::Order { task, to } => self.order(task, to),
            SteerArgs::Close { task, reason } => {
                self.not_blank("the reason of a close", &reason)?;
                let task = ready!(self.load(task));
                self.no_watcher(&task, verb)?;
                if matches!(task.meta.role, Role::Ask | Role::Checkin) {
                    return Err(refuse(words::NOT_IN_THAT_STATE, "an ask settles and a check-in is done at once: neither is a row to close"));
                }
                self.in_state(&task, verb, &[TaskState::Open, TaskState::Assigned, TaskState::Taken, TaskState::Blocked, TaskState::Unconfirmed])?;
                self.close(&task, reason, Batch::new())
            }
            SteerArgs::Reopen { task, left } => {
                self.not_blank("what is left", &left)?;
                let task = ready!(self.load(task));
                self.in_state(&task, verb, &[TaskState::Done, TaskState::Failed])?;
                let Some((closing, _)) = task.closing() else { return Err(refuse(words::NOT_IN_THAT_STATE, "the task has no result to set aside")) };
                let reopened = Fact::Reopened { by: self.me(), sets_aside: closing.id };
                // Who, when and why (row m3-done-task-opens-again): the Reopened fact under the steering one's stamp, and
                // in the same act its words, a report with no try; the closing result is set aside, never changed.
                let batch = Batch::new().put(self.fact(task.id, task.place, reopened.clone())?).put(self.report(&task, None, ReportKind::Progress, left, Vec::new())?);
                // The state it then reads as: the task's facts with this reopen folded in (what was given or taken
                // before it stands no more) and that result set aside.
                let results: Vec<state::ResultSeen> = task.results.iter().map(|(seen, _)| seen.clone()).collect();
                let reports: Vec<state::ReportSeen> = task.reports.iter().map(|(seen, _)| seen.clone()).collect();
                let mut facts = task.facts.clone();
                facts.push(FactSeen { id: fact_id(task.id, &reopened), fact: reopened, written_by: self.me(), at: self.cx.at });
                let standing = facts::fold(&facts, &task.closed, &state::given_back_tries(&reports), &task.rules);
                let state = state::state_of(task.meta.role, &standing, &results, &reports, &set_aside(&facts), task.settled.is_some());
                steered(task.id, state, Vec::new(), batch)
            }
            // A steering answer picks the sole option, but never chooses among alternatives.
            SteerArgs::Answer { ask, text } => {
                self.not_blank("an answer", &text)?;
                let (ask, spec) = ready!(self.open_ask(ask));
                if ask.state != TaskState::Asked {
                    return Err(refuse(words::NOT_IN_THAT_STATE, format!("the question reads as {}: only an open question is answered", ask.state.word())));
                }
                let (option, how) = match spec.options.as_slice() {
                    [] => return Err(refuse(words::NO_SUCH_OPTION, "the ask has no option")),
                    [only] => (only.id.clone(), Settled::Decided { option: only.id.clone() }),
                    _ => (String::new(), Settled::InWords),
                };
                let (word, batch) = self.put_answer(&ask, option, Vec::new())?;
                let batch = self.with_closing_result(&ask, text, batch)?;
                let answer = steered(ask.id, TaskState::Settled, Vec::new(), Batch::new())?;
                Ok(self.settle(&ask, &spec, how, vec![word], batch, answer)?.ending_in(receipts::SETTLED))
            }
            // A fact about one counted try, never a new state. A refused start of the open try
            // gives that try back in the same act. A late one, a continuation and a receipt do not.
            SteerArgs::DisposeTry { task, attempt, kind, reason } => {
                self.dispose_try(task, attempt, kind, reason)
            }
            SteerArgs::Carry { task, expected, source, events } => {
                self.carry(task, expected, source, events)
            }
            SteerArgs::Resume { task, pause } => self.resume(task, pause),
            SteerArgs::CloseWithDone { task, reason, done_means } => {
                self.close_with_done(task, reason, done_means)
            }
            SteerArgs::AnswerLegacyQuestion {
                task,
                expected_revision,
                answer,
            } => self.answer_legacy_question(task, expected_revision, answer),
        }
    }

    fn order(&self, task: Id, to: Placing) -> Result<Answer, Refusal> {
        let target = ready!(self.load(task));
        if target.state.is_end() || matches!(target.meta.role, Role::Ask | Role::Checkin) {
            return Err(refuse(
                words::NOT_IN_THAT_STATE,
                format!(
                    "the task reads as {}: only a row that has not ended has a place in the order",
                    target.state.word()
                ),
            ));
        }
        let mut rows = ready!(self.rows_in_order(|row| !row.meta.watch && row.id != target.id));
        let at = Self::placement(&rows, to)?;
        rows.insert(at, target);
        let mut ordered = Vec::new();
        let batch = self.renumber(&mut rows, 1, Batch::new(), &mut ordered)?;
        // Unnumbered rows sort by id. Even a numbered move can push its anchor into that tail.
        if rows.len() > usize::from(u8::MAX) {
            let keys = rows
                .iter()
                .map(|row| Self::order_key(row.meta.priority, row.id))
                .collect();
            Self::verify_placement(keys, task, to)?;
        }
        done(&Steered { task, state: rows[at].state, ordered }, batch)
    }

    /// These moves apply only to ordinary tasks, never asks, watchers or other roles.
    pub(super) fn ordinary_task(&self, id: Id) -> Reading<Loaded> {
        let task = self.load(id)?;
        self.not_forked(&task)?;
        if task.meta.role != Role::Task || task.meta.watch {
            return Err(refuse(words::NOT_IN_THAT_STATE, "expected a non-watcher task").into());
        }
        Ok(task)
    }

    /// The result and the fact that makes it the closing result, under the caller's name.
    pub(super) fn with_closing_result(&self, task: &Loaded, text: String, batch: Batch) -> Result<Batch, Refusal> {
        let (result, draft) = self.result(task.id, task.place, None, Outcome::Done, text, None)?;
        let closed = Fact::Closed { by: self.me(), result };
        Ok(batch.put(draft).put(self.fact(task.id, task.place, closed)?))
    }

    /// Append the ordinary steering close to any revision made in the same act.
    fn close(&self, task: &Loaded, reason: String, batch: Batch) -> Result<Answer, Refusal> {
        done(
            &Steered { task: task.id, state: TaskState::Done, ordered: Vec::new() },
            self.with_closing_result(task, reason, batch)?,
        )
    }

    fn close_with_done(
        &self,
        id: Id,
        reason: String,
        done_means: Vec<String>,
    ) -> Result<Answer, Refusal> {
        self.not_blank("the reason of a close", &reason)?;
        let [default, answer] = done_means.as_slice() else {
            return Err(refuse(words::INPUT_UNREADABLE, "expected a default and an answer"));
        };
        self.not_blank("the answer", answer)?;
        let task = ready!(self.ordinary_task(id));
        task.unpaused()?;
        if task.state != TaskState::Open || task.meta.open_to_take
            || task.standing.holder.is_some() || task.standing.assignee.is_some()
        {
            return Err(refuse(words::NOT_IN_THAT_STATE, "not an open question task"));
        }
        let before = self.briefs(&task);
        let current = before.last().map(|brief| brief.done_means.as_slice());
        if !matches!(current, Some([first, _]) if first == default) {
            return Err(refuse(words::MOVED_SINCE_READ, "the default no longer matches"));
        }
        if reason != format!("answered: {answer}") {
            return Err(refuse(words::INPUT_UNREADABLE, "the reason must name this answer"));
        }
        self.fits_an_answer(&before, &done_means)?;
        let args = ReviseArgs { done_means: Some(done_means), ..ReviseArgs::of(id) };
        let (_, batch) = self.write_revision(&task, args, before, task.meta.short_name.clone())?;
        self.close(&task, reason, batch)
    }

    /// `tasks.steer` AnswerLegacyQuestion (row record-and-project-lane-questions): a q-numbered question of the lane's
    /// table, kept as a task (its line the question's id, its brief's objective the question, its limits what it is
    /// about, its done means the default and the answer), answered in ONE act against the brief revision the caller
    /// read. The act writes the next revision of the brief, the answer whole as its second done means and every other
    /// part as it stood, the task's line, order and wiring kept; and the steering close, its result "answered: " and
    /// the answer. A task that is not an open question held for nobody, or a revision that moved since it was read,
    /// is refused, and nothing is written.
    fn answer_legacy_question(
        &self,
        id: Id,
        expected_revision: u32,
        answer: String,
    ) -> Result<Answer, Refusal> {
        self.not_blank("the answer", &answer)?;
        let task = ready!(self.ordinary_task(id));
        task.unpaused()?;
        if !q_numbered(&task.line)
            || task.state != TaskState::Open
            || task.meta.open_to_take
            || task.standing.holder.is_some()
            || task.standing.assignee.is_some()
        {
            return Err(refuse(
                words::NOT_IN_THAT_STATE,
                "not an open q-numbered question held for nobody",
            ));
        }
        let before = self.briefs(&task);
        let stands = before.len() as u32;
        if expected_revision != stands {
            return Err(refuse(
                words::MOVED_SINCE_READ,
                format!(
                    "the answer read revision {expected_revision}; the brief stands at revision {stands}: read it again"
                ),
            ));
        }
        let default = match before.last().map(|brief| brief.done_means.as_slice()) {
            Some([default]) | Some([default, _]) => default.clone(),
            _ => {
                return Err(refuse(
                    words::NOT_IN_THAT_STATE,
                    "not a question: its done means are not a default and an answer",
                ));
            }
        };
        let reason = format!("answered: {answer}");
        let done_means = vec![default, answer];
        self.fits_an_answer(&before, &done_means)?;
        let args = ReviseArgs {
            done_means: Some(done_means),
            ..ReviseArgs::of(id)
        };
        let (_, batch) = self.write_revision(&task, args, before, task.meta.short_name.clone())?;
        self.close(&task, reason, batch)
    }

    /// Records a disposition of one counted try. A blank reason is refused. A try that is not a
    /// counted Accepted try is refused `tasks.closed_try`. The same refused start or continuation,
    /// and the same receipt reason, writes nothing again.
    fn dispose_try(
        &self,
        task: Id,
        attempt: Id,
        kind: TryDisposition,
        reason: String,
    ) -> Result<Answer, Refusal> {
        self.not_blank("the reason of a try disposition", &reason)?;
        let task = ready!(self.load(task));
        if !task.standing.tries.iter().any(|holder| holder.attempt == attempt) {
            return Err(refuse(
                words::CLOSED_TRY,
                "the try named is not a counted try of this task",
            ));
        }
        if Self::disposition_stands(&task, attempt, kind, &reason) {
            return done(
                &Steered { task: task.id, state: task.state, ordered: Vec::new() },
                Batch::new(),
            );
        }
        let disposed = Fact::TryDisposed { by: self.me(), attempt, kind, reason: reason.clone() };
        let mut batch = Batch::new().put(self.fact(task.id, task.place, disposed)?);
        let open_now = task.standing.holder.is_some_and(|holder| holder.attempt == attempt);
        if kind == TryDisposition::RefusedStart && open_now {
            let back = self.report(
                &task,
                Some(attempt),
                ReportKind::GivenBack,
                reason,
                Vec::new(),
            )?;
            batch = batch.put(back);
            let state = Self::given_back_reads(&task);
            return done(&Steered { task: task.id, state, ordered: Vec::new() }, batch);
        }
        done(&Steered { task: task.id, state: task.state, ordered: Vec::new() }, batch)
    }

    /// A valid disposition already stored for this try. A refused start or a continuation matches
    /// on `(attempt, kind)` alone. A receipt also matches its reason, so a different reason is new.
    fn disposition_stands(task: &Loaded, attempt: Id, kind: TryDisposition, reason: &str) -> bool {
        task.facts.iter().any(|seen| {
            let Fact::TryDisposed {
                by,
                attempt: prior,
                kind: prior_kind,
                reason: prior_reason,
            } = &seen.fact
            else {
                return false;
            };
            if *by != seen.written_by || *prior != attempt {
                return false;
            }
            match kind {
                TryDisposition::RowReceipt => {
                    *prior_kind == TryDisposition::RowReceipt && prior_reason == reason
                }
                TryDisposition::RefusedStart | TryDisposition::Continued => *prior_kind == kind,
            }
        })
    }

    fn add_row(
        &self,
        row: crate::forms::SteerRow,
        priority: Option<u8>,
    ) -> Reading<(Created, Batch)> {
        let create = CreateArgs {
            brief: row.brief,
            waits_on: row.waits_on,
            open_to_take: Some(row.open_to_take),
            ..CreateArgs::line(&row.line)
        };
        self.made(create.into(), priority)
    }

    fn add_at(&self, row: crate::forms::SteerRow, to: Placing) -> Result<Answer, Refusal> {
        // Watchers can appear in a ready read, but steering never renumbers them.
        let (mut rows, watchers): (Vec<_>, Vec<_>) = ready!(self.rows_in_order(|_| true))
            .into_iter()
            .partition(|task| !task.meta.watch);
        let at = Self::placement(&rows, to)?;
        let priority = u8::try_from(at + 1).ok();
        self.fits("what it waits on", row.waits_on.len(), ceilings::WAITS_ON)?;
        if !ready!(self.ready_to_take(row.open_to_take, &row.waits_on)) {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "the new row is not ready to take",
            ));
        }
        let (created, batch) = ready!(self.add_row(row, priority));
        // Number both sides of the new row: even an earlier row may be unnumbered.
        let mut ordered = Vec::new();
        let batch = self.renumber(&mut rows[..at], 1, batch, &mut ordered)?;
        ordered.push((created.task, priority));
        let batch = self.renumber(&mut rows[at..], at + 2, batch, &mut ordered)?;

        // Beyond 255 the id decides the order. Check the whole ready list, not just
        // `ordered`: an unchanged row can end up between the new row and its anchor.
        let mut ready = Vec::new();
        for task in rows.iter().chain(&watchers) {
            if task.state == TaskState::Open
                && ready!(self.ready_to_take(task.meta.open_to_take, &task.meta.waits_on))
            {
                ready.push(Self::order_key(task.meta.priority, task.id));
            }
        }
        ready.push(Self::order_key(priority, created.task));
        Self::verify_placement(ready, created.task, to)?;
        done(
            &Steered {
                task: created.task,
                state: created.state,
                ordered,
            },
            batch,
        )
    }

    fn ready_to_take(&self, open_to_take: bool, waits_on: &[Id]) -> Reading<bool> {
        if !open_to_take {
            return Ok(false);
        }
        let mut waits = Vec::with_capacity(waits_on.len());
        for id in waits_on {
            waits.push(self.try_load(*id)?.map(|task| task.state));
        }
        Ok(state::ready(&waits))
    }

    pub(super) fn order_key(priority: Option<u8>, task: Id) -> (u16, Id) {
        (priority.filter(|p| *p != 0).map_or(u16::MAX, u16::from), task)
    }

    fn verify_placement(mut keys: Vec<(u16, Id)>, task: Id, to: Placing) -> Result<(), Refusal> {
        keys.sort_unstable();
        let adjacent = |a, b| keys.windows(2).any(|pair| (pair[0].1, pair[1].1) == (a, b));
        let placed = match to {
            Placing::First => keys.first().is_some_and(|key| key.1 == task),
            Placing::Last => keys.last().is_some_and(|key| key.1 == task),
            Placing::Before(anchor) => adjacent(task, anchor),
            Placing::After(anchor) => adjacent(anchor, task),
        };
        if !placed {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "the requested placement cannot be represented in the ready order",
            ));
        }
        Ok(())
    }

    fn placement(rows: &[Loaded], to: Placing) -> Result<usize, Refusal> {
        let at = |other: Id| {
            rows.iter().position(|row| row.id == other).ok_or_else(|| {
                refuse(
                    words::INPUT_UNREADABLE,
                    format!(
                        "the task {} is no row of this place that has not ended",
                        other.to_hex()
                    ),
                )
            })
        };
        Ok(match to {
            Placing::First => 0,
            Placing::Last => rows.len(),
            Placing::Before(other) => at(other)?,
            Placing::After(other) => at(other)? + 1,
        })
    }

    /// Append just the priority changes, in table order, starting at the 1-based number `first`.
    fn renumber(
        &self,
        rows: &mut [Loaded],
        first: usize,
        mut batch: Batch,
        ordered: &mut Vec<(Id, Option<u8>)>,
    ) -> Result<Batch, Refusal> {
        for (number, row) in (first..).zip(rows) {
            let priority = u8::try_from(number).ok();
            if row.meta.priority == priority {
                continue;
            }
            row.meta.priority = priority;
            row.meta.edits += 1;
            let (_, write) = self.write_entity(
                row.meta.made_as.clone(),
                row.place,
                row.line.clone(),
                &row.meta,
                None,
                Vec::new(),
            )?;
            batch = batch.and(write);
            ordered.push((row.id, priority));
        }
        Ok(batch)
    }

    /// The rows at the call's place that have not ended (no ask, no check-in), in the order
    /// `tasks.list` gives them, except those `keep` leaves out.
    fn rows_in_order(&self, keep: impl Fn(&Loaded) -> bool) -> Reading<Vec<Loaded>> {
        let (mut rows, mut from) = (Vec::new(), None);
        loop {
            let walked = self.walk_where(from, ceilings::TASKS_READ, |_| true, |row| {
                Ok(!row.state.is_end()
                    && !matches!(row.meta.role, Role::Ask | Role::Checkin)
                    && keep(row))
            })?;
            rows.extend(walked.tasks);
            match walked.next {
                Some(next) => from = Some(next),
                None => break,
            }
        }
        rows.sort_by_key(|row| Self::order_key(row.meta.priority, row.id));
        Ok(rows)
    }

    /// `tasks.accept` (the assignee) and `tasks.take` (anyone, for a task open to take): the Accepted fact with its
    /// try, which follows the try before it. While a result waits `tasks.accept` is its reviewer's, and accepts that.
    pub fn accept(&self, verb: &Name, args: TaskRef, take: bool) -> Result<Answer, Refusal> {
        let task = ready!(self.load(args.task));
        if let Some((_, waiting)) = task.in_review().filter(|_| !take) {
            return self.accept_result(&task, waiting);
        }
        task.unpaused()?;
        self.not_forked(&task)?;
        self.no_watcher(&task, verb)?;
        // A CLOSED TASK (row m3-table-close-is-closed-in-the-vault): a task that ended is taken by nobody, held or not
        // when it ended; the refusal names its state, and who closed it and why when a result with no try closed it.
        if task.state.is_end() {
            let closed = task.closing().filter(|(seen, _)| seen.attempt.is_none()).map(|(seen, row)| format!(" (closed by {}: {})", seen.by.to_hex(), row.text)).unwrap_or_default();
            return Err(refuse(words::NOT_IN_THAT_STATE, format!("the task reads as {}{closed}, and {verb} is no move from there", task.state.word())));
        }
        // A second take of a taken task is the refusal it always was, and says who took it and when.
        if let Some(holder) = task.standing.holder {
            return Err(refuse(words::NOT_HOLDER, format!("taken by {} at {} (try {})", holder.by.to_hex(), holder.at.0, holder.number)));
        }
        let mut batch = Batch::new();
        // A TASK GIVEN BY NAME (row m3-dispatch-to-seat): an Assigned task is refused to anyone else's take by name, and
        // the one it is given to takes it as its accept (a builder's claim is a take, whoever gave it the row).
        let given_to = task.standing.assignee.filter(|_| take && task.state == TaskState::Assigned);
        if let Some(to) = given_to.filter(|to| *to != self.me()) {
            return Err(refuse(words::NOT_ASSIGNEE, format!("the task is given to {} by name: only they take it", to.to_hex())));
        }
        let take = take && given_to.is_none();
        if take {
            self.in_state(&task, verb, &[TaskState::Open])?;
            if !task.meta.open_to_take {
                return Err(refuse(words::NOT_ASSIGNEE, format!("the task is not open to take: it waits for an assign (the key {} opens new tasks)", keys::OPEN_TO_TAKE)));
            }
            // A take names only the taker itself.
            batch = batch.put(self.fact(task.id, task.place, Fact::Assigned { to: self.me(), by: self.me(), replaces: None, sets_aside: None })?);
        } else {
            self.in_state(&task, verb, &[TaskState::Assigned])?;
            if task.standing.assignee != Some(self.me()) {
                return Err(refuse(words::NOT_ASSIGNEE, "the task is assigned to someone else"));
            }
        }
        if !ready!(self.seen(&task, false, &Default::default())).ready {
            return Err(refuse(words::NOT_IN_THAT_STATE, "the task is not ready: something it waits on has no result"));
        }
        if let Some(held) = self.check_roster(task.place, self.me())? {
            return Ok(Answer::waiting_on(held));
        }
        let (after, number) = task.last_try().map_or((None, 1), |(attempt, number)| (Some(attempt), number.saturating_add(1)));
        let attempt = act_row_id(self.cx.act, b"try");
        // NEED[machine]: the context names no machine, so the fact names none.
        let fact = Fact::Accepted { by: self.me(), attempt, number, after, machine: None };
        // NEED[G4]: a person's hold is not claimed as a try of the core's (a kind of work with no runner); the try
        // is this fact, keyed as every fact is by what it says (its try is this act's). It is never keyed by its
        // number: two machines that have not met each make a try of the same number, and both rows must stand for
        // the fold to tell them apart by the stamp.
        batch = batch.put(self.fact(task.id, task.place, fact)?);
        self.moved(task.id, TaskState::Taken, Some(attempt), batch)
    }

    pub fn decline(&self, verb: &Name, args: NoteArgs) -> Result<Answer, Refusal> {
        let task = ready!(self.load(args.task));
        self.in_state(&task, verb, &[TaskState::Assigned])?;
        if task.standing.assignee != Some(self.me()) {
            return Err(refuse(words::NOT_ASSIGNEE, "the task is assigned to someone else"));
        }
        let batch = Batch::new().put(self.report(&task, None, ReportKind::Declined, args.text, Vec::new())?);
        self.moved(task.id, TaskState::Assigned, None, batch)
    }

    pub fn report_progress(&self, args: ReportArgs) -> Result<Answer, Refusal> {
        let task = ready!(self.load(args.task));
        let holder = self.holder_only(&task)?;
        self.not_in_review(&task)?;
        self.fits("what it waits on", args.blocked_on.len(), ceilings::WAITS_ON)?;
        let (kind, state) = if args.blocked_on.is_empty() { (ReportKind::Progress, TaskState::Taken) } else { (ReportKind::Blocked, TaskState::Blocked) };
        let batch = Batch::new().put(self.report(&task, Some(holder.attempt), kind, args.text, args.blocked_on)?);
        let moved = self.moved(task.id, state, Some(holder.attempt), batch)?;
        Ok(if kind == ReportKind::Blocked { moved.ending_in(receipts::BLOCKED) } else { moved })
    }

    /// `tasks.wait`: the block is recorded. NEED[park]: a run is not parked by this pack; Run's park is the core's.
    pub fn wait(&self, args: WaitArgs) -> Result<Answer, Refusal> {
        if args.on.is_empty() {
            return Err(refuse(words::INPUT_UNREADABLE, "a wait names what it waits on"));
        }
        self.report_progress(ReportArgs { task: args.task, text: String::new(), blocked_on: args.on })
    }

    pub(super) fn validate_pause_labels(
        &self,
        reason: &str,
        head: &str,
        session: &str,
        session_id: &str,
    ) -> Result<(), Refusal> {
        self.fits("the reason", reason.len(), ceilings::TEXT_BYTES)?;
        self.fits("the session", session.len(), ceilings::LINE_BYTES)?;
        self.fits("the session id", session_id.len(), ceilings::LINE_BYTES)?;
        for text in [reason, session, session_id] {
            if text.trim().is_empty() || text.chars().any(char::is_control) {
                return Err(refuse(words::INPUT_UNREADABLE, "blank or control in a pause label"));
            }
        }
        let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
        if !matches!(head.len(), 40 | 64) || !head.bytes().all(hex) {
            return Err(refuse(words::INPUT_UNREADABLE, "expected a lowercase hex head"));
        }
        Ok(())
    }

    fn validate_pause(&self, args: &PauseArgs) -> Result<(), Refusal> {
        self.validate_pause_labels(&args.reason, &args.head, &args.session, &args.session_id)?;
        if args.via != "kit/pause" || args.hand_in_seq.is_some() {
            return Err(refuse(words::INPUT_UNREADABLE, "only a holder's kit pause is supported"));
        }
        Ok(())
    }

    /// The holder can close the gate, not revise the entity's other fields or document.
    pub(super) fn toggle_gate(&self, task: &Loaded, open_to_take: bool) -> Result<Batch, Refusal> {
        let meta = Meta { open_to_take, edits: task.meta.edits + 1, ..task.meta.clone() };
        let (id, batch) = self.write_entity(
            meta.made_as.clone(), task.place, task.line.clone(), &meta, None, Vec::new(),
        )?;
        if id != task.id {
            return Err(refuse(words::ROW_UNREADABLE, "the origin does not identify this task"));
        }
        Ok(batch)
    }

    pub fn pause(&self, args: PauseArgs) -> Result<Answer, Refusal> {
        self.validate_pause(&args)?;
        let task = ready!(self.ordinary_task(args.task));
        task.unpaused()?;
        if task.state.is_end() {
            return Err(refuse(words::NOT_IN_THAT_STATE, "the task has ended"));
        }
        let holder = self.holder_only(&task)?;
        let attempt = args.attempt;
        self.written_for_the_try_that_stands(&task, holder, Some(attempt))?;
        self.in_state(&task, &verbs::PAUSE, &[TaskState::Taken, TaskState::Blocked])?;
        if !task.meta.open_to_take || !task.live_tries().eq([&holder]) {
            return Err(refuse(words::NOT_IN_THAT_STATE, "expected an open gate and one live try"));
        }
        let state = task.after_release(attempt)?;
        let back = self.report(
            &task, Some(attempt), ReportKind::GivenBack, args.reason.clone(), Vec::new(),
        )?;
        let paused = Fact::Paused {
            by: self.me(), attempt, reason: args.reason, head: args.head,
            session: args.session, session_id: args.session_id, via: args.via,
        };
        let batch = self.toggle_gate(&task, false)?
            .put(back)
            .put(self.fact(task.id, task.place, paused)?);
        self.moved(task.id, state, Some(attempt), batch)
    }

    fn resume(&self, id: Id, pause: Id) -> Result<Answer, Refusal> {
        let task = ready!(self.ordinary_task(id));
        self.in_state(&task, &verbs::STEER, &[TaskState::Open, TaskState::Assigned])?;
        if task.meta.open_to_take || task.live_tries().next().is_some()
            || task.pauses.active.len() != 1
        {
            return Err(refuse(words::NOT_IN_THAT_STATE, "expected one pause and no live try"));
        }
        if !task.pauses.active.contains(&pause) {
            return Err(refuse(words::MOVED_SINCE_READ, "a different pause stands"));
        }
        let resumed = Fact::Resumed { by: self.me(), pause };
        let batch = self.toggle_gate(&task, true)?.put(self.fact(id, task.place, resumed)?);
        done(&Steered { task: id, state: task.state, ordered: Vec::new() }, batch)
    }

    pub fn give_back(&self, args: NoteArgs) -> Result<Answer, Refusal> {
        self.not_blank("the reason of a give-back", &args.text)?;
        let task = ready!(self.load(args.task));
        let holder = self.holder_only(&task)?;
        self.written_for_the_try_that_stands(&task, holder, args.attempt)?;
        let batch = Batch::new().put(self.report(&task, Some(holder.attempt), ReportKind::GivenBack, args.text, Vec::new())?);
        self.moved(task.id, Self::given_back_reads(&task), Some(holder.attempt), batch)
    }

    /// A hand-back ends only the try it was written for. Named (`attempt`): it is the try that stands, or nothing is
    /// written. Not named: the caller's open try, unless an earlier try of the caller was closed by another's hand
    /// (the owner's reassign, an assign over its take, the owner's word on a fork, the fold over one who stands no
    /// more) and not by the caller itself. Its session may not have heard that, and its hand-back may come late, after
    /// the next try under the same key began: such a hand-back names no try and ends nothing, and the refusal says to
    /// name the try (TEAM-05 of the team's batch read).
    fn written_for_the_try_that_stands(&self, task: &Loaded, holder: Holder, named: Option<Id>) -> Result<(), Refusal> {
        if let Some(attempt) = named {
            return if attempt == holder.attempt { Ok(()) } else { Err(refuse(words::CLOSED_TRY, format!("the try named is not the try that stands (try {}): a hand-back ends only the try it was written for", holder.number))) };
        }
        let me = self.me();
        let closed_by_me = |attempt: Id| {
            task.reports.iter().any(|(seen, _)| seen.attempt == Some(attempt) && seen.by == me && matches!(seen.kind, ReportKind::GivenBack | ReportKind::Refused))
                || task.results.iter().any(|(seen, _)| seen.attempt == Some(attempt) && seen.by == me)
        };
        match task.standing.tries.iter().find(|earlier| earlier.by == me && earlier.attempt != holder.attempt && !closed_by_me(earlier.attempt)) {
            None => Ok(()),
            Some(earlier) => Err(refuse(
                words::CLOSED_TRY,
                format!(
                    "your try {} of this task was closed by another's hand and your try {} stands since: a hand-back that names no try may be the late one of the try that was closed, so it ends nothing; name the try it is for (attempt, as {} answered it)",
                    earlier.number,
                    holder.number,
                    verbs::ACCEPT
                ),
            )),
        }
    }

    /// What a task reads as once its holder gave it back: a TAKE that is given back is spent, so the task is open
    /// again for another taker; an assignment by the owner stands, and so does a take one of whose results was sent
    /// back by its reviewer (that try was not given back).
    fn given_back_reads(task: &Loaded) -> TaskState {
        let since = task.standing.reopened_at;
        let sent_back = task.results.iter().any(|(seen, _)| {
            seen.attempt.is_some()
                && Some(seen.by) == task.standing.assignee
                && since.is_none_or(|at| seen.at > at)
        });
        if task.standing.by_take && !sent_back && task.standing.owner != task.standing.assignee { TaskState::Open } else { TaskState::Assigned }
    }

    /// `tasks.refuse`: what the holder's refusal dial allows. Voice records one objection and the task goes on;
    /// veto or full gives it back.
    pub fn refuse_task(&self, args: NoteArgs) -> Result<Answer, Refusal> {
        // A refusal names its reason (the old door took none without one, `task_verb/refusal.rs`).
        self.not_blank("the reason of a refusal", &args.text)?;
        let task = ready!(self.load(args.task));
        let holder = self.holder_only(&task)?;
        // Only the AGENT that runs a task refuses it through the dial (the old door: "only an agent's own refusal
        // reaches the refusal dial"). A person's no is no self-refusal: a person gives the task back or declines it.
        if self.core.memory().writer().map(|writer| writer.class) != Some(WriterClass::Agent) {
            return Err(refuse(words::REFUSAL_NOT_ALLOWED, format!("only an agent that runs a task refuses it through its dial: a person gives the task back ({}) or declines it ({})", verbs::GIVE_BACK, verbs::DECLINE)));
        }
        let set = match self.cx.settings.get(&keys::REFUSAL) {
            Some(Value::Text(word)) => RefusalLevel::from_word(word),
            _ => None,
        };
        let level = match set {
            Some(level) => level,
            None => {
                // As in Vault's end rule, a personal vault has one Owner. The bond is
                // the task's relationship, even if the call came from a wider place.
                let vault = match self.core.owners()?.as_slice() {
                    [_] => VaultKind::Personal,
                    _ => VaultKind::Work,
                };
                let domain = match task.place.relationship {
                    Axis::One(_) => RefusalDomain::Bond,
                    Axis::Whole => RefusalDomain::Logistics,
                };
                refusal::default_refusal(vault, domain)
            }
        };
        let objected = task.reports.iter().any(|(seen, _)| seen.attempt == Some(holder.attempt) && seen.kind == ReportKind::Objected);
        match refusal::judge(level, objected) {
            RefusalOutcome::NotAllowed => Err(refuse(words::REFUSAL_NOT_ALLOWED, format!("the refusal dial is at {}: the key {} lets the holder object or refuse", level.word(), keys::REFUSAL))),
            RefusalOutcome::Objected if objected => self.moved(task.id, task.state, Some(holder.attempt), Batch::new()),
            RefusalOutcome::Objected => Ok(self.moved(task.id, task.state, Some(holder.attempt), Batch::new().put(self.report(&task, Some(holder.attempt), ReportKind::Objected, args.text, Vec::new())?))?.ending_in(receipts::OBJECTED)),
            RefusalOutcome::GivenBack => Ok(self.moved(task.id, Self::given_back_reads(&task), Some(holder.attempt), Batch::new().put(self.report(&task, Some(holder.attempt), ReportKind::Refused, args.text, Vec::new())?))?.ending_in(receipts::REFUSED)),
        }
    }

    /// `tasks.finish`: the result of the caller's open try, expecting no result of that try yet. On a task that names a
    /// reviewer the result waits for them, and the task with it.
    pub fn finish(&self, args: FinishArgs) -> Result<Answer, Refusal> {
        let task = ready!(self.load(args.task));
        let holder = self.holder_only(&task)?;
        if args.attempt.is_some_and(|attempt| attempt != holder.attempt) {
            return Err(refuse(words::CLOSED_TRY, "the try named is not the try that stands"));
        }
        self.not_in_review(&task)?;
        if let Some(held) = self.check_roster(task.place, holder.by)? {
            return Ok(Answer::waiting_on(held));
        }
        if let Some(reviewer) = task.reviewer() {
            return self.put_to_review(&task, reviewer, holder, args);
        }
        let (own, draft) = self.result(task.id, task.place, Some(holder.attempt), Outcome::Done, args.result.clone(), Some(&args))?;
        let batch = Batch::new().expect(id_key(&kinds::RESULT, task.id, own), Expected::Absent).put(draft);
        let ended = self.moved(task.id, TaskState::Done, Some(holder.attempt), batch)?;
        Ok(task.with_due_disarmed(ended))
    }

    /// `tasks.redo`: the owner sets the result aside and assigns again; the old result stays as a row. While a result
    /// waits the move is its reviewer's, by the same rule: the result set aside is the waiting one, and it is sent back
    /// to its holder with words, which the next try reads first.
    pub fn redo(&self, verb: &Name, args: NoteArgs) -> Result<Answer, Refusal> {
        let task = ready!(self.load(args.task));
        let (aside, by) = match task.in_review() {
            Some((waiting, _)) => {
                self.reviewer_only(&task)?;
                self.not_blank("the words a result is sent back with", &args.text)?;
                (waiting.id, waiting.by)
            }
            None => {
                self.owner_only(&task)?;
                self.in_state(&task, verb, &[TaskState::Done])?;
                let none = "the task has no result to set aside";
                let closing = task.closing();
                let (closing, _) = closing.ok_or_else(|| refuse(words::NOT_IN_THAT_STATE, none))?;
                (closing.id, closing.by)
            }
        };
        let to = task.standing.assignee.unwrap_or(by);
        let lead = match self.eligible(task.place, to)? {
            Roster::Ready(lead) => lead,
            Roster::Held(held) => return Ok(Answer::waiting_on(held)),
        };
        let replaces = task.standing.assignment;
        let by = self.me();
        // A non-owner reviewer may also be the lead. Do not confer lead authority
        // on a reviewer just because the reviewer can send a result back.
        let assigned = if task.standing.owner != Some(by) && lead == Some(by) {
            Manager::Lead(by).assignment(to, replaces, Some(aside))
        } else {
            Fact::Assigned { to, by, replaces, sets_aside: Some(aside) }
        };
        let mut batch = Batch::new().put(self.fact(task.id, task.place, assigned)?);
        if !args.text.is_empty() {
            batch = batch.put(self.report(&task, None, ReportKind::Progress, args.text, Vec::new())?);
        }
        let answer = self.moved(task.id, TaskState::Assigned, None, batch)?;
        // A result the owner sets aside had ended the task and disarmed its due moment: one still ahead is armed again.
        // A result its reviewer sends back had ended nothing: what the create armed still stands.
        Ok(match task.meta.due {
            Some(due) if task.state == TaskState::Done && !task.meta.watch && due > self.cx.at => {
                answer.arming(jobs::DUE, task_key(task.id), due)
            }
            _ => answer,
        })
    }

    /// `tasks.fail`: the owner closes the task as failed. The result names no try.
    pub fn fail(&self, verb: &Name, args: NoteArgs) -> Result<Answer, Refusal> {
        self.not_blank("the cause of a failure", &args.text)?;
        let task = ready!(self.load(args.task));
        self.owner_only(&task)?;
        self.in_state(&task, verb, &[TaskState::Open, TaskState::Assigned, TaskState::Taken, TaskState::Blocked, TaskState::Unconfirmed])?;
        let (_, draft) = self.result(task.id, task.place, None, Outcome::Failed, args.text, None)?;
        let ended = self.moved(task.id, TaskState::Failed, None, Batch::new().put(draft))?;
        Ok(task.with_due_disarmed(ended))
    }

    /// `tasks.cancel`: the Cancelled fact. A cancel wins over an assign or an accept that did not see it.
    /// `forced` (`tasks.cancel.force`): the caller need not be the task's owner; the Gate judged that it holds that
    /// power, which no role preset gives (the vault's Owner holds every power).
    /// The task's open asks are left as they are, as the old moves left them (`task_verb/query_facade/cancel_effect.rs`
    /// stops a task's live tries and writes the Cancelled fact, nothing else).
    pub fn cancel(&self, verb: &Name, args: NoteArgs, forced: bool) -> Result<Answer, Refusal> {
        let task = ready!(self.load(args.task));
        if !forced {
            ready!(self.manager(&task));
        }
        if task.state.is_end() {
            return Err(refuse(words::NOT_IN_THAT_STATE, format!("the task reads as {}, and {verb} is no move from there", task.state.word())));
        }
        let mut batch = Batch::new().put(self.fact(task.id, task.place, Fact::Cancelled { by: self.me() })?);
        if !args.text.is_empty() {
            batch = batch.put(self.report(&task, None, ReportKind::Progress, args.text, Vec::new())?);
        }
        // The answer says what the task then reads as: a result that landed before this cancel still closes it (the
        // kept result of a fork; any other task with such a result has ended and was refused above).
        let kept = task.closing().filter(|(result, _)| result.at <= self.cx.at).map(|(result, _)| if result.outcome == Outcome::Done { TaskState::Done } else { TaskState::Failed });
        let answer = self.moved(task.id, if task.meta.role == Role::Ask { TaskState::Withdrawn } else { kept.unwrap_or(TaskState::Cancelled) }, None, batch)?;
        Ok(match (task.meta.role, task.meta.watch) {
            (Role::Ask, _) if task.meta.ask.as_ref().is_some_and(|spec| spec.until.is_some()) => answer.disarming(jobs::ASK_CUTOFF, task_key(task.id)),
            (_, true) if task.meta.due.is_some() => answer.disarming(jobs::WATCH, task_key(task.id)),
            (_, false) if task.meta.due.is_some() => answer.disarming(jobs::DUE, task_key(task.id)),
            _ => answer,
        })
    }

    /// `tasks.checkin`: one occurrence of a habit, as a child done at once; the streak is made again from the
    /// habit's check-in children.
    pub fn checkin(&self, args: CheckinArgs) -> Result<Answer, Refusal> {
        self.fits("the note", args.note.len(), ceilings::LINE_BYTES)?;
        let habit = ready!(self.load(args.habit));
        if habit.meta.role != Role::Habit || habit.state.is_end() {
            return Err(refuse(words::NOT_IN_THAT_STATE, "a check-in hangs under a habit that has not ended"));
        }
        if habit.standing.owner != Some(self.me()) && habit.standing.assignee != Some(self.me()) {
            return Err(refuse(words::NOT_HOLDER, "only the habit's owner or the one it is assigned to checks in"));
        }
        let meta = Meta { parent: Some(habit.id), ..Meta::of_role(Role::Checkin) };
        let line = if args.note.is_empty() { habit.line.clone() } else { args.note };
        let (checkin, mut batch) = self.put_task(line, &meta, b"checkin", None, Vec::new())?;
        let (_, result) = self.result(checkin, self.cx.place, None, Outcome::Done, String::new(), None)?;
        // The check-in is also a fact of the HABIT, so that a habit's check-ins are read by the prefix of its own
        // key (no walk of every task of the place).
        batch = batch.put(self.fact(checkin, self.cx.place, Fact::Owner { owner: self.me() })?).put(result).put(self.fact(habit.id, habit.place, Fact::CheckedIn { by: self.me(), checkin })?);
        // The streak is made again from the habit's check-ins whose child still stands, and this one: from all of
        // them, or the answer says it is partial and no streak row is written from a part.
        let (mut days, partial) = checkin_days(&habit.facts, ceilings::CHECKINS_READ, |child| self.view.get(&task_key(child)).is_some_and(|row| row.kind == kinds::TASK));
        days.push(self.cx.at.0 / DAY_MS);
        let streak = tree::streak(&days);
        if !partial {
            batch = batch.put(self.draft(&kinds::STREAK, streak_key(habit.id), habit.place, &StreakRow { habit: habit.id, streak })?);
        }
        done(&CheckedIn { checkin, streak, partial }, batch)
    }

    /// The job `tasks.watch`, armed for one watcher task at its due time: it writes the watcher's result, once. Armed
    /// beside a result that waits for its reviewer, it accepts that at the time the task names.
    pub fn watch(&self, input: &[u8]) -> Result<Answer, Refusal> {
        let task = ready!(self.own_job_task(&jobs::WATCH, input));
        if let Some(task) = task.as_ref().filter(|task| task.in_review().is_some()) {
            return self.accept_by_rule(task);
        }
        let Some(task) = task.filter(|task| task.meta.watch && !task.state.is_end() && task.meta.due.is_some_and(|due| due <= self.cx.at)) else { return done(&false, Batch::new()) };
        // The watcher's one result is keyed by the TASK, so a second firing (on another machine too) meets the
        // first one's key and writes no second result.
        let key = id_key(&kinds::RESULT, task.id, Id::of(purposes::ROW, &[&task.id.to_stored(), b"watch"]));
        let row = ResultRow { task: task.id, attempt: None, outcome: Outcome::Done, text: String::new(), by: self.me(), behind: None, judged: None };
        done(&true, Batch::new().expect(key.clone(), Expected::Absent).put(self.draft(&kinds::RESULT, key, task.place, &row)?))
    }

    /// The job `tasks.due`, armed for one task that is no watcher, at its due moment. While the task has not ended it
    /// wakes the partner the task keeps, or with none the one the task is assigned to, ONCE: `dispatch.wake` keeps one
    /// wake for a person and a cause, and the cause is the task. The wake is the pack's own act, as a reviewer's is.
    /// Held, it stands, asked of the holders of the power first and of the Owners then, and one yes runs it; refused
    /// (no installed pack keeps wakes), it wakes nobody. The job is done either way.
    pub fn due_wake(&self, input: &[u8]) -> Result<Answer, Refusal> {
        let task = ready!(self.own_job_task(&jobs::DUE, input));
        let Some(task) = task.filter(|task| {
            !task.meta.watch
                && !task.state.is_end()
                && task.meta.due.is_some_and(|due| due <= self.cx.at)
        }) else {
            return done(&false, Batch::new());
        };
        let Some(who) = task.meta.partner.or(task.standing.assignee) else {
            return done(&false, Batch::new());
        };
        let wake = WakeArgs {
            agent: who,
            cause: Cause {
                kind: kinds::TASK,
                row: task_key(task.id),
            },
            line: None,
            class: None,
            job: None,
            from: Some(task_key(task.id)),
        };
        let input = ActInput {
            place: Some(task.place),
            args: postcard::to_allocvec(&wake).expect("a wake encodes: plain data"),
            ..ActInput::default()
        };
        let woken = match self.core.call_verb(&DISPATCH_WAKE, &input.encode()) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) | InnerCall::Held(_) => true,
            InnerCall::Refused(_) => false,
        };
        done(&woken, Batch::new())
    }

    /// The task a firing of one of the pack's armed jobs is about: it is armed about the task's row, or about a row
    /// that hangs on the task. Only the pack's own act is trusted with the key: a call by hand of a job's verb is
    /// refused. A task that is gone reads as `None`: the firing then does nothing.
    pub fn own_job_task(&self, job: &Name, input: &[u8]) -> Reading<Option<Loaded>> {
        if !self.cx.is_own_act_of(&PACK) {
            return Err(refuse(
                words::NO_SUCH_ENTRY,
                format!("{job} is run by the pack's own armed job alone"),
            ).into());
        }
        let about = armed_about(input)?;
        let task = task_of_key(&about).or_else(|| task_of_part_key(&about.key));
        Ok(task.map(|task| self.try_load(task)).transpose()?.flatten())
    }
}

/// The days of a habit's check-ins, from its own facts: each `CheckedIn` fact its writer wrote for itself, whose
/// child `stands`. At most `most` facts are read; true when more were there (the days are then a part).
pub fn checkin_days(facts: &[crate::facts::FactSeen], most: usize, stands: impl Fn(Id) -> bool) -> (Vec<u64>, bool) {
    let mut checkins = facts.iter().filter_map(|seen| match &seen.fact {
        Fact::CheckedIn { by, checkin } if *by == seen.written_by => Some((seen.at.0 / DAY_MS, *checkin)),
        _ => None,
    });
    let days = checkins.by_ref().take(most).filter(|(_, checkin)| stands(*checkin)).map(|(day, _)| day).collect();
    (days, checkins.next().is_some())
}

/// A legacy question's id on the lane's table: `q` and its number, as q204.
fn q_numbered(line: &str) -> bool {
    line.strip_prefix('q').is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// The refusal of a move on a task whose assignment is forked: the task and both people, by id.
pub fn fork(task: Id, one: Id, other: Id) -> Refusal {
    refuse(words::ASSIGNMENT_FORK, format!("the task {} is assigned to two different people, {} and {}: nobody is picked", task.to_hex(), one.to_hex(), other.to_hex()))
}

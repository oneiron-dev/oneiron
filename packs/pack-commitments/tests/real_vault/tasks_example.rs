//! An example pack of this test set-up, named `tasks`, that writes rows of the PUBLISHED form of the pack `tasks`
//! (its NAMES at 6ab3d39e): the kind `tasks.task` (an Entity of Memory's; the task's id is the entity's, made by
//! Memory), the kind `tasks.result` (a plain table, key `<task>/<result>`, the row whole) and the read `tasks.get`
//! (input `TaskRef { task }`, output `TaskSeen` whole, in its published order; its last field `ask` is always none
//! here, so its form is not spelt). As the real pack, it lets nobody finish who is not the holder, and only the
//! task's owner fail it. Its `tasks.assign` is the example's own short way to a held task: it answers the task's
//! id. Who holds the try is a row of the example's own table `tasks.example_try`. Its `tasks.example_meet` is the
//! example's short way to a task as the real pack's fold reads it when two results MEET (a second machine's
//! arrives): done by a result that is not its holder's, or done by its holder beside a fork of who holds it.
//! The real pack has not landed; the test with it as a dev-dependency is owed after its landing.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use std::collections::BTreeMap;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl, Version, read_input};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("tasks");
pub const RESULT: Name = Name::new("tasks.result");
pub const TASK: Name = Name::new("tasks.task");
const TRY: Name = Name::new("tasks.example_try");
pub const GET: Name = Name::new("tasks.get");
pub const ASSIGN: Name = Name::new("tasks.assign");
pub const FINISH: Name = Name::new("tasks.finish");
pub const FAIL: Name = Name::new("tasks.fail");
pub const MEET: Name = Name::new("tasks.example_meet");
pub const NOT_HOLDER: Name = Name::new("tasks.not_holder");
const NOT_OWNER: Name = Name::new("tasks.not_owner");
const NO_SUCH_TASK: Name = Name::new("tasks.no_such_task");
const ROWS: Name = Name::new("tasks.rows");
const PURPOSE_RESULT: Purpose = Purpose::new("tasks.example_result");

/// `TaskRef`, as published.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRef {
    pub task: Id,
}

/// `Role`, `TaskState`, `Outcome`, `Judged`, `Brief`, `ResultSeen`, `TaskSeen` and `ResultRow`, as published.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Task,
    Goal,
    Milestone,
    Habit,
    Checkin,
    Ask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskState {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judged {
    pub brief_revision: u32,
    pub by: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Brief {
    pub objective: String,
    pub intent: String,
    pub limits: Vec<String>,
    pub read_first: Vec<String>,
    pub done_means: Vec<String>,
    pub ask_when: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultSeen {
    pub outcome: Outcome,
    pub text: String,
    pub attempt: Option<Id>,
    pub by: Id,
    pub behind: Option<Id>,
    pub judged: Option<Judged>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSeen {
    pub task: Id,
    pub line: String,
    pub role: Role,
    pub state: TaskState,
    pub ready: bool,
    pub parent: Option<Id>,
    pub waits_on: Vec<Id>,
    pub due: Option<Moment>,
    pub type_ref: Option<Id>,
    pub owner: Option<Id>,
    pub assignee: Option<Id>,
    pub holder: Option<Id>,
    pub attempt: Option<Id>,
    pub partner: Option<Id>,
    pub open_to_take: bool,
    pub watch: bool,
    pub blocked_on: Vec<Id>,
    pub fork: Option<(Id, Id)>,
    pub brief: Option<Brief>,
    pub result: Option<ResultSeen>,
    /// For the role `Ask` (`AskSeen`, not spelt here): none for every task of the example.
    pub ask: Option<()>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultRow {
    pub task: Id,
    pub attempt: Option<Id>,
    pub outcome: Outcome,
    pub text: String,
    pub by: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judged: Option<Judged>,
}

/// The example's own task row: its owner, the holder of its one try, and the result that closed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRow {
    pub owner: Id,
    pub holder: Id,
    pub closed: Option<(Outcome, Id)>,
    pub fork: Option<(Id, Id)>,
}

/// `tasks.example_meet` of the example: a done result met the fold of `task`. `fork` false: the result is the
/// caller's, who does not hold the try. `fork` true: the result is the holder's own, and a fork stands between
/// the holder and the caller.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct MeetArgs {
    pub task: Id,
    pub fork: bool,
}

/// `tasks.assign` of the example: (what makes the task one of its own, the person who holds its try). It answers
/// the task's id.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct AssignArgs {
    pub task: Id,
    pub assignee: Id,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let plain = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::AnyoneInThePlace);
    d.kinds = vec![KindDecl::new(TASK, TABLE_ENTITY, Shape::Entity { document: None }), plain(TRY), plain(RESULT)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let write = |name, undo| VerbDecl::write(name, Name::new("tasks.form.args"), Name::new("tasks.form.out"), classes::REVERSIBLE_WORK, undo, &[ROWS]);
    d.verbs = vec![write(ASSIGN, Undo::Unstated), write(FINISH, Undo::OneWay), write(FAIL, Undo::OneWay), write(MEET, Undo::OneWay), VerbDecl::read(GET, Name::new("tasks.form.task_ref"), Name::new("tasks.form.task_seen"))];
    d.words.role_presets = vec![RolePreset { role: MEMBER, powers: [ASSIGN, FINISH, FAIL, MEET, GET].into_iter().collect() }];
    d.words.error_words = vec![NO_SUCH_TASK, NOT_HOLDER, NOT_OWNER];
    d
}

pub fn body() -> TasksExample {
    TasksExample(declaration())
}

pub struct TasksExample(Declaration);

fn task_key(task: Id) -> RowKey {
    RowKey::by_id(TRY, task)
}

fn out<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

impl CompiledBody for TasksExample {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let decl = self.0.verbs.iter().find(|v| &v.name == name).expect("a verb of the example");
        let args = read_input(decl, &cx.place, input)?.args;
        let gone = || Refusal::new(NO_SUCH_TASK, "no such task");
        if name == &ASSIGN {
            let a: AssignArgs = postcard::from_bytes(&args).map_err(|_| gone())?;
            let class = if cx.actor.kind == HolderKind::Person { WriterClass::Human } else { WriterClass::Agent };
            let writer = WriteContext { writer: Writer { id: cx.actor.id, class }, at: cx.at };
            let new = NewEntity { origin: a.task.to_stored().to_vec(), place: cx.place, label: "send the lease".into(), fields: BTreeMap::new(), level: level::PRIVATE, document: None, source: Source::UserStated, written_from: Vec::new() };
            let (EntityId(task), batch) = core.memory().put_entity(view, &self.0.kinds[0], &writer, new)?;
            let row = Draft::in_form(task_key(task), TRY, cx.place, &TaskRow { owner: cx.actor.id, holder: a.assignee, closed: None, fork: None }).expect("encodes");
            return Ok(Answer { output: out(&task), batch: batch.put(row), ..Answer::default() });
        }
        let met: Option<MeetArgs> = (name == &MEET).then(|| postcard::from_bytes(&args).map_err(|_| gone())).transpose()?;
        let task = match met {
            Some(met) => met.task,
            None => postcard::from_bytes::<TaskRef>(&args).map_err(|_| gone())?.task,
        };
        let row: TaskRow = view.get(&task_key(task)).and_then(|row| row.read_in_form().ok()).ok_or_else(gone)?;
        if name == &GET {
            let (state, holder) = match row.closed {
                None => (TaskState::Taken, Some(row.holder)),
                Some((Outcome::Done, _)) => (TaskState::Done, None),
                Some((Outcome::Failed, _)) => (TaskState::Failed, None),
            };
            let result = row.closed.map(|(outcome, by)| ResultSeen { outcome, text: "the lease went out".into(), attempt: None, by, behind: None, judged: None });
            let seen = TaskSeen {
                task,
                line: "send the lease".into(),
                role: Role::Task,
                state,
                ready: true,
                parent: None,
                waits_on: Vec::new(),
                due: None,
                type_ref: None,
                owner: Some(row.owner),
                assignee: Some(row.holder),
                holder,
                attempt: None,
                partner: None,
                open_to_take: false,
                watch: false,
                blocked_on: Vec::new(),
                fork: row.fork,
                brief: Some(Brief::default()),
                result,
                ask: None,
            };
            return Ok(Answer { output: out(&seen), ..Answer::default() });
        }
        // A result: `tasks.finish` by the holder of the try, `tasks.fail` by the task's owner; nobody else.
        let outcome = if name == &FAIL { Outcome::Failed } else { Outcome::Done };
        let (by, fork) = match (met, outcome) {
            (Some(met), _) if met.fork => (row.holder, Some((row.holder, cx.actor.id))),
            (Some(_), _) => (cx.actor.id, None),
            (None, Outcome::Done) if row.holder != cx.actor.id => return Err(Refusal::new(NOT_HOLDER, "only the holder of the try finishes a task")),
            (None, Outcome::Failed) if row.owner != cx.actor.id => return Err(Refusal::new(NOT_OWNER, "only the task's owner fails it")),
            (None, _) => (cx.actor.id, None),
        };
        let result = Id::of(PURPOSE_RESULT, &[&cx.act.to_stored()]);
        let key = RowKey::new(RESULT, [task.to_stored().as_slice(), b"/", &result.to_stored()].concat());
        let stored = ResultRow { task, attempt: None, outcome, text: "the lease went out".into(), by, behind: None, judged: None };
        let batch = Batch::new()
            .put(Draft::in_form(key, RESULT, cx.place, &stored).expect("encodes"))
            .put(Draft::in_form(task_key(task), TRY, cx.place, &TaskRow { closed: Some((outcome, by)), fork, ..row }).expect("encodes"));
        Ok(Answer { output: out(&result), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

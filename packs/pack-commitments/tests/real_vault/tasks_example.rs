//! An example pack of this test set-up, named `tasks`, that writes rows of the PUBLISHED form of the pack `tasks`
//! (its NAMES at 6ab3d39e): the kind `tasks.result` (a plain table, key `<task>/<result>`) and the read `tasks.get`
//! (input `TaskRef { task }`, output `TaskSeen`, of which it answers the head up to the assignee, in its order).
//! The real pack has not landed; the test with it as a dev-dependency is owed after its landing.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl, Version, read_input};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("tasks");
pub const RESULT: Name = Name::new("tasks.result");
pub const TASK: Name = Name::new("tasks.task");
pub const GET: Name = Name::new("tasks.get");
pub const ASSIGN: Name = Name::new("tasks.assign");
pub const FINISH: Name = Name::new("tasks.finish");
const ROWS: Name = Name::new("tasks.rows");
const PURPOSE_RESULT: Purpose = Purpose::new("tasks.example_result");

/// `TaskRef`, as published.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRef {
    pub task: Id,
}

/// The example's task row: who is assigned, and whether a result stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRow {
    pub assignee: Id,
    pub done: bool,
}

/// `ResultRow`, as published (stored by name).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultRow {
    pub task: Id,
    pub attempt: Option<Id>,
    pub outcome: u32,
    pub text: String,
    pub by: Id,
}

/// The head of `TaskSeen`, as published, in its order: `task, line, role, state, ready, parent, waits_on, due,
/// type_ref, owner, assignee`. `role` and `state` are unit enums: their variant numbers (`TaskState::Done` is 5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSeenHead {
    pub task: Id,
    pub line: String,
    pub role: u32,
    pub state: u32,
    pub ready: bool,
    pub parent: Option<Id>,
    pub waits_on: Vec<Id>,
    pub due: Option<Moment>,
    pub type_ref: Option<Id>,
    pub owner: Option<Id>,
    pub assignee: Option<Id>,
}

/// `tasks.assign` of the example: (the task's id, the person assigned).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct AssignArgs {
    pub task: Id,
    pub assignee: Id,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(TASK, TASK, Shape::Table).read_by(ReaderRule::AnyoneInThePlace), KindDecl::new(RESULT, RESULT, Shape::Table).read_by(ReaderRule::AnyoneInThePlace)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let write = |name, undo| VerbDecl::write(name, Name::new("tasks.form.args"), Name::new("tasks.form.out"), classes::REVERSIBLE_WORK, undo, &[ROWS]);
    d.verbs = vec![write(ASSIGN, Undo::Unstated), write(FINISH, Undo::OneWay), VerbDecl::read(GET, Name::new("tasks.form.task_ref"), Name::new("tasks.form.task_seen"))];
    d.words.role_presets = vec![RolePreset { role: MEMBER, powers: [ASSIGN, FINISH, GET].into_iter().collect() }];
    d.words.error_words = vec![Name::new("tasks.no_such_task")];
    d
}

pub fn body() -> TasksExample {
    TasksExample(declaration())
}

pub struct TasksExample(Declaration);

fn task_key(task: Id) -> RowKey {
    RowKey::by_id(TASK, task)
}

impl CompiledBody for TasksExample {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let decl = self.0.verbs.iter().find(|v| &v.name == name).expect("a verb of the example");
        let args = read_input(decl, &cx.place, input)?.args;
        let gone = || Refusal::new(Name::new("tasks.no_such_task"), "no such task");
        let out = |value: &dyn erased::Encode| value.bytes();
        if name == &ASSIGN {
            let a: AssignArgs = postcard::from_bytes(&args).map_err(|_| gone())?;
            let row = Draft::in_form(task_key(a.task), TASK, cx.place, &TaskRow { assignee: a.assignee, done: false }).expect("encodes");
            return Ok(Answer { output: out(&a.task), batch: Batch::new().put(row), ..Answer::default() });
        }
        let TaskRef { task } = postcard::from_bytes(&args).map_err(|_| gone())?;
        let row: TaskRow = view.get(&task_key(task)).and_then(|row| row.read_in_form().ok()).ok_or_else(gone)?;
        if name == &FINISH {
            let result = Id::of(PURPOSE_RESULT, &[&cx.act.to_stored()]);
            let key = RowKey::new(RESULT, [task.to_stored().as_slice(), b"/", &result.to_stored()].concat());
            let stored = ResultRow { task, attempt: None, outcome: 0, text: "the lease went out".into(), by: cx.actor.id };
            let batch = Batch::new()
                .put(Draft::in_form(key, RESULT, cx.place, &stored).expect("encodes"))
                .put(Draft::in_form(task_key(task), TASK, cx.place, &TaskRow { done: true, ..row }).expect("encodes"));
            return Ok(Answer { output: out(&result), batch, ..Answer::default() });
        }
        let seen = TaskSeenHead { task, line: "send the lease".into(), role: 0, state: if row.done { 5 } else { 1 }, ready: true, parent: None, waits_on: Vec::new(), due: None, type_ref: None, owner: None, assignee: Some(row.assignee) };
        Ok(Answer { output: out(&seen), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

mod erased {
    pub trait Encode {
        fn bytes(&self) -> Vec<u8>;
    }
    impl<T: serde::Serialize> Encode for T {
        fn bytes(&self) -> Vec<u8> {
            postcard::to_allocvec(self).expect("plain data")
        }
    }
}

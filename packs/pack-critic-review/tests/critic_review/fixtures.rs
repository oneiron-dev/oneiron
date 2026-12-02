//! Two fixture packs of the test set-up's kind, each declaring the form another pack publishes, since
//! neither pack has landed: `dispatch` (its brief, section 2: `dispatch.spawn`, a repeat answers the
//! child that exists) and `tasks` (shared/names/tasks.md: the entity `tasks.task` and the table
//! `tasks.result`). OWED after their landing: the same tests with the real packs as dev-dependencies.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl,
    Version, Words,
};
use core_pack_api::base::fingerprint::Purpose;
use pack_critic_review::forms::{TaskOutcome, TaskResultRow};
use serde::{Deserialize, Serialize};

fn args<T: for<'a> Deserialize<'a>>(word: Name, input: &[u8]) -> Result<T, Refusal> {
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| Refusal::new(word.clone(), "frame"))?;
    postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(word, "args"))
}

fn answer<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(value).expect("plain data"), batch, ..Answer::default() })
}

fn pack(name: Name, word: Name, kinds: Vec<KindDecl>, verbs: Vec<VerbDecl>, effect: Name) -> Declaration {
    let mut d = Declaration::new(name, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = kinds;
    d.effects = vec![EffectDecl { name: effect, guarded: false }];
    d.words = Words { purposes: vec![], receipt_words: vec![], error_words: vec![word], role_presets: vec![] };
    d.verbs = verbs;
    d
}

// ---- dispatch -------------------------------------------------------------------------------------

// NAMES[agent-dispatch]: the form of `dispatch.spawn` as its brief's section 2 gives it ("a definition, the need, the
// prompt as a reference, a narrowing, an optional id"), spelt HERE and not taken from the critic pack, so that a
// difference between what the pack sends and this form fails a test.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnArgs {
    pub definition: Id,
    pub need: String,
    pub prompt: String,
    pub narrowing: Narrowing,
    pub id: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Narrowing {
    ProposeOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spawned {
    pub child: Id,
}

/// A definition the stand-in does not know: a spawn that names it is refused with `dispatch.no_such_definition`.
pub fn unknown_definition() -> Id {
    Id::of(Purpose::new("critic.tests"), &[b"a definition dispatch does not know"])
}
pub const NO_SUCH_DEFINITION: Name = Name::new("dispatch.no_such_definition");

pub const SPAWN: Name = Name::new("dispatch.spawn");
pub const CHILD: Name = Name::new("dispatch.child");
const DISPATCH_ROWS: Name = Name::new("dispatch.rows");
const DISPATCH_UNREADABLE: Name = Name::new("dispatch.unreadable");

pub fn dispatch() -> Declaration {
    let spawn = VerbDecl::write(SPAWN, Name::new("dispatch.form.spawn"), Name::new("dispatch.form.spawned"), classes::REVERSIBLE_WORK, Undo::Unstated, &[DISPATCH_ROWS]);
    let mut d = pack(Name::new("dispatch"), DISPATCH_UNREADABLE, vec![KindDecl::new(CHILD, CHILD, Shape::Table)], vec![spawn], DISPATCH_ROWS);
    d.words.role_presets = vec![RolePreset { role: core_pack_api::decls::grant::roles::ADMIN, powers: [SPAWN].into_iter().collect() }];
    d.words.error_words.push(NO_SUCH_DEFINITION);
    d
}

/// One row per child, keyed by the id the caller named; a repeat answers the child that exists.
pub struct DispatchBody(Pin);

impl DispatchBody {
    pub fn new() -> DispatchBody {
        DispatchBody(dispatch().pin())
    }
}

impl CompiledBody for DispatchBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let spawn: SpawnArgs = args(DISPATCH_UNREADABLE, input)?;
        if spawn.definition == unknown_definition() {
            return Err(Refusal::new(NO_SUCH_DEFINITION, "no definition with that id"));
        }
        let child = spawn.id.unwrap_or(cx.act);
        let key = RowKey::by_id(CHILD, child);
        if view.get(&key).is_some() {
            return answer(&Spawned { child }, Batch::new());
        }
        answer(&Spawned { child }, Batch::new().put(Draft::of(key, CHILD, cx.place, &spawn.definition)))
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
}

// ---- tasks ----------------------------------------------------------------------------------------

pub const TASK: Name = Name::new("tasks.task");
pub const RESULT: Name = Name::new("tasks.result");
pub const CREATE: Name = Name::new("tasks.create");
pub const FINISH: Name = Name::new("tasks.finish");
const TASK_ROWS: Name = Name::new("tasks.rows");
const TASKS_UNREADABLE: Name = Name::new("tasks.unreadable");

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FinishArgs {
    pub task: Id,
    pub done: bool,
}

pub fn tasks() -> Declaration {
    let task = KindDecl::new(TASK, TABLE_ENTITY, Shape::Entity { document: None });
    let result = KindDecl::new(RESULT, RESULT, Shape::Table).read_by(ReaderRule::AnyoneInThePlace);
    let write = |name| VerbDecl::write(name, Name::new("tasks.form.any"), Name::new("tasks.form.any"), classes::REVERSIBLE_WORK, Undo::Unstated, &[TASK_ROWS]);
    pack(Name::new("tasks"), TASKS_UNREADABLE, vec![task, result], vec![write(CREATE), write(FINISH)], TASK_ROWS)
}

pub struct TasksBody(Declaration);

impl TasksBody {
    pub fn new() -> TasksBody {
        TasksBody(tasks())
    }
}

impl CompiledBody for TasksBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &CREATE {
            let line: String = args(TASKS_UNREADABLE, input)?;
            let new = NewEntity { origin: cx.act.to_stored().to_vec(), place: cx.place, label: line, fields: Default::default(), level: level::PRIVATE, document: None, source: Source::UserStated, written_from: vec![] };
            let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
            let (EntityId(task), batch) = core.memory().put_entity(view, &self.0.kinds[0], &writer, new)?;
            return answer(&task, batch);
        }
        let finish: FinishArgs = args(TASKS_UNREADABLE, input)?;
        let result = cx.act;
        let row = TaskResultRow {
            task: finish.task,
            attempt: None,
            outcome: if finish.done { TaskOutcome::Done } else { TaskOutcome::Failed },
            text: "the work is finished".into(),
            by: cx.actor.id,
            behind: None,
            judged: None,
        };
        let key = RowKey::new(RESULT, [finish.task.to_stored().as_slice(), b"/", result.to_stored().as_slice()].concat());
        let draft = Draft::in_form(key, RESULT, cx.place, &row).map_err(|_| Refusal::new(TASKS_UNREADABLE, "row"))?;
        answer(&result, Batch::new().put(draft))
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
}

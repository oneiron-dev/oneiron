//! A fixture of the tests, not a pack of the engine: a tracker that fills `tasks.tracker` the way the names of
//! the tasks pack tell a filler to (one write verb that fills the one operation, the port in `ports_filled`, the
//! entry's power asked for the pack itself). It keeps one row for each task it was told of: ids, a state and a
//! count, and no word of the task; told that a task is gone, it deletes that row.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_tasks::forms::{TaskState, TrackerChanged, TrackerHow, TrackerTold};
use pack_tasks::{forms, ports};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("tracker");
pub const TOLD: Name = Name::new("tracker.told");
const ENTRY: Name = Name::new("tracker.task_changed");
const EFFECT: Name = Name::new("tracker.rows");
/// A cancel and a revise made in the tracker, mirrored by the tracker's BODY as nested calls of `tasks.cancel` and
/// `tasks.revise` (the old mirrored edit).
pub const CANCEL_TASK: Name = Name::new("tracker.cancel_task");
pub const REVISE_TASK: Name = Name::new("tracker.revise_task");
/// A revise the tracker's BODY passes to a THIRD pack (the proofs host's calling pack), which calls `tasks.revise`.
pub const REVISE_THROUGH_A_THIRD: Name = Name::new("tracker.revise_through_a_third");
/// An ask the tracker's BODY puts as a nested call of `tasks.ask` (the same arguments).
pub const ASK_TASK: Name = Name::new("tracker.ask");
pub const CANCEL_FORCE_TASK: Name = Name::new("tracker.cancel_force_task");
pub const FINISH_TASK: Name = Name::new("tracker.finish_task");
/// An assignee, a reassign, a redo and a withdrawn ask from the tracker, passed on by its BODY as nested calls of
/// `tasks.assign`, `tasks.reassign`, `tasks.redo` and `tasks.ask.withdraw` (the same arguments).
pub const ASSIGN_TASK: Name = Name::new("tracker.assign_task");
pub const REASSIGN_TASK: Name = Name::new("tracker.reassign_task");
pub const REDO_TASK: Name = Name::new("tracker.redo_task");
pub const WITHDRAW_ASK: Name = Name::new("tracker.withdraw_ask");

/// What the fixture keeps of one task: how often it was told, and what the last telling said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    pub times: u32,
    pub gone: bool,
    pub state: Option<TaskState>,
    pub assignee: Option<Id>,
    pub with_the_brief: bool,
    /// The task's place, as the request named it.
    pub place: Option<core_pack_api::rows::scope::Place>,
    /// The task's edit number the request gave.
    pub edits: u32,
}

pub fn told_key(task: Id) -> RowKey {
    RowKey::by_id(TOLD, task)
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    // Its row about a task sits at the task's place, keyed by the task's id, and goes with the task's erase: a
    // "gone" telling after an erase names no place (the task's row is not there to read it from).
    d.kinds = vec![KindDecl::new(TOLD, TOLD, Shape::Table).goes_with(&[pack_tasks::kinds::TASK])];
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    d.verbs = vec![VerbDecl::write(ENTRY, forms::names::TRACKER_CHANGED, forms::names::TRACKER_TOLD, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]).filling(ports::TRACKER, ports::TRACKER_CHANGED)];
    d.verbs.push(VerbDecl::write(CANCEL_TASK, forms::names::NOTE_ARGS, forms::names::MOVED, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]));
    d.verbs.push(VerbDecl::write(REVISE_TASK, forms::names::REVISE_ARGS, forms::names::REVISED, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]));
    d.verbs.push(VerbDecl::write(ASK_TASK, forms::names::ASK_ARGS, forms::names::ASKED, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]));
    d.verbs.push(VerbDecl::write(REVISE_THROUGH_A_THIRD, forms::names::REVISE_ARGS, forms::names::REVISED, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]));
    d.verbs.push(VerbDecl::write(CANCEL_FORCE_TASK, forms::names::NOTE_ARGS, forms::names::MOVED, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]));
    d.verbs.push(VerbDecl::write(FINISH_TASK, forms::names::FINISH_ARGS, forms::names::MOVED, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]));
    d.verbs.push(VerbDecl::write(ASSIGN_TASK, forms::names::ASSIGN_ARGS, forms::names::MOVED, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]));
    d.verbs.push(VerbDecl::write(REASSIGN_TASK, forms::names::ASSIGN_ARGS, forms::names::MOVED, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]));
    d.verbs.push(VerbDecl::write(REDO_TASK, forms::names::NOTE_ARGS, forms::names::MOVED, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]));
    d.verbs.push(VerbDecl::write(WITHDRAW_ASK, forms::names::TASK_REF, forms::names::MOVED, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]));
    d.ports_filled = vec![ports::TRACKER];
    d.grant_asked.powers = [ENTRY, CANCEL_TASK, REVISE_TASK, ASK_TASK, REVISE_THROUGH_A_THIRD, proofs_host::calling_pack::CALL, pack_tasks::verbs::CANCEL, pack_tasks::verbs::REVISE, pack_tasks::verbs::ASK, CANCEL_FORCE_TASK, FINISH_TASK, pack_tasks::verbs::CANCEL_FORCE, pack_tasks::verbs::FINISH, ASSIGN_TASK, REASSIGN_TASK, REDO_TASK, WITHDRAW_ASK, pack_tasks::verbs::ASSIGN, pack_tasks::verbs::REASSIGN, pack_tasks::verbs::REDO, pack_tasks::verbs::ASK_WITHDRAW, core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d.words.error_words = vec![Name::new("tracker.unreadable")];
    d
}

pub struct Tracker(Declaration);

pub fn body() -> Tracker {
    Tracker(declaration())
}

impl CompiledBody for Tracker {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        // The mirrored moves: the same arguments, passed on to the tasks pack's verb at the call's place.
        if [&CANCEL_TASK, &REVISE_TASK, &ASK_TASK, &REVISE_THROUGH_A_THIRD, &CANCEL_FORCE_TASK, &FINISH_TASK, &ASSIGN_TASK, &REASSIGN_TASK, &REDO_TASK, &WITHDRAW_ASK].contains(&name) {
            let verb = match name {
                n if n == &CANCEL_TASK => pack_tasks::verbs::CANCEL,
                n if n == &REVISE_TASK => pack_tasks::verbs::REVISE,
                n if n == &ASK_TASK => pack_tasks::verbs::ASK,
                n if n == &CANCEL_FORCE_TASK => pack_tasks::verbs::CANCEL_FORCE,
                n if n == &FINISH_TASK => pack_tasks::verbs::FINISH,
                n if n == &ASSIGN_TASK => pack_tasks::verbs::ASSIGN,
                n if n == &REASSIGN_TASK => pack_tasks::verbs::REASSIGN,
                n if n == &REDO_TASK => pack_tasks::verbs::REDO,
                n if n == &WITHDRAW_ASK => pack_tasks::verbs::ASK_WITHDRAW,
                _ => proofs_host::calling_pack::CALL,
            };
            let outer = postcard::from_bytes::<ActInput>(input).map_err(|_| Refusal::new(Name::new("tracker.unreadable"), "the input does not read"))?;
            return match core.call_verb(&verb, &ActInput { args: outer.args, ..ActInput::default() }.encode()) {
                core_pack_api::InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
                core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
                other => Err(Refusal::new(Name::new("tracker.unreadable"), format!("the nested call did not end: {other:?}"))),
            };
        }
        let unreadable = || Refusal::new(Name::new("tracker.unreadable"), "the request does not read as the port's form");
        let changed: TrackerChanged = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args).map_err(|_| unreadable())?;
        let key = told_key(changed.task);
        let told = TrackerTold { mirrored: changed.how != TrackerHow::Gone };
        let output = postcard::to_allocvec(&told).expect("plain data");
        let before = view.get(&key);
        // A task that is gone: the row about it is DELETED, as a filler's link must be. A row keyed by the id of an
        // erased row cannot be written again, and nothing of the task is kept.
        if changed.how == TrackerHow::Gone {
            return Ok(Answer { output, batch: if before.is_some() { Batch::new().delete(key) } else { Batch::new() }, ..Answer::default() });
        }
        let times = before.and_then(|row| row.read::<Told>()).map_or(0, |told| told.times) + 1;
        let seen = changed.seen.as_ref();
        let told = Told { times, gone: changed.how == TrackerHow::Gone, state: seen.map(|seen| seen.state), assignee: seen.and_then(|seen| seen.assignee), with_the_brief: seen.is_some_and(|seen| seen.brief.is_some()), place: changed.place, edits: changed.edits };
        // The row is written at the place the FILL was judged at: the task's place, which the tasks pack names in
        // the fill (`PortCall::at`); a task told as gone is filled at the vault's level.
        Ok(Answer { output, batch: Batch::new().put(Draft::of(key, TOLD, cx.place, &told)), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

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
    d.ports_filled = vec![ports::TRACKER];
    d.grant_asked.powers = [ENTRY].into_iter().collect();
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

    fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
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
        let told = Told { times, gone: changed.how == TrackerHow::Gone, state: seen.map(|seen| seen.state), assignee: seen.and_then(|seen| seen.assignee), with_the_brief: seen.is_some_and(|seen| seen.brief.is_some()), place: changed.place };
        // The row is written at the place the FILL was judged at: the task's place, which the tasks pack names in
        // the fill (`PortCall::at`); a task told as gone is filled at the vault's level.
        Ok(Answer { output, batch: Batch::new().put(Draft::of(key, TOLD, cx.place, &told)), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

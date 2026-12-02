//! A fixture of the tests, not a pack of the engine: a pack that keeps something for a TRY and must learn when the
//! try is given back. It hears `tasks.report` (a row of that kind is written for progress, a block and a give-back),
//! takes the task's id from the heard key, and reads the live try with `tasks.get` AT THE HEARD ROW'S PLACE, as the
//! names of the tasks pack tell a hearer to. It keeps, for each task, the try `tasks.get` last named and how often
//! it was told.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HeardChanges, HeardHow, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version};
use pack_tasks::forms::{TaskRef, TaskSeen, TaskState};
use pack_tasks::{kinds, verbs};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("tryholder");
pub const KEPT: Name = Name::new("tryholder.kept");
const HEARD: Name = Name::new("tryholder.heard");
const EFFECT: Name = Name::new("tryholder.rows");
const FORM: Name = Name::new("tryholder.form.any");
const UNREADABLE: Name = Name::new("tryholder.unreadable");

/// What the fixture keeps of one task: the try `tasks.get` named when it was last told, the state, and how often.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub attempt: Option<Id>,
    pub state: TaskState,
    pub times: u32,
}

pub fn kept_key(task: Id) -> RowKey {
    RowKey::by_id(KEPT, task)
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KEPT, KEPT, Shape::Table).goes_with(&[kinds::TASK])];
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    d.hears = vec![kinds::REPORT];
    d.jobs = vec![JobDecl::hearing(HEARD).under_power(powers::WORK)];
    d.verbs = vec![VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(HEARD, FORM, FORM, classes::STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT]) }];
    // Its own Grant: the job's power, the read that reaches a row's place, and the tasks pack's read of one task.
    d.grant_asked.powers = [powers::WORK, powers::READ, verbs::GET].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d
}

pub struct TryHolder(Declaration);

pub fn body() -> TryHolder {
    TryHolder(declaration())
}

impl CompiledBody for TryHolder {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let mut batch = Batch::new();
        for change in heard.changes.iter().filter(|change| change.kind == kinds::REPORT && change.how == HeardHow::Written) {
            // The key alone: `<task's 33 stored bytes>/<the report's own part>`; the row's place from the view.
            let Some(task) = change.key.key.get(..33).and_then(Id::from_stored) else { continue };
            let Some(row) = view.get(&change.key) else { continue };
            let frame = ActInput { place: Some(row.place), args: postcard::to_allocvec(&TaskRef { task }).expect("plain data"), ..ActInput::default() }.encode();
            let seen: TaskSeen = match core.call_verb(&verbs::GET, &frame) {
                InnerCall::Done(output) => postcard::from_bytes(&output).map_err(|_| Refusal::new(UNREADABLE, "tasks.get answered no TaskSeen"))?,
                InnerCall::Refused(refusal) => return Err(refusal),
                _ => return Err(Refusal::new(UNREADABLE, "tasks.get answered no TaskSeen")),
            };
            let times = view.get(&kept_key(task)).and_then(|kept| kept.read::<Kept>()).map_or(0, |kept| kept.times) + 1;
            batch = batch.put(Draft::of(kept_key(task), KEPT, row.place, &Kept { attempt: seen.attempt, state: seen.state, times }));
        }
        Ok(Answer { output: postcard::to_allocvec(&(heard.changes.len() as u64)).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

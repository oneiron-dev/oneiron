//! One fixture pack of the test set-up's kind for a pack that has not landed: `dispatch` (its published names page:
//! `dispatch.spawn`, a repeat answers the child that exists; its forms stand in `forms-dispatch`). OWED after its
//! landing: the same tests with the real pack as a dev-dependency. The pack `tasks` has landed: the tests install the
//! real one.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl,
    Version, Words,
};
use core_pack_api::base::fingerprint::Purpose;
use forms_dispatch::{SpawnArgs, Spawned};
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

/// A definition that is off: a spawn that names it is refused with `dispatch.agent_off` (the names page's word).
pub fn unknown_definition() -> Id {
    Id::of(Purpose::new("critic.tests"), &[b"a definition dispatch does not know"])
}
pub const AGENT_OFF: Name = Name::new("dispatch.agent_off");

/// The child's id as the names page makes it: from the asker (the proved actor of the spawn) and the id or the act.
fn child_id(asker: &Id, id_or_act: &Id) -> Id {
    Id::of(Purpose::new("dispatch.run.id"), &[&asker.to_stored(), &id_or_act.to_stored()])
}

pub const SPAWN: Name = Name::new("dispatch.spawn");
pub const CHILD: Name = Name::new("dispatch.child");
const WAKE: Name = Name::new("dispatch.wake");
const DISPATCH_ROWS: Name = Name::new("dispatch.rows");
const DISPATCH_UNREADABLE: Name = Name::new("dispatch.unreadable");

pub fn dispatch() -> Declaration {
    let spawn = VerbDecl::write(SPAWN, Name::new("dispatch.form.spawn"), Name::new("dispatch.form.spawned"), classes::REVERSIBLE_WORK, Undo::Unstated, &[DISPATCH_ROWS]);
    let mut d = pack(Name::new("dispatch"), DISPATCH_UNREADABLE, vec![KindDecl::new(CHILD, CHILD, Shape::Table)], vec![spawn], DISPATCH_ROWS);
    // Tasks asks the power of the wake: it is declared as the real pack declares it. No test here wakes anybody.
    let [asked, woken] = ["dispatch.form.wake", "dispatch.form.woken"].map(Name::new);
    let class = classes::REVERSIBLE_WORK;
    d.verbs.push(VerbDecl::write(WAKE, asked, woken, class, Undo::Unstated, &[DISPATCH_ROWS]));
    d.words.role_presets = vec![RolePreset { role: core_pack_api::decls::grant::roles::ADMIN, powers: [SPAWN].into_iter().collect() }];
    d.words.error_words.push(AGENT_OFF);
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
            return Err(Refusal::new(AGENT_OFF, "the definition is off"));
        }
        let child = child_id(&cx.actor.id, &spawn.id.unwrap_or(cx.act));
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

//! A fixture of the tests, not a pack of the engine: the one verb of the pack `agent-dispatch` this pack calls,
//! decoded and answered with the forms its names page publishes. The sentences proved against it wait for the
//! pack `agent-dispatch`.
// NAMES[agent-dispatch]

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::decls::setting::Loss;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, MoneyOut, PayerLine, Pin, Quote, RolePreset, Undo, VerbDecl, Version};
use pack_agent_dispatch::{forms::names, verbs};
use pack_work_planning::forms::dispatch::{SpawnArgs, Spawned};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("dispatch");
pub const RUN: Name = Name::new("dispatch.run");
const OFF: Name = Name::new("dispatch.fixture_off");
pub const SPAWN: Name = Name::new("dispatch.spawn");
/// The fixture's own switch: a definition that is off refuses its spawn, as the pack does (`dispatch.agent_off`).
pub const SWITCH: Name = Name::new("dispatch.fixture_switch");
/// A child's own paid call (in the engine a model call below the child's run, with its own quote and line): a
/// verb that makes money leave, quoted in its frame on the line its frame names, and writes nothing.
pub const PAID_CALL: Name = Name::new("dispatch.fixture_paid_call");
const EFFECT: Name = Name::new("dispatch.rows");
pub const AGENT_OFF: Name = Name::new("dispatch.agent_off");
const NOT_A_REPEAT: Name = Name::new("dispatch.not_a_repeat");
const FORM: Name = Name::new("dispatch.form.fixture");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Switch {
    pub definition: Id,
    pub off: bool,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(RUN, RUN, Shape::Table), KindDecl::new(OFF, OFF, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    let write = |name: Name| VerbDecl::write(name, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]);
    let mut paid = write(PAID_CALL);
    paid.losses = vec![Loss::MoneyLeaving];
    paid.money = Some(MoneyOut { quote: Quote::Input { unit: Name::new("line.unit_of_payer") }, payer: PayerLine::Input });
    d.verbs = vec![write(SPAWN), write(SWITCH), paid];
    // Tasks asks the power of the wake: it is declared as the real pack declares it. No test here wakes anybody.
    let (input, output) = (names::WAKE, names::WOKEN);
    d.verbs.push(VerbDecl { input, output, ..write(verbs::WAKE) });
    d.words.error_words = vec![AGENT_OFF, NOT_A_REPEAT];
    // As published: a delegate (an agent's Grant) holds the spawn; the Owner holds every power.
    d.words.role_presets = vec![RolePreset { role: roles::DELEGATE, powers: vec![SPAWN] }];
    d
}

pub struct Dispatch(Declaration);

pub fn body() -> Dispatch {
    Dispatch(declaration())
}

impl CompiledBody for Dispatch {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(NOT_A_REPEAT, "the input does not read as the published form");
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        if name == &SWITCH {
            let switch: Switch = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let key = RowKey::by_id(OFF, switch.definition);
            let batch = if switch.off { Batch::new().put(Draft::of(key, OFF, cx.place, &true)) } else { Batch::new().delete(key) };
            return Ok(Answer { batch, ..Answer::default() });
        }
        if name == &PAID_CALL {
            return Ok(Answer::default());
        }
        let spawn: SpawnArgs = postcard::from_bytes(&args).map_err(|_| unreadable())?;
        if view.get(&RowKey::by_id(OFF, spawn.definition)).is_some() {
            return Err(Refusal::new(AGENT_OFF, "the definition is off"));
        }
        // The child's id, as published: the proved asker and the id asked (or the act).
        let child = Id::of(Purpose::new("dispatch.run.id"), &[&cx.actor.id.to_stored(), &spawn.id.unwrap_or(cx.act).to_stored()]);
        let key = RowKey::new(RUN, [cx.actor.id.to_stored().as_slice(), b"/run/", child.to_stored().as_slice()].concat());
        let output = postcard::to_allocvec(&Spawned { child }).expect("plain data");
        match view.get(&key).map(|row| row.read::<SpawnArgs>()) {
            // A repeat under the same id answers the child that exists; other terms under it are refused.
            Some(Some(stands)) if stands == spawn => Ok(Answer { output, ..Answer::default() }),
            Some(_) => Err(Refusal::new(NOT_A_REPEAT, "another definition, need, prompt or narrowing under that id")),
            None => Ok(Answer { output, batch: Batch::new().put(Draft::of(key, RUN, cx.place, &spawn)), ..Answer::default() }),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

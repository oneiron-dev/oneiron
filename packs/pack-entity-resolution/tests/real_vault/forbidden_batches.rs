//! Sentence 9 of the gate, first half: a body under THIS pack's declaration whose batch writes a claim, or merges two
//! entities (writes one entity of another pack's kind over and deletes the other), is refused by the Gate. The real
//! body builds neither batch; this one stands in its place to try both.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ClaimId, EntityBody, EntityId, TABLE_CLAIM, TABLE_ENTITY, claim_key};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use pack_entity_resolution::{declaration, verbs, words};

pub struct ForbiddenBatches(Declaration);

pub fn body() -> ForbiddenBatches {
    ForbiddenBatches(declaration())
}

impl CompiledBody for ForbiddenBatches {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    /// `resolve.settle` answers a claim drafted by hand about the first entity; `resolve.unsettle` answers a merge:
    /// the first entity written over with both names, the second deleted. The pack's job and its entry that hears
    /// do nothing.
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name != &verbs::SETTLE && name != &verbs::UNSETTLE {
            return Ok(Answer::default());
        }
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).expect("declared");
        let (kept, gone): (Id, Id) = postcard::from_bytes(&read_input(verb, &cx.place, input)?.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "args"))?;
        let entity = |id: Id| RowKey::by_id(TABLE_ENTITY, id);
        let person = super::tag_stand_in::PERSON;
        let batch = if name == &verbs::SETTLE {
            Batch::new().put(Draft::of(claim_key(EntityId(kept), ClaimId(gone)), TABLE_CLAIM, cx.place, &"a claim drafted by hand"))
        } else {
            Batch::new().put(Draft::of(entity(kept), person.clone(), cx.place, &EntityBody::new(person, "Ann Lee, Ann Li"))).delete(entity(gone))
        };
        Ok(Answer { batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

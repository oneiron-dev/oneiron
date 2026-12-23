//! The four claim verbs in a vault, on a person's entity of Memory (gate sentences 7 and 8). The core's contact
//! (G87) is not built, so the person is an entity of the smallest kind a test can declare, put by the Owner with
//! Memory's own verb.

use crate::vault::{Compliance, home};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ClaimId, EntityId, TABLE_ENTITY};
use core_pack_api::{CompiledBody, ActContext, ActInput, Answer, BodyForm, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, Version};
use pack_compliance::forms::{Claimed, MarkArgs, UnmarkArgs};
use proofs_host::{decode, done, Build, Vault, refused};
use serde::Serialize;
use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{KindDecl, RowKey, Shape, View};
use pack_compliance::{verbs, words};

fn claimed<T: Serialize>(c: &mut Compliance, verb: Name, args: &T) -> ClaimId {
    decode::<Claimed>(&done(c.call(None, verb.clone(), args, home()), &verb).0).claim
}

const STAND_IN: Name = Name::new("standin");
const KIND_PERSON: Name = Name::new("standin.person");

/// A pack that declares one kind of entity and no verb: the person a claim is about.
fn stand_in_declaration() -> Declaration {
    let mut d = Declaration::new(STAND_IN, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_PERSON, TABLE_ENTITY, Shape::Entity { document: None })];
    d
}

struct NoVerbs;

impl CompiledBody for NoVerbs {
    fn pin(&self) -> Pin {
        stand_in_declaration().pin()
    }
    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(Name::new("standin.no_entry"), format!("no entry {name}")))
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}

fn vault_with_a_person_kind() -> Compliance {
    let build = Build::default().with_pack(pack_compliance::declaration(), pack_compliance::body()).with_pack(stand_in_declaration(), NoVerbs);
    let mut vault = Vault::open(build);
    vault.install(&pack_compliance::declaration());
    vault.install(&stand_in_declaration());
    Compliance { vault }
}

/// The Owner puts an entity with Memory's own verb: its id.
fn an_entity(c: &mut Compliance, origin: &[u8]) -> EntityId {
    let new = PutEntityInput { kind: KIND_PERSON, origin: origin.to_vec(), label: "a stand-in person".into(), fields: Default::default(), level: level::PRIVATE, written_from: Vec::new() };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&new).unwrap(), ..ActInput::default() };
    let key: RowKey = decode(&done(c.vault.owner_frame(PUT_ENTITY, frame, home()), &PUT_ENTITY).0);
    EntityId(Id::from_stored(&key.key).expect("an entity's key is its id"))
}

// Guards against any caller stripping another writer's governed mark so later sends to that person go unjudged.
#[test]
fn compliance_governed_unmark_withdraws_only_a_mark_its_own_writer_made() {
    let mut c = vault_with_a_person_kind();
    let person = an_entity(&mut c, b"person unmark");
    let member = c.vault.let_in("a member", Some(home()));
    let theirs = decode::<Claimed>(&done(c.call(Some(&member.key), verbs::GOVERNED_MARK, &MarkArgs { subject: person, worked_by: "a worker".into() }, home()), &verbs::GOVERNED_MARK).0).claim;
    let second = c.vault.let_in("a second member", Some(home()));
    let unmark = |c: &mut Compliance, who: &core_secret::KeyHandle, claim| c.call(Some(who), verbs::GOVERNED_UNMARK, &UnmarkArgs { subject: person, claim }, home());
    assert_eq!(refused(unmark(&mut c, &second.key, theirs)).word, words::NO_SUCH_CLAIM, "another writer's mark answers as not there");
    done(unmark(&mut c, &member.key, theirs), &verbs::GOVERNED_UNMARK);
    assert_eq!(refused(unmark(&mut c, &member.key, theirs)).word, words::NO_SUCH_CLAIM, "the mark its writer withdrew no longer stands");
}

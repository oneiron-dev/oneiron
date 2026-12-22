//! The moves of `grove` through the real Gate with a reader who is NOT the Owner: a member of the home world, let in
//! the real way, who is shown what stands in that world and not what stands in another. Each test is named as the sentence it proves.

use super::*;
use core_pack_api::rows::memory::edge_key;

/// A world the member is no member of: what the Owner plants there the member is not shown.
fn elsewhere() -> core_pack_api::rows::scope::Place {
    core_pack_api::rows::scope::Place::whole_world(Id::of(core_pack_api::base::fingerprint::Purpose::new("proofs.grove"), &[b"the Owner's other world"]))
}

/// A member let in at the home world: every verb of the pack is theirs by its preset for the role.
fn member(vault: &mut Vault) -> proofs_host::LetIn {
    vault.let_in("Bob", Some(home()))
}

fn shown(vault: &mut Vault, who: Option<core_secret::KeyHandle>, key: &RowKey) -> bool {
    vault.done_by(who, SHOWN, key, home())
}

/// One of the core's verbs that names a row (`memory.delete`, `memory.delete_own`, `memory.erase`), the place in the
/// frame as they read it.
fn about(key: &RowKey) -> ActInput {
    ActInput { place: Some(home()), args: postcard::to_allocvec(key).expect("plain data"), ..ActInput::default() }
}

/// Need TASK-DEL for a reader who is not shown a child (the second reading of c-gate-21, its first two MED): the
/// member's own tree has a child the Owner planted in another world, which the member is not shown. The core's old verb
/// `memory.delete_own` hands no pick, and still asks for one; the pack's delete asks for it, and refuses either pick
/// with Memory's one word. The child is untouched and the parent stands: no child names a gone parent, and the member
/// is told no more than that children exist.
#[test]
fn a_members_delete_of_a_parent_whose_child_they_are_not_shown_asks_the_pick_and_touches_no_child() {
    let mut vault = vault();
    let bob = member(&mut vault);
    let oak: Id = vault.done_by(Some(bob.key), PLANT, &("oak".to_string(), None::<Id>), home());
    let ash = vault.owner(PLANT, &("ash".to_string(), Some(oak)), elsewhere());
    assert!(!shown(&mut vault, Some(bob.key), &tree_key(ash)) && shown(&mut vault, Some(bob.key), &tree_key(oak)), "the member is shown their tree, not the child in the other world");
    let old_verb = proofs_host::refused(vault.call(Some(bob.key), core_gate::core_body::part_a::memory::DELETE_OWN, about(&tree_key(oak)), home()));
    assert_eq!(old_verb.word, Name::new("memory.children_need_a_pick"), "{old_verb}");
    let fell = |vault: &mut Vault, pick: Option<ChildPick>| proofs_host::refused(vault.call_as(&bob.key, FELL, &(oak, pick), home())).word;
    assert_eq!(fell(&mut vault, None), Name::new("memory.children_need_a_pick"));
    for pick in [ChildPick::Cascade, ChildPick::Promote] {
        assert_eq!(fell(&mut vault, Some(pick)), Name::new("memory.not_shown"), "{pick:?}");
    }
    assert!(stands(&mut vault, &tree_key(oak)) && stands(&mut vault, &tree_key(ash)), "the parent stands and the hidden child is untouched");
}

/// A second pack, `orchard`: an Entity kind and a Claim kind of its own, a plant and a fact.
const ORCHARD: Name = Name::new("orchard");
const ORCHARD_TREE: Name = Name::new("orchard.tree");
const ORCHARD_FACT: Name = Name::new("orchard.fact");
const ORCHARD_PLANT: Name = Name::new("orchard.plant");
const ORCHARD_STATE: Name = Name::new("orchard.fact.state");
const ORCHARD_ROWS: Name = Name::new("orchard.rows");
const ORCHARD_FORM: Name = Name::new("orchard.form");
const ORCHARD_UNREADABLE: Name = Name::new("orchard.unreadable");

fn orchard() -> Declaration {
    let mut d = Declaration::new(ORCHARD, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(ORCHARD_TREE, TABLE_ENTITY, Shape::Entity { document: None }), KindDecl::new(ORCHARD_FACT, TABLE_CLAIM, Shape::Claim)];
    d.effects = vec![EffectDecl { name: ORCHARD_ROWS, guarded: false }];
    d.verbs = [ORCHARD_PLANT, ORCHARD_STATE].into_iter().map(|name| VerbDecl::write(name, ORCHARD_FORM, ORCHARD_FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[ORCHARD_ROWS])).collect();
    d.words.error_words = vec![ORCHARD_UNREADABLE];
    d
}

struct OrchardBody(Declaration);

impl CompiledBody for OrchardBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let kind = |named: &Name| self.0.kinds.iter().find(|kind| &kind.name == named).expect("a kind this pack declares");
        if name == &ORCHARD_PLANT {
            let (EntityId(id), batch) = core.memory().put_entity(view, kind(&ORCHARD_TREE), &writer(cx), tree(cx, "pear", None, Vec::new()))?;
            done(&id, batch)
        } else {
            let about: Id = args(input).map_err(|_| Refusal::new(ORCHARD_UNREADABLE, "the arguments do not read as the verb's form"))?;
            let (ClaimId(id), batch) = core.memory().state_claim(view, kind(&ORCHARD_FACT), &writer(cx), fact(cx, about, "ripe".to_string()))?;
            done(&id, batch)
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The vault with both packs installed by the Owner.
fn with_orchard() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), GroveBody(declaration())).with_pack(orchard(), OrchardBody(orchard())));
    vault.install(&declaration());
    vault.install(&orchard());
    vault
}

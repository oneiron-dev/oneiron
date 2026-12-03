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

/// The old verbs meet the pick for the Owner too (the second reading of c-gate-21, its first MED): `memory.delete`
/// of a parent hands no pick and is refused with the word that names the picks; `memory.erase`, held for his own
/// confirm, is refused with that word when he confirms it. The subtree stands. A leaf still goes with the old verb.
#[test]
fn the_old_delete_and_erase_of_a_parent_are_refused_with_the_word_that_names_the_picks() {
    use core_gate::core_body::part_a::memory::{DELETE, ERASE};
    let mut vault = vault();
    let oak = plant(&mut vault, "oak", None);
    let ash = plant(&mut vault, "ash", Some(oak));
    let refusal = proofs_host::refused(vault.owner_frame(DELETE, about(&tree_key(oak)), home()));
    assert_eq!(refusal.word, Name::new("memory.children_need_a_pick"), "{refusal}");
    let answer = vault.owner_frame(ERASE, about(&tree_key(oak)), home());
    assert!(matches!(answer, core_gate::types::CallAnswer::Held { .. }), "an Owner's erase is held for his own confirm: {answer:?}");
    let (_, refused) = vault.confirm_every_open_ask();
    assert_eq!(refused.iter().map(|r| r.word.clone()).collect::<Vec<_>>(), [Name::new("memory.children_need_a_pick")], "the confirmed erase is refused at its resume");
    assert!(stands(&mut vault, &tree_key(oak)) && stands(&mut vault, &tree_key(ash)), "the subtree stands");
    proofs_host::done(vault.owner_frame(DELETE, about(&tree_key(ash)), home()), &DELETE);
    assert!(!stands(&mut vault, &tree_key(ash)), "a leaf goes with the old verb");
}

/// Need SI-EDGE for a reader of one end only: the Owner links the member's tree to a tree of his in another world. The Owner reads
/// the link; the member, who is shown one end, does not, and cannot link their tree to the Owner's.
#[test]
fn an_edge_is_not_read_by_a_reader_of_one_end() {
    let mut vault = vault();
    let bob = member(&mut vault);
    let oak: Id = vault.done_by(Some(bob.key), PLANT, &("oak".to_string(), None::<Id>), home());
    let ash: Id = vault.owner(PLANT, &("ash".to_string(), None::<Id>), elsewhere());
    let () = vault.owner(LINK_TREES, &(oak, ash), home());
    let edge = edge_key(EntityId(oak), EntityId(ash), &Name::new("grove.shades"));
    assert!(shown(&mut vault, None, &edge), "the Owner reads the link");
    assert!(!shown(&mut vault, Some(bob.key), &edge), "the member, shown one end, does not");
    assert_eq!(proofs_host::refused(vault.call_as(&bob.key, LINK_TREES, &(oak, ash), home())).word, Name::new("memory.source_not_shown"));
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

/// Need TASK-ABOUT-READ and need C-7 across two packs: `grove`'s bind of an entity of `orchard`'s kind to its own
/// note, and its supersede of a fact of `orchard`'s Claim kind, are refused; the other pack's tree and fact stand
/// as they were, and the note's erase does not take the tree.
#[test]
fn a_bind_of_another_packs_kind_and_a_supersede_of_another_packs_claim_are_refused() {
    let mut vault = with_orchard();
    let pear: Id = vault.owner(ORCHARD_PLANT, &(), home());
    let ripe: Id = vault.owner(ORCHARD_STATE, &pear, home());
    let note: Id = vault.owner(WRITE_NOTE, &"a letter about the pear".to_string(), home());
    assert_eq!(word(&mut vault, BIND, &(pear, note)), Name::new("memory.not_shown"), "a bind of another pack's kind");
    assert_eq!(word(&mut vault, RESTATE, &(pear, ripe, "rotten".to_string())), Name::new("memory.not_shown"), "a supersede of another pack's claim");
    let claim = claim_key(EntityId(pear), ClaimId(ripe));
    let belief = vault.stored_rows().into_iter().find(|(at, _)| *at == claim).and_then(|(_, row)| row.read::<ClaimBody>()).map(|body| body.belief);
    vault.reopen();
    assert_eq!(belief, Some(core_pack_api::rows::memory::BeliefState::Believed), "the other pack's fact stands as it was");
    vault.erase(&record_key(RecordId(note)), home());
    assert!(stands(&mut vault, &tree_key(pear)), "no bind landed: the note's erase leaves the other pack's tree");
}

/// Need SI-ENTITY-FROM-OWN-ROW for a reader who does not read the source: the Owner puts a tag in a world the member
/// is no member of, and plants a tree from it in the home world, where the member reads what stands. The Owner reads
/// the tree; the member does not, and cannot plant a tree from that tag.
#[test]
fn an_entity_from_the_packs_own_row_is_read_only_where_that_row_is_read() {
    let mut vault = vault();
    let bob = member(&mut vault);
    let () = vault.owner(PUT_TAG, &"willow".to_string(), elsewhere());
    let willow: Id = vault.owner(PLANT_FROM_TAG, &("willow".to_string(), "willow".to_string()), home());
    assert!(shown(&mut vault, None, &tree_key(willow)), "the Owner reads the tree");
    assert!(!shown(&mut vault, Some(bob.key), &tree_key(willow)), "the member, who does not read its tag, does not");
    assert_eq!(proofs_host::refused(vault.call_as(&bob.key, PLANT_FROM_TAG, &("yew".to_string(), "willow".to_string()), home())).word, Name::new("memory.source_not_shown"));
}

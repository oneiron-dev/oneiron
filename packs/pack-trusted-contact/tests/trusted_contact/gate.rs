//! The doors of the gate's sentences through the base host, one test per sentence part that the core lets pass
//! today; the parts it does not are NOT PASSED in `NOTES.md` with their needs.

use crate::stand_in;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_trusted_contact::forms::{NameArgs, ProposeArgs, Proposed, Relation, RelationAnswer, RelationRef, RelationState, Relations};
use pack_trusted_contact::{body, declaration, kinds, verbs};
use proofs_host::{Build, Vault, decode, done, refused};

const TEST: Purpose = Purpose::new("trust.gate_test");

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

/// The Owner's own place, where his relation sits.
fn home() -> Place {
    Place::whole_world(id("the owner's world"))
}

fn thread(n: &str) -> RowKey {
    RowKey::new(Name::new("memory.record"), format!("stand-in-thread-{n}").into_bytes())
}

/// A rooted vault with the packs `trust` leans on and `trust` itself, installed by the core's verb.
fn vault() -> Vault {
    let mut build = Build::default();
    for (d, b) in stand_in::packs() {
        build = build.with_pack(d, b);
    }
    let mut vault = Vault::open(build.with_pack(declaration(), body()));
    for (d, _) in stand_in::packs() {
        vault.install(&d);
    }
    vault.install(&declaration());
    vault
}

fn name_bo(vault: &mut Vault, n: &str) -> RelationAnswer {
    vault.owner(verbs::NAME, &NameArgs { contact: id("bo"), thread: thread(n) }, home())
}

/// The relations as stored, read in their form by name (the scan closes the vault).
fn relations_stored(vault: &mut Vault) -> Vec<Relation> {
    vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::RELATION).map(|(_, row)| row.read_in_form::<Relation>().expect("a stored relation")).collect()
}

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = vault();
    let named = name_bo(&mut vault, "1");
    assert_eq!((named.version, named.state), (1, RelationState::Named));
    let listed: Relations = vault.owner(verbs::LIST, &(), home());
    assert_eq!(listed.relations.len(), 1);
    assert_eq!(listed.relations[0].0, named.relation);
}

#[test]
fn a_new_reach_is_the_next_version_and_a_party_ends_the_relation() {
    let mut vault = vault();
    name_bo(&mut vault, "1");
    let again = name_bo(&mut vault, "2");
    assert_eq!((again.version, again.state), (2, RelationState::Named));
    let ended: RelationAnswer = vault.owner(verbs::END, &RelationRef { relation: again.relation.clone() }, home());
    assert_eq!(ended.state, RelationState::Ended);
    let stored = relations_stored(&mut vault);
    assert_eq!((stored.len(), stored[0].version, stored[0].thread.clone()), (1, 2, thread("2")));
}

#[test]
fn close_reopen_and_tick_give_the_same_relation_once() {
    let mut vault = vault();
    let named = name_bo(&mut vault, "1");
    vault.close();
    vault.reopen();
    vault.ticks(2);
    let listed: Relations = vault.owner(verbs::LIST, &(), home());
    assert_eq!(listed.relations.iter().map(|(k, r)| (k.clone(), r.version)).collect::<Vec<_>>(), vec![(named.relation, 1)]);
}

#[test]
fn a_member_who_is_neither_party_lists_no_relation() {
    let mut vault = vault();
    let member = vault.let_in("a member", Some(home()));
    let other = vault.let_in("a member elsewhere", Some(Place::whole_world(id("elsewhere"))));
    vault.never_ask_for_reversible_work();
    name_bo(&mut vault, "1");
    assert_eq!(relations_stored(&mut vault).len(), 1, "the relation stands, in the member's place");
    vault.reopen();
    // In the same place, with the power of the role preset: none of his.
    let listed: Relations = decode(&done(vault.call_signed(&member.key, verbs::LIST, &(), home()), &verbs::LIST).0);
    assert!(listed.relations.is_empty());
    // A member who holds the power in another place reads nothing here: refused, no relation given.
    let refusal = refused(vault.call_signed(&other.key, verbs::LIST, &(), home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power");
}

#[test]
fn trust_notify_called_by_a_person_is_refused() {
    let mut vault = vault();
    let named = name_bo(&mut vault, "1");
    let answer = vault.owner_answer(verbs::NOTIFY, &named.relation, home());
    let refusal = refused(answer);
    // An entry only the core calls is no verb a caller can name, the Owner's call included.
    assert_eq!(refusal.word.as_str(), "gate.no_such_verb");
    assert!(vault.stored_rows().iter().all(|(key, _)| key.table != kinds::NOTICE), "no notice was written");
}

#[test]
fn an_erase_of_the_relation_with_the_body_switched_off_leaves_no_row_of_it() {
    let mut vault = vault();
    let named = name_bo(&mut vault, "1");
    let marker = thread("1").key;
    assert!(!vault.tables_holding(&marker).is_empty(), "the thread's key is stored in the relation before the erase");
    vault.reopen();
    // The body switched off: the erase is the core's alone.
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_trusted_contact::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&named.relation, home());
    assert_eq!(vault.tables_holding(&marker), Vec::<String>::new(), "no stored row keeps the relation's reach after its erase");
    // The core's own records of the acts (receipts, the erase's mark) keep the key, an id; no row of this pack does.
    let ours: Vec<String> = vault.tables_holding(&named.relation.key).into_iter().filter(|t| t.starts_with("trust.")).collect();
    assert_eq!(ours, Vec::<String>::new(), "no row of the pack names the relation after its erase");
}

#[test]
fn trust_propose_hands_in_no_verdict_and_keeps_no_word_of_the_text() {
    let mut vault = vault();
    let text = "stand-in words seven herons over the quarry";
    let proposed: Proposed = vault.owner(verbs::PROPOSE, &ProposeArgs { text: text.into(), about: None }, home());
    assert_eq!((proposed.word.as_str(), proposed.help), ("egress.route_to_help", None), "the policy's word, and no row: the caller handed in no verdict");
    assert_eq!(vault.tables_holding(text.as_bytes()), Vec::<String>::new(), "no stored row keeps the proposed text");
}

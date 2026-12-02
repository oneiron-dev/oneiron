//! The doors of the gate's sentences through the base host, one test per sentence part that the core lets pass
//! today; the parts it does not are NOT PASSED in `NOTES.md` with their needs.

use crate::stand_in;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_trusted_contact::forms::{NameArgs, ProposeArgs, Relation, RelationAnswer, RelationRef, RelationState, Relations};
use pack_trusted_contact::{body, declaration, kinds, verbs};
use proofs_host::{Build, Vault, decode, done, refused};

const TEST: Purpose = Purpose::new("trust.gate_test");

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

/// The place the relations of these tests sit at.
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

/// A person of the vault let in at the relations' place: the contact a relation names.
fn contact_b(vault: &mut Vault) -> Id {
    vault.let_in("contact-b", Some(home())).person.0
}

/// The Owner names `contact` on the reach `n`.
fn name(vault: &mut Vault, contact: Id, n: &str) -> RelationAnswer {
    vault.owner(verbs::NAME, &NameArgs { contact, thread: thread(n) }, home())
}

/// The relations as stored, read in their form by name (the scan closes the vault).
fn relations_stored(vault: &mut Vault) -> Vec<Relation> {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table == kinds::RELATION && !row.body.is_empty());
    rows.map(|(_, row)| row.read_in_form::<Relation>().expect("a stored relation")).collect()
}

/// The stored rows of this pack's tables that still hold a body.
fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str().starts_with("trust.") && !row.body.is_empty()).map(|(key, _)| key.table.to_string()).collect()
}

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = vault();
    let contact = contact_b(&mut vault);
    let named = name(&mut vault, contact, "1");
    assert_eq!((named.version, named.state), (1, RelationState::Named));
    let listed: Relations = vault.owner(verbs::LIST, &(), home());
    assert_eq!(listed.relations.len(), 1);
    assert_eq!(listed.relations[0].0, named.relation);
}

#[test]
fn a_new_reach_is_the_next_version_and_a_party_ends_the_relation() {
    let mut vault = vault();
    let contact = contact_b(&mut vault);
    name(&mut vault, contact, "1");
    let again = name(&mut vault, contact, "2");
    assert_eq!((again.version, again.state), (2, RelationState::Named));
    let ended: RelationAnswer = vault.owner(verbs::END, &RelationRef { relation: again.relation.clone() }, home());
    assert_eq!(ended.state, RelationState::Ended);
    let stored = relations_stored(&mut vault);
    assert_eq!((stored.len(), stored[0].version, stored[0].thread.clone()), (1, 2, thread("2")));
}

#[test]
fn a_contact_who_is_no_row_the_person_is_shown_is_not_named() {
    let mut vault = vault();
    let refusal = refused(vault.owner_answer(verbs::NAME, &NameArgs { contact: id("nobody"), thread: thread("1") }, home()));
    assert_eq!(refusal.word.as_str(), "memory.source_not_shown", "a relation names its contact's row as its source");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no relation with someone who is not there");
}

#[test]
fn close_reopen_and_tick_give_the_same_relation_once() {
    let mut vault = vault();
    let contact = contact_b(&mut vault);
    let named = name(&mut vault, contact, "1");
    vault.close();
    vault.reopen();
    vault.ticks(2);
    let listed: Relations = vault.owner(verbs::LIST, &(), home());
    assert_eq!(listed.relations.iter().map(|(k, r)| (k.clone(), r.version)).collect::<Vec<_>>(), vec![(named.relation, 1)]);
}

#[test]
fn a_member_who_is_neither_party_lists_no_relation_and_ends_none() {
    let mut vault = vault();
    let contact = contact_b(&mut vault);
    let member = vault.let_in("nonparty-c", Some(home()));
    let other = vault.let_in("a member elsewhere", Some(Place::whole_world(id("elsewhere"))));
    let named = name(&mut vault, contact, "1");
    assert_eq!(relations_stored(&mut vault).len(), 1, "the relation stands, in the member's place");
    vault.reopen();
    // In the same place, with the power of the role preset: none of his, and he ends none.
    let listed: Relations = decode(&done(vault.call_signed(&member.key, verbs::LIST, &(), home()), &verbs::LIST).0);
    assert!(listed.relations.is_empty());
    let refusal = refused(vault.call_signed(&member.key, verbs::END, &RelationRef { relation: named.relation.clone() }, home()));
    assert_eq!(refusal.word.as_str(), "trust.no_such_relation");
    // A member who holds the power in another place reads nothing here: refused, no relation given.
    let refusal = refused(vault.call_signed(&other.key, verbs::LIST, &(), home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power");
    assert_eq!(relations_stored(&mut vault)[0].state, RelationState::Named, "the relation stands as the person left it");
}

#[test]
fn trust_notify_called_by_a_person_reaches_the_body_and_is_refused_there() {
    let mut vault = vault();
    let contact = contact_b(&mut vault);
    let named = name(&mut vault, contact, "1");
    // The armed job's verb is one the Gate reaches by its name; the body refuses every act but the pack's own.
    let refusal = refused(vault.owner_answer(verbs::NOTIFY, &named.relation, home()));
    assert_eq!(refusal.word.as_str(), "trust.not_own_act");
    let refusal = refused(vault.owner_answer(verbs::SETTLE, &named.relation, home()));
    assert_eq!(refusal.word.as_str(), "trust.not_own_act");
    // An agent let in at the same place holds no power for it: refused before the body.
    let agent = vault.let_in_agent("agent-d", Some(home()));
    let refusal = refused(vault.call_signed(&agent.key, verbs::NOTIFY, &named.relation, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power");
    assert!(vault.stored_rows().iter().all(|(key, _)| key.table != kinds::NOTICE), "no notice was written");
}

/// The body switched off, then the erase of one PARTY's own row (the core's alone): no row of the pack is left.
fn erase_of_a_party_leaves_no_row(vault: &mut Vault, party: Id, named: &RelationAnswer) {
    let marker = thread("1").key;
    assert!(vault.tables_holding(&marker).iter().any(|t| t.starts_with("trust.")), "the reach is stored in the relation before the erase");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_trusted_contact::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, party), core_vault::log::log_place());
    assert_eq!(vault.tables_holding(&marker), Vec::<String>::new(), "no stored row keeps the relation's reach after the erase of a party");
    assert_eq!(rows_of_the_pack(vault), Vec::<String>::new(), "no row of the pack stands after the erase of a party");
    let ours: Vec<String> = vault.tables_holding(&named.relation.key).into_iter().filter(|t| t.starts_with("trust.")).collect();
    assert_eq!(ours, Vec::<String>::new(), "no row of the pack names the relation after the erase");
}

#[test]
fn an_erase_of_the_contact_with_the_body_switched_off_leaves_no_row_of_the_relation() {
    let mut vault = vault();
    let contact = contact_b(&mut vault);
    let named = name(&mut vault, contact, "1");
    erase_of_a_party_leaves_no_row(&mut vault, contact, &named);
}

#[test]
fn an_erase_of_the_person_with_the_body_switched_off_leaves_no_row_of_the_relation() {
    let mut vault = vault();
    let contact = contact_b(&mut vault);
    // A member at the vault's own level, where the rows of people sit: a person who is shown the contact's row.
    let level = core_vault::log::log_place();
    let person = vault.let_in("person-a", Some(level));
    vault.never_ask_for_reversible_work();
    let answer = vault.call_signed(&person.key, verbs::NAME, &NameArgs { contact, thread: thread("1") }, level);
    let named: RelationAnswer = decode(&done(answer, &verbs::NAME).0);
    erase_of_a_party_leaves_no_row(&mut vault, person.person.0, &named);
}

/// A person who is not the Owner (a member at the vault's own level, who is shown the contact's row) names, lists
/// and ends their own relation; the contact, let in elsewhere, is given no relation by the list.
#[test]
fn a_person_who_is_not_the_owner_names_lists_and_ends_their_own_relation() {
    let mut vault = vault();
    let contact = vault.let_in("contact-b", Some(home()));
    let level = core_vault::log::log_place();
    let person = vault.let_in("person-a", Some(level));
    vault.never_ask_for_reversible_work();
    let named: RelationAnswer = decode(&done(vault.call_signed(&person.key, verbs::NAME, &NameArgs { contact: contact.person.0, thread: thread("1") }, level), &verbs::NAME).0);
    let listed: Relations = decode(&done(vault.call_signed(&person.key, verbs::LIST, &(), level), &verbs::LIST).0);
    assert_eq!(listed.relations.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>(), vec![named.relation.clone()]);
    let listed: Relations = decode(&done(vault.call_signed(&contact.key, verbs::LIST, &(), home()), &verbs::LIST).0);
    assert!(listed.relations.is_empty(), "the contact does not reach the person's place: TRUST-N1");
    let ended: RelationAnswer = decode(&done(vault.call_signed(&person.key, verbs::END, &RelationRef { relation: named.relation }, level), &verbs::END).0);
    assert_eq!(ended.state, RelationState::Ended);
}

#[test]
fn trust_propose_takes_a_ref_and_is_closed_with_its_own_word() {
    let mut vault = vault();
    let refusal = refused(vault.owner_answer(verbs::PROPOSE, &ProposeArgs { about: thread("a turn") }, home()));
    assert_eq!(refusal.word.as_str(), "trust.propose_closed");
}

//! The doors of the gate's sentences through the base host, one test per sentence part that the core lets pass
//! today; the parts it does not are NOT PASSED in `NOTES.md` with their needs.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_trusted_contact::forms::{AcceptArgs, NameArgs, Party, ProposeById, Relation, RelationAnswer, RelationRef, RelationState, Relations};
use pack_trusted_contact::{body, declaration, kinds, verbs};
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::{Holder, Reach};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;

const TEST: Purpose = Purpose::new("trust.gate_test");

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

/// The place the relations of these tests sit at.
fn home() -> Place {
    Place::whole_world(id("the owner's world"))
}

/// A rooted vault with the real `egress-policy` and `trust`, installed by the core's verb, on the shipped defaults.
fn vault() -> Vault {
    let build = Build::default().with_pack(pack_egress_policy::declaration(), pack_egress_policy::body());
    let mut vault = Vault::open(build.with_pack(declaration(), body()));
    vault.install(&pack_egress_policy::declaration());
    vault.install(&declaration());
    vault
}

/// The Owner names `contact`, with no reach.
fn name(vault: &mut Vault, contact: Id) -> RelationAnswer {
    vault.owner(verbs::NAME, &NameArgs { contact, reach: None }, home())
}

/// A signed call of `who` that is done: its answer.
fn done_by<T: Serialize>(vault: &mut Vault, who: &LetIn, verb: Name, args: &T, place: Place) -> RelationAnswer {
    decode(&done(vault.call_signed(&who.key, verb.clone(), args, place), &verb).0)
}

/// An act of `who` held for its ask: the Owner's yes to THAT ask, and the words the resumed act ends refused with.
fn refused_after_the_yes<T: Serialize>(vault: &mut Vault, who: &LetIn, verb: Name, args: &T, place: Place) -> Vec<String> {
    let CallAnswer::Held { held, .. } = vault.call_as(&who.key, verb.clone(), args, place) else { panic!("{verb} is held for its ask") };
    vault.answer_the_ask_of(held);
    vault.ticks_and_refusals(8).1.into_iter().map(|refusal| refusal.word.to_string()).collect()
}

/// The relations as stored, by key, read in their form (the scan closes the vault).
fn relations_stored(vault: &mut Vault) -> Vec<(RowKey, Relation)> {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table == kinds::RELATION && !row.body.is_empty());
    rows.map(|(key, row)| (key, row.read_in_form::<Relation>().expect("a stored relation"))).collect()
}

/// The stored rows of this pack's tables that still hold a body.
fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str().starts_with("trust.") && !row.body.is_empty()).map(|(key, _)| key.table.to_string()).collect()
}

/// Sentence 1: installed beside the real `egress-policy` on the shipped defaults; the Owner names a person of the
/// vault, Named at version 1, and the list gives that relation.
#[test]
fn installed_beside_egress_policy_a_naming_is_listed_named_at_version_one() {
    let mut vault = vault();
    let contact = vault.let_in("contact-b", Some(home())).person.0;
    let named = name(&mut vault, contact);
    assert_eq!((named.version, named.state), (1, RelationState::Named));
    let listed: Relations = vault.owner(verbs::LIST, &(), home());
    assert_eq!(listed.relations.iter().map(|(k, r)| (k.clone(), r.version)).collect::<Vec<_>>(), vec![(named.relation, 1)]);
}

/// Sentence 1, the contact's side, through the base host, the parties at the vault's own level (where the rows of
/// people sit, so the contact is shown their own row, the relation's source) and under the Owner's row "reversible
/// work never asks" (the power to accept given by name with `grant.give`: G16): the contact accepts the version
/// shown (Named to Live); a naming again is version 2 and Named (the acceptance void); version 1 and a word that is
/// not "adult" are refused; the contact ends it, Ended by the contact.
#[test]
fn the_contact_accepts_the_shown_version_a_new_naming_voids_it_and_the_contact_ends_it() {
    let mut vault = vault();
    let level = core_vault::log::log_place();
    let person = vault.let_in("person-a", Some(level));
    let contact = vault.let_in("contact-b", Some(level));
    vault.give(Holder::person(contact.person), None, &[verbs::ACCEPT], Reach::At(level));
    vault.never_ask_for_reversible_work();
    let named = done_by(&mut vault, &person, verbs::NAME, &NameArgs { contact: contact.person.0, reach: None }, level);
    let live = done_by(&mut vault, &contact, verbs::ACCEPT, &AcceptArgs { relation: named.relation.clone(), version: 1, adult: true }, level);
    assert_eq!((live.version, live.state), (1, RelationState::Live));
    let again = done_by(&mut vault, &person, verbs::NAME, &NameArgs { contact: contact.person.0, reach: None }, level);
    assert_eq!((again.relation.clone(), again.version, again.state), (named.relation.clone(), 2, RelationState::Named));
    let stale = refused(vault.call_signed(&contact.key, verbs::ACCEPT, &AcceptArgs { relation: named.relation.clone(), version: 1, adult: true }, level));
    assert_eq!(stale.word.as_str(), "trust.not_the_naming_shown");
    let minor = refused(vault.call_signed(&contact.key, verbs::ACCEPT, &AcceptArgs { relation: named.relation.clone(), version: 2, adult: false }, level));
    assert_eq!(minor.word.as_str(), "trust.not_an_adult");
    let ended = done_by(&mut vault, &contact, verbs::END, &RelationRef { relation: named.relation.clone() }, level);
    assert_eq!(ended.state, RelationState::Ended);
    let stored = relations_stored(&mut vault);
    assert_eq!(stored.iter().map(|(k, r)| (k.clone(), r.version, r.state, r.ended_by)).collect::<Vec<_>>(), vec![(named.relation, 2, RelationState::Ended, Some(Party::Contact))]);
}

/// TRUST-N1, today's answer: a contact let in at another place than the person's is not given the relation (its
/// source, the contact's own row, sits at the vault's level): the contact's accept, held by the shipped policy and
/// said yes to, ends `trust.no_such_relation`.
#[test]
fn today_a_contact_at_another_place_is_not_given_the_relation_and_cannot_accept_it() {
    let mut vault = vault();
    let contact = vault.let_in("contact-b", Some(home()));
    vault.give(Holder::person(contact.person), None, &[verbs::ACCEPT], Reach::At(home()));
    let named = name(&mut vault, contact.person.0);
    let words = refused_after_the_yes(&mut vault, &contact, verbs::ACCEPT, &AcceptArgs { relation: named.relation, version: 1, adult: true }, home());
    assert_eq!(words, vec!["trust.no_such_relation".to_string()]);
}

/// HIGH 2, on the shipped defaults: a signed AGENT let in at the vault's level with the Member's powers (and the
/// power to accept, given by name) is held for the Owner's confirm at name, accept and end; after his yes each ends
/// refused `trust.not_a_human`, and the one relation stands as the Owner left it.
#[test]
fn a_signed_agent_with_the_members_powers_is_refused_at_name_accept_and_end() {
    let mut vault = vault();
    let level = core_vault::log::log_place();
    let contact = vault.let_in("contact-b", Some(home())).person.0;
    let agent = vault.let_in_agent("agent-d", Some(level));
    vault.give(Holder::person(agent.person), None, &[verbs::ACCEPT], Reach::At(level));
    let named: RelationAnswer = vault.owner(verbs::NAME, &NameArgs { contact, reach: None }, level);
    let words = [
        refused_after_the_yes(&mut vault, &agent, verbs::NAME, &NameArgs { contact, reach: None }, level),
        refused_after_the_yes(&mut vault, &agent, verbs::ACCEPT, &AcceptArgs { relation: named.relation.clone(), version: 1, adult: true }, level),
        refused_after_the_yes(&mut vault, &agent, verbs::END, &RelationRef { relation: named.relation.clone() }, level),
    ];
    assert_eq!(words, [(); 3].map(|_| vec!["trust.not_a_human".to_string()]));
    let stored = relations_stored(&mut vault);
    assert_eq!(stored.iter().map(|(k, r)| (k.clone(), r.version, r.state)).collect::<Vec<_>>(), vec![(named.relation, 1, RelationState::Named)]);
}

/// The form `trust.name` took before this run: a reach as a row key whose bytes a caller filled.
#[derive(Serialize)]
struct NameArgsWithARowKey {
    contact: Id,
    thread: RowKey,
}

/// HIGH 1: a reach is a typed id and is refused `trust.reach_not_checked` (no published read binds a thread to the
/// contact); a frame that carries a text where the reach stands is refused `trust.unreadable`. After both, the
/// relation named with no reach stands by its key, and no stored row holds the text.
#[test]
fn a_reach_is_refused_unchecked_and_no_stored_row_holds_a_text_handed_in_as_one() {
    let mut vault = vault();
    let contact = vault.let_in("contact-b", Some(home())).person.0;
    const MARKER: &[u8] = b"stand-in reach marker 5d1c: reach me at someone@example.com";
    let typed = refused(vault.owner_answer(verbs::NAME, &NameArgs { contact, reach: Some(id("a thread")) }, home()));
    assert_eq!(typed.word.as_str(), "trust.reach_not_checked");
    let text = refused(vault.owner_answer(verbs::NAME, &NameArgsWithARowKey { contact, thread: RowKey::new(Name::new("memory.record"), MARKER.to_vec()) }, home()));
    assert_eq!(text.word.as_str(), "trust.unreadable");
    let named = name(&mut vault, contact);
    let stored = relations_stored(&mut vault);
    assert_eq!(stored.iter().map(|(k, r)| (k.clone(), r.reach)).collect::<Vec<_>>(), vec![(named.relation, None)], "the row exists by its key, with no reach");
    assert_eq!(vault.tables_holding(MARKER), Vec::<String>::new(), "no stored row holds the text handed in as a reach");
}

/// MED relation.rs:37: one word, `trust.no_such_contact`, for an id no row is shown for and for a shown person who
/// cannot be a contact (an agent); no relation is written.
#[test]
fn a_contact_not_shown_and_an_agent_as_contact_are_refused_with_one_word() {
    let mut vault = vault();
    let agent = vault.let_in_agent("agent-d", Some(home())).person.0;
    for contact in [id("nobody"), agent] {
        let refusal = refused(vault.owner_answer(verbs::NAME, &NameArgs { contact, reach: None }, home()));
        assert_eq!(refusal.word.as_str(), "trust.no_such_contact");
    }
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no relation with someone who cannot be a contact");
}

/// MED relation.rs:37, its twin: a person the Owner puts out of the vault keeps a `people.person` row (standing
/// out) that he is still shown; naming that person is refused with the same word, and no relation is written.
#[test]
fn a_person_put_out_of_the_vault_is_refused_as_a_contact_with_the_same_word() {
    use core_gate::core_body::part_b::people as people_verbs;
    let mut vault = vault();
    let contact = vault.let_in("contact-b", Some(home())).person;
    let put_out = vault.owner_answer(people_verbs::PUT_OUT, &people_verbs::PutOutArgs { person: contact, how: core_people::acts::PutOutHow::Remove }, core_vault::log::log_place());
    vault.done_or_confirmed(put_out, &people_verbs::PUT_OUT);
    let refusal = refused(vault.owner_answer(verbs::NAME, &NameArgs { contact: contact.0, reach: None }, home()));
    assert_eq!(refusal.word.as_str(), "trust.no_such_contact");
    assert_eq!(rows_of_the_pack(&mut vault), Vec::<String>::new(), "no relation with a person who is out");
}

/// Sentence 4, the relation's part: closed, reopened and ticked, the list gives the one relation at its version.
#[test]
fn close_reopen_and_tick_list_the_same_relation_once_at_its_version() {
    let mut vault = vault();
    let contact = vault.let_in("contact-b", Some(home())).person.0;
    let named = name(&mut vault, contact);
    vault.close();
    vault.reopen();
    vault.ticks(2);
    let listed: Relations = vault.owner(verbs::LIST, &(), home());
    assert_eq!(listed.relations.iter().map(|(k, r)| (k.clone(), r.version)).collect::<Vec<_>>(), vec![(named.relation, 1)]);
}

/// Sentence 6, in part: a member in the same place who is neither party is LISTED no relation and his end is
/// refused; a member elsewhere is refused at the Grant. The row stands as the person left it. (Whether the VIEW
/// withholds the row from him is not asserted: TRUST-N1.)
#[test]
fn a_member_who_is_neither_party_is_listed_none_and_his_end_is_refused() {
    let mut vault = vault();
    let contact = vault.let_in("contact-b", Some(home())).person.0;
    let member = vault.let_in("nonparty-c", Some(home()));
    let other = vault.let_in("a member elsewhere", Some(Place::whole_world(id("elsewhere"))));
    let named = name(&mut vault, contact);
    let listed: Relations = decode(&done(vault.call_signed(&member.key, verbs::LIST, &(), home()), &verbs::LIST).0);
    assert!(listed.relations.is_empty());
    let refusal = refused(vault.call_signed(&member.key, verbs::END, &RelationRef { relation: named.relation.clone() }, home()));
    assert_eq!(refusal.word.as_str(), "trust.no_such_relation");
    let refusal = refused(vault.call_signed(&other.key, verbs::LIST, &(), home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power");
    assert_eq!(relations_stored(&mut vault)[0].1.state, RelationState::Named, "the relation stands as the person left it");
}

/// The form `trust.propose` took before this run: a row key whose bytes a caller filled.
#[derive(Serialize)]
struct ProposeArgsWithARowKey {
    about: RowKey,
}

/// HIGH 3: `trust.propose` is a READ that refuses. A stale frame that carries a text is refused `trust.unreadable`
/// and a frame of ids `trust.propose_closed`, for the Owner and for an agent with the Delegate's power under the
/// shipped asking policy; no ask opens and no stored row holds the text.
#[test]
fn a_stale_propose_frame_with_a_text_is_refused_and_nothing_holds_the_text() {
    let mut vault = vault();
    const MARKER: &[u8] = b"stand-in private message marker 9e7b";
    let stale = ProposeArgsWithARowKey { about: RowKey::new(Name::new("memory.record"), MARKER.to_vec()) };
    assert_eq!(refused(vault.owner_answer(verbs::PROPOSE, &stale, home())).word.as_str(), "trust.unreadable");
    assert_eq!(refused(vault.owner_answer(verbs::PROPOSE, &ProposeById { message: id("a message") }, home())).word.as_str(), "trust.propose_closed");
    let agent = vault.let_in_agent("agent-d", None);
    vault.give(Holder::person(agent.person), Some(core_pack_api::decls::grant::roles::DELEGATE), &[], Reach::At(home()));
    assert_eq!(refused(vault.call_signed(&agent.key, verbs::PROPOSE, &stale, home())).word.as_str(), "trust.unreadable");
    assert_eq!(vault.open_asks().len(), 0, "no ask is open: a read is never held");
    assert_eq!(vault.tables_holding(MARKER), Vec::<String>::new(), "no stored row holds the text of the stale frame");
}

/// Sentence 7: a marker put into a party's own row (its label in People's row), found there; the body switched
/// off; the erase of that party's row: no stored row holds the marker, no row of the pack stands, and no row of
/// the pack names the relation's key.
fn erase_of_a_party_leaves_no_row(vault: &mut Vault, party: Id, marker: &[u8], named: &RelationAnswer) {
    assert_eq!(relations_stored(vault).iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(), vec![named.relation.clone()], "the relation stands by its key");
    assert!(!vault.tables_holding(marker).is_empty(), "the marker is in the party's own row before the erase");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_trusted_contact::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, party), core_vault::log::log_place());
    assert_eq!(rows_of_the_pack(vault), Vec::<String>::new(), "no row of the pack stands after the erase of a party");
    let ours: Vec<String> = vault.tables_holding(&named.relation.key).into_iter().filter(|t| t.starts_with("trust.")).collect();
    assert_eq!(ours, Vec::<String>::new(), "no row of the pack names the relation after the erase");
    let entity: Vec<String> = vault.tables_holding(marker).into_iter().filter(|t| t.starts_with("memory.entity") || t.starts_with("trust.")).collect();
    assert_eq!(entity, Vec::<String>::new(), "no entity row and no row of the pack holds the party's marker after the erase");
}

#[test]
fn an_erase_of_the_contact_with_the_body_switched_off_leaves_no_row_of_the_relation() {
    let mut vault = vault();
    const MARKER: &str = "contact-marker-41a7";
    let contact = vault.let_in(MARKER, Some(home())).person.0;
    let named = name(&mut vault, contact);
    erase_of_a_party_leaves_no_row(&mut vault, contact, MARKER.as_bytes(), &named);
}

#[test]
fn an_erase_of_the_person_with_the_body_switched_off_leaves_no_row_of_the_relation() {
    let mut vault = vault();
    let contact = vault.let_in("contact-b", Some(home())).person.0;
    // A member at the vault's own level, where the rows of people sit: a person who is shown the contact's row.
    let level = core_vault::log::log_place();
    const MARKER: &str = "person-marker-8c2e";
    let person = vault.let_in(MARKER, Some(level));
    let named = done_by(&mut vault, &person, verbs::NAME, &NameArgs { contact, reach: None }, level);
    erase_of_a_party_leaves_no_row(&mut vault, person.person.0, MARKER.as_bytes(), &named);
}

/// A person who is not the Owner (a member at the vault's own level, who is shown the contact's row) names, lists
/// and ends their own relation on the shipped defaults; the contact, let in elsewhere, is listed none (TRUST-N1).
#[test]
fn a_person_who_is_not_the_owner_names_lists_and_ends_their_own_relation() {
    let mut vault = vault();
    let contact = vault.let_in("contact-b", Some(home()));
    let level = core_vault::log::log_place();
    let person = vault.let_in("person-a", Some(level));
    let named = done_by(&mut vault, &person, verbs::NAME, &NameArgs { contact: contact.person.0, reach: None }, level);
    let listed: Relations = decode(&done(vault.call_signed(&person.key, verbs::LIST, &(), level), &verbs::LIST).0);
    assert_eq!(listed.relations.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>(), vec![named.relation.clone()]);
    let listed: Relations = decode(&done(vault.call_signed(&contact.key, verbs::LIST, &(), home()), &verbs::LIST).0);
    assert!(listed.relations.is_empty(), "the contact does not reach the person's place: TRUST-N1");
    let ended = done_by(&mut vault, &person, verbs::END, &RelationRef { relation: named.relation }, level);
    assert_eq!(ended.state, RelationState::Ended);
}

/// The heard kind against the REAL `egress-policy`: `egress.help` is a kind of its declaration that `trust` hears,
/// and a row in its stored form reads as this pack's copy of the form and writes back to the same bytes, for
/// either tier. (Whether the row reaches the entry that hears is C-2; a nested `egress.help.read` answers a
/// second pack no row today: EGRESS-CR-4. Neither is asserted here.)
#[test]
fn the_heard_kind_is_egress_policys_and_its_stored_form_reads_byte_for_byte() {
    use pack_egress_policy::forms::{HelpRow as TheirRow, Tier as TheirTier};
    use pack_trusted_contact::forms::HelpRow;
    let theirs = pack_egress_policy::declaration();
    assert!(theirs.kinds.iter().any(|kind| declaration().hears.contains(&kind.name)), "trust hears a kind egress-policy declares");
    for tier in [TheirTier::Concern, TheirTier::Imminent] {
        let row = TheirRow { act: id("a judged act"), rule: "a rule of the Owner's".into(), tier, person: id("person-a") };
        let bytes = postcard::to_allocvec(&row).expect("plain data");
        let ours: HelpRow = postcard::from_bytes(&bytes).expect("the stored form reads as trust's copy");
        assert_eq!(postcard::to_allocvec(&ours).expect("plain data"), bytes);
    }
}

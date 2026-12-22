//! The doors of the gate's sentences through the base host, one test per sentence part that the core lets pass
//! today; the parts it does not are NOT PASSED in `NOTES.md` with their needs.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_trusted_contact::forms::{AcceptArgs, NameArgs, Party, Relation, RelationAnswer, RelationRef, RelationState, Relations};
use pack_trusted_contact::{body, declaration, kinds, verbs};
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

/// The relations as stored, by key, read in their form (the scan closes the vault).
fn relations_stored(vault: &mut Vault) -> Vec<(RowKey, Relation)> {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table == kinds::RELATION && !row.body.is_empty());
    rows.map(|(key, row)| (key, row.read_in_form::<Relation>().expect("a stored relation"))).collect()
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
    let ended = done_by(&mut vault, &person, verbs::END, &RelationRef { person: person.person.0, contact: contact.person.0 }, level);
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

/// A vault as [`vault`], with proofs-host's calling pack installed beside: its verb `caller.call`, called by a
/// person, calls `verb` nested with the args it was handed, as that person.
fn vault_with_a_body_that_calls(verb: Name) -> Vault {
    let (caller, caller_body) = proofs_host::calling_pack::calling(verb);
    let build = Build::default().with_pack(pack_egress_policy::declaration(), pack_egress_policy::body());
    let mut vault = Vault::open(build.with_pack(declaration(), body()).with_pack(caller.clone(), caller_body));
    vault.install(&pack_egress_policy::declaration());
    vault.install(&declaration());
    vault.install(&caller);
    vault
}

/// What `who`'s call of `caller.call` answered: the word the nested trust verb was refused with.
fn refused_through_a_body<T: Serialize>(vault: &mut Vault, who: &LetIn, args: &T, place: Place) -> Option<String> {
    let called: proofs_host::calling_pack::Called = decode(&done(vault.call_signed(&who.key, proofs_host::calling_pack::CALL, args, place), &proofs_host::calling_pack::CALL).0);
    called.refused
}

/// HIGH relation.rs:44: a person agrees by their own call, never through another pack's verb. Two humans at the
/// vault's level hold every Grant needed (given by `grant.give`, the Owner's act) under "reversible work never
/// asks". Made directly, the name, the accept and the end pass; the SAME calls made by a body in that human's act
/// (`caller.call` calling the trust verb with the args it was handed) are each refused `trust.called_by_a_body`,
/// and the relation each would have changed is stored as it stood.
#[test]
fn a_name_an_accept_and_an_end_that_a_body_calls_in_a_humans_act_are_refused_and_change_no_relation() {
    let level = core_vault::log::log_place();
    for verb in [verbs::NAME, verbs::ACCEPT, verbs::END] {
        let mut vault = vault_with_a_body_that_calls(verb.clone());
        let (person, other) = (vault.let_in("person-a", Some(level)), vault.let_in("person-e", Some(level)));
        let contact = vault.let_in("contact-b", Some(level));
        for who in [&person, &other, &contact] {
            vault.give(Holder::person(who.person), None, &[verbs::ACCEPT, proofs_host::calling_pack::CALL], Reach::At(level));
        }
        vault.never_ask_for_reversible_work();
        let (direct, nested) = (RelationRef { person: person.person.0, contact: contact.person.0 }, RelationRef { person: other.person.0, contact: contact.person.0 });
        let word = if verb == verbs::NAME {
            done_by(&mut vault, &person, verbs::NAME, &NameArgs { contact: contact.person.0, reach: None }, level);
            refused_through_a_body(&mut vault, &other, &NameArgs { contact: contact.person.0, reach: None }, level)
        } else {
            done_by(&mut vault, &person, verbs::NAME, &NameArgs { contact: contact.person.0, reach: None }, level);
            done_by(&mut vault, &other, verbs::NAME, &NameArgs { contact: contact.person.0, reach: None }, level);
            if verb == verbs::ACCEPT {
                let accept = |relation| AcceptArgs { relation, version: 1, adult: true };
                assert_eq!(done_by(&mut vault, &contact, verbs::ACCEPT, &accept(direct), level).state, RelationState::Live);
                refused_through_a_body(&mut vault, &contact, &accept(nested), level)
            } else {
                assert_eq!(done_by(&mut vault, &person, verbs::END, &direct, level).state, RelationState::Ended);
                refused_through_a_body(&mut vault, &other, &nested, level)
            }
        };
        assert_eq!(word.as_deref(), Some("trust.called_by_a_body"), "{verb}");
        let nested_key = pack_trusted_contact::relation_key(nested.person, nested.contact);
        let stood = relations_stored(&mut vault).into_iter().find(|(key, _)| *key == nested_key).map(|(_, r)| (r.version, r.state));
        let expected = if verb == verbs::NAME { None } else { Some((1, RelationState::Named)) };
        assert_eq!(stood, expected, "{verb}: the relation the body's call names stands as it was");
    }
}

/// The chief's ruling of 3 Dec 2026 (no relation stands live through a put-out): `who` of a Live relation is put out
/// of the vault; the entry that hears ends it (`ended_by: PutOut`, version 1). Let back in as a Member, it is still
/// ended and the contact's accept of the old version is refused; a NEW naming and a NEW acceptance make it live.
fn put_out_and_let_back_in_ends_the_relation_until_named_and_accepted_again(out_is_the_contact: bool) {
    use core_gate::core_body::part_b::people as people_verbs;
    let mut vault = vault();
    let level = core_vault::log::log_place();
    let person = vault.let_in("person-a", Some(level));
    let contact = vault.let_in("contact-b", Some(level));
    vault.give(Holder::person(contact.person), None, &[verbs::ACCEPT], Reach::At(level));
    vault.never_ask_for_reversible_work();
    let ids = RelationRef { person: person.person.0, contact: contact.person.0 };
    done_by(&mut vault, &person, verbs::NAME, &NameArgs { contact: contact.person.0, reach: None }, level);
    assert_eq!(done_by(&mut vault, &contact, verbs::ACCEPT, &AcceptArgs { relation: ids, version: 1, adult: true }, level).state, RelationState::Live);
    vault.reopen();
    let out = if out_is_the_contact { contact.person } else { person.person };
    let put_out = vault.owner_answer(people_verbs::PUT_OUT, &people_verbs::PutOutArgs { person: out, how: core_people::acts::PutOutHow::Remove }, level);
    vault.done_or_confirmed(put_out, &people_verbs::PUT_OUT);
    assert_eq!(vault.ticks_and_refusals(8).1.len(), 0, "the entry that hears is told and refuses nothing");
    let ended = relations_stored(&mut vault);
    assert_eq!((ended[0].1.version, ended[0].1.state, ended[0].1.ended_by), (1, RelationState::Ended, Some(Party::PutOut)), "the put-out ends the relation");
    vault.reopen();
    let back = people_verbs::LetBackInArgs { person: out, role: core_pack_api::decls::grant::roles::MEMBER };
    let answer = vault.owner_answer(people_verbs::LET_BACK_IN, &back, level);
    vault.done_or_confirmed(answer, &people_verbs::LET_BACK_IN);
    assert_eq!(vault.ticks_and_refusals(8).1.len(), 0);
    assert_eq!(relations_stored(&mut vault), ended, "let back in, nothing comes back by itself");
    vault.reopen();
    if out_is_the_contact {
        // No Grant comes back with a let-back-in (landing 53): the contact is given the accept again, as at first.
        vault.give(Holder::person(contact.person), None, &[verbs::ACCEPT], Reach::At(level));
    }
    let again = vault.call_signed(&contact.key, verbs::ACCEPT, &AcceptArgs { relation: ids, version: 1, adult: true }, level);
    assert_eq!(refused(again).word, pack_trusted_contact::words::NOT_THE_NAMING_SHOWN, "the old acceptance is not revived");
    assert_eq!(done_by(&mut vault, &person, verbs::NAME, &NameArgs { contact: contact.person.0, reach: None }, level).state, RelationState::Named);
    let live = done_by(&mut vault, &contact, verbs::ACCEPT, &AcceptArgs { relation: ids, version: 2, adult: true }, level);
    assert_eq!((live.version, live.state), (2, RelationState::Live), "a new naming and a new acceptance make it live");
}

#[test]
fn a_contact_put_out_ends_the_relation_and_let_back_in_it_is_live_only_after_a_new_naming_and_acceptance() {
    put_out_and_let_back_in_ends_the_relation_until_named_and_accepted_again(true);
}

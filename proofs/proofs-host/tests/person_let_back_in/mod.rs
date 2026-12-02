//! A person who was put out is let back in by the Owner (the owner's ruling on removal), through the base host's
//! door on a rooted vault: the same identity, whose record is still the one row that holds their name, whose own
//! key proves their call again, and who comes back with the role the Owner names. An Admin's call is refused, a
//! person never in the vault is refused, and a second let-back-in changes nothing.

use crate::{a_world, vault_place};
use core_gate::core_body::part_b::people as people_verbs;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, roles};
use core_grant::Reach;
use core_people::PersonId;
use core_people::acts::PutOutHow;
use proofs_host::{Vault, Build, refused};
use people_verbs::{LET_BACK_IN, LetBackInArgs};

fn roster(vault: &mut Vault) -> Vec<PersonId> {
    let people: Vec<(PersonId, core_people::PersonKind)> = vault.owner(people_verbs::READ, &(), vault_place());
    people.into_iter().map(|(person, _)| person).collect()
}

fn proved_as(answer: CallAnswer) -> Option<Holder> {
    match answer {
        CallAnswer::Done { receipt, .. } | CallAnswer::Held { receipt, .. } => Some(receipt.actor),
        CallAnswer::Refused { receipt, .. } => receipt.map(|r| r.actor),
    }
}

#[test]
fn the_owner_lets_a_person_who_was_put_out_back_in_as_the_same_identity_and_an_admin_cannot() {
    let mut vault = Vault::open(Build::default());
    let dana = vault.let_in("Dana", Some(a_world()));
    let admin = vault.let_in("Adam", None);
    vault.give(Holder::person(admin.person), Some(roles::ADMIN), &[], Reach::Vault);
    let put_out = vault.owner_answer(people_verbs::PUT_OUT, &people_verbs::PutOutArgs { person: dana.person, how: PutOutHow::Remove }, vault_place());
    vault.done_or_confirmed(put_out, &people_verbs::PUT_OUT);
    assert!(!roster(&mut vault).contains(&dana.person), "she is out");
    assert_ne!(proved_as(vault.call_as(&dana.key, people_verbs::READ, &(), vault_place())), Some(Holder::person(dana.person)), "out, her key proves nobody");
    let rows_with_her_name = vault.tables_holding(b"Dana");
    assert!(!rows_with_her_name.is_empty(), "her record stays while she is out");
    vault.reopen();

    // An Admin holds the power to add and to remove people, and no owner key: refused, and she stays out.
    let back = LetBackInArgs { person: dana.person, role: roles::MEMBER };
    let by_admin = vault.call_signed(&admin.key, LET_BACK_IN, &back, vault_place());
    assert!(!matches!(by_admin, CallAnswer::Done { .. }), "an Admin's let-back-in: {by_admin:?}");
    let _ = vault.confirm_every_open_ask();
    assert!(!roster(&mut vault).contains(&dana.person), "an Admin does not let her back in");

    // The Owner lets her back in, as a Member.
    let by_owner = vault.owner_answer(LET_BACK_IN, &back, vault_place());
    vault.done_or_confirmed(by_owner, &LET_BACK_IN);
    assert!(roster(&mut vault).contains(&dana.person), "she is in again, the same person");
    assert_eq!(vault.tables_holding(b"Dana"), rows_with_her_name, "the same record, no second one");
    vault.reopen();
    assert_eq!(proved_as(vault.call_as(&dana.key, people_verbs::READ, &(), vault_place())), Some(Holder::person(dana.person)), "her own key proves her call again");

    // A second let-back-in changes nothing; a person never in the vault is refused.
    let again = refused(vault.owner_answer(LET_BACK_IN, &back, vault_place()));
    assert_eq!(again.word, core_people::words::ALREADY_ON_ROSTER, "{again}");
    let stranger = PersonId(Id::of(Purpose::new("proofs.host_test"), &[b"never in this vault"]));
    let never = refused(vault.owner_answer(LET_BACK_IN, &LetBackInArgs { person: stranger, role: roles::MEMBER }, vault_place()));
    assert_eq!(never.word, core_people::words::PERSON_UNKNOWN, "{never}");
    vault.reopen();
    assert!(roster(&mut vault).contains(&dana.person), "she is in after a close and an open");
}

/// The owner's ruling on the lock-out guard, through the door: the last Owner's put-out is refused, and the refusal
/// points to deleting the vault instead.
#[test]
fn the_last_owners_put_out_is_refused_at_the_door_with_the_way_to_delete_the_vault() {
    let mut vault = Vault::open(Build::default());
    let owner = vault.owner_person();
    let leave = vault.owner_answer(people_verbs::PUT_OUT, &people_verbs::PutOutArgs { person: owner, how: PutOutHow::Leave }, vault_place());
    let refusal = refused(leave);
    assert!(refusal.why.contains(core_people::start::LOCK_OUT_WAY), "{refusal}");
    assert!(roster(&mut vault).contains(&owner), "the Owner stays in");
}

/// The Grants a person holds that Grant's fold calls Standing, as the Owner reads them through `grant.show`.
fn standing_grants_of(vault: &mut Vault, person: PersonId) -> Vec<core_grant::Grant> {
    use core_gate::core_body::part_b::grant as grant_verbs;
    let shown: grant_verbs::Shown = vault.owner(grant_verbs::SHOW, &(), vault_place());
    shown.grants.into_iter().filter(|(g, s)| g.holder == Holder::person(person) && *s == core_grant::GrantState::Standing).map(|(g, _)| g).collect()
}

/// The two HIGH lines of the second reading of c-people-4, through the door: give, put out, let back in; the Grant
/// given before the put-out stays ended, she holds the role the Owner gives back and nothing of before, after a close
/// and an open too. (The give the fold meets BEFORE a put-out that names no take-back of it: core-gate-read's fold test
/// `a_grant_the_fold_met_before_a_put_out_is_ended_by_it_and_a_let_back_in_revives_none`.)
#[test]
fn a_grant_given_before_the_put_out_stays_ended_after_the_let_back_in() {
    use core_pack_api::decls::grant::powers;
    let mut vault = Vault::open(Build::default());
    let dana = vault.let_in("Dana", None);
    vault.give(Holder::person(dana.person), None, &[powers::READ], Reach::Vault);
    assert_eq!(standing_grants_of(&mut vault, dana.person).len(), 1, "the read stands");
    let put_out = vault.owner_answer(people_verbs::PUT_OUT, &people_verbs::PutOutArgs { person: dana.person, how: PutOutHow::Remove }, vault_place());
    vault.done_or_confirmed(put_out, &people_verbs::PUT_OUT);
    assert!(standing_grants_of(&mut vault, dana.person).is_empty(), "every Grant of hers ended with the put-out");
    let by_owner = vault.owner_answer(LET_BACK_IN, &LetBackInArgs { person: dana.person, role: roles::MEMBER }, vault_place());
    vault.done_or_confirmed(by_owner, &LET_BACK_IN);
    let held = standing_grants_of(&mut vault, dana.person);
    assert_eq!(held.iter().map(|g| (g.role.clone(), g.powers.len())).collect::<Vec<_>>(), vec![(Some(roles::MEMBER), 0)], "the Member role alone: {held:?}");
    vault.reopen();
    assert_eq!(standing_grants_of(&mut vault, dana.person).len(), 1, "after a close and an open too");
}

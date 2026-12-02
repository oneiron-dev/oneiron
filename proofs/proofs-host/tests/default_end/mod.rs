//! The end a give leaves to the vault (the design's chapter on handing someone access, row S19), through the base
//! host's door on a rooted vault: with `grant.person_access_ends_after_ms` set, a giver who is no Owner gives a role
//! with the vault's default end capped at the end of the Grant they stand under, and a person let back in gets the
//! vault's end as any give to a person does.

use crate::vault_place;
use core_gate::core_body::part_b::grant::{GIVE_ROLE, RoleArgs, Shown};
use core_gate::core_body::part_b::people as people_verbs;
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, keys, roles};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_people::acts::PutOutHow;
use proofs_host::{Build, Vault};

const DAY_MS: u64 = core_pack_api::decls::schedule::DAY_MS;
const SHOW: Name = Name::new("grant.show");

fn set_person_end(vault: &mut Vault, days: u64) {
    let set = vault.set(None, keys::PERSON_ACCESS_ENDS_AFTER_MS, Value::Int((days * DAY_MS) as i64));
    vault.done_or_confirmed(set, &Name::new("setting.set"));
}

/// The ends of the Grants `person` holds, as the Owner reads them.
fn ends_of(vault: &mut Vault, person: core_people::PersonId) -> Vec<Option<Moment>> {
    let shown: Shown = vault.owner(SHOW, &(), vault_place());
    shown.grants.iter().filter(|(g, _)| g.holder == Holder::person(person)).map(|(g, _)| g.kind.ends()).collect()
}

/// An Admin on a 30-day Grant gives a role on day 10 with no end of their own;
/// the give is not refused, and the role ends with the Admin's Grant, not 30 days after the give.
#[test]
fn a_giver_who_is_no_owner_gives_a_role_whose_default_end_is_capped_at_their_own() {
    let mut vault = Vault::open(Build::default());
    let (adam, ben) = (vault.let_in("Adam", None), vault.let_in("Ben", None));
    set_person_end(&mut vault, 30);
    let admin_ends = Moment(vault.now() + 30 * DAY_MS);
    vault.give(Holder::person(adam.person), Some(roles::ADMIN), &[], Reach::Vault);
    vault.tick_after(10 * DAY_MS);
    let given = vault.call_signed(&adam.key, GIVE_ROLE, &RoleArgs { holder: Holder::person(ben.person), role: roles::MEMBER, reach: Reach::Vault }, vault_place());
    vault.done_or_confirmed(given, &GIVE_ROLE);
    let ends = ends_of(&mut vault, ben.person);
    assert_eq!(ends.len(), 1, "{ends:?}");
    let end = ends[0].expect("the role ends");
    assert!(end <= Moment(admin_ends.0 + DAY_MS) && end > Moment(vault.now()), "capped at the Admin's end: {end:?} against {admin_ends:?}");
}

/// MED 18 of the second reading of c-gate-12b: the same Admin after the Owner cleared the vault's end again. The
/// role left to the vault has no end of its own now; the give is still not refused, and the role ends with the
/// Admin's Grant.
#[test]
fn a_giver_who_is_no_owner_gives_a_role_capped_at_their_own_end_when_the_vault_sets_no_end() {
    let mut vault = Vault::open(Build::default());
    let (adam, ben) = (vault.let_in("Adam", None), vault.let_in("Ben", None));
    set_person_end(&mut vault, 30);
    let admin_ends = Moment(vault.now() + 30 * DAY_MS);
    vault.give(Holder::person(adam.person), Some(roles::ADMIN), &[], Reach::Vault);
    let cleared = vault.set(None, keys::PERSON_ACCESS_ENDS_AFTER_MS, Value::Absent);
    vault.done_or_confirmed(cleared, &Name::new("setting.set"));
    vault.tick_after(10 * DAY_MS);
    let given = vault.call_signed(&adam.key, GIVE_ROLE, &RoleArgs { holder: Holder::person(ben.person), role: roles::MEMBER, reach: Reach::Vault }, vault_place());
    vault.done_or_confirmed(given, &GIVE_ROLE);
    let ends = ends_of(&mut vault, ben.person);
    assert_eq!(ends.len(), 1, "{ends:?}");
    let end = ends[0].expect("the role ends with the Admin's Grant");
    assert!(end <= Moment(admin_ends.0 + DAY_MS) && end > Moment(vault.now()), "capped at the Admin's end: {end:?} against {admin_ends:?}");
}

/// With `grant.person_access_ends_after_ms` set, the Grant a let-back-in gives
/// has the vault's end for a person, as a `grant.give` to that person would.
#[test]
fn a_person_let_back_in_gets_the_vaults_end_for_a_person() {
    let mut vault = Vault::open(Build::default());
    let dana = vault.let_in("Dana", None);
    set_person_end(&mut vault, 30);
    let out = vault.owner_answer(people_verbs::PUT_OUT, &people_verbs::PutOutArgs { person: dana.person, how: PutOutHow::Remove }, vault_place());
    vault.done_or_confirmed(out, &people_verbs::PUT_OUT);
    let back = vault.owner_answer(people_verbs::LET_BACK_IN, &people_verbs::LetBackInArgs { person: dana.person, role: roles::MEMBER }, vault_place());
    vault.done_or_confirmed(back, &people_verbs::LET_BACK_IN);
    let ends = ends_of(&mut vault, dana.person);
    let now = vault.now();
    assert!(!ends.is_empty() && ends.iter().all(|e| e.is_some_and(|e| e.0 > now && e.0 <= now + 30 * DAY_MS)), "{ends:?}");
    vault.tick_after(30 * DAY_MS);
    let after = vault.call_as(&dana.key, SHOW, &(), vault_place());
    assert!(matches!(after, CallAnswer::Refused { .. }), "the end binds: {after:?}");
}

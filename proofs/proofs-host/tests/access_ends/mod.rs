//! How long a Grant lasts, through the Gate's door on a rooted vault (the design's chapter on handing someone
//! access, row S19 of the re-check): a Delegate's end is the one its giver writes, with no ceiling of the core's,
//! and that end binds; a Delegate may have no end; a person's ordinary Grant may carry an end, and it binds.

use crate::vault_place;
use core_gate::types::CallAnswer;
use core_grant::fold::Give;
use core_grant::{EndChoice, GrantKind, Reach};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::rows::scope::Moment;
use proofs_host::{Build, Vault};
use std::collections::BTreeSet;

const DAY_MS: u64 = core_pack_api::decls::schedule::DAY_MS;
const GIVE: Name = Name::new("grant.give");
const SHOW: Name = Name::new("grant.show");

/// The Owner gives a person a Delegate's Grant of `read` that ends 200 days on, past what the core once capped at
/// 90: it is given, the person reads under it until the end the Owner wrote, and from that end on they are refused.
#[test]
fn a_delegates_end_is_the_one_its_giver_writes_and_it_binds() {
    let mut vault = Vault::open(Build::default());
    let ben = vault.let_in("Ben", None);
    let ends = Moment(vault.now() + 200 * DAY_MS);
    let give = Give::new(Holder::person(ben.person), None, BTreeSet::from([powers::READ]), Reach::Vault, GrantKind::Delegate { ends });
    let answer = vault.owner_answer(GIVE, &give, vault_place());
    vault.done_or_confirmed(answer, &GIVE);
    let read = vault.call_as(&ben.key, SHOW, &(), vault_place());
    assert!(matches!(read, CallAnswer::Done { .. }), "the Delegate reads under the Grant before its end: {read:?}");
    vault.tick_after(ends.0 - vault.now());
    let after = vault.call_as(&ben.key, SHOW, &(), vault_place());
    assert!(matches!(after, CallAnswer::Refused { .. }), "the end the giver wrote binds: {after:?}");
}

/// The door of a build that declares Grant's three access Settings: each passes the rules every declared key
/// meets, so the Gate can put them in force with the rest of Grant's part.
#[test]
fn the_access_keys_meet_the_rules_of_a_declared_key() {
    use core_setting::KeyDeclRules;
    for key in core_grant::access::setting_keys() {
        key.check().unwrap_or_else(|refusal| panic!("{}: {refusal:?}", key.name));
    }
}

/// The door of `grant.give` for a Delegate whose giver writes no end (S19-DELEGATE, "a default you can switch off"):
/// it is given, and ten years on the person still reads under it.
#[test]
fn a_delegate_given_with_no_end_stands_until_it_is_taken_back() {
    let mut vault = Vault::open(Build::default());
    let ben = vault.let_in("Ben", None);
    let kind = GrantKind::DelegateEnding { end: EndChoice::Never };
    let give = Give::new(Holder::person(ben.person), None, BTreeSet::from([powers::READ]), Reach::Vault, kind);
    let answer = vault.owner_answer(GIVE, &give, vault_place());
    vault.done_or_confirmed(answer, &GIVE);
    vault.tick_after(3_650 * DAY_MS);
    let read = vault.call_as(&ben.key, SHOW, &(), vault_place());
    assert!(matches!(read, CallAnswer::Done { .. }), "a Delegate with no end still reads: {read:?}");
}

/// The door of `grant.give` for an ordinary Grant to a person with an end its giver wrote (S19-PERSON): the person
/// reads under it until that end and is refused from it on.
#[test]
fn a_persons_ordinary_grant_with_an_end_binds_at_that_end() {
    let mut vault = Vault::open(Build::default());
    let ben = vault.let_in("Ben", None);
    let ends = Moment(vault.now() + 30 * DAY_MS);
    let kind = GrantKind::OrdinaryEnding { end: EndChoice::At(ends) };
    let give = Give::new(Holder::person(ben.person), None, BTreeSet::from([powers::READ]), Reach::Vault, kind);
    let answer = vault.owner_answer(GIVE, &give, vault_place());
    vault.done_or_confirmed(answer, &GIVE);
    let read = vault.call_as(&ben.key, SHOW, &(), vault_place());
    assert!(matches!(read, CallAnswer::Done { .. }), "the person reads before the end: {read:?}");
    vault.tick_after(ends.0 - vault.now());
    let after = vault.call_as(&ben.key, SHOW, &(), vault_place());
    assert!(matches!(after, CallAnswer::Refused { .. }), "the end the giver wrote binds: {after:?}");
}

/// Hunk 8 of Grant's GATE-LINES (S19-PERSON and S19-DELEGATE), through the door: the end a give leaves to the vault
/// is written at the give from the Setting in force. With `grant.person_access_ends_after_ms` set to 30 days a
/// person's ordinary Grant reads on day 29 and is refused on day 30; a Delegate whose end is left to the vault ends
/// at the default 90 days.
#[test]
fn the_end_a_give_leaves_to_the_vault_is_the_setting_in_force_at_the_give() {
    use core_pack_api::decls::setting::Value;
    let mut vault = Vault::open(Build::default());
    let (ben, dana) = (vault.let_in("Ben", None), vault.let_in("Dana", None));
    let set = vault.set(None, core_pack_api::decls::grant::keys::PERSON_ACCESS_ENDS_AFTER_MS, Value::Int((30 * DAY_MS) as i64));
    vault.done_or_confirmed(set, &Name::new("setting.set"));
    let reads = |vault: &mut Vault, who: &proofs_host::LetIn| matches!(vault.call_as(&who.key, SHOW, &(), vault_place()), CallAnswer::Done { .. });
    let ordinary = Give::new(Holder::person(ben.person), None, BTreeSet::from([powers::READ]), Reach::Vault, GrantKind::Ordinary);
    let delegate = Give::new(Holder::person(dana.person), None, BTreeSet::from([powers::READ]), Reach::Vault, GrantKind::DelegateEnding { end: EndChoice::Default });
    for give in [ordinary, delegate] {
        let answer = vault.owner_answer(GIVE, &give, vault_place());
        vault.done_or_confirmed(answer, &GIVE);
    }
    vault.tick_after(29 * DAY_MS);
    assert!(reads(&mut vault, &ben) && reads(&mut vault, &dana), "both read on day 29");
    vault.tick_after(DAY_MS);
    assert!(!reads(&mut vault, &ben), "the person's Grant ends at the 30 days in force at the give");
    assert!(reads(&mut vault, &dana), "the Delegate's runs on");
    vault.tick_after(60 * DAY_MS);
    assert!(!reads(&mut vault, &dana), "the Delegate's ends at the default 90 days");
}

/// MED 9 of the second reading of c-grant-2, through the door: a widening keeps the end of the Grant it widens. Ben's
/// read was given before `grant.person_access_ends_after_ms` was set, with no end; once the key says 30 days, the
/// Owner widens it with `memory.write`, and on day 31 Ben still reads under it.
#[test]
fn a_widening_keeps_the_end_of_the_grant_it_widens() {
    use core_pack_api::decls::setting::Value;
    let mut vault = Vault::open(Build::default());
    let ben = vault.let_in("Ben", None);
    let read = Give::new(Holder::person(ben.person), None, BTreeSet::from([powers::READ]), Reach::Vault, GrantKind::Ordinary);
    let answer = vault.owner_answer(GIVE, &read, vault_place());
    vault.done_or_confirmed(answer, &GIVE);
    let set = vault.set(None, core_pack_api::decls::grant::keys::PERSON_ACCESS_ENDS_AFTER_MS, Value::Int((30 * DAY_MS) as i64));
    vault.done_or_confirmed(set, &Name::new("setting.set"));
    let shown: core_gate::core_body::part_b::grant::Shown = vault.owner(SHOW, &(), vault_place());
    let old = shown.grants.iter().find(|(g, _)| g.holder == Holder::person(ben.person)).map(|(g, _)| g.id).expect("Ben's read");
    let wider = Give { widens: Some(old), ..Give::new(Holder::person(ben.person), None, BTreeSet::from([powers::READ, powers::WORK]), Reach::Vault, GrantKind::Ordinary) };
    let answer = vault.owner_answer(GIVE, &wider, vault_place());
    vault.done_or_confirmed(answer, &GIVE);
    vault.tick_after(31 * DAY_MS);
    let after = vault.call_as(&ben.key, SHOW, &(), vault_place());
    assert!(matches!(after, CallAnswer::Done { .. }), "the widened Grant keeps no end: {after:?}");
}

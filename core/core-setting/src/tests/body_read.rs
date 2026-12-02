//! The reads a body asks of the core beside the values handed with its act (needs TAG-N4, SHARE-PERSON-KEY, AV-3,
//! C-4 and OPS-MARK-READ of the fan-out): what each gives, and what stays refused.

use super::*;
use core_base::register::Refusal;

fn whole() -> Place {
    Place::whole_world(id("world"))
}
fn in_project(p: &str) -> Place {
    Place { project: Axis::One(id(p)), ..whole() }
}
fn refused<T: std::fmt::Debug>(read: Result<T, Refusal>) -> Name {
    read.expect_err("the read is refused").word
}

/// The door: `CoreCalls::setting_at`. The promise (TAG-N4): an act judged at the vault's level reads the value in
/// force at a project it names, and an act judged at a project reads a project that descends from it. Refused: a
/// key of another pack; a place outside the judged place (a project apart, the place above, another world, a chain
/// of another project).
#[test]
fn a_body_reads_its_packs_key_at_a_named_place_inside_the_judged_place_and_at_no_other() {
    let (store, mut w, keys) = opened();
    set_now(&store, &mut w, &keys, &SWITCH, project("p"), Value::Bool(false));
    set_now(&store, &mut w, &keys, &CAP, project("child"), Value::Int(3));
    set_now(&store, &mut w, &keys, &CAP, project("p"), Value::Int(5));
    let view = store.snapshot();
    let ask = |key: &Name, judged: &Place, place: &Place, links: &[(u32, &str)]| value_at_place(&view, &keys, &CORE, key, judged, place, &at(links)).map(|v| v.value);
    assert_eq!(ask(&SWITCH, &whole(), &in_project("p"), &[(0, "p")]), Ok(Value::Bool(false)), "the project switched off under a vault that is on");
    assert_eq!(ask(&SWITCH, &whole(), &in_project("q"), &[(0, "q")]), Ok(Value::Bool(true)));
    assert_eq!(ask(&SWITCH, &whole(), &whole(), &[]).map_err(|r| r.word), Err(words::OUTSIDE_THE_JUDGED_PLACE), "a chain that is not the place's own");
    assert_eq!(value_at_place(&view, &keys, &CORE, &SWITCH, &whole(), &whole(), &ReadAt { chain: ParentChain::alone(whole()), ..ReadAt::vault() }).map(|v| v.value), Ok(Value::Bool(true)), "the judged place itself");
    // Judged at a project: its own descendants, with the bounds of the line of parents.
    assert_eq!(ask(&CAP, &in_project("p"), &in_project("child"), &[(0, "child"), (1, "p")]), Ok(Value::Int(3)));
    assert_eq!(ask(&CAP, &in_project("p"), &in_project("p"), &[(0, "p")]), Ok(Value::Int(5)));
    // What stays refused.
    assert_eq!(refused(value_at_place(&view, &keys, &CORE, &ROLES, &whole(), &whole(), &ReadAt { chain: ParentChain::alone(whole()), ..ReadAt::vault() })), words::UNKNOWN_KEY, "a key of another pack");
    assert_eq!(refused(ask(&CAP, &in_project("p"), &in_project("q"), &[(0, "q")])), words::OUTSIDE_THE_JUDGED_PLACE, "a project apart");
    assert_eq!(refused(ask(&CAP, &in_project("child"), &in_project("p"), &[(0, "p")])), words::OUTSIDE_THE_JUDGED_PLACE, "the parent of the judged project");
    assert_eq!(refused(value_at_place(&view, &keys, &CORE, &CAP, &in_project("p"), &whole(), &ReadAt { chain: ParentChain::alone(whole()), ..ReadAt::vault() })), words::OUTSIDE_THE_JUDGED_PLACE, "the vault's level from a project");
    assert_eq!(refused(ask(&CAP, &in_project("p"), &in_project("q"), &[(0, "p")])), words::OUTSIDE_THE_JUDGED_PLACE, "a chain of another project than the place named");
    let elsewhere = Place { project: Axis::One(id("p")), ..Place::whole_world(id("another world")) };
    assert_eq!(refused(ask(&CAP, &whole(), &elsewhere, &[(0, "p")])), words::OUTSIDE_THE_JUDGED_PLACE, "another world");
}

/// The door: `CoreCalls::setting_of_person`. The promise (SHARE-PERSON-KEY): the pack's own job reads each person's
/// value of a key of its own kept at a person's place. Refused: a key of another pack; a key that keeps no value at
/// a person's place; and, for an act by hand, the value of a person who is neither its actor nor the one it is for.
#[test]
fn a_packs_own_job_reads_one_persons_value_and_an_act_by_hand_only_its_own() {
    let (store, mut w, keys) = opened();
    set_now(&store, &mut w, &keys, &SWITCH, SettingPlace::Person(id("ana")), Value::Bool(false));
    let view = store.snapshot();
    let ask = |key: &Name, person: &str, reader: PersonReader| value_of_person(&view, &keys, &CORE, key, id(person), reader, &ReadAt::vault()).map(|v| (v.value, v.source));
    let by = |actor: &str, for_whom: &str| PersonReader::ByHand { actor: id(actor), for_whom: id(for_whom) };
    assert_eq!(ask(&SWITCH, "ana", PersonReader::PacksOwnAct), Ok((Value::Bool(false), Source::Row(SettingPlace::Person(id("ana"))))));
    assert_eq!(ask(&SWITCH, "bob", PersonReader::PacksOwnAct), Ok((Value::Bool(true), Source::Default)), "a person who set nothing reads the vault's");
    assert_eq!(ask(&SWITCH, "ana", by("ana", "ana")).map(|v| v.0), Ok(Value::Bool(false)), "a person reads their own");
    assert_eq!(ask(&SWITCH, "ana", by("an agent", "ana")).map(|v| v.0), Ok(Value::Bool(false)), "an act made for a person reads theirs");
    // What stays refused.
    assert_eq!(refused(ask(&SWITCH, "ana", by("bob", "bob"))), words::ANOTHER_PERSONS_VALUE, "an act of another person");
    assert_eq!(refused(ask(&ROLES, "ana", PersonReader::PacksOwnAct)), words::UNKNOWN_KEY, "a key of another pack, also for the pack's own job");
    assert_eq!(refused(ask(&MODEL, "ana", PersonReader::PacksOwnAct)), words::PLACE_NOT_ADMITTED, "a key kept at no person's place");
}

/// The door: `CoreCalls::setting_origin`. The promise (AV-3, C-4, OPS-MARK-READ): beside the value in force a body
/// reads the signed acts that set it, by the row that decided, and the key's mark in force. No act is named where
/// none decided (the accepted default); two acts made apart are both named. Refused: a key of another pack.
#[test]
fn a_body_reads_the_signed_acts_that_set_a_value_in_force_and_the_keys_mark() {
    let (store, mut w, keys) = marked();
    let mut part = SettingPart::new();
    let ana = SettingPlace::Person(id("ana"));
    let ana_proofs = ActProofs { decider: Some(Actor::Person(id("ana"))), power_live: false, doubt: Doubt::None, kin: Kin::default() };
    fold(&mut part, &act("the Owner sets the cap", vec![SlotWrite::set(CAP, SettingPlace::Vault, &Value::Int(4), vec![])]), &owner_proofs(), &keys).unwrap();
    fold(&mut part, &act("ana narrows her own", vec![SlotWrite::set(CAP, ana, &Value::Int(1), vec![])]), &ana_proofs, &keys).unwrap();
    fold(&mut part, &act("the wait, on one machine", vec![SlotWrite::set(WAIT, SettingPlace::Vault, &Value::Int(90), vec![])]), &owner_proofs(), &keys).unwrap();
    fold(&mut part, &act("the wait, on another", vec![SlotWrite::set(WAIT, SettingPlace::Vault, &Value::Int(120), vec![])]), &owner_proofs(), &keys).unwrap();
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "the fold's step");
    // The Owner's signed move of a mark, folded by the one fold rule.
    let (proofs, none_before, no_rows) = (owner_proofs(), BTreeSet::new(), std::collections::BTreeMap::new());
    let handed = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner: true, owner_grants: &[], ancestors: &none_before, rows: &no_rows, rootings_batch: false };
    core_rows::act::FoldRule::fold_act(&SettingFold, &mut part, &parts("the Owner marks the switch risky", ACT_MOVE_MARK, MarkMove { key: SWITCH, to: SetBy::Risky }.encode()), &handed).unwrap();
    apply(&mut w, projection(&store.snapshot(), &part, &keys), "the mark's row");
    let view = store.snapshot();
    let ask = |key: &Name, at: &ReadAt| value_with_origin(&view, &part, &keys, &CORE, key, at, true).map(|o| (o.in_force.value, o.mark, o.acts));
    assert_eq!(ask(&CAP, &ReadAt::vault()), Ok((Value::Int(4), SetBy::Normal, vec![id("the Owner sets the cap")])));
    assert_eq!(ask(&CAP, &ReadAt { person: Some(id("ana")), ..ReadAt::vault() }), Ok((Value::Int(1), SetBy::Normal, vec![id("ana narrows her own")])), "the narrower row decided: its act is named");
    assert_eq!(ask(&SWITCH, &ReadAt::vault()), Ok((Value::Bool(true), SetBy::Risky, vec![])), "the default decided: no act; the mark as the Owner moved it");
    assert_eq!(ask(&GUARD, &ReadAt::vault()).map(|o| o.1), Ok(SetBy::Risky), "the declared mark");
    let (_, _, both) = ask(&WAIT, &ReadAt::vault()).unwrap();
    assert_eq!(both.iter().collect::<BTreeSet<_>>(), [id("the wait, on one machine"), id("the wait, on another")].iter().collect(), "two acts made apart are both named");
    assert_eq!(refused(ask(&ROLES, &ReadAt::vault())), words::UNKNOWN_KEY, "a key of another pack");
    // With no root the rows are the state: the stored mark, and no act is named.
    apply(&mut w, move_mark(&store.snapshot(), &keys, &CAP, SetBy::Risky, &owner()).unwrap(), "a mark's row with no move behind it");
    let unrooted = value_with_origin(&store.snapshot(), &part, &keys, &CORE, &CAP, &ReadAt::vault(), false).unwrap();
    assert_eq!((unrooted.in_force.value, unrooted.mark, unrooted.acts), (Value::Int(4), SetBy::Risky, vec![]));
    assert_eq!(value_with_origin(&store.snapshot(), &part, &keys, &CORE, &CAP, &ReadAt::vault(), true).unwrap().mark, SetBy::Normal, "rooted: a row no move backs is nobody's word");
}

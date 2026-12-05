//! How long access lasts when nobody writes an end (the owner's ruling on handing someone access, the re-check's
//! row S19): an app or agent unused past the Setting is paused and says how it is resumed, a person is not, and
//! each default is a Setting the Owner changes.

use super::*;
use crate::access::{end_at_give, last_use_of, last_use_row, paused, setting_keys};
use core_decls::grant::{AGENT_ACCESS_PAUSES_AFTER_UNUSED_DEFAULT_MS, DELEGATE_ENDS_AFTER_DEFAULT_MS, EndChoice, SHARE_LINK_LASTS_DEFAULT_MS, keys};
use core_decls::setting::SetBy;

const DAY: u64 = core_decls::schedule::DAY_MS;

/// The door of the pause, with the last-use row written by hand where the Gate would write it at each use: an
/// agent's Grant unused for six months is refused with `grant.paused`, which names the Owner's resume and the
/// Setting; a day short of it, it stands; a person's Grant is not paused; the absent value switches the pause off.
#[test]
fn an_agents_grant_unused_six_months_is_paused_and_a_persons_is_not() {
    let mut v = Log::new(&["alice", "bob"]);
    v.admit("helper", PersonKind::Agent);
    let (bob, helper) = (v.holder("bob"), v.holder("helper"));
    let of = |act: &SignedAct| GrantId::of(&[&act.id().0.to_stored()]);
    let root = v.root;
    let (to_bob, to_helper) = (v.give("alice", bob, None, &[powers::READ], vec![root]), v.give("alice", helper, None, &[powers::READ], vec![root]));
    let (bob_grant, helper_grant) = (of(&to_bob), of(&to_helper));
    let (store, mut write) = Store::open_in_memory();
    let used = Moment(1_000);
    apply(&mut write, Batch::new().put(last_use_row(bob_grant, used, &vault_place())).put(last_use_row(helper_grant, used, &vault_place())));
    let view = store.snapshot();
    assert_eq!(last_use_of(&view, &helper_grant), Some(used), "the row reads back");
    let six_months = Value::Int(AGENT_ACCESS_PAUSES_AFTER_UNUSED_DEFAULT_MS);
    let grant = |id: &GrantId| v.part.grant(id).expect("given").0.clone();
    let at = |days: u64| Moment(used.0 + days * DAY);
    assert!(paused(&grant(&helper_grant), last_use_of(&view, &helper_grant), &six_months, &v.people, at(182)).is_ok());
    let refusal = paused(&grant(&helper_grant), last_use_of(&view, &helper_grant), &six_months, &v.people, at(183)).unwrap_err();
    assert_eq!(refusal.word, words::PAUSED);
    assert!(refusal.why.contains("paused") && refusal.why.contains("Owner resumes") && refusal.why.contains(keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS.as_str()), "{}", refusal.why);
    assert!(paused(&grant(&bob_grant), last_use_of(&view, &bob_grant), &six_months, &v.people, at(10_000)).is_ok(), "a person is not paused");
    assert!(paused(&grant(&helper_grant), last_use_of(&view, &helper_grant), &Value::Absent, &v.people, at(10_000)).is_ok(), "absent: no pause");
}

/// The door of the defaults: each of the three keys is declared once, risky (the Owner changes it), with the
/// owner's defaults: no end for a person, a pause after six months unused for an app or agent, seven days for a
/// one-off share link.
#[test]
fn access_defaults_are_risky_settings_with_the_owners_defaults() {
    let decls = setting_keys();
    let of = |name: &core_base::register::Name| decls.iter().find(|k| k.name == *name).expect("declared");
    assert_eq!(decls.len(), 4);
    assert!(decls.iter().all(|k| k.set_by == SetBy::Risky));
    assert_eq!(of(&keys::PERSON_ACCESS_ENDS_AFTER_MS).default, Value::Absent);
    assert_eq!(of(&keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS).default, Value::Int(183 * DAY as i64));
    assert_eq!(of(&keys::SHARE_LINK_LASTS_MS).default, Value::Int(SHARE_LINK_LASTS_DEFAULT_MS));
    assert_eq!(SHARE_LINK_LASTS_DEFAULT_MS, 7 * DAY as i64);
    assert_eq!(of(&keys::DELEGATE_ENDS_AFTER_MS).default, Value::Int(DELEGATE_ENDS_AFTER_DEFAULT_MS));
    assert_eq!(DELEGATE_ENDS_AFTER_DEFAULT_MS, 90 * DAY as i64);
}

/// The promise of S19 at the give: with `grant.person_access_ends_after_ms` set, an ordinary Grant to a person whose
/// giver wrote no end takes that end; absent, it keeps none; a giver's own end or `Never` stays, and a pack or a
/// machine takes no person's default. A Delegate takes `grant.delegate_ends_after_ms` when its giver leaves the end
/// to it, none when that key is absent, and stays one hop either way.
#[test]
fn an_end_left_to_the_vault_is_written_at_the_give_and_a_givers_own_end_or_none_stays() {
    let now = Moment(1_000);
    let (person, pack) = (Holder::person(id("ben")), Holder::pack(id("a pack")));
    let (thirty, absent, ninety) = (Value::Int(30 * DAY as i64), Value::Absent, Value::Int(DELEGATE_ENDS_AFTER_DEFAULT_MS));
    let at = |days: u64| EndChoice::At(Moment(now.0 + days * DAY));
    let ordinary = |end| GrantKind::OrdinaryEnding { end };
    let delegate = |end| GrantKind::DelegateEnding { end };
    assert_eq!(end_at_give(GrantKind::Ordinary, &person, &thirty, &ninety, now), ordinary(at(30)));
    assert_eq!(end_at_give(GrantKind::Ordinary, &person, &absent, &ninety, now), GrantKind::Ordinary, "absent: no end, as GR-7");
    assert_eq!(end_at_give(ordinary(EndChoice::Default), &person, &absent, &ninety, now), ordinary(EndChoice::Never));
    assert_eq!(end_at_give(ordinary(at(400)), &person, &thirty, &ninety, now), ordinary(at(400)), "the giver's own end");
    assert_eq!(end_at_give(ordinary(EndChoice::Never), &person, &thirty, &ninety, now), ordinary(EndChoice::Never), "the giver's none");
    assert_eq!(end_at_give(GrantKind::Ordinary, &pack, &thirty, &ninety, now), GrantKind::Ordinary, "a pack is not a person");
    assert_eq!(end_at_give(delegate(EndChoice::Default), &person, &absent, &ninety, now), delegate(at(90)));
    assert_eq!(end_at_give(delegate(EndChoice::Default), &person, &absent, &absent, now), delegate(EndChoice::Never));
    assert_eq!(end_at_give(delegate(EndChoice::Never), &person, &absent, &ninety, now), delegate(EndChoice::Never));
    assert_eq!(ordinary(at(30)).ends(), Some(Moment(now.0 + 30 * DAY)));
    assert_eq!(delegate(EndChoice::Never).ends(), None);
    assert!(delegate(EndChoice::Never).is_delegate() && !delegate(EndChoice::Never).may_pass_on(), "a Delegate stays one hop");
    assert!(ordinary(at(30)).may_pass_on());
}

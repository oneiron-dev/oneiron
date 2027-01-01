use super::*;
use crate::access::{end_at_give, last_use_of, last_use_row, paused, setting_keys};
use core_decls::grant::{EndChoice, SHARE_LINK_LASTS_DEFAULT_MS, keys};
use core_decls::setting::{AbsentEnd, SetBy};

const DAY: u64 = core_decls::schedule::DAY_MS;
const SIX_MONTHS_MS: i64 = 183 * DAY as i64;
const NINETY_DAYS_MS: i64 = 90 * DAY as i64;

#[test]
fn an_agents_grant_unused_six_months_is_paused_and_a_persons_is_not() {
    let mut v = Vault::with_agents(&["alice", "bob"], &["helper"]);
    let root = v.first.id();
    let bob_grant = grant_of(&v.give_after("alice", v.holder("bob"), None, &[powers::READ], root));
    let helper_grant = grant_of(&v.give_after("alice", v.holder("helper"), None, &[powers::READ], root));
    let (store, mut write) = Store::open_in_memory();
    let used = Moment(1_000);
    apply(&mut write, Batch::new().put(last_use_row(bob_grant, used, &vault_place())).put(last_use_row(helper_grant, used, &vault_place())));
    let view = store.snapshot();
    assert_eq!(last_use_of(&view, &helper_grant), Some(used), "the row reads back");
    let six_months = Value::Int(SIX_MONTHS_MS);
    let check = |id, days: u64, setting: &Value| {
        let grant = v.part.grant(&id).unwrap().0;
        paused(grant, last_use_of(&view, &id), setting, &v.people, Moment(used.0 + days * DAY))
    };
    check(helper_grant, 182, &six_months).unwrap();
    let refusal = check(helper_grant, 183, &six_months).unwrap_err();
    assert_eq!(refusal.word, words::PAUSED);
    for detail in ["paused", "Owner resumes", keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS.as_str()] {
        assert!(refusal.why.contains(detail), "{}", refusal.why);
    }
    check(bob_grant, 10_000, &six_months).unwrap();
    check(helper_grant, 10_000, &Value::Absent).unwrap();
}

#[test]
fn an_end_left_to_the_vault_is_written_at_the_give_and_a_givers_own_end_or_none_stays() {
    let now = Moment(1_000);
    let (person, pack) = (Holder::person(id("ben")), Holder::pack(id("a pack")));
    let (thirty, absent, ninety) = (
        Value::Int(30 * DAY as i64),
        Value::Absent,
        Value::Int(NINETY_DAYS_MS),
    );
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

#[test]
fn agent_pause_and_delegate_end_default_to_absent_while_share_link_keeps_its_default() {
    let decls = setting_keys();
    for key in [
        keys::PERSON_ACCESS_ENDS_AFTER_MS,
        keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
        keys::DELEGATE_ENDS_AFTER_MS,
    ] {
        let decl = decls.iter().find(|d| d.name == key).expect("declared");
        assert_eq!(
            (&decl.default, decl.absent, decl.set_by),
            (&Value::Absent, Some(AbsentEnd::Loosest), SetBy::Risky),
            "{key}"
        );
    }
    let share = decls
        .iter()
        .find(|d| d.name == keys::SHARE_LINK_LASTS_MS)
        .expect("share link declared");
    assert_eq!(share.default, Value::Int(SHARE_LINK_LASTS_DEFAULT_MS));
    assert_eq!(share.absent, None);
}

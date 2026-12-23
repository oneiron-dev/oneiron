//! How long access lasts when nobody writes an end (the owner's ruling on handing someone access, the re-check's
//! row S19): an app or agent unused past the Setting is paused and says how it is resumed, a person is not, and
//! each default is a Setting the Owner changes.

use super::*;
use crate::access::{end_at_give, last_use_of, last_use_row, paused, setting_keys};
use core_decls::grant::{EndChoice, SHARE_LINK_LASTS_DEFAULT_MS, keys};
use core_decls::setting::{AbsentEnd, SetBy};

const DAY: u64 = core_decls::schedule::DAY_MS;
const SIX_MONTHS_MS: i64 = 183 * DAY as i64;
const NINETY_DAYS_MS: i64 = 90 * DAY as i64;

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
    let six_months = Value::Int(SIX_MONTHS_MS);
    let grant = |id: &GrantId| v.part.grant(id).expect("given").0.clone();
    let at = |days: u64| Moment(used.0 + days * DAY);
    assert!(paused(&grant(&helper_grant), last_use_of(&view, &helper_grant), &six_months, &v.people, at(182)).is_ok());
    let refusal = paused(&grant(&helper_grant), last_use_of(&view, &helper_grant), &six_months, &v.people, at(183)).unwrap_err();
    assert_eq!(refusal.word, words::PAUSED);
    assert!(refusal.why.contains("paused") && refusal.why.contains("Owner resumes") && refusal.why.contains(keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS.as_str()), "{}", refusal.why);
    assert!(paused(&grant(&bob_grant), last_use_of(&view, &bob_grant), &six_months, &v.people, at(10_000)).is_ok(), "a person is not paused");
    assert!(paused(&grant(&helper_grant), last_use_of(&view, &helper_grant), &Value::Absent, &v.people, at(10_000)).is_ok(), "absent: no pause");
}

/// The promise of S19 at the give: with `grant.person_access_ends_after_ms` set, an ordinary Grant to a person whose
/// giver wrote no end takes that end; absent, it keeps none; a giver's own end or `Never` stays, and a pack or a
/// machine takes no person's default. A Delegate takes `grant.delegate_ends_after_ms` when its giver leaves the end
/// to it, none when that key is absent, and stays one hop either way.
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

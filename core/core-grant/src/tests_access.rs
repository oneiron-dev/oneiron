//! How long access lasts when nobody writes an end (the owner's ruling on handing someone access, the re-check's
//! row S19): an app or agent unused past the Setting is paused and says how it is resumed, a person never is, and
//! each default is a Setting the Owner changes.

use super::*;
use crate::access::{last_use_of, last_use_row, paused, setting_keys};
use core_decls::grant::{AGENT_ACCESS_PAUSES_AFTER_UNUSED_DEFAULT_MS, SHARE_LINK_LASTS_DEFAULT_MS, keys};
use core_decls::setting::SetBy;

const DAY: u64 = 24 * 60 * 60 * 1000;

/// The door of the pause, with the last-use row written by hand where the Gate would write it at each use: an
/// agent's Grant unused for six months is refused with `grant.paused`, which names the Owner's resume and the
/// Setting; a day short of it, it stands; a person's Grant is never paused; the absent value switches the pause off.
#[test]
fn an_agents_grant_unused_six_months_is_paused_and_a_persons_never_is() {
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
    assert!(paused(&grant(&bob_grant), last_use_of(&view, &bob_grant), &six_months, &v.people, at(10_000)).is_ok(), "a person is never paused");
    assert!(paused(&grant(&helper_grant), last_use_of(&view, &helper_grant), &Value::Absent, &v.people, at(10_000)).is_ok(), "absent: no pause");
}

/// The door of the defaults: each of the three keys is declared once, risky (the Owner changes it), with the
/// owner's defaults: no end for a person, a pause after six months unused for an app or agent, seven days for a
/// one-off share link.
#[test]
fn access_defaults_are_risky_settings_with_the_owners_defaults() {
    let decls = setting_keys();
    let of = |name: &core_base::register::Name| decls.iter().find(|k| k.name == *name).expect("declared");
    assert_eq!(decls.len(), 3);
    assert!(decls.iter().all(|k| k.set_by == SetBy::Risky));
    assert_eq!(of(&keys::PERSON_ACCESS_ENDS_AFTER_MS).default, Value::Absent);
    assert_eq!(of(&keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS).default, Value::Int(183 * DAY as i64));
    assert_eq!(of(&keys::SHARE_LINK_LASTS_MS).default, Value::Int(SHARE_LINK_LASTS_DEFAULT_MS));
    assert_eq!(SHARE_LINK_LASTS_DEFAULT_MS, 7 * DAY as i64);
}

//! THE GATE ON THE RAISE under the DEFAULT build (the switch's join, run 10): a build that does not allow the raise
//! (`Tables::line_raise_allowed` false, as the Gate's open builds its tables unless its host allows it) counts every
//! act on `vault.crypto_policy` that asks a signature line above format 1 for nothing, in the word
//! `secret.policy_line_raise_not_built`, whoever signed it and however it came. Each way to line 2 is walked here on
//! the real fold: after each the line in force is 1 and no key but the root holds pins.

use super::policy_line::{dual_act, pinned_root_and_a_grant_holder, policy_act};
use super::*;
use core_decls::setting::Value;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_setting::SettingPlace;

/// The tables of the default build: the policy's key with Secret's order and check, the raise NOT allowed.
pub(super) fn default_tables() -> Arc<Tables> {
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    core.keys = vec![core_secret::policy::key()];
    let tables = core_pack::put_together_with(
        &core,
        &[],
        &core_secret::policy::supplied_rules_by_verdict(),
    )
    .expect("the core with the policy's key");
    assert!(
        !tables.line_raise_allowed,
        "the tables of a build allow no raise unless its host says so"
    );
    Arc::new(tables)
}

fn not_built() -> Option<Verdict> {
    Some(Verdict::CountsForNothing(
        core_secret::words::POLICY_LINE_RAISE_NOT_BUILT,
    ))
}

/// The value in force of the policy as the fold holds it, with its standing.
fn in_force(m: &TestMachine) -> (core_setting::SlotRead, core_decls::setting::SlotStanding) {
    let slot = core_setting::SlotId {
        key: KEY_CRYPTO_POLICY,
        place: SettingPlace::Vault,
    };
    m.folded
        .setting
        .read(&slot, &m.tables.keys, &core_setting::SlotRead::NoRow)
        .expect("a key of the table")
}

/// THE WHOLE SENTENCE after every way to line 2: the line the value in force asks is 1 (the folded value and the one
/// read a seal is handed), and no key but the root holds pins, so no seal or signature waits for line 2.
pub(super) fn line_1_stands(m: &TestMachine, keys: &[PublicKey]) {
    let line_of = |value: &Value| {
        core_secret::policy::line_asked(value).unwrap_or(core_secret::SIGNATURE_FORMAT)
    };
    if let (core_setting::SlotRead::Value(value), _) = in_force(m) {
        assert_eq!(
            line_of(&value),
            core_secret::SIGNATURE_FORMAT,
            "the line in force as folded"
        );
    }
    assert_eq!(
        line_of(&m.read().crypto_policy().value),
        core_secret::SIGNATURE_FORMAT,
        "the line a seal is handed"
    );
    let root = m.folded.vault.root().map(|r| r.key);
    for key in keys.iter().filter(|key| Some(**key) != root) {
        assert!(
            m.folded.vault.pins_of(key).is_none(),
            "a key other than the root holds pins under the default build"
        );
    }
}

fn line_2() -> Policy {
    Policy {
        signed_as: 2,
        ..Policy::default_of_the_build().next_revision()
    }
}

/// The acts `m` holds, in Vault's order.
fn held_in_order(m: &TestMachine) -> Vec<SignedAct> {
    let held = log::acts(&m.view());
    core_vault::fold_order(held.iter(), &BTreeSet::new())
        .acts
        .iter()
        .filter_map(|id| held.iter().find(|a| a.id() == *id).cloned())
        .collect()
}

/// A Grant holder's act that asks line 2 (a Grant of the Owner's names the policy's key; the holder's key has no
/// pins): the gate's word comes first, before the holder's own line or the Owners' pins are asked.
#[test]
fn a_grant_holders_act_asking_line_2_counts_for_nothing_under_the_default_build() {
    let (m, mut a, holder, base) = pinned_root_and_a_grant_holder();
    let asks = policy_act(&mut a, &holder, &line_2(), &[], log::heads(&m.view()));
    let here = every_arrival_order_on(&default_tables(), &base, &[asks.clone()]);
    assert_eq!(log::verdict(&here.view(), &asks.id()), not_built());
    line_1_stands(
        &here,
        &[a.s.ks.public(&holder).expect("a key of this test")],
    );
}

// Guards against the root's raise entering line 2 on a default build.
#[test]
fn the_pinned_roots_raise_counts_for_nothing_under_the_default_build() {
    let (m, mut a, _holder, base) = pinned_root_and_a_grant_holder();
    let root = a.owner;
    let raised = dual_act(&mut a, &root, &line_2(), &[], log::heads(&m.view()));
    let here = every_arrival_order_on(&default_tables(), &base, &[raised.clone()]);
    assert_eq!(
        log::verdict(&here.view(), &raised.id()),
        not_built(),
        "the pinned root's raise counts for nothing here"
    );
}

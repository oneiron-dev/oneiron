use super::policy_line::{dual_act, pinned_root_and_a_grant_holder, policy_act};
use super::*;
use core_decls::setting::Value;
use core_secret::policy::KEY_CRYPTO_POLICY;
use core_setting::SettingPlace;

use super::enrolment_pins::raise;

fn default_tables() -> Arc<Tables> {
    let tables = super::policy_line::defaults();
    assert!(!tables.line_raise_allowed);
    Arc::new(tables)
}

fn not_built() -> Option<Verdict> {
    Some(Verdict::CountsForNothing(
        core_secret::words::POLICY_LINE_RAISE_NOT_BUILT,
    ))
}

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

fn line_1_stands(m: &TestMachine, keys: &[PublicKey]) {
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

#[test]
fn a_grant_holders_act_asking_line_2_counts_for_nothing_under_the_default_build() {
    let (m, mut a, holder, base) = pinned_root_and_a_grant_holder();
    let asks = policy_act(&mut a, &holder, &raise(), &[], log::heads(&m.view()));
    let here = every_arrival_order_on(&default_tables(), &base, std::slice::from_ref(&asks));
    assert_eq!(log::verdict(&here.view(), &asks.id()), not_built());
    line_1_stands(
        &here,
        &[a.s.ks.public(&holder).expect("a key of this test")],
    );
}

#[test]
fn the_pinned_roots_raise_counts_for_nothing_under_the_default_build() {
    let (m, mut a, _holder, base) = pinned_root_and_a_grant_holder();
    let root = a.owner;
    let raised = dual_act(&mut a, &root, &raise(), &[], log::heads(&m.view()));
    let here = every_arrival_order_on(&default_tables(), &base, std::slice::from_ref(&raised));
    assert_eq!(
        log::verdict(&here.view(), &raised.id()),
        not_built(),
        "the pinned root's raise counts for nothing here"
    );
    line_1_stands(&here, &[a.owner_pub]);
}

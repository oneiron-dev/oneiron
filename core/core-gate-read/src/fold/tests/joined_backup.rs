//! The switch review's second HIGH (the switch's design, part 15, R7), the Gate's share: on a copy that joined on the
//! Owner's word `replica.no_other_machine_left`, the policy its backup held is not sealed under until an act written
//! after the join states it again ([`crate::crypto_policy::stated_again_after_the_join`]) by an Owner's own act
//! (`fold::policy_restated_by_an_owner`); `ReadState::crypto_policy` asks both on every machine whose fold holds the
//! join act, reading the policy Unreadable for sealing until then.

use super::*;
use core_decls::setting::Value;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotWrite};

fn policy_payload(value: &Policy, seen: &[ActId]) -> Vec<u8> {
    SettingActPayload {
        writes: vec![SlotWrite::set(
            KEY_CRYPTO_POLICY,
            SettingPlace::Vault,
            &value.to_value(),
            seen.iter().map(|s| s.0).collect(),
        )],
    }
    .encode()
}

fn policy_tables() -> Arc<Tables> {
    let mut core = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
    core.keys = vec![core_secret::policy::key()];
    let mut tables = core_pack::put_together_with(
        &core,
        &[],
        &core_secret::policy::supplied_rules_by_verdict(),
    )
    .expect("the core with the policy's key");
    // The pin line's tests build what the default build keeps closed: the raise of the line is allowed here.
    tables.line_raise_allowed = true;
    Arc::new(tables)
}

/// The review's sequence: the backup's log states revision 2 (in the review, the revision before the lost machines
/// counted ML-KEM-1024 as nothing); the copy is joined on the Owner's word that no other machine is left. Before the
/// mend the copy sealed under revision 2 at once. Now revision 2, in force, is not stated again after the join; the
/// Owner's revision 3, written after the join act, is.
#[test]
fn after_a_join_on_the_owners_word_the_backups_policy_counts_for_sealing_only_once_stated_again() {
    let tables = policy_tables();
    let mut m = TestMachine::new(&tables, false);
    let mut a = start_a(&m);
    m.take_all(&a.acts);
    let owner = a.owner;
    let revision_2 = Policy::default_of_the_build().next_revision();
    let backups = a.s.next(
        &m,
        &owner,
        a.vault,
        core_setting::ACT_SET,
        policy_payload(&revision_2, &[]),
    );
    assert_eq!(
        m.take(&backups),
        FoldOutcome::Counted,
        "the backup's own policy"
    );
    let word = core_replica::copies::NoOtherMachineLeft {
        storage: id("the landed copy"),
        vault: a.vault,
    };
    let join = a.s.next(
        &m,
        &owner,
        a.vault,
        core_replica::copies::KIND_ACT_NO_OTHER_MACHINE_LEFT,
        bytes(&word),
    );
    assert_eq!(
        m.take(&join),
        FoldOutcome::Counted,
        "the Owner's word that no other machine is left"
    );
    let slot = SlotId {
        key: KEY_CRYPTO_POLICY,
        place: SettingPlace::Vault,
    };
    let in_force = || m.read().crypto_policy().value;
    assert_eq!(in_force(), revision_2.to_value());
    let stated_again = |m: &TestMachine, value: &Value| {
        crate::crypto_policy::stated_again_after_the_join(
            &m.folded.setting,
            &m.tables.keys,
            &m.folded.values.ancestry,
            &join.id(),
            value,
        )
    };
    assert!(
        !stated_again(&m, &revision_2.to_value()),
        "the backup's revision 2 is not sealed under after the join"
    );
    // The door, through the one read every seal takes, on a machine that holds the join act and no copy row of its
    // own: the policy reads Unreadable, so `seal_under` waits (`WaitsFor::Unreadable`).
    assert_eq!(
        m.read().crypto_policy().standing,
        core_secret::PolicyStanding::Unreadable,
        "every seal waits"
    );

    let revision_3 = revision_2.next_revision();
    let again = a.s.next(
        &m,
        &owner,
        a.vault,
        core_setting::ACT_SET,
        policy_payload(
            &revision_3,
            &m.folded
                .setting
                .heads(&slot)
                .into_iter()
                .map(ActId)
                .collect::<Vec<_>>(),
        ),
    );
    assert_eq!(
        m.take(&again),
        FoldOutcome::Counted,
        "the Owner states the policy again after the join"
    );
    assert_eq!(m.read().crypto_policy().value, revision_3.to_value());
    assert!(
        stated_again(&m, &revision_3.to_value()),
        "stated again, one revision up, after the join"
    );
    assert_eq!(
        m.read().crypto_policy().standing,
        core_secret::PolicyStanding::Settled,
        "seals go on under the Owner's revision 3"
    );
}

/// The sequences reading's MED on the hold: only an act of an OWNER's written after the join lifts it. A Grant
/// holder's counted act one revision up (the backup's revision 2, the join, then his revision 3) states a revision
/// above the join, and before the mend that lifted the hold, so the copy sealed under the backup's lists without the
/// Owner having seen them. Now the hold stands until the Owner's own revision 4 after it, and the holder's revision 5
/// after the Owner's brings no hold back.
#[test]
fn after_a_join_on_the_owners_word_only_an_owners_act_lifts_the_hold_on_the_backups_policy() {
    let (mut m, mut a, holder, _) = super::policy_line::pinned_root_and_a_grant_holder();
    let owner = a.owner;
    let slot = SlotId {
        key: KEY_CRYPTO_POLICY,
        place: SettingPlace::Vault,
    };
    let heads = |m: &TestMachine| {
        m.folded
            .setting
            .heads(&slot)
            .into_iter()
            .map(ActId)
            .collect::<Vec<_>>()
    };
    let revision_2 = Policy::default_of_the_build().next_revision();
    let backups = a.s.next(
        &m,
        &owner,
        a.vault,
        core_setting::ACT_SET,
        policy_payload(&revision_2, &[]),
    );
    assert_eq!(
        m.take(&backups),
        FoldOutcome::Counted,
        "the backup's own policy"
    );
    let word = core_replica::copies::NoOtherMachineLeft {
        storage: id("the landed copy"),
        vault: a.vault,
    };
    let join = a.s.next(
        &m,
        &owner,
        a.vault,
        core_replica::copies::KIND_ACT_NO_OTHER_MACHINE_LEFT,
        bytes(&word),
    );
    assert_eq!(
        m.take(&join),
        FoldOutcome::Counted,
        "the Owner's word that no other machine is left"
    );
    let lifted = |m: &TestMachine| {
        let in_force = m.read().crypto_policy().value;
        crate::crypto_policy::stated_again_after_the_join(
            &m.folded.setting,
            &m.tables.keys,
            &m.folded.values.ancestry,
            &join.id(),
            &in_force,
        ) && crate::fold::policy_restated_by_an_owner(&m.folded, &m.view(), &join.id())
    };

    let revision_3 = revision_2.next_revision();
    let by_the_holder = a.s.next(
        &m,
        &holder,
        a.vault,
        core_setting::ACT_SET,
        policy_payload(&revision_3, &heads(&m)),
    );
    assert_eq!(
        m.take(&by_the_holder),
        FoldOutcome::Counted,
        "a Grant holder's act one revision up"
    );
    assert_eq!(m.read().crypto_policy().value, revision_3.to_value());
    assert!(!lifted(&m), "a Grant holder's act lifts no hold");
    assert_eq!(
        m.read().crypto_policy().standing,
        core_secret::PolicyStanding::Unreadable,
        "every seal still waits"
    );

    let revision_4 = revision_3.next_revision();
    let by_the_owner = a.s.next(
        &m,
        &owner,
        a.vault,
        core_setting::ACT_SET,
        policy_payload(&revision_4, &heads(&m)),
    );
    assert_eq!(
        m.take(&by_the_owner),
        FoldOutcome::Counted,
        "the Owner states the policy again after the join"
    );
    assert!(lifted(&m), "the Owner's own act after the join lifts it");
    assert_eq!(
        m.read().crypto_policy().standing,
        core_secret::PolicyStanding::Settled
    );

    // The hold does not come back: the Grant holder's revision 5 after the Owner's restatement.
    let revision_5 = revision_4.next_revision();
    let later = a.s.next(
        &m,
        &holder,
        a.vault,
        core_setting::ACT_SET,
        policy_payload(&revision_5, &heads(&m)),
    );
    assert_eq!(
        m.take(&later),
        FoldOutcome::Counted,
        "a Grant holder's act after the Owner's"
    );
    assert_eq!(m.read().crypto_policy().value, revision_5.to_value());
    assert_eq!(
        m.read().crypto_policy().standing,
        core_secret::PolicyStanding::Settled,
        "seals go on: the Owner restated it"
    );
}
